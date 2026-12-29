using System;
using System.IO;
using System.Windows.Forms;
using System.Drawing;
using System.Reflection;
using System.Threading;
using System.Linq;
class TestSetup {
    static Form form;
    static T Field<T>(string name) {
        return (T)form.GetType().GetField(name,BindingFlags.Instance|BindingFlags.NonPublic).GetValue(form);
    }
    static void Check(bool ok,string msg) {
        if(!ok) throw new InvalidOperationException(msg);
        Console.WriteLine("PASS "+msg);
    }
    static void Show(string file) {
        form.StartPosition=FormStartPosition.Manual;
        form.Location=new Point(-5000,-5000);
        form.ShowInTaskbar=false;
        form.Show();Application.DoEvents();
        Save(file);
    }
    static void Save(string file) {
        Application.DoEvents();
        using(var b=new Bitmap(form.Width,form.Height)) {
            form.DrawToBitmap(b,new Rectangle(Point.Empty,form.Size)); b.Save(Path.GetFullPath(file+".png"));
        }
    }
    [STAThread] static int Main(string[] args) {
        Application.EnableVisualStyles();Application.SetCompatibleTextRenderingDefault(false);
        Control.CheckForIllegalCrossThreadCalls=true;
        string temp=Path.Combine(Path.GetFullPath(args[1]),"Setup-test-"+Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(temp);
        try {
            var asm=Assembly.LoadFile(Path.GetFullPath(args[0]));
            var type=asm.GetType("Setup");
            string msi=(string)asm.GetType("Package").GetMethod("Unpack").Invoke(null,new object[]{temp});
            Check(File.ReadAllBytes(msi).SequenceEqual(File.ReadAllBytes(args[2])),"embedded MSI");
            using(form=(Form)Activator.CreateInstance(type)) {
                Show("target/Setup-existing");
                Console.WriteLine(Field<Label>("summary").Text+"   "+Field<Label>("space").Text);
                Check(Field<CheckBox>("keep").Checked==(bool)asm.GetType("Package").GetProperty("Current").GetValue(null,null),
                      "update an older package by default");
                foreach(string key in new[]{"vst","app"}) {
                    var box=Field<CheckBox>(key);
                    Check(box.Enabled || box.Checked || Field<CheckBox>("keep").Checked,"retain installed component "+key);
                }
                form.Close();
            }
            var cfg=Path.Combine(temp,"isolated.library");
            var dir=Path.Combine(temp,"Test Library");
            Environment.SetEnvironmentVariable("EMBER_LIBRARY_CONFIG",cfg);
            File.WriteAllText(cfg,dir+"\n");
            using(form=(Form)Activator.CreateInstance(type)) {
                Show("target/Setup-empty");
                var list=Field<ListView>("list");var tabs=Field<Button[]>("tabs");
                Check(list.CheckedItems.Count==2,"two recommended sounds");
                tabs[3].PerformClick();
                list.Items[0].Checked=true;
                Save("target/Setup-check");
                tabs[0].PerformClick(); Check(list.CheckedItems.Count==2,"recommendations retained");
                tabs[3].PerformClick(); Check(list.Items[0].Checked,"bank retained");
                var buttons=Field<Panel>("options").Controls.OfType<Button>();
                buttons.Single(b=>b.Text=="清空全部").PerformClick();
                Check(list.CheckedItems.Count==0,"clear selection");
                tabs[2].PerformClick();Field<TextBox>("search").Text="S0529";
                buttons.Single(b=>b.Text=="全选列表").PerformClick();
                Check(list.CheckedItems.Count==1 && list.Items.Count==1,"filtered select");
                if(args.Length==4 && Field<CheckBox>("keep").Checked) {
                    // The first test window was closed without an Application.Run loop.
                    SynchronizationContext.SetSynchronizationContext(new WindowsFormsSynchronizationContext());
                    Field<Button>("go").PerformClick();
                    var start=DateTime.UtcNow;
                    while(Field<Button>("go").Text!="完成" && (DateTime.UtcNow-start).TotalSeconds<55) {
                        Application.DoEvents();Thread.Sleep(10);
                    }
                    Save("target/Setup-done");
                    Check(Field<bool>("finished") && Field<Button>("go").Enabled && Field<ProgressBar>("bar").Value==1000 &&
                        Directory.GetFiles(dir,"*.nsmp4",SearchOption.AllDirectories).Length==1,"online download and import through Setup");
                    Field<Button>("go").PerformClick();
                    Check(form.IsDisposed,"finish closes the wizard");
                }
                else form.Close();
            }
            return 0;
        } catch(Exception e) {Console.Error.WriteLine(e);return 1;}
        finally {Directory.Delete(temp,true);}
    }
}
