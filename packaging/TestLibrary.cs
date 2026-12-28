using System;
using System.IO;
using System.Linq;
using System.Threading;

static class TestLibrary {
    static void Check(bool ok) {if(!ok)throw new Exception("Library test failed");}
    static void Main(string[] args) {
        string root=Path.Combine(Path.GetFullPath(args[0]),"Ember-test-"+Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        Environment.SetEnvironmentVariable("EMBER_LIBRARY_CONFIG",Path.Combine(root,"test.library"));
        try {
            var entries=Sound.Catalog();
            Check(entries.Count(s=>s.Type=="pianos")==159 && entries.Count(s=>s.Type=="samples")==533 &&
                  entries.Where(s=>s.Bank).Sum(s=>int.Parse(s.Group))==383);
            var piano=entries.Single(x=>x.Name.StartsWith("P0005 "));
            var bank=entries.Single(x=>x.Name=="EP Classics");
            var cancel=new CancellationToken(true);
            var source=Path.Combine(args[1],piano.Relative);
            Action<string,int> quiet=(s,n)=>{};
            try {Store.Install(piano,root,source,cancel,quiet);throw new Exception("Did not cancel");}
            catch(OperationCanceledException) {}
            Check(!Directory.EnumerateFileSystemEntries(root).Any());
            Store.Install(piano,root,source,CancellationToken.None,quiet);
            Store.Use(root);
            Check(piano.Installed(root) && Store.Current()==root);
            File.AppendAllText(Store.Config,"keep\n");
            Store.Use(root);
            Check(File.ReadAllText(Store.Config).Contains("keep"));
            Store.Install(bank,root,Path.Combine(args[1],"Sound Collections","EP Classics.ns4pbundle"),CancellationToken.None,quiet);
            Check(bank.Installed(root));
            var lines=File.ReadAllLines(Path.Combine(root,bank.Relative,"instruments.tsv"));
            Check(lines.Length==14);
            foreach(string line in lines) {
                var f=line.Split('\t');
                Check(f[0]==Path.GetFileNameWithoutExtension(f[2]) && new FileInfo(Path.Combine(root,f[2])).Length==long.Parse(f[1]));
            }
            File.Delete(Path.Combine(root,lines[0].Split('\t')[2]));
            Check(!bank.Installed(root));
            Console.WriteLine("PASS catalog, cancel, White Grand M, shared config, EP Classics 64 programs / 14 dependencies");
            if(args.Length>2) {
                var s=entries.Where(x=>x.Type=="samples").OrderBy(x=>x.Size).First();
                Store.Install(s,root,null,CancellationToken.None,quiet);
                Check(s.Installed(root));
                Console.WriteLine("PASS official download and checksum: "+s.Name);
            }
        } finally {Directory.Delete(root,true);}
    }
}
