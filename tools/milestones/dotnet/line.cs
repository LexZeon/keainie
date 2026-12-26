// SPDX-License-Identifier: MIT
// 命令行的 .NET Framework 4.x 程序（tools/milestones/dotnet.sh 现编）：平常的小工具会用到的各来一样，每行「题<TAB>答案」，退出码 42。
// 该答什么是 line.txt，照公开的规矩就算得出来（SHA-256 的「abc」在 FIPS 180-4 里，德国的数怎么写在文档「CultureInfo」里）。
using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Xml.Linq;
using Microsoft.Win32;

static class Line
{
    static readonly StreamWriter o = new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false)) { AutoFlush = true, NewLine = "\n" };

    static void Say(string what, Func<object> how)
    {
        string answer;
        try { answer = Convert.ToString(how(), CultureInfo.InvariantCulture); }
        catch (Exception e) { answer = e.GetType().Name + "：" + e.Message; }
        o.WriteLine(what + "\t" + answer);
    }

    static async Task<int> Later(int n) { await Task.Delay(5); return n * n; }

    static int Main(string[] args)
    {
        if (args.Length == 2 && args[0] == "child") { Console.Write("child:" + args[1]); return 5; }
        string folder = Path.Combine(Path.GetTempPath(), "dotnet-line-" + Process.GetCurrentProcess().Id);
        Say("位数", () => IntPtr.Size * 8 == int.Parse(args[0]) && Environment.Is64BitProcess == (args[0] == "64"));
        Say("版本", () => Environment.Version.Major);
        Say("参数", () => string.Join("|", args.Skip(1)));
        Say("标准输入", () => new StreamReader(Console.OpenStandardInput(), Encoding.UTF8).ReadToEnd().Trim().ToUpperInvariant());
        Say("一层层列文件", () => {
            for (int i = 0; i < 3; i++) {
                string at = Path.Combine(folder, "第 " + i + " 个", "里面");
                Directory.CreateDirectory(at);
                File.WriteAllText(Path.Combine(at, i + ".txt"), new string('x', i + 1));
            }
            string[] all = Directory.GetFiles(folder, "*.txt", SearchOption.AllDirectories);
            return all.Length + " " + all.Sum(f => new FileInfo(f).Length) + " " + Directory.GetDirectories(folder, "*", SearchOption.AllDirectories).Length;
        });
        Say("改名、挪、删", () => {
            string a = Path.Combine(folder, "a"), b = Path.Combine(folder, "b");
            File.WriteAllLines(a, new[] { "一", "二" });
            File.Move(a, b);
            File.AppendAllText(b, "三");
            string got = string.Join(",", File.ReadAllLines(b)) + " " + File.Exists(a);
            Directory.Delete(folder, true);
            return got + " " + Directory.Exists(folder);
        });
        Say("异步", () => Task.WhenAll(Enumerable.Range(1, 10).Select(Later)).Result.Sum());
        Say("几条线程", () => {
            int sum = 0;
            Parallel.For(0, 1000, i => Interlocked.Add(ref sum, i));
            return sum;
        });
        Say("命名的互斥体", () => {
            bool made;
            using (var mutex = new Mutex(true, @"Local\dotnet-line-" + Process.GetCurrentProcess().Id, out made)) return made;
        });
        Say("德国的数", () => 1234.5.ToString("N2", CultureInfo.GetCultureInfo("de-DE")));
        Say("日期", () => new DateTime(2026, 2, 3).ToString("yyyy'年'M'月'd'日' dddd", CultureInfo.GetCultureInfo("zh-CN")));
        Say("简体中文的老编码", () => BitConverter.ToString(Encoding.GetEncoding(936).GetBytes("中文")));
        Say("正则", () => Regex.Replace("2026-12-25", @"(?<y>\d+)-(?<m>\d+)-(?<d>\d+)", "${d}.${m}.${y}"));
        Say("摘要", () => BitConverter.ToString(SHA256.Create().ComputeHash(Encoding.ASCII.GetBytes("abc")), 0, 4));
        Say("压缩", () => {
            var packed = new MemoryStream();
            using (var gzip = new GZipStream(packed, CompressionMode.Compress, true)) gzip.Write(new byte[100000], 0, 100000);
            long small = packed.Length;
            packed.Position = 0;
            var back = new MemoryStream();
            using (var gzip = new GZipStream(packed, CompressionMode.Decompress)) gzip.CopyTo(back);
            return (small < 1000) + " " + back.Length;
        });
        Say("XML", () => XDocument.Parse("<书 价='3'><章/><章/></书>").Root.Elements("章").Count());
        Say("装的是哪一版", () => (int)Registry.GetValue(@"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full", "Release", 0) >= 528040);
        Say("反射", () => {
            MethodInfo max = typeof(Math).GetMethod("Max", new[] { typeof(int), typeof(int) });
            return max.Invoke(null, new object[] { 3, 9 });
        });
        Say("开自己当子程序", () => {
            var start = new ProcessStartInfo(Assembly.GetExecutingAssembly().Location, "child \"两 个字\"") { UseShellExecute = false, RedirectStandardOutput = true, StandardOutputEncoding = Console.OutputEncoding };
            using (Process child = Process.Start(start)) {
                string said = child.StandardOutput.ReadToEnd();
                child.WaitForExit();
                return said.StartsWith("child:") + " " + child.ExitCode;
            }
        });
        Say("出错抓得住", () => {
            try { return ((string)null).Length; }
            catch (NullReferenceException) { return "抓住了"; }
            finally { GC.Collect(); }
        });
        return 42;
    }
}
