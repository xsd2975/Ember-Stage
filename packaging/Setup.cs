using System;
using System.IO;
using System.Linq;
using System.Collections.Generic;
using System.Drawing;
using System.Windows.Forms;
using System.Threading;
using System.Threading.Tasks;
using System.Diagnostics;
using System.Reflection;
using System.Runtime.InteropServices;

[assembly: AssemblyTitle("Ember Stage Setup")]

static class Package {
    [DllImport("msi.dll", CharSet=CharSet.Unicode)]
    static extern int MsiQueryProductState(string product);
    [DllImport("msi.dll", CharSet=CharSet.Unicode)]
    static extern int MsiQueryFeatureState(string product,string feature);
    const string Old="{44746663-B341-414E-AFA6-364FCCBED318}";
    [DllImport("msi.dll", CharSet=CharSet.Unicode)]
    static extern uint MsiEnumRelatedProducts(string upgrade,uint reserved,uint index,System.Text.StringBuilder product);
    static IEnumerable<string> Products() {
        var id=new System.Text.StringBuilder(39);
        for(uint i=0;MsiEnumRelatedProducts(BuildInfo.Upgrade,0,i,id)==0;i++) {
            var product=id.ToString();
            if(MsiQueryProductState(product)==5) yield return product;
        }
    }
    public static bool Installed {get {return Products().Any();}}
    public static bool Current {get {return MsiQueryProductState(BuildInfo.Product)==5;}}
    public static bool Has(string feature) {
        return Products().Any(id=>MsiQueryFeatureState(id,id==Old?"Main":feature)==3);
    }
    public static string Features(bool plugin,bool player) {
        return "Main"+(plugin?",VST3":"")+(player?",Standalone":"");
    }
    public static string Unpack(string folder) {
        var asm=typeof(Package).Assembly;
        string file=Path.Combine(folder,"Ember-Stage-"+BuildInfo.Label+".msi");
        string sha;
        using(var reader=new StreamReader(asm.GetManifestResourceStream("sha256.txt"))) sha=reader.ReadToEnd().Trim();
        Directory.CreateDirectory(folder);
        if(File.Exists(file) && Store.Digest(file)==sha) return file;
        var temp=Path.Combine(folder,Guid.NewGuid().ToString("N")+".tmp");
        try {
            using(var s=asm.GetManifestResourceStream("Stage.msi"))
            using(var dst=new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None)) s.CopyTo(dst);
            if(Store.Digest(temp)!=sha) throw new IOException("程序包校验失败，请重新获取安装程序。");
            if(File.Exists(file)) File.Replace(temp,file,null);
            else File.Move(temp,file);
        } finally {File.Delete(temp);}
        return file;
    }
    public static bool Install(string features) {
        // Keep the original MSI available to Windows Installer for later feature changes.
        var folder=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Ember Stage","Installer",BuildInfo.Label);
        var file=Unpack(folder);
        var log=Path.Combine(folder,"install.log");
        var start=new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"msiexec.exe"),
            "/i \""+file+"\" ADDLOCAL="+features+" /passive /norestart /L*v \""+log+"\""){
            UseShellExecute=true,Verb="runas",WorkingDirectory=Environment.SystemDirectory
        };
        using(var p=Process.Start(start)) {
            p.WaitForExit();
            if(p.ExitCode==1602) throw new OperationCanceledException();
            if(p.ExitCode==3010) return true;
            if(p.ExitCode!=0 || features.Split(',').Any(f=>MsiQueryFeatureState(BuildInfo.Product,f)!=3))
                throw new IOException("Windows Installer 返回 "+p.ExitCode+"。请关闭宿主后重试。\n日志位于 "+log);
        }
        return false;
    }
}

sealed class Setup : Form {
    static readonly Color ink=Color.FromArgb(34,37,42), dim=Color.FromArgb(89,94,104),
        paper=Color.FromArgb(244,245,247), red=Color.FromArgb(175,51,32);
    readonly Sound[] catalog=Sound.Catalog();
    readonly HashSet<Sound> ready=new HashSet<Sound>(), chosen=new HashSet<Sound>();
    readonly Panel options=new Panel();
    readonly CheckBox vst,app,keep;
    readonly TextBox path,search;
    readonly ListView list;
    readonly Label summary,space,notice;
    readonly Button go,exit,original;
    readonly Button[] tabs;
    readonly ProgressBar bar;
    bool updating,installing,finished,restart;
    int tab;
    CancellationTokenSource stop;
    static bool Starter(Sound x) {return x.Name.StartsWith("P0005 ") || x.Name.StartsWith("S0596 ");}
    static string FormatSize(long n) {
        if(n<1048576) return (n/1024d).ToString("0.0")+" KB";
        return n>=1073741824?(n/1073741824d).ToString("0.00")+" GB":(n/1048576d).ToString("0.0")+" MB";
    }
    static T Put<T>(Control parent,T c,string text,int x,int y,int w,int h) where T:Control {
        c.Text=text;c.SetBounds(x,y,w,h);c.ForeColor=ink;
        var l=c as Label;
        if(l!=null) {l.TextAlign=ContentAlignment.MiddleLeft;l.AutoEllipsis=true;}
        var b=c as Button;
        if(b!=null) {
            b.FlatStyle=FlatStyle.Flat;b.BackColor=Color.White;b.FlatAppearance.BorderColor=Color.FromArgb(206,209,215);
            b.Cursor=Cursors.Hand;
        }
        parent.Controls.Add(c);
        return c;
    }
    Button Btn(string text,int x,int y,int w,Action action) {
        var b=Put(options,new Button(),text,x,y,w,31);
        b.Click+=(s,e)=>{try {action();} catch(Exception err){Warn(err.Message);}};
        return b;
    }
    void Warn(string text) {MessageBox.Show(this,text,Text,MessageBoxButtons.OK,MessageBoxIcon.Warning);}
    public Setup() {
        Text="Ember Stage  ·  安装";
        Font=new Font("Microsoft YaHei UI",9.5f);
        BackColor=paper; ClientSize=new Size(896,636);
        FormBorderStyle=FormBorderStyle.FixedSingle;MaximizeBox=false;
        StartPosition=FormStartPosition.CenterScreen;
        AutoScaleDimensions=new SizeF(96,96);AutoScaleMode=AutoScaleMode.Dpi;
        var title=Put(this,new Panel(),"",0,0,896,58);
        title.BackColor=ink;
        title.Paint+=(s,e)=>{
            float scale=title.Height/58f;
            e.Graphics.SmoothingMode=System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
            using(var pen=new Pen(Color.Coral,4*scale))
                for(int x=24;x<=44;x+=10) e.Graphics.DrawLine(pen,x*scale,40*scale,(x+8)*scale,18*scale);
        };
        var name=Put(title,new Label(),"EMBER STAGE",68,6,220,46);
        name.Font=new Font("Segoe UI",16,FontStyle.Bold);name.ForeColor=Color.White;
        var version=Put(title,new Label(),"安装与音色下载   /   "+BuildInfo.Label+"   Windows x64",380,8,492,42);
        version.ForeColor=Color.Gainsboro;version.TextAlign=ContentAlignment.MiddleRight;
        Put(this,options,"",0,58,896,449);
        Put(options,new Label(),"程序组件",24,8,85,34).Font=new Font(Font,FontStyle.Bold);
        vst=Put(options,new CheckBox(),"VST3 插件",120,8,122,34);
        app=Put(options,new CheckBox(),"独立版",250,8,108,34);
        Put(options,new Label(),"含 Ember Library 音色管理器",362,8,246,34).ForeColor=dim;
        keep=Put(options,new CheckBox(),"保留已安装程序，仅管理音色",622,8,250,34);
        vst.Checked=app.Checked=true;
        keep.Visible=Package.Installed;
        keep.Checked=Package.Current;
        keep.CheckedChanged+=(s,e)=>{SetFeatures();Summary();};
        SetFeatures();
        Put(options,new Label(),"音色目录",24,50,85,32).Font=new Font(Font,FontStyle.Bold);
        path=Put(options,new TextBox(),"",120,54,638,28);
        path.ReadOnly=true;path.BackColor=Color.White;
        string current=Store.Current();
        path.Text=current.Length>0?current:Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments),"Ember Library");
        Btn("更改…",770,50,102,Choose);
        tabs=new[]{Btn("推荐",24,98,82,()=>ShowTab(0)),Btn("钢琴",109,98,100,()=>ShowTab(1)),
            Btn("采样",212,98,100,()=>ShowTab(2)),Btn("预设包",315,98,114,()=>ShowTab(3))};
        Put(options,new Label(),"搜索",450,97,47,32).ForeColor=dim;
        search=Put(options,new TextBox(),"",495,101,174,28);
        Btn("全选列表",680,98,95,()=>SelectShown(true));
        Btn("清空全部",780,98,92,()=>SelectShown(false));
        list=Put(options,new ListView(),"",24,139,848,263);
        list.View=View.Details;list.CheckBoxes=true;list.FullRowSelect=true;list.MultiSelect=false;
        list.HeaderStyle=ColumnHeaderStyle.Nonclickable;list.HideSelection=false;list.BorderStyle=BorderStyle.FixedSingle;
        list.Columns.Add("音色 / 预设包",385);list.Columns.Add("分类 / 内容",205);
        list.Columns.Add("下载大小",116);list.Columns.Add("状态",108);
        list.ItemCheck+=Check;
        original=Btn("官网原链",766,411,106,()=>{
            if(list.SelectedItems.Count!=0) Process.Start(((Sound)list.SelectedItems[0].Tag).Url);
        });
        list.SelectedIndexChanged+=(s,e)=>original.Enabled=list.SelectedItems.Count>0;
        search.TextChanged+=(s,e)=>Rows();
        space=Put(options,new Label(),"",24,408,730,36);space.ForeColor=dim;
        bar=Put(this,new ProgressBar(),"",24,510,848,7);bar.Maximum=1000;
        summary=Put(this,new Label(),"",24,527,840,30);summary.Font=new Font(Font.FontFamily,11,FontStyle.Bold);
        notice=Put(this,new Label(),"",24,561,570,59);notice.ForeColor=dim;
        exit=Put(this,new Button(),"取消",603,570,100,40);
        go=Put(this,new Button(),"安装",715,570,157,40);
        go.BackColor=red;go.ForeColor=Color.White;go.FlatAppearance.BorderSize=0;go.Font=new Font(Font,FontStyle.Bold);
        go.Click+=(s,e)=>{if(finished) Close();else Start();};
        exit.Click+=(s,e)=>{if(stop==null) Close();else Cancel();};
        FormClosing+=(s,e)=>{if(stop!=null){e.Cancel=true;if(!installing) Cancel();}};
        Scan(true);
        Shown+=(s,e)=>Rows();
    }
    void SetFeatures() {
        bool present=Package.Installed;
        vst.Enabled=!keep.Checked && !Package.Has("VST3");
        app.Enabled=!keep.Checked && !Package.Has("Standalone");
        if(present) {vst.Checked=Package.Has("VST3");app.Checked=Package.Has("Standalone");}
    }
    void Choose() {
        using(var d=new FolderBrowserDialog{SelectedPath=path.Text,Description="选择音色库根目录，安装完成后将在插件中启用此库。"}) {
            if(d.ShowDialog(this)!=DialogResult.OK) return;
            path.Text=d.SelectedPath; Scan(false);
        }
    }
    void Scan(bool initial) {
        ready.Clear();
        foreach(var sound in catalog) if(sound.Installed(path.Text)) ready.Add(sound);
        chosen.ExceptWith(ready);
        if(initial && ready.Count==0) chosen.UnionWith(catalog.Where(Starter));
        ShowTab(initial && ready.Count>0?3:tab);
    }
    IEnumerable<Sound> Group(int i) {
        if(i==0) return catalog.Where(Starter);
        string type=new[]{"","pianos","samples","banks"}[i];
        return catalog.Where(x=>x.Type==type);
    }
    void ShowTab(int i) {
        tab=i;
        if(search.Text!="") search.Clear();else Rows();
    }
    void Rows() {
        updating=true;
        list.BeginUpdate();list.Items.Clear();
        var query=search.Text.Trim();
        foreach(var x in Group(tab).Where(a=>(a.Name+" "+a.Group).IndexOf(query,StringComparison.OrdinalIgnoreCase)>=0)) {
            bool has=ready.Contains(x);
            var row=new ListViewItem(new[]{x.Name,x.Bank?x.Group+" 预设 / "+x.Instruments+" 乐器":x.Group,
                FormatSize(x.Size),has?"已安装":"可下载"});
            row.Tag=x;row.Checked=has || chosen.Contains(x);
            if(has) row.ForeColor=Color.FromArgb(65,117,92);
            if(list.Items.Count%2==1) row.BackColor=Color.FromArgb(248,249,251);
            list.Items.Add(row);
        }
        list.EndUpdate();updating=false;
        if(list.Items.Count>0) list.Items[0].Selected=true;
        original.Enabled=list.SelectedItems.Count>0;
        Summary();
    }
    void Check(object sender,ItemCheckEventArgs e) {
        if(updating) return;
        var item=(Sound)list.Items[e.Index].Tag;
        if(ready.Contains(item)) {e.NewValue=CheckState.Checked;return;}
        if(e.NewValue==CheckState.Checked) chosen.Add(item);else chosen.Remove(item);
        Summary();
    }
    void SelectShown(bool all) {
        if(!all) chosen.Clear();
        else foreach(ListViewItem row in list.Items) {
            var sound=(Sound)row.Tag;
            if(!ready.Contains(sound)) chosen.Add(sound);
        }
        Rows();
    }
    Sound[] Queue() {
        return chosen.OrderByDescending(x=>x.Bank).ThenByDescending(x=>x.Size).ThenBy(x=>x.Name).ToArray();
    }
    static long Required(Sound[] queue) {
        long total=0,peak=0;
        foreach(var x in queue) {
            total+=x.Bank?x.Size*2:x.Size;
            peak=Math.Max(peak,total+(x.Bank?x.Size:0));
        }
        return peak;
    }
    long Free() {
        try {return new DriveInfo(Path.GetPathRoot(path.Text)).AvailableFreeSpace;}
        catch(IOException) {return -1;} catch(ArgumentException) {return -1;}
    }
    bool ChangeLibrary() {
        return !String.Equals(path.Text,Store.Current(),StringComparison.OrdinalIgnoreCase) && (ready.Count!=0 || chosen.Count!=0);
    }
    void Summary() {
        if(stop!=null) return;
        for(int i=0;i<4;i++) {
            tabs[i].BackColor=i==tab?ink:Color.White;
            tabs[i].ForeColor=i==tab?Color.White:ink;
            int count=Group(i).Count(x=>chosen.Contains(x));
            tabs[i].Text=new[]{"推荐","钢琴","采样","预设包"}[i]+"  "+(count==0?"":count+"/")+Group(i).Count();
        }
        var queue=Queue();long free=Free(),required=Required(queue);
        bool shortSpace=free>=0 && required>free;
        space.Text="已安装 "+ready.Count+" / "+catalog.Length+"    ·    自动跳过已有音色"+
            (free<0?"":"    ·    可用 "+FormatSize(free))+(required==0?"":"    ·    建议预留 "+FormatSize(required));
        space.ForeColor=shortSpace?red:dim;
        summary.Text=chosen.Count>0?"已勾选 "+chosen.Count+" 项     /     从 Nord 官网下载 "+FormatSize(queue.Sum(x=>x.Size)):
            keep.Checked?(ChangeLibrary()?"启用所选音色库":"当前无需下载，已安装的程序和音色会保留"):"仅安装程序，不下载音色";
        notice.Text=shortSpace?"空间不足，请减少选择或更改音色目录。":
            (keep.Checked?(chosen.Count==0 && !ChangeLibrary()?"想换一个音色目录，请点击「更改…」。":""):"安装前请关闭 FL Studio 等宿主。")+
            (ChangeLibrary()?"完成后将启用所选音色目录。":"")+
            (chosen.Count>0?"\n请遵守 Nord 的下载及使用条款。":"");
        go.Enabled=!shortSpace;
        go.Text=keep.Checked?(chosen.Count>0?"开始下载":ChangeLibrary()?"启用此库":"完成"):
            (chosen.Count==0?"安装":"安装并下载");
    }
    void Cancel() {
        stop.Cancel();exit.Enabled=false;notice.Text="正在取消，已完成的项目会保留。";
    }
    async void Start() {
        if(stop!=null) return;
        if(keep.Checked && chosen.Count==0 && !ChangeLibrary()) {Close();return;}
        var queue=Queue();
        var features=Package.Features(vst.Checked,app.Checked);
        var folder=path.Text;
        options.Enabled=go.Enabled=false;exit.Text="取消下载";
        stop=new CancellationTokenSource();
        var ct=stop.Token;
        int done=0;
        bool install=!keep.Checked;
        try {
            if(install) {
                installing=true;exit.Enabled=false;bar.Style=ProgressBarStyle.Marquee;
                summary.Text="正在安装 Ember Stage";
                notice.Text="请确认 Windows 的安装提示。";
                restart=await Task.Run(()=>Package.Install(features));
                keep.Visible=keep.Checked=true;
                SetFeatures();
            }
            installing=false;bar.Style=ProgressBarStyle.Continuous;exit.Enabled=true;
            long total=queue.Sum(x=>x.Size),completed=0;
            foreach(var x in queue) {
                ct.ThrowIfCancellationRequested();
                summary.Text=(done+1)+" / "+queue.Length+"     "+x.Name;
                long previous=completed;
                notice.Text="正在连接 Nord 官网…";
                await Task.Run(()=>Store.Install(x,folder,null,ct,(state,n)=>{
                    BeginInvoke(new Action(()=>{
                        if(stop==null || ct!=stop.Token || ct.IsCancellationRequested) return;
                        notice.Text=state+"     "+n+"%";
                        int percent=state=="校验文件"?(x.Bank?80:98):
                            state=="整理预设和采样"?80+n*19/100:state=="从 Nord 下载"?n*(x.Bank?80:98)/100:n;
                        bar.Value=Math.Max(bar.Value,(int)((previous+x.Size*percent/100)*1000/total));
                    }));
                }));
                completed+=x.Size;done++;chosen.Remove(x);
            }
            if(ChangeLibrary() || done>0) Store.Use(folder);
            finished=true;
        } catch(Exception err) {
            bool cancel=ct.IsCancellationRequested || err is OperationCanceledException ||
                (err is System.ComponentModel.Win32Exception && ((System.ComponentModel.Win32Exception)err).NativeErrorCode==1223);
            if(!cancel) Warn(summary.Text+"\n"+err.Message+"\n已完成的项目会保留，可重新尝试。");
        } finally {
            installing=false;stop.Dispose();stop=null;
            options.Enabled=true;bar.Style=ProgressBarStyle.Continuous;bar.Value=0;
            exit.Enabled=true;exit.Text="取消";
            Scan(false);
            if(finished) {
                options.Enabled=false;bar.Value=1000;exit.Visible=false;
                summary.Text=(install?"程序已安装":"音色库已就绪")+(done>0?"    ·    已导入 "+done+" 项":"");
                notice.Text=restart?"请重启 Windows 完成更新。":"可从开始菜单打开 Ember Library。请重新打开插件实例或让宿主重新扫描 VST3。";
                go.Enabled=true;go.Text="完成";go.Focus();
            } else notice.Text="操作未完成。已导入 "+done+" 项，其余项目保留勾选。";
        }
    }
    [STAThread] public static int Main() {
        Application.EnableVisualStyles();Application.SetCompatibleTextRenderingDefault(false);
        try {using(var form=new Setup()) Application.Run(form);return 0;}
        catch(Exception e) {MessageBox.Show(e.Message,"Ember Stage");return 1;}
    }
}
