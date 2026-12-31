// dxlibc.cpp：把几个函数编成着色器库（lib_4_0 这一类档位）、问库里有什么（D3DReflectLibrary）。HLSL 都是自己写的。
// WinUI 3 的每一种效果画刷（字的颜色也是）都是运行时先编成库、再拼起来的。编出来的指令不比（谁家的优化都不一样），比：
// 哪些函数进库、按什么次序、参数排在哪个寄存器、用到的常数和贴图、错误号、反射怎么答。
// 编：x86_64-w64-mingw32-g++ -O1 -static -o dxlibc.exe dxlibc.cpp -ld3dcompiler_47 -ldxguid -luuid
#include <windows.h>
#include <d3dcommon.h>
#include <d3d11.h>
#include <d3d11shader.h>
#include <d3dcompiler.h>
#include <stdio.h>
#include <string.h>
#include <initializer_list>

/* 有的头文件没有这几样，照公开的文档写在这里，换个名字 */
struct LIBD { const char *Creator; UINT Flags, FunctionCount; };
struct FUND { UINT Version; const char *Creator; UINT Flags, ConstantBuffers, BoundResources, n[21]; UINT Level; UINT64 Need; const char *Name; INT Params; BOOL Ret, Vs9, Ps9; };
struct PARD { const char *Name, *Semantic; UINT Type, Class, Rows, Columns, Interp, Flags, InReg, InComp, OutReg, OutComp; };
struct IPar { virtual HRESULT STDMETHODCALLTYPE GetDesc(PARD *) = 0; };
struct IFun { virtual HRESULT STDMETHODCALLTYPE GetDesc(FUND *) = 0; virtual ID3D11ShaderReflectionConstantBuffer *STDMETHODCALLTYPE Cb(UINT) = 0; virtual ID3D11ShaderReflectionConstantBuffer *STDMETHODCALLTYPE CbNamed(const char *) = 0;
    virtual HRESULT STDMETHODCALLTYPE Bound(UINT, D3D11_SHADER_INPUT_BIND_DESC *) = 0; virtual ID3D11ShaderReflectionVariable *STDMETHODCALLTYPE Var(const char *) = 0; virtual HRESULT STDMETHODCALLTYPE BoundNamed(const char *, D3D11_SHADER_INPUT_BIND_DESC *) = 0; virtual IPar *STDMETHODCALLTYPE Param(INT) = 0; };
struct ILib : IUnknown { virtual HRESULT STDMETHODCALLTYPE GetDesc(LIBD *) = 0; virtual IFun *STDMETHODCALLTYPE Function(INT) = 0; };
static const GUID IID_Lib = {0x54384f1b, 0x5b3e, 0x4bb7, {0xae, 0x01, 0x60, 0xba, 0x30, 0x97, 0xcb, 0xb6}};
static HRESULT (WINAPI *reflib)(const void *, SIZE_T, REFIID, void **);

struct one { const char *name, *source; };
static const struct one sources[] = {
{ "one", "float4 F(float4 c) { return c * 2; }" },
{ "bare", "float H(float a) { return a * 2; } float4 F(float4 c) { return c * H(c.x); } float4 G(float4 c) { return c; }" },
{ "some", "float H(float a) { return a * 2; } export float4 F(float4 c) { return c * H(c.x); } export float4 A(float4 c) { return c; } static float Z(float a) { return a; }" },
{ "static", "static export float4 F(float4 c) { return c; } export float4 G(float4 c) { return c; }" },
{ "none", "cbuffer C { float4 k; };" },
{ "empty", "" },
{ "params", "struct S { float2 a; float b; }; export float4 F(float a, float2 b, int3 c, uint d, bool e, float2x3 m, row_major float2x3 r, min16float2 h, half q, float4 v[2], S s) { return a + b.xyxy + c.xyzx + d + e + m[0].xyzx + r[1].xyzx + h.xyxy + q + v[1] + s.a.xyxy + s.b; }" },
{ "plain", "export float4 F(float a, float2 b, int3 c, uint d, bool e, float2x3 m, row_major float2x3 r, half q) { return a + b.xyxy + c.xyzx + d + e + m[0].xyzx + r[1].xyzx + q; }" },
{ "min16", "export min16float4 F(min16float a, min10float2 b, min16int2 c, min16uint d) { return a + b.xyxy + c.xyxy + d; }" },
{ "array", "export float4 F(float4 v[2]) { return v[0] + v[1]; }" },
{ "struct", "struct S { float2 a; float b; }; export float4 F(S s) { return s.a.xyxy + s.b; }" },
{ "retstruct", "struct S { float2 a; float b; }; export S F(float a) { S s; s.a = a; s.b = a * 2; return s; }" },
{ "inout", "export void F(in float a, out float2 b, inout float3 c, out float2x2 m, float4 z, inout float d) { b = a + z.xy; c *= a; m = float2x2(1, 2, 3, 4) * a; d = d + 1; }" },
{ "ret", "export float2x4 F(float4 a) { return float2x4(a, a.wzyx); } export int G(uint a) { return a + 1; } export bool B(float a) { return a > 1; } export void V() { }" },
{ "unused", "Texture2D t : register(t3); SamplerState s : register(s2); cbuffer C : register(b1) { float4 k; float4 j; }; export float4 F(float2 uv, float4 never) { return uv.xyxy; } export float4 G(float2 uv) { return t.Sample(s, uv) * j; }" },
{ "semantic", "export float4 F(float2 uv : TEXCOORD3, float4 p : SV_Position, nointerpolation float2 n, centroid float2 m, linear float2 l) : SV_Target { return uv.xyxy + p + n.xyxy + m.xyxy + l.xyxy; }" },
{ "const", "export float4 F(const float a, const in float2 b, uniform float2 u) { return a + b.xyxy + u.xyxy; }" },
{ "default", "export float4 F(float a, float b = 2) { return a + b; }" },
{ "texparam", "export float4 F(Texture2D t, SamplerState s, float2 uv) { return t.Sample(s, uv); }" },
{ "overload", "export float4 F(float4 a) { return a; } export float4 F(float2 a) { return a.xyxy; }" },
{ "calls", "export float4 F(float4 a) { return a * 3; } export float4 G(float4 a) { return F(a) + 1; }" },
{ "undefined", "float4 H(float4 a); export float4 F(float4 a) { return H(a); }" },
{ "protoexp", "export float4 F(float4 a); float4 F(float4 a) { return a; } float4 G(float4 a) { return a; }" },
{ "defexp", "float4 F(float4 a); export float4 F(float4 a) { return a; } float4 G(float4 a) { return a; }" },
{ "protoonly", "export float4 F(float4 a); export float4 G(float4 a) { return a; }" },
{ "recursion", "export float F(float a) { if (a > 1) return F(a - 1); return a; }" },
{ "auto", "Texture2D a; Texture2D b; SamplerState s; cbuffer X { float4 x; }; cbuffer Y { float4 y; }; export float4 F(float2 uv) { return b.Sample(s, uv) * y; } export float4 G(float2 uv) { return a.Sample(s, uv) * x; } export float4 H(float2 uv) { return a.Sample(s, uv) * b.Sample(s, uv); }" },
{ "globals", "float4 g; float2 h = 3; static float4 st = 2; Texture2D t[2]; SamplerState s; export float4 F(float2 uv) { return g + h.xyxy * st; } export float4 G(float2 uv) { return t[1].Sample(s, uv); }" },
{ "buffers", "Buffer<float4> b : register(t2); tbuffer T : register(t5) { float4 z; }; export float4 F(int i) { return b.Load(i) + z; }" },
{ "five", "struct I { float4 c; uint n; }; StructuredBuffer<I> i : register(t0); RWStructuredBuffer<uint> u : register(u1); ByteAddressBuffer r : register(t4); export float4 F(uint k) { u[k] = 1; return i[k].c + r.Load(k); } export double D(double a, float b) { return a + b; }" },
{ "slope", "export float2 F(float2 a) { return ddx(a); }" },
{ "kill", "export float F(float a) { clip(a); return a; }" },
{ "sample", "Texture2D t : register(t0); SamplerState s : register(s0); export float4 F(float2 uv) { return t.Sample(s, uv); }" },
{ "syntax", "export float4 F(float4 a) { return a + ; }" },
{ "noreturn", "export float4 F(float4 a) { }" },
{ "uninit", "export void F(out float a) { }" },
{ "exportvar", "export float4 k; export float4 F(float4 a) { return a * k; }" },
{ "exportstruct", "export struct S { float a; }; export float4 F(float4 a) { return a; }" },
{ "wrongret", "export float4 F(float4 a) { return missing; }" },
{ "nameless", "export float4 F(float4, float b) { return b; }" },
{ "group", "[numthreads(1, 1, 1)] export void F(uint3 id : SV_DispatchThreadID) { }" },
{ "attr", "export float4 F(float4 a, int n) { [loop] for (int i = 0; i < n; i++) a *= 2; return a; }" },
{ "intrinsic", "export float4 F(float4 a) { return saturate(a); } export float lerp(float a) { return a; }" },
{ "minalias", "#define minfloat4 min16float4\nexport minfloat4 PSBody(float4 p4_sample) { minfloat4 l; l = p4_sample.wzyx; return l; }" },
};

static const struct one more[] = {
{ "half", "export float4 F(half q, half2 r) { return q + r.xyxy; }" }, { "bool", "export float4 F(bool q) { return q ? 1 : 2; }" }, { "min16f", "export float4 F(min16float q) { return q; }" }, { "retbool", "export bool F(float q) { return q > 1; }" },
{ "matrix", "export float4 F(float2x3 m, row_major float2x3 r, int2x2 i, column_major float3x2 c) { return m[0].xyzx + r[1].xyzx + i[0].xyxy + c[0].xyxy; } export row_major float2x3 R(float a) { return a; } export float2x3 Q(float a) { return a; }" },
{ "rets", "export float2x4 F(float4 a) { return float2x4(a, a.wzyx); } export int G(uint a) { return a + 1; } export uint3 H(int a) { return a; }" }, { "void", "export void V() { }" }, { "void1", "export void V(float a) { }" },
{ "double5", "export float F(double a) { return (float)a; }" }, { "uav5", "RWStructuredBuffer<uint> u : register(u1); export float4 F(uint k) { u[k] = 1; return 1; }" }, { "byte5", "ByteAddressBuffer r : register(t4); export float4 F(uint k) { return r.Load(k); }" }, { "struct5", "struct I { float4 c; uint n; }; StructuredBuffer<I> i : register(t0); export float4 F(uint k) { return i[k].c; }" }, { "rwtex5", "RWTexture2D<float4> u : register(u0); export float4 F(uint2 k) { u[k] = 1; return 1; }" },
{ "buffer", "Buffer<float4> b : register(t2); export float4 F(int i) { return b.Load(i); }" }, { "tbuffer", "tbuffer T : register(t5) { float4 z; }; export float4 F(int i) { return z; }" }, { "cbarray", "cbuffer C { float4 k[4]; float2 m; }; export float4 F(int i) { return k[i] + m.xyxy; }" },
{ "auto2", "Texture2D a; Texture2D b; SamplerState s; SamplerState z; cbuffer X { float4 x; }; cbuffer Y { float4 y; }; export float4 F(float2 uv) { return a.Sample(s, uv) * x; } export float4 G(float2 uv) { return a.Sample(z, uv) * x; } export float4 H(float2 uv) { return b.Sample(s, uv) * x * y; } export float4 I(float2 uv) { return a.Sample(s, uv); }" },
{ "auto3", "Texture2D a : register(t0); Texture2D b; cbuffer X : register(b0) { float4 x; }; cbuffer Y { float4 y; }; export float4 F(int3 p) { return b.Load(p) * y; } export float4 G(int3 p) { return a.Load(p) * x; } export float4 H(int3 p) { return a.Load(p) * b.Load(p) * x * y; }" },
{ "i1", "export float4 F(noperspective float2 a) { return a.xyxy; }" }, { "i2", "export float4 F(centroid float2 a) { return a.xyxy; }" }, { "i3", "export float4 F(linear float2 a) { return a.xyxy; }" }, { "i4", "export float4 F(nointerpolation int2 a) { return a.xyxy; }" }, { "i5", "export float4 F(linear centroid float2 a, float2 b) { return a.xyxy + b.xyxy; }" }, { "i6", "export float4 F(noperspective centroid float2 a) { return a.xyxy; }" }, { "i7", "export float4 F(sample float2 a) { return a.xyxy; }" }, { "i8", "export float4 F(linear float2 a, nointerpolation float2 b, float2 c, noperspective float2 d) { return a.xyxy + b.xyxy + c.xyxy + d.xyxy; }" },
};

/* 几个函数各用几样，自动排的号 */
static const struct one slots[] = {
{ "r1", "Texture2D a; Texture2D b; Texture2D c; Texture2D d; SamplerState s; export float4 F(float2 uv) { return b.Sample(s, uv); } export float4 G(float2 uv) { return a.Sample(s, uv) + b.Sample(s, uv); } " },
{ "r2", "Texture2D a; Texture2D b; Texture2D c; Texture2D d; SamplerState s; export float4 F(float2 uv) { return a.Sample(s, uv); } export float4 G(float2 uv) { return b.Sample(s, uv); } export float4 H(float2 uv) { return a.Sample(s, uv) + b.Sample(s, uv); } " },
{ "r3", "Texture2D a; Texture2D b; Texture2D c; Texture2D d; SamplerState s; export float4 F(float2 uv) { return a.Sample(s, uv) + c.Sample(s, uv); } export float4 G(float2 uv) { return b.Sample(s, uv); } export float4 H(float2 uv) { return a.Sample(s, uv) + b.Sample(s, uv) + c.Sample(s, uv); } " },
{ "r4", "Texture2D a; Texture2D b; Texture2D c; Texture2D d; SamplerState s; export float4 F(float2 uv) { return b.Sample(s, uv); } export float4 G(float2 uv) { return a.Sample(s, uv); } export float4 H(float2 uv) { return a.Sample(s, uv) + b.Sample(s, uv); } export float4 I(float2 uv) { return b.Sample(s, uv); } export float4 J(float2 uv) { return a.Sample(s, uv) + b.Sample(s, uv); } export float4 K(float2 uv) { return a.Sample(s, uv); } " },
{ "r5", "Texture2D a[2]; Texture2D b; SamplerState s; export float4 F(float2 uv) { return b.Sample(s, uv); } export float4 G(float2 uv) { return a[1].Sample(s, uv); } export float4 H(float2 uv) { return a[0].Sample(s, uv) + b.Sample(s, uv); }" },
{ "r6", "Texture2D a; Texture2D b; Texture2D c; Texture2D d; SamplerState s; export float4 F(float2 uv) { return a.Sample(s, uv); } export float4 G(float2 uv) { return b.Sample(s, uv) + a.Sample(s, uv); } export float4 H(float2 uv) { return d.Sample(s, uv) + c.Sample(s, uv); } export float4 I(float2 uv) { return a.Sample(s, uv) + d.Sample(s, uv); } " },
{ "r7", "Texture2D a; Texture2D b : register(t1); Texture2D c; Texture2D d : register(t2); SamplerState s; export float4 F(float2 uv) { return c.Sample(s, uv); } export float4 G(float2 uv) { return a.Sample(s, uv); } export float4 H(float2 uv) { return a.Sample(s, uv) + b.Sample(s, uv) + c.Sample(s, uv) + d.Sample(s, uv); } " },
{ "r8", "Texture2D a; Texture2D b; Texture2D c; Texture2D d; SamplerState s; export float4 F(float2 uv) { return a.Sample(s, uv) + b.Sample(s, uv) + c.Sample(s, uv) + d.Sample(s, uv); } export float4 G(float2 uv) { return d.Sample(s, uv); } export float4 H(float2 uv) { return b.Sample(s, uv) + c.Sample(s, uv); } " },
{ "r9", "Texture2D a; Texture2D b; Texture2D c; Texture2D d; SamplerState s; export float4 F(float2 uv) { return c.Sample(s, uv); } export float4 G(float2 uv) { return b.Sample(s, uv); } export float4 H(float2 uv) { return a.Sample(s, uv); } export float4 I(float2 uv) { return a.Sample(s, uv) + b.Sample(s, uv); } export float4 J(float2 uv) { return b.Sample(s, uv) + c.Sample(s, uv); } export float4 K(float2 uv) { return a.Sample(s, uv) + c.Sample(s, uv); } " },
{ "ra", "cbuffer X { float4 x; }; cbuffer Y { float4 y; }; float4 g; export float4 F(float a) { return y * a; } export float4 G(float a) { return x + g; } export float4 H(float a) { return x + y; } export float4 I(float a) { return g; }" },
};

/* 编译器说的话只留号：error X3000、warning X3206 */
static void numbers(ID3DBlob *b)
{
    const char *p, *e; char last[40] = ""; int same = 0; if (!b) return; p = (const char *)b->GetBufferPointer(); e = p + b->GetBufferSize(); printf("  said");
    for (; p + 12 < e; p++) if ((!strncmp(p, "error X", 7) || !strncmp(p, "warning X", 9)) ) { char now[40]; int n = *p == 'e' ? 11 : 13; memcpy(now, p, n); now[n] = 0; if (strcmp(now, last)) printf(" %s", now), strcpy(last, now), same = 0; else if (!same++) printf(" again"); }
    printf("\n");
}
static const char *str(const char *s) { return s ? *s ? s : "\"\"" : "null"; }
static void bound(const char *what, HRESULT hr, const D3D11_SHADER_INPUT_BIND_DESC &d) { if (FAILED(hr)) printf("   %s %08lx\n", what, hr); else printf("   %s %s type %d at %u x%u flags %x ret %d dim %d samples %d\n", what, str(d.Name), d.Type, d.BindPoint, d.BindCount, d.uFlags, d.ReturnType, d.Dimension, (int)d.NumSamples); }
static void inside(const void *p, SIZE_T n, int deep)
{
    const DWORD *d = (const DWORD *)p; UINT i; if (n < 32 || d[0] != 0x43425844) { printf("not a container"); return; }
    for (i = 0; i < d[7]; i++) { const DWORD *c = (const DWORD *)((const char *)p + d[8 + i]); printf(" %.4s", (const char *)c); if (c[0] == 0x4642494c) { printf("("); inside(c + 2, c[1], deep + 1); printf(" )"); }
        if (c[0] == 0x52444853 || c[0] == 0x58454853) printf(":%lx", c[2]); if (c[0] == 0x4842494c) { UINT k; printf(": %lx %lx %lu [", c[2], c[4], c[5]); for (k = 0; k < c[5]; k++) printf(" %lx %s", c[2 + c[6] / 4 + 2 * k], (const char *)(c + 2) + c[2 + c[6] / 4 + 2 * k + 1]); printf(" ]"); } }
}
static void reflect(ID3DBlob *b)
{
    ILib *l = 0; LIBD ld; UINT i, k; HRESULT hr = reflib(b->GetBufferPointer(), b->GetBufferSize(), IID_Lib, (void **)&l); if (FAILED(hr) || !l) { printf(" reflect %08lx\n", hr); return; }
    memset(&ld, 0, sizeof ld); hr = l->GetDesc(&ld); printf(" reflect %08lx flags %x, %u functions, maker %d\n", hr, ld.Flags, ld.FunctionCount, !!ld.Creator);
    for (i = 0; i < ld.FunctionCount; i++)
    {
        IFun *f = l->Function(i); FUND d; memset(&d, 0, sizeof d); hr = f->GetDesc(&d); if (FAILED(hr)) { printf("  function %08lx\n", hr); continue; }
        printf("  %s: version %x flags %x buffers %u bound %u level %x needs %x params %d returns %d vs9 %d ps9 %d maker %d\n", str(d.Name), d.Version, d.Flags, d.ConstantBuffers, d.BoundResources, d.Level, (UINT)d.Need, d.Params, d.Ret, d.Vs9, d.Ps9, !!d.Creator);
        for (k = 0; k < d.BoundResources; k++) { D3D11_SHADER_INPUT_BIND_DESC r; memset(&r, 0, sizeof r); hr = f->Bound(k, &r); bound("uses", hr, r); }
        for (k = 0; k < d.ConstantBuffers; k++) { D3D11_SHADER_BUFFER_DESC c; UINT v; ID3D11ShaderReflectionConstantBuffer *cb = f->Cb(k); memset(&c, 0, sizeof c); hr = cb->GetDesc(&c); printf("   buffer %08lx %s type %d vars %u size %u flags %x:", hr, str(c.Name), c.Type, c.Variables, c.Size, c.uFlags);
            for (v = 0; v < c.Variables; v++) { D3D11_SHADER_VARIABLE_DESC vd; memset(&vd, 0, sizeof vd); cb->GetVariableByIndex(v)->GetDesc(&vd); printf(" %s@%u+%u/%x%s", str(vd.Name), vd.StartOffset, vd.Size, vd.uFlags, vd.DefaultValue ? "=" : ""); } printf("\n"); }
        for (INT q = d.Ret ? -1 : 0; q < d.Params; q++) { PARD p; memset(&p, 0, sizeof p); hr = f->Param(q)->GetDesc(&p); printf("   param %d %08lx %s %s type %d class %d %ux%u interp %d flags %x in %d.%d out %d.%d\n", q, hr, str(p.Name), str(p.Semantic), p.Type, p.Class, p.Rows, p.Columns, p.Interp, p.Flags, p.InReg, p.InComp, p.OutReg, p.OutComp); }
    }
    printf(" left %lu\n", l->Release());
}
static ID3DBlob *make(const char *source, const char *target, UINT flags = 0, const char *entry = 0, int show = 3)
{
    ID3DBlob *b = 0, *e = 0; HRESULT hr = D3DCompile(source, strlen(source), 0, 0, 0, entry, target, flags, 0, &b, &e); printf("%s %08lx%s\n", target, hr, b ? "" : " nothing"); numbers(e); if (e) e->Release();
    if (b && show & 1) { printf(" "); inside(b->GetBufferPointer(), b->GetBufferSize(), 0); printf("\n"); } if (b && show & 2) reflect(b); return b;
}
static const char *source(const char *name) { for (const one &o : sources) if (!strcmp(o.name, name)) return o.source; return ""; }
static void drop(ID3DBlob *b) { if (b) b->Release(); }

int main(int argc, char **argv)
{
    int part = argc > 1 ? atoi(argv[1]) : 1; setvbuf(stdout, 0, _IONBF, 0); reflib = (decltype(reflib))GetProcAddress(LoadLibraryA("d3dcompiler_47.dll"), "D3DReflectLibrary"); if (!reflib) { printf("no reflection\n"); return 1; }
    if (part == 1 || part == 2) for (const one &o : sources) { int five = !strcmp(o.name, "five"); if ((part == 2) != (five || o.name[0] >= 's' || !strcmp(o.name, "params") || !strcmp(o.name, "minalias"))) continue; printf("[%s] ", o.name); drop(make(o.source, five ? "lib_5_0" : "lib_4_0")); }
    if (part == 3)
    {
        static const char *t[] = { "lib_4_0", "lib_4_1", "lib_5_0", "lib_5_1", "lib_4_0_level_9_0", "lib_4_0_level_9_1", "lib_4_0_level_9_2", "lib_4_0_level_9_3", "lib_4_0_level_9_1_vs_only", "lib_4_0_level_9_1_ps_only", "lib_4_0_level_9_3_vs_only", "lib_4_0_level_9_3_ps_only", "lib_4_0_ps_only", "lib_5_0_ps_only", "lib_3_0", "lib_2_0", "lib_6_0", "lib", "LIB_4_0", "lib_4_2" };
        for (const char *x : t) { printf("[sample] "); drop(make(source("sample"), x, 0, 0, 1)); } for (const char *x : t) if (strstr(x, "level_9")) { printf("[some] "); drop(make(source("some"), x, 0, 0, 1)); }
        printf("[sample] "); drop(make(source("sample"), "lib_4_0_level_9_3_ps_only", 0x8800)); printf("[slope] "); drop(make(source("slope"), "lib_4_0_level_9_3_ps_only", 0, 0, 1)); printf("[slope] "); drop(make(source("slope"), "lib_4_0_level_9_3_vs_only", 0, 0, 1)); printf("[slope] "); drop(make(source("slope"), "lib_4_0_level_9_1", 0, 0, 1));
        printf("[kill] "); drop(make(source("kill"), "lib_4_0_level_9_3", 0, 0, 1)); printf("[minalias] "); drop(make(source("minalias"), "lib_4_0_level_9_3_ps_only", 0x8800)); printf("[unused] "); drop(make(source("unused"), "lib_4_0_level_9_3_ps_only", 0x8800)); printf("[min16] "); drop(make(source("min16"), "lib_5_0", 0));
    }
    if (part == 6) for (const one &o : slots) { printf("[%s] ", o.name); drop(make(o.source, "lib_4_0")); }
    if (part == 5) for (const one &o : more) { printf("[%s] ", o.name); drop(make(o.source, strstr(o.name, "5") && o.name[0] != 'i' ? "lib_5_0" : !strcmp(o.name, "i7") ? "lib_4_1" : "lib_4_0")); }
    if (part == 4)
    {
        printf("entry F: "); drop(make(source("some"), "lib_4_0", 0, "F", 1)); printf("entry nobody: "); drop(make(source("some"), "lib_4_0", 0, "nobody", 1)); printf("entry empty: "); drop(make(source("some"), "lib_4_0", 0, "", 1));
        printf("bare, entry F: "); drop(make(source("bare"), "lib_4_0", 0, "F", 1)); printf("no entry, a shader: "); drop(make("float4 main() : SV_Target { return 1; }", "ps_4_0", 0, 0, 1)); printf("export in a shader: "); drop(make("export float4 main() : SV_Target { return 1; }", "ps_4_0", 0, "main", 1));
        for (UINT f : { 1u, 4u, 8u, 0x10u, 0x800u, 0x1000u, 0x8000u, 0x40000u, 0x100u }) { printf("flags %x: ", f); drop(make(source("some"), "lib_4_0", f, 0, 1)); } printf("rows first: "); drop(make(source("plain"), "lib_4_0", 8)); printf("columns first: "); drop(make(source("plain"), "lib_4_0", 16));
        ID3DBlob *b = make(source("unused"), "lib_4_0", 0, 0, 0), *ps = make("float4 main() : SV_Target { return 1; }", "ps_4_0", 0, "main", 0), *o; if (!b || !ps) return 0; void *p = b->GetBufferPointer(); SIZE_T n = b->GetBufferSize(); IUnknown *u; HRESULT hr;
#define TRY(what, call) u = 0; hr = call; printf("%s %08lx %d\n", what, hr, !!u); if (u && u != (IUnknown *)1) u->Release()
        TRY("nothing", reflib(0, 0, IID_Lib, (void **)&u)); TRY("no size", reflib(p, 0, IID_Lib, (void **)&u)); TRY("cut short", reflib(p, n - 4, IID_Lib, (void **)&u)); TRY("half", reflib(p, n / 2, IID_Lib, (void **)&u)); TRY("as unknown", reflib(p, n, IID_IUnknown, (void **)&u)); TRY("as a device", reflib(p, n, IID_ID3D11Device, (void **)&u));
        TRY("a shader", reflib(ps->GetBufferPointer(), ps->GetBufferSize(), IID_Lib, (void **)&u)); TRY("as a shader's", D3DReflect(p, n, IID_ID3D11ShaderReflection, (void **)&u)); TRY("library read as a shader", reflib(p, n, IID_ID3D11ShaderReflection, (void **)&u));
        { DWORD *c = (DWORD *)malloc(n); memcpy(c, p, n); c[1] ^= 1; TRY("wrong sum", reflib(c, n, IID_Lib, (void **)&u)); free(c); }
        for (int part_ : { 0, 1, 2, 3, 4, 5, 6 }) { o = 0; hr = D3DGetBlobPart(p, n, (D3D_BLOB_PART)part_, 0, &o); printf("part %d %08lx %d\n", part_, hr, !!o); drop(o); }
        for (UINT f : { 1u, 2u, 4u, 7u }) { o = 0; hr = D3DStripShader(p, n, f, &o); printf("strip %x %08lx", f, hr); if (o) inside(o->GetBufferPointer(), o->GetBufferSize(), 0); printf("\n"); drop(o); }
        ILib *l = 0; reflib(p, n, IID_Lib, (void **)&l); if (!l) return 0; FUND d; PARD q; D3D11_SHADER_INPUT_BIND_DESC r; D3D11_SHADER_BUFFER_DESC c; D3D11_SHADER_VARIABLE_DESC v; LIBD ld; IFun *g = l->Function(1), *w; hr = l->GetDesc(0); printf("no room %08lx\n", hr); (void)ld;
        for (INT i : { 2, -1, 100 }) { w = l->Function(i); printf("function %d: %s", i, w ? "something" : "nothing"); if (w) { hr = w->GetDesc(&d); printf(" %08lx, buffer %08lx, bound %08lx, param %08lx", hr, w->Cb(0) ? w->Cb(0)->GetDesc(&c) : 1, w->Bound(0, &r), w->Param(0) ? w->Param(0)->GetDesc(&q) : 1); } printf("\n"); }
        printf("no desc %08lx\n", g->GetDesc(0)); printf("same function %d, same param %d\n", g == l->Function(1), g->Param(0) == g->Param(0)); for (INT i : { -2, 1, 99 }) { IPar *x = g->Param(i); printf("param %d: %s", i, x ? "something" : "nothing"); if (x) { memset(&q, 0, sizeof q); hr = x->GetDesc(&q); printf(" %08lx %s", hr, str(q.Name)); } printf("\n"); }
        printf("no param desc %08lx\n", g->Param(0)->GetDesc(0)); printf("buffer 1 %08lx, C %08lx, none %08lx\n", g->Cb(1)->GetDesc(&c), g->CbNamed("C")->GetDesc(&c), g->CbNamed("none")->GetDesc(&c)); hr = g->Bound(9, &r); printf("bound 9 %08lx\n", hr); for (const char *x : { "t", "s", "C", "none" }) { memset(&r, 0, sizeof r); hr = g->BoundNamed(x, &r); bound(x, hr, r); }
        for (const char *x : { "k", "j", "t", "none" }) { memset(&v, 0, sizeof v); hr = g->Var(x)->GetDesc(&v); printf("variable %s %08lx %s at %u flags %x\n", x, hr, str(v.Name), v.StartOffset, v.uFlags); } l->AddRef(); printf("count %lu", l->Release()); printf(" %lu\n", l->Release()); drop(b); drop(ps);
    }
    return 0;
}
