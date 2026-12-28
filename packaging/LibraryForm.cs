using System;
using System.IO;
using System.Linq;
using System.Drawing;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using System.Diagnostics;

sealed class LibraryForm : Form {
    readonly Color dark=Color.FromArgb(30,33,38), panel=Color.FromArgb(44,48,54), accent=Color.FromArgb(180,63,43);
    readonly Sound[] items=Sound.Catalog();
    TextBox root,filter;
    ListView table;
    Label status;
    Button[] tabs;
    Button get,local,open,site,use,choose,cancel;
    ProgressBar progress;
    string section;
    CancellationTokenSource running;
    T Put<T>(T c,string text,int x,int y,int w,int h) where T:Control {
        c.Text=text;
        c.SetBounds(x,y,w,h);
        c.ForeColor=Color.WhiteSmoke;
        c.BackColor=panel;
        var b=c as Button;
        if(b!=null) {b.FlatStyle=FlatStyle.Flat;b.FlatAppearance.BorderSize=0;b.Cursor=Cursors.Hand;}
        var l=c as Label;
        if(l!=null) {l.TextAlign=ContentAlignment.MiddleLeft;l.BackColor=dark;}
        Controls.Add(c);
        return c;
    }
    Button ActionButton(string title,int x,int y,int w,Action action) {
        var b=Put(new Button(),title,x,y,w,34);
        b.Click+=(s,e)=>{try { action(); } catch(Exception err) {Error(err.Message);} };
        return b;
    }
    void Error(string msg) { MessageBox.Show(this,msg,Text,MessageBoxButtons.OK,MessageBoxIcon.Warning); }
    Sound Selection {get {return table.SelectedItems.Count==0 ? null : table.SelectedItems[0].Tag as Sound;}}
    void ShowList(string tab) {
        section=tab;
        for(int j=0;j<3;j++) tabs[j].BackColor=(tab==new[]{"pianos","samples","banks"}[j])?accent:panel;
        table.BeginUpdate();
        table.Items.Clear();
        var list=items.Where(a=>a.Type==tab && (a.Name+" "+a.Group).IndexOf(filter.Text.Trim(),StringComparison.OrdinalIgnoreCase)>=0)
                      .OrderBy(a=>a.Name.StartsWith("P0005 ")||a.Name.StartsWith("S0596 ")?0:1).ThenBy(a=>a.Name);
        int count=0;
        foreach(var a in list) {
            bool exists=a.Installed(root.Text);
            var row=new ListViewItem(new[]{a.Name,a.Bank?a.Group+" 预设 / "+a.Instruments+" 乐器":a.Group,(a.Size/1048576.0).ToString("0.0")+" MB",exists?"已安装":"可下载"});
            row.Tag=a;
            if(count++%2==0) row.BackColor=Color.FromArgb(37,40,45);
            row.UseItemStyleForSubItems=false;
            row.SubItems[3].ForeColor=exists?Color.FromArgb(139,220,179):Color.LightGray;
            table.Items.Add(row);
        }
        table.EndUpdate();
        if(count>0) table.Items[0].Selected=true;
        status.Text=count+" 项   ·   "+(tab=="banks"?"预设包将自动解包并生成乐器索引":"可搜索名称、编号或分类")+"   ·   下载源为 Nord 官网";
        Buttons();
    }
    void Buttons() {
        var a=Selection;
        bool idle=running==null;
        foreach(var b in tabs) b.Enabled=idle;
        get.Enabled=idle && a!=null && !a.Installed(root.Text);
        open.Enabled=site.Enabled=idle && a!=null;
        table.Enabled=filter.Enabled=local.Enabled=use.Enabled=choose.Enabled=idle;
        cancel.Visible=!idle;
    }
    void SetRoot() {
        Store.Use(root.Text);
        status.Text="已启用此音色库。请重新打开插件实例，或在 Library 中选择同一目录刷新。";
    }
    void Browse() {
        using(var dlg=new FolderBrowserDialog{Description="选择可写入的音色库根目录",SelectedPath=root.Text}) {
            if(dlg.ShowDialog(this)!=DialogResult.OK) return;
            root.Text=dlg.SelectedPath;
            ShowList(section);
            status.Text="已选择目标目录。导入完成后，点「启用此库」让插件使用此目录。";
        }
    }
    void Import() {
        using(var dlg=new OpenFileDialog{Filter="Nord 文件|*.ns4pbundle;*.npno;*.nsmp4",Multiselect=true}) {
            if(dlg.ShowDialog(this)==DialogResult.OK) Run(dlg.FileNames);
        }
    }
    async void Run(string[] files) {
        if(running!=null) return;
        var chosen=Selection;
        var dir=root.Text;
        if(files==null) {
            if(chosen==null) return;
            files=new string[]{null};
        }
        var cts=new CancellationTokenSource();
        running=cts;
        Buttons();
        string result="";
        int done=0;
        try {
            foreach(string file in files) {
                var entry=chosen;
                if(file!=null) {
                    var size=new FileInfo(file).Length;
                    var found=items.Where(x=>x.Size==size && x.Bank==file.EndsWith(".ns4pbundle",StringComparison.OrdinalIgnoreCase)).ToArray();
                    if(found.Length>1) {
                        var hash=await Task.Run(()=>Store.Digest(file));
                        found=found.Where(x=>x.Hash==hash).ToArray();
                    }
                    if(found.Length!=1) throw new IOException("未能匹配目录版本，请核对文件或从插件直接打开单个采样。\n"+file);
                    entry=found[0];
                }
                string title=entry.Name;
                await Task.Run(()=>Store.Install(entry,dir,file,cts.Token,(state,n)=>BeginInvoke(new Action(()=>{
                    progress.Value=n;status.Text=state+"    "+title+"    "+n+"%";
                }))));
                done++;
            }
            if(String.IsNullOrEmpty(Store.Current())) Store.Use(dir);
            result="已处理 "+done+" 项。"+(String.Equals(Store.Current(),dir,StringComparison.OrdinalIgnoreCase)?
                "重新打开插件实例或刷新 Library 后生效。":"点「启用此库」切换到新目录。");
        } catch(Exception err) {
            result="已完成 "+done+" 项。"+(cts.IsCancellationRequested?"已取消。":"未完成的项目可重试。");
            if(!cts.IsCancellationRequested) Error(err.Message+"\n可用「官网原链」在浏览器下载，再点「导入文件」。");
        } finally {
            cts.Dispose(); running=null;
            progress.Value=0;
            ShowList(section);
            status.Text=result;
        }
    }
    LibraryForm(string start) {
        Text="Ember Stage  ·  音色库";
        Font=new Font("Microsoft YaHei UI",9.5f);
        BackColor=dark; ClientSize=new Size(900,624);
        FormBorderStyle=FormBorderStyle.FixedSingle; MaximizeBox=false;
        StartPosition=FormStartPosition.CenterScreen;
        AutoScaleDimensions=new SizeF(96,96);AutoScaleMode=AutoScaleMode.Dpi;
        Put(new Label(),"EMBER  STAGE    /    音色库",20,10,450,42).Font=new Font("Microsoft YaHei UI",15,FontStyle.Bold);
        var os=ActionButton("Stage 4 官网与 OS",700,14,178,()=>Process.Start("https://www.nordkeyboards.com/products/nord-stage-4/downloads/"));
        os.ForeColor=Color.LightGray;
        var dir=Store.Current();
        root=Put(new TextBox(),dir.Length>0?dir:Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments),"Ember Library"),22,65,602,30);
        root.ReadOnly=true;root.BorderStyle=BorderStyle.FixedSingle;
        choose=ActionButton("选择目录",640,60,110,Browse);
        use=ActionButton("启用此库",760,60,118,SetRoot);
        tabs=new[]{ActionButton("钢琴   "+items.Count(x=>x.Type=="pianos"),22,112,136,()=>ShowList("pianos")),
            ActionButton("采样   "+items.Count(x=>x.Type=="samples"),162,112,136,()=>ShowList("samples")),
            ActionButton("预设包   "+items.Count(x=>x.Bank),302,112,136,()=>ShowList("banks"))};
        Put(new Label(),"搜索",525,112,48,34);
        filter=Put(new TextBox(),"",576,117,302,28);
        table=Put(new ListView(),"",22,156,856,334);
        table.View=View.Details;table.FullRowSelect=true;table.MultiSelect=false;table.HideSelection=false;
        table.HeaderStyle=ColumnHeaderStyle.Nonclickable;table.BorderStyle=BorderStyle.None;
        table.Columns.Add("名称",397);table.Columns.Add("分类 / 数量",200);table.Columns.Add("大小",130);table.Columns.Add("状态",96);
        status=Put(new Label(),"",22,494,730,36);
        cancel=ActionButton("取消",768,494,110,()=>running.Cancel());
        progress=Put(new ProgressBar(),"",22,533,856,5);
        site=ActionButton("官网介绍",22,548,120,()=>Process.Start(Selection.Page));
        open=ActionButton("官网原链",150,548,120,()=>Process.Start(Selection.Url));
        local=ActionButton("导入文件…",586,548,130,Import);
        get=ActionButton("下载并导入",724,548,154,()=>Run(null));
        get.BackColor=accent;
        Put(new Label(),"独立开发的音色库工具。请遵守 Nord 的下载及使用条款。预设包可能需要数 GB 可用空间。",22,587,850,26).ForeColor=Color.Silver;
        table.SelectedIndexChanged+=(s,e)=>Buttons();
        filter.TextChanged+=(s,e)=>ShowList(section);
        FormClosing+=(s,e)=>{if(running!=null){running.Cancel();e.Cancel=true;}};
        ShowList(start=="samples"||start=="banks"?start:"pianos");
    }
    [STAThread] public static int Main(string[] args) {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        try {
            using(var form=new LibraryForm(args.Length==0?"pianos":args[0])) Application.Run(form);
            return 0;
        } catch(Exception e) { MessageBox.Show(e.Message,"Ember Stage");return 1; }
    }
}
