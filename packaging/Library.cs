// Windows .NET Framework 4.8. Catalog contains links and metadata only.
using System;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Collections.Generic;
using System.Text;
using System.Net;
using System.Security.Cryptography;
using System.Threading;

sealed class Sound {
    public string Type, Name, Group, Relative, Hash, Url, Page;
    public long Size;
    public int Instruments;
    public Sound(string line) {
        var f = line.Split('\t');
        if(f.Length!=9) throw new InvalidDataException(line);
        Type=f[0]; Name=f[1]; Group=f[2]; Size=long.Parse(f[3]);
        Relative=f[4].Replace('/', '\\'); Hash=f[5]; Url=f[6]; Page=f[7];
        Instruments=int.Parse(f[8]);
        if ((Bank ? Instruments<=0 : Hash.Length!=64) || Path.IsPathRooted(Relative) || Relative.Contains("..") ||
            !Official(new Uri(Url)) || !Official(new Uri(Page))) throw new InvalidDataException(line);
    }
    public static bool Official(Uri u) {
        return u.Scheme=="https" && (u.Host=="www.nordkeyboards.com" || u.Host=="assets.nordkeyboards.com");
    }
    public bool Bank {get {return Type=="banks";}}
    public bool Installed(string root) {
        var file=Path.Combine(root,Relative);
        try {
            if(!Bank) return File.Exists(file) && new FileInfo(file).Length==Size;
            string index=Path.Combine(file,"instruments.tsv");
            if(!File.Exists(index) || Directory.GetFiles(file,"*.ns4p").Length!=int.Parse(Group)) return false;
            var lines=File.ReadAllLines(index);
            return lines.Length==Instruments && lines.All(line=>{
                var fields=line.Split('\t');
                long size;
                if(fields.Length!=3 || !long.TryParse(fields[1],out size) ||
                   Path.IsPathRooted(fields[2]) || fields[2].Contains("..")) return false;
                var sound=new FileInfo(Path.Combine(root,fields[2]));
                return sound.Exists && sound.Length==size;
            });
        } catch(IOException) {return false;}
          catch(UnauthorizedAccessException) {return false;}
          catch(ArgumentException) {return false;}
    }
    public static Sound[] Catalog() {
        using(var stream=typeof(Sound).Assembly.GetManifestResourceStream("Catalog.tsv"))
        using(var reader=new StreamReader(stream,Encoding.UTF8))
            return reader.ReadToEnd().Split(new[]{'\r','\n'},StringSplitOptions.RemoveEmptyEntries)
                .Select(s=>new Sound(s)).ToArray();
    }
}

static class Store {
    public static string Config {
        get {
            var cfg=Environment.GetEnvironmentVariable("EMBER_LIBRARY_CONFIG");
            return !String.IsNullOrEmpty(cfg) && Path.IsPathRooted(cfg) ? cfg :
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
                             "Ember Stage","Ember Stage.library");
        }
    }
    public static string Current() {
        if (File.Exists(Config)) {
            var line=File.ReadLines(Config).FirstOrDefault();
            if (!String.IsNullOrWhiteSpace(line))
                return Path.GetFullPath(Path.Combine(Path.GetDirectoryName(Config),line.Trim()));
        }
        return "";
    }
    public static void Use(string root) {
        root=Path.GetFullPath(root);
        if (String.Equals(Current(),root,StringComparison.OrdinalIgnoreCase)) return;
        if (!(new[]{"Artist Programs","Piano Library","Sample Library 4"}).Any(x=>Directory.Exists(Path.Combine(root,x))))
            throw new IOException("请先导入音色，或选择已有音色库的上级目录。");
        Directory.CreateDirectory(Path.GetDirectoryName(Config));
        var tmp=Config+"."+Guid.NewGuid().ToString("N");
        try {
            File.WriteAllText(tmp,root+"\n",new UTF8Encoding(false));
            if (File.Exists(Config)) File.Replace(tmp,Config,Config+"."+Guid.NewGuid().ToString("N")+".bak");
            else File.Move(tmp,Config);
        } finally { File.Delete(tmp); }
    }
    public static string Digest(string file) {
        using(var s=File.OpenRead(file))
        using(var h=SHA256.Create()) return BitConverter.ToString(h.ComputeHash(s)).Replace("-","").ToLowerInvariant();
    }
    static void Copy(Stream src,string file,long length,CancellationToken ct,Action<long> report) {
        var buf=new byte[131072];
        long total=0;
        using(var dst=new FileStream(file,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
            for(;;) {
                ct.ThrowIfCancellationRequested();
                int n=src.Read(buf,0,buf.Length);
                if(n==0) break;
                total+=n;
                if(total>length) throw new InvalidDataException("文件超过目录中的大小。");
                dst.Write(buf,0,n);
                report(total);
            }
        }
        if(total!=length) throw new InvalidDataException("文件不完整，或官网版本已更新。");
    }
    static void Fetch(Sound item,string dest,CancellationToken ct,Action<long> report) {
        var uri=new Uri(item.Url);
        for(int redirects=0;redirects<6 && Sound.Official(uri);redirects++) {
            ct.ThrowIfCancellationRequested();
            var req=(HttpWebRequest)WebRequest.Create(uri);
            req.AllowAutoRedirect=false;
            req.Timeout=30000;
            req.ReadWriteTimeout=45000;
            req.UserAgent="EmberStage-Library/0.1";
            using(ct.Register(req.Abort))
            using(var res=(HttpWebResponse)req.GetResponse()) {
                if ((int)res.StatusCode>=300 && (int)res.StatusCode<400) {
                    uri=new Uri(uri,res.Headers["Location"]);
                    continue;
                }
                if (res.StatusCode!=HttpStatusCode.OK) throw new IOException(res.StatusDescription);
                using(var s=res.GetResponseStream()) Copy(s,dest,item.Size,ct,report);
                return;
            }
        }
        throw new IOException("下载地址已变更，请到 Nord 官网查看。");
    }
    static void Extract(string input,string stage,Sound item,CancellationToken ct,Action<long> progress) {
        string bank=Path.Combine(stage,item.Relative);
        Directory.CreateDirectory(bank);
        var lines=new List<string>();
        long total=0;
        int programs=0;
        using(var z=ZipFile.OpenRead(input)) {
            if(z.Entries.Count>512) throw new InvalidDataException("包内文件过多。");
            foreach(var e in z.Entries) {
                ct.ThrowIfCancellationRequested();
                if(e.FullName.StartsWith("__MACOSX/") || e.Name.StartsWith("._")) continue;
                string ext=Path.GetExtension(e.Name).ToLowerInvariant();
                bool program=ext==".ns4p";
                if(!program && ext!=".npno" && ext!=".nsmp4") continue;
                string stem=Path.GetFileNameWithoutExtension(e.Name);
                if(e.Name.IndexOfAny(Path.GetInvalidFileNameChars())>=0 || String.IsNullOrWhiteSpace(stem) ||
                   stem.Length>160 || e.Length<44 || e.Length>536870912 || (program && e.Length!=868) ||
                   total+e.Length>item.Size*3) throw new InvalidDataException(e.Name);
                // Keep the exact archive stem for library_id. Only leaf names become files.
                string rel=program ? Path.Combine(item.Relative,e.Name) :
                    Path.Combine(ext==".npno"?"Piano Library":"Sample Library 4","Banks",item.Name,e.Name);
                string dest=Path.Combine(stage,rel);
                Directory.CreateDirectory(Path.GetDirectoryName(dest));
                using(var s=e.Open()) Copy(s,dest,e.Length,ct,x=>progress(total+x));
                using(var f=new BinaryReader(File.OpenRead(dest))) {
                    string header=Encoding.ASCII.GetString(f.ReadBytes(12));
                    if(!header.StartsWith("CBIN") || header.Substring(8)!=(program?"ns4p":ext==".npno"?"npno":"nsmp"))
                        throw new InvalidDataException(e.Name);
                }
                total+=e.Length;
                if(program) programs++;
                else lines.Add(stem+"\t"+e.Length+"\t"+rel);
            }
        }
        if(programs!=int.Parse(item.Group) || lines.Count!=item.Instruments)
            throw new InvalidDataException("包内预设或采样不完整。");
        File.WriteAllLines(Path.Combine(bank,"instruments.tsv"),lines,new UTF8Encoding(false));
    }
    public static void Install(Sound item,string root,string source,CancellationToken ct,Action<string,int> status) {
        var final=Path.Combine(root,item.Relative);
        if(item.Installed(root)) {status("已有该音色",100);return;}
        if(Directory.Exists(final)||File.Exists(final)) throw new IOException("保留现有文件，请检查 "+final);
        var drive=new DriveInfo(Path.GetPathRoot(root));
        long needed=(item.Bank ? item.Size*2 : item.Size) + (source==null && item.Bank ? item.Size : 0);
        if(drive.IsReady && drive.AvailableFreeSpace<needed)
            throw new IOException("可用空间不足，请预留约 "+Math.Ceiling(needed/1048576.0)+" MB。");
        var stage=Path.Combine(root,".ember-"+Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(stage);
        var moved=new List<string>();
        try {
            string tmp=Path.Combine(stage,"source.tmp");
            int last=-1;
            Action<string,long> progress=(state,n)=>{
                int percent=(int)Math.Min(100,100*n/item.Size);
                if(percent!=last) status(state,last=percent);
            };
            if(source==null) Fetch(item,tmp,ct,n=>progress("从 Nord 下载",n));
            else if(!item.Bank) {
                using(var s=File.OpenRead(source)) Copy(s,tmp,item.Size,ct,n=>progress("导入",n));
            } else tmp=source;
            status("校验文件",0);
            if(new FileInfo(tmp).Length!=item.Size || (item.Hash!="" && Digest(tmp)!=item.Hash))
                throw new InvalidDataException("与目录中的文件不匹配。");
            ct.ThrowIfCancellationRequested();
            if(item.Bank) {
                Extract(tmp,stage,item,ct,n=>progress("整理预设和采样",n));
                ct.ThrowIfCancellationRequested();
                foreach(string kind in new[]{"Piano Library","Sample Library 4"}) {
                    var rel=Path.Combine(kind,"Banks",item.Name);
                    var local=Path.Combine(stage,rel);
                    if(!Directory.Exists(local)) continue;
                    var dest=Path.Combine(root,rel);
                    Directory.CreateDirectory(Path.GetDirectoryName(dest));
                    Directory.Move(local,dest);
                    moved.Add(dest);
                }
                Directory.CreateDirectory(Path.GetDirectoryName(final));
                Directory.Move(Path.Combine(stage,item.Relative),final);
            } else {
                Directory.CreateDirectory(Path.GetDirectoryName(final));
                File.Move(tmp,final);
            }
        } catch {
            foreach(var dir in moved) Directory.Move(dir,Path.Combine(stage,dir.Substring(root.TrimEnd('\\').Length+1)));
            throw;
        } finally { Directory.Delete(stage,true); }
        status("已导入",100);
    }
}
