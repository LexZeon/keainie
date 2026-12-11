// Keainie 的 .NET 探针（MIT）：检查 Wine 里的 Mono 能不能跑 .NET 程序。
// 打印运行时版本，做几件常见的事（LINQ、线程池、反射、文件读写），最后一行是 RESULT ok 或 RESULT bad。
using System;
using System.IO;
using System.Linq;
using System.Threading.Tasks;

static class Probe
{
    static int Main()
    {
        bool ok = true;
        Console.WriteLine("clr_version=" + Environment.Version);
        Console.WriteLine("is_64bit_process=" + Environment.Is64BitProcess);
        Console.WriteLine("os=" + Environment.OSVersion);

        long sum = Enumerable.Range(1, 1000).Where(i => i % 3 == 0).Select(i => (long)i * i).Sum();
        Console.WriteLine("linq_sum=" + sum);
        ok &= sum == 111277611;

        int[] squares = Task.WhenAll(Enumerable.Range(0, 8).Select(i => Task.Run(() => i * i))).Result;
        Console.WriteLine("tasks_sum=" + squares.Sum());
        ok &= squares.Sum() == 140;

        var m = typeof(string).GetMethod("Concat", new[] { typeof(string), typeof(string) });
        string joined = (string)m.Invoke(null, new object[] { "可爱", "捏" });
        Console.WriteLine("reflection=" + (joined == "可爱捏"));
        ok &= joined == "可爱捏";

        string path = Path.Combine(Path.GetTempPath(), "keainie-dotnet-probe.txt");
        File.WriteAllText(path, "hello");
        ok &= File.ReadAllText(path) == "hello";
        File.Delete(path);

        Console.WriteLine(ok ? "RESULT ok" : "RESULT bad");
        return ok ? 0 : 1;
    }
}
