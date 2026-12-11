// SPDX-License-Identifier: MIT
// .NET JIT 基准：游戏里常见的几类计算。RyuJIT 按 cpuid 决定用不用 AVX/AVX2（VEX 编码、Vector<T> 宽度），
// 用来比较 Rosetta 下声明和不声明 AVX 的差别。每项先预热（让分层编译升到优化版），再计时约 1 秒。
// 输出 name_per_s=… 行、一行 check 和 RESULT ok。
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.Intrinsics;
using System.Runtime.Intrinsics.X86;

static class Bench
{
    static double Run(string name, Func<int, double> body, int batch)
    {
        var sw = Stopwatch.StartNew();
        while (sw.Elapsed.TotalSeconds < 0.6) body(batch);   // 预热
        double sink = 0;
        long n = 0;
        sw.Restart();
        while (sw.Elapsed.TotalSeconds < 1.0) { sink += body(batch); n += batch; }
        Console.WriteLine($"{name}_per_s={n / sw.Elapsed.TotalSeconds:F0}");
        return sink;
    }

    // 粒子更新：Vector3（System.Numerics，128 位 SIMD）
    static readonly Vector3[] pos = new Vector3[4096], vel = new Vector3[4096];
    static double Particles(int reps)
    {
        var g = new Vector3(0, -9.8f, 0);
        const float dt = 1f / 120f;
        for (int r = 0; r < reps; r++)
            for (int i = 0; i < pos.Length; i++)
            {
                vel[i] = vel[i] * 0.999f + g * dt;
                pos[i] += vel[i] * dt;
                if (pos[i].Y < 0) { pos[i].Y = -pos[i].Y; vel[i].Y = -vel[i].Y * 0.8f; }
            }
        return pos[17].Y;
    }

    // 场景图：Matrix4x4 连乘再变换顶点
    static readonly Vector3[] verts = new Vector3[1024];
    static double SceneGraph(int reps)
    {
        double s = 0;
        for (int r = 0; r < reps; r++)
        {
            var m = Matrix4x4.CreateRotationY(0.01f * r) * Matrix4x4.CreateTranslation(1, 2, 3) * Matrix4x4.CreateScale(1.01f);
            for (int i = 0; i < verts.Length; i++) s += Vector3.Transform(verts[i], m).X;
        }
        return s;
    }

    // 标量双精度：经典 n-body（物理、AI 里大量这样的标量运算）
    static readonly double[] bx = new double[64], by = new double[64], bz = new double[64], bvx = new double[64], bvy = new double[64], bvz = new double[64];
    static double NBody(int steps)
    {
        int n = bx.Length;
        for (int s = 0; s < steps; s++)
            for (int i = 0; i < n; i++)
                for (int j = i + 1; j < n; j++)
                {
                    double dx = bx[i] - bx[j], dy = by[i] - by[j], dz = bz[i] - bz[j];
                    double d2 = dx * dx + dy * dy + dz * dz + 0.01;
                    double mag = 0.001 / (d2 * Math.Sqrt(d2));
                    bvx[i] -= dx * mag; bvy[i] -= dy * mag; bvz[i] -= dz * mag;
                    bvx[j] += dx * mag; bvy[j] += dy * mag; bvz[j] += dz * mag;
                }
        for (int i = 0; i < n; i++) { bx[i] += bvx[i] * 0.01; by[i] += bvy[i] * 0.01; bz[i] += bvz[i] * 0.01; }
        return bx[3];
    }

    // Vector<T>：宽度跟着 CPU 走（有 AVX2 时 8 个 float，没有时 4 个）
    static readonly float[] fa = new float[8192], fb = new float[8192];
    static double VectorT(int reps)
    {
        double total = 0;
        for (int r = 0; r < reps; r++)
        {
            var acc = Vector<float>.Zero;
            int w = Vector<float>.Count, i = 0;
            for (; i <= fa.Length - w; i += w) acc += new Vector<float>(fa, i) * new Vector<float>(fb, i);
            total += Vector.Sum(acc);
        }
        return total;
    }

    // 基础库里已经向量化的操作：字节查找、比较（读存档、解析文本时常用）
    static readonly byte[] blob = new byte[65536], blob2 = new byte[65536];
    static double Spans(int reps)
    {
        long s = 0;
        for (int r = 0; r < reps; r++)
        {
            s += blob.AsSpan().IndexOf((byte)0xEE);
            s += blob.AsSpan().SequenceEqual(blob2) ? 1 : 0;
            s += blob.AsSpan().Count((byte)7);
        }
        return s;
    }

    // 对照组：整数排序和字典查找，基本不受 AVX 影响
    static readonly int[] src = new int[4096], work = new int[4096];
    static double Sort(int reps)
    {
        long s = 0;
        for (int r = 0; r < reps; r++) { Array.Copy(src, work, src.Length); Array.Sort(work); s += work[100]; }
        return s;
    }

    static readonly Dictionary<string, int> dict = new();
    static readonly string[] keys = new string[1024];
    static double Dict(int reps)
    {
        long s = 0;
        for (int r = 0; r < reps; r++) foreach (var k in keys) s += dict[k];
        return s;
    }

    static int Main()
    {
        Console.WriteLine($"runtime={Environment.Version} x64={RuntimeInformationArch()} avx={Avx.IsSupported} avx2={Avx2.IsSupported} fma={Fma.IsSupported} " +
                          $"vector_float_count={Vector<float>.Count} vector256_accel={Vector256.IsHardwareAccelerated}");
        var rng = new Random(42);
        for (int i = 0; i < pos.Length; i++) { pos[i] = new Vector3(rng.NextSingle(), rng.NextSingle() * 10, rng.NextSingle()); vel[i] = new Vector3(rng.NextSingle(), 0, rng.NextSingle()); }
        for (int i = 0; i < verts.Length; i++) verts[i] = new Vector3(rng.NextSingle(), rng.NextSingle(), rng.NextSingle());
        for (int i = 0; i < bx.Length; i++) { bx[i] = rng.NextDouble(); by[i] = rng.NextDouble(); bz[i] = rng.NextDouble(); }
        for (int i = 0; i < fa.Length; i++) { fa[i] = (i % 7) * 0.25f; fb[i] = (i % 5) * 0.5f; }
        for (int i = 0; i < blob.Length; i++) blob[i] = blob2[i] = (byte)(i % 200);
        for (int i = 0; i < src.Length; i++) src[i] = rng.Next();
        for (int i = 0; i < keys.Length; i++) { keys[i] = "entity_" + i.ToString("x5"); dict[keys[i]] = i; }

        // 正确性：Vector<T> 点积和标量算的一致
        double want = 0;
        for (int i = 0; i < fa.Length; i++) want += (double)fa[i] * fb[i];
        double got = VectorT(1);
        bool ok = Math.Abs(got - want) / want < 1e-5;
        Console.WriteLine($"check vectorT_rel_diff={Math.Abs(got - want) / want:E2}");

        Run("particles", Particles, 10);
        Run("scenegraph", SceneGraph, 50);
        Run("nbody", NBody, 20);
        Run("vectorT", VectorT, 100);
        Run("spans", Spans, 50);
        Run("sort", Sort, 10);
        Run("dict", Dict, 50);
        Console.WriteLine(ok ? "RESULT ok" : "RESULT fail");
        return ok ? 0 : 1;
    }

    static string RuntimeInformationArch() => System.Runtime.InteropServices.RuntimeInformation.ProcessArchitecture.ToString();
}
