// SPDX-License-Identifier: MIT
// 5.1 版着色器的资源数组：一整组贴图、采样器、缓冲声明成数组，用的时候再挑一个。wgpu 一家的程序（Ruffle、iced、Bevy）和新引擎都这样写。
// 文档「Resource binding in HLSL」「Dynamic indexing using HLSL 5.1」。段：list 编得过没有、绑定表怎么报；open 说明要用不限个数的；asm 反汇编（不登题单，只看）；run 每种写法在显卡上真跑；inside 结构里夹资源数组，微软自己的编译器会崩（不登）。库：d3dcompiler d3d12
#include <windows.h>
#include <initguid.h>
#include <d3d12.h>
#include <d3d12shader.h>
#include <d3dcompiler.h>
#include <stdio.h>
#include <string.h>
// mingw 的库里没有这个号（文档「ID3D12ShaderReflection」）
static const GUID REFLECTION = {0x5a58797d, 0xa72c, 0x478d, {0x8b, 0xa2, 0xef, 0xc6, 0xb0, 0xef, 0xe8, 0x8e}};
#define PS "float4 main(float4 p : SV_Position, float2 uv : UV, nointerpolation uint n : N) : SV_Target "
static const struct { const char *name, *profile, *text; } tests[] = {
    {"heap", "ps_5_1", "SamplerState heap[2048] : register(s0, space0); SamplerComparisonState compare[2048] : register(s2048, space0); StructuredBuffer<uint> at : register(t1, space0); Texture2D<float4> t : register(t0);\n"
        "static const SamplerState s = heap[at[0]];\n" PS "{ return t.Sample(s, uv); }"},
    {"both", "ps_5_1", "SamplerState heap[2048] : register(s0, space0); SamplerComparisonState compare[2048] : register(s2048, space0); StructuredBuffer<uint> at : register(t1, space0); Texture2D<float4> t : register(t0);\n"
        "static const SamplerState s = heap[at[0]]; static const SamplerComparisonState c = compare[at[1]];\n" PS "{ return t.Sample(s, uv) * t.SampleCmp(c, uv, 0.5); }"},
    {"fixed", "ps_5_1", "Texture2D t[4] : register(t3, space1); SamplerState s : register(s0);\n" PS "{ return t[2].Sample(s, uv); }"},
    {"fixed2", "ps_5_1", "Texture2D t[4] : register(t3, space1); SamplerState s[3] : register(s1);\n" PS "{ return t[2].Sample(s[1], uv) + t[0].Sample(s[2], uv); }"},
    {"dynamic", "ps_5_1", "Texture2D t[4] : register(t3, space1); SamplerState s : register(s0); cbuffer b : register(b0) { uint i; };\n" PS "{ return t[i].Sample(s, uv); }"},
    {"plus", "ps_5_1", "Texture2D t[4] : register(t3, space1); SamplerState s : register(s0); cbuffer b : register(b0) { uint i; };\n" PS "{ return t[i + 1].Sample(s, uv); }"},
    {"nonuniform", "ps_5_1", "Texture2D t[4] : register(t3, space1); SamplerState s[4] : register(s0);\n" PS "{ return t[NonUniformResourceIndex(n)].Sample(s[NonUniformResourceIndex(n)], uv); }"},
    {"open", "ps_5_1", "Texture2D t[] : register(t0, space1); SamplerState s : register(s0);\n" PS "{ return t[n].Sample(s, uv); }"},
    {"open0", "ps_5_1", "Texture2D t[0] : register(t0, space1); SamplerState s : register(s0);\n" PS "{ return t[n].Sample(s, uv); }"},
    {"auto", "ps_5_1", "Texture2D a[3]; Texture2D b[2]; Texture2D c; SamplerState s;\n" PS "{ return a[n].Sample(s, uv) + b[n].Sample(s, uv) + c.Sample(s, uv); }"},
    {"autoopen", "ps_5_1", "Texture2D a[]; Texture2D c; SamplerState s;\n" PS "{ return a[n].Sample(s, uv) + c.Sample(s, uv); }"},
    {"load", "ps_5_1", "Texture2D<float4> t[4] : register(t0); Texture2D<uint4> u[2] : register(t8); Buffer<float4> b[2] : register(t12);\n" PS "{ uint w, h; t[n].GetDimensions(w, h); return t[n].Load(int3(p.xy, 0)) + t[n][p.xy] + u[n][p.xy] + b[n][3] + w + h; }"},
    {"gather", "ps_5_1", "Texture2D<float4> t[4] : register(t0); SamplerState s[2] : register(s0); SamplerComparisonState c[2] : register(s2);\n" PS "{ return t[n].Gather(s[n], uv) + t[n].SampleLevel(s[1], uv, 1) + t[n].SampleGrad(s[0], uv, uv, uv) + t[n].SampleBias(s[0], uv, 1) + t[n].SampleCmpLevelZero(c[n], uv, 0.5); }"},
    {"shapes", "ps_5_1", "Texture2DArray a[2] : register(t0); TextureCube b[2] : register(t2); Texture3D c[2] : register(t4); Texture2DMS<float4> d[2] : register(t6); SamplerState s;\n" PS "{ return a[n].Sample(s, uv.xyx) + b[n].Sample(s, uv.xyx) + c[n].Sample(s, uv.xyx) + d[n].Load(p.xy, 1); }"},
    {"structured", "ps_5_1", "struct S { float4 a; float2 b; }; StructuredBuffer<S> t[4] : register(t0); ByteAddressBuffer r[4] : register(t4);\n" PS "{ return t[n][7].a + t[1][n].b.xyxy + asfloat(r[n].Load4(16)); }"},
    {"writes", "cs_5_1", "RWTexture2D<float4> t[2] : register(u0); RWStructuredBuffer<uint> b[2] : register(u2); RWByteAddressBuffer r[2] : register(u4); RWBuffer<uint> f[2] : register(u6);\n"
        "[numthreads(4, 1, 1)] void main(uint3 id : SV_DispatchThreadID) { t[id.x & 1][id.xy] = 1; b[id.x & 1][id.x] = 3; r[id.x & 1].Store(id.x * 4, 5); f[id.x & 1][id.x] = 6; InterlockedAdd(b[id.x & 1][9], 1); InterlockedAdd(f[1][9], 1); r[0].InterlockedAdd(4, 1); }"},
    {"reads", "cs_5_1", "RWTexture2D<uint> t[2] : register(u0); RWStructuredBuffer<uint> b[2] : register(u2); RWByteAddressBuffer r[2] : register(u4);\n[numthreads(4, 1, 1)] void main(uint3 id : SV_DispatchThreadID) { t[id.x & 1][id.xy] += b[id.x & 1][id.x] + r[id.x & 1].Load(4); }"},
    {"counter", "cs_5_1", "RWStructuredBuffer<uint> b[2] : register(u2); AppendStructuredBuffer<uint> a[2] : register(u4);\n[numthreads(4, 1, 1)] void main(uint3 id : SV_DispatchThreadID) { uint n = b[id.x & 1].IncrementCounter(); b[id.x & 1][n] = n; a[id.x & 1].Append(n); }"},
    {"constants", "ps_5_1", "struct S { float4 a; float4 b[3]; }; ConstantBuffer<S> c[4] : register(b1, space2);\n" PS "{ return c[2].a + c[n].b[1] + c[n].b[n]; }"},
    {"constant1", "ps_5_1", "struct S { float4 a; float4 b[3]; }; ConstantBuffer<S> c : register(b1, space2);\n" PS "{ return c.a + c.b[n]; }"},
    {"grid", "ps_5_1", "Texture2D t[2][3] : register(t1); SamplerState s;\n" PS "{ return t[1][2].Sample(s, uv) + t[n][1].Sample(s, uv) + t[1][n].Sample(s, uv); }"},
    {"passed", "ps_5_1", "Texture2D t[4] : register(t0); SamplerState s[2] : register(s0);\nfloat4 pick(Texture2D x, SamplerState y, float2 uv) { return x.Sample(y, uv); }\n" PS "{ return pick(t[n], s[n], uv) + pick(t[1], s[0], uv); }"},
    {"passall", "ps_5_1", "Texture2D t[4] : register(t0); SamplerState s;\nfloat4 pick(Texture2D x[4], uint i, float2 uv) { return x[i].Sample(s, uv); }\n" PS "{ return pick(t, n, uv); }"},
    {"local", "ps_5_1", "Texture2D t[4] : register(t0); SamplerState s;\n" PS "{ Texture2D x = t[n]; return x.Sample(s, uv); }"},
    {"branch", "ps_5_1", "Texture2D t[4] : register(t0); SamplerState s;\n" PS "{ Texture2D x = t[0]; if (n > 2) x = t[1]; return x.SampleLevel(s, uv, 0); }"},
    {"loop", "ps_5_1", "Texture2D t[4] : register(t0); SamplerState s;\n" PS "{ float4 c = 0; for (uint i = 0; i < n; ++i) c += t[i].SampleLevel(s, uv, 0); return c; }"},
    {"unroll", "ps_5_1", "Texture2D t[4] : register(t0); SamplerState s;\n" PS "{ float4 c = 0; for (uint i = 0; i < 4; ++i) c += t[i].Sample(s, uv); return c; }"},
    {"unused", "ps_5_1", "Texture2D t[4] : register(t0); Texture2D z[9] : register(t9); SamplerState s;\n" PS "{ return t[0].Sample(s, uv); }"},
    {"over", "ps_5_1", "Texture2D t[4] : register(t0); Texture2D z : register(t2); SamplerState s;\n" PS "{ return t[n].Sample(s, uv) + z.Sample(s, uv); }"},
    {"past", "ps_5_1", "Texture2D t[4] : register(t0); SamplerState s;\n" PS "{ return t[4].Sample(s, uv); }"},
    {"fewer", "ps_5_1", "Texture2D t[4] : register(t0); SamplerState s[8] : register(s0);\n" PS "{ return t[n].Sample(s[0], uv) + t[1].Sample(s[1], uv); }"},
    {"past2", "ps_5_1", "Texture2D t[4][2] : register(t0); SamplerState s;\n" PS "{ return t[n][2].Sample(s, uv); }"},
    {"sized", "ps_5_1", "Texture2D a[3] : register(t2); Texture2D b; Texture2D c[2]; Texture2D d[4]; SamplerState s;\n" PS "{ return a[n].Sample(s, uv) + b.Sample(s, uv) + c[n].Sample(s, uv) + d[n].Sample(s, uv); }"},
    {"spaces", "ps_5_1", "Texture2D a[3] : register(t0, space0); Texture2D b[3] : register(t0, space7); Texture2D c; SamplerState s : register(space3);\n" PS "{ return a[n].Sample(s, uv) + b[n].Sample(s, uv) + c.Sample(s, uv); }"},
    {"signed", "ps_5_1", "Texture2D t[4] : register(t0); SamplerState s; cbuffer b { int i; float f; };\n" PS "{ return t[i].Sample(s, uv) + t[f].Sample(s, uv) + t[i - 1].Sample(s, uv); }"},
    {"oldwarn", "ps_5_0", "Texture2D t[4] : register(t0); SamplerState s[3] : register(s0);\n" PS "{ return t[NonUniformResourceIndex(1)].Sample(s[2], uv); }"},
    {"index", "ps_5_1", "StructuredBuffer<float4> t[4] : register(t0);\n" PS "{ uint k = NonUniformResourceIndex(n); return t[k + 1][0] + t[NonUniformResourceIndex(n) * 2][1]; }"},
    {"oneconst", "ps_5_1", "struct S { float4 a; }; ConstantBuffer<S> c[4]; ConstantBuffer<S> d; cbuffer e { float4 z; };\n" PS "{ return c[1].a + d.a + z; }"},
    {"nonconst", "ps_5_1", "struct S { float4 a; float b[3]; row_major float3x3 m; }; ConstantBuffer<S> c[4] : register(b0);\n" PS "{ return c[NonUniformResourceIndex(n)].a + c[n].b[n] + float4(mul(c[n + 1].m, p.xyz), 1); }"},
    {"spaces2", "ps_5_1", "Texture2D a[3] : register(t5, space0); Texture2D b[3] : register(t0, space7); Texture2D c; SamplerState s : register(s0, space3); SamplerState z : register(s4);\n" PS "{ return a[n].Sample(s, uv) + b[n].Sample(z, uv) + c.Sample(s, uv); }"},
    {"oldbranch", "ps_5_0", "Texture2D t[4] : register(t0); SamplerState s;\n" PS "{ Texture2D x = t[0]; if (n > 2) x = t[1]; return x.SampleLevel(s, uv, 0); }"},
    {"flow", "ps_5_0", "Texture2D a : register(t0); Texture2D b : register(t1); SamplerState s;\n" PS "{ Texture2D x = a; if (uv.x > 2) x = b; return x.SampleLevel(s, uv, 0); }"},
    {"compare4", "ps_4_0", "Texture2D a; SamplerComparisonState s;\n" PS "{ return a.SampleCmpLevelZero(s, uv, 0.5); }"},
    {"compare5", "ps_5_0", "Texture2D a; SamplerComparisonState s; SamplerState z;\n" PS "{ return a.SampleCmpLevelZero(s, uv, 0.5) + a.Sample(z, uv); }"},
    {"multi4", "ps_4_0", "Texture2DMS<float4, 4> a; Texture2DMSArray<float2, 2> b;\n" PS "{ return a.Load(uv, 1) + b.Load(uv.xyx, 1).xyxy; }"},
    {"multi5", "ps_5_0", "Texture2DMS<float4> a; Texture2DMS<float4, 8> b; Texture2DMSArray<float4> c;\n" PS "{ return a.Load(uv, 1) + b.Load(uv, 1) + c.Load(uv.xyx, 1); }"},
    {"multi51", "ps_5_1", "Texture2DMS<float4> a; Texture2DMS<float4, 8> b; Texture2DMSArray<float4> c;\n" PS "{ return a.Load(uv, 1) + b.Load(uv, 1) + c.Load(uv.xyx, 1); }"},
    {"passed3", "ps_5_1", "Texture2D t[3][4] : register(t0); SamplerState s;\nfloat4 pick(Texture2D x[4], uint i, float2 uv) { return x[i].Sample(s, uv) + x[1].Sample(s, uv); }\n" PS "{ return pick(t[n], n + 1, uv) + pick(t[2], 3, uv); }"},
    {"openconst", "ps_5_1", "struct S { float4 a; }; ConstantBuffer<S> c[] : register(b2);\n" PS "{ return c[n].a; }"},
    {"openlocal", "ps_5_1", "Texture2D t[2] : register(t0); SamplerState s;\n" PS "{ Texture2D x[] = t; return x[n].Sample(s, uv); }"},
    {"vertex", "vs_5_1", "StructuredBuffer<float4> v[] : register(t0, space3); uint pick : register(b0);\nfloat4 main(uint i : SV_VertexID) : SV_Position { return v[pick][i]; }"},
    {"old", "ps_5_0", "Texture2D t[4] : register(t0); SamplerState s;\n" PS "{ return t[n].Sample(s, uv); }"},
    {"old1", "ps_5_0", "Texture2D t[4] : register(t0); SamplerState s;\n" PS "{ return t[1].Sample(s, uv); }"},
    {"oldspace", "ps_5_0", "Texture2D t : register(t0, space1); SamplerState s;\n" PS "{ return t.Sample(s, uv); }"}};
static const struct { const char *name, *profile, *text; } crash[] = {{"inside", "ps_5_1", "struct M { Texture2D a; Texture2D b[2]; float4 tint; }; M m; SamplerState s;\n" PS "{ return m.a.Sample(s, uv) * m.tint + m.b[1].Sample(s, uv); }"},
    {"insideone", "ps_5_1", "struct M { Texture2D a; float4 tint; }; M m; SamplerState s;\n" PS "{ return m.a.Sample(s, uv) * m.tint; }"}};
static void show(const char *name, const char *profile, const char *text, bool code, UINT flags)
{
    ID3DBlob *blob = nullptr, *said = nullptr; HRESULT hr = D3DCompile(text, strlen(text), nullptr, nullptr, nullptr, "main", profile, flags, 0, &blob, &said);
    printf("%s %08lx", name, hr); if (FAILED(hr) && code && said) printf("\n%s", (char *)said->GetBufferPointer()); printf("\n"); if (said) said->Release(); if (!blob) return;
    if (code) {
        ID3DBlob *list = nullptr; D3DDisassemble(blob->GetBufferPointer(), blob->GetBufferSize(), 0, nullptr, &list);
        if (list) { char *p = (char *)list->GetBufferPointer(), *line; for (line = strtok(p, "\n"); line; line = strtok(nullptr, "\n")) if (line[0] != '/' && line[0]) printf("  %s\n", line); list->Release(); }
    }
    ID3D12ShaderReflection *r = nullptr; hr = D3DReflect(blob->GetBufferPointer(), blob->GetBufferSize(), REFLECTION, (void **)&r); if (!r) { printf("  反射 %08lx\n", hr); blob->Release(); return; }
    D3D12_SHADER_DESC d = {}; r->GetDesc(&d); printf("  绑%u 常数组%u\n", d.BoundResources, d.ConstantBuffers);
    for (UINT i = 0; i < d.BoundResources; i++) { D3D12_SHADER_INPUT_BIND_DESC b = {}; r->GetResourceBindingDesc(i, &b); printf("  %s 种%d 在%u 个%u 区%u 号%u 标%x 返%d 维%d 采%u\n", b.Name, b.Type, b.BindPoint, b.BindCount, b.Space, b.uID, b.uFlags, b.ReturnType, b.Dimension, b.NumSamples); }
    r->Release(); blob->Release();
}
// 真跑：十一种写法各一个计算着色器，八个线程各写一格，看取到的是不是那一个
#define COMMON "struct C { float4 a; float4 b[2]; }; Texture2D<float4> t[4] : register(t0, space1); Texture2D<float4> g[2][2] : register(t4, space1); StructuredBuffer<float4> b[4] : register(t0, space2); ByteAddressBuffer r[2] : register(t4, space2);\n" \
    "StructuredBuffer<uint> at : register(t6, space2); Buffer<float4> f[2] : register(t7, space2); SamplerState s[3] : register(s0); ConstantBuffer<C> c[3] : register(b1, space2); RWStructuredBuffer<float4> o : register(u0); RWStructuredBuffer<uint> w[2] : register(u1); RWByteAddressBuffer x[2] : register(u3);\n" \
    "float4 pick(Texture2D<float4> a, SamplerState k, float2 uv) { return a.SampleLevel(k, uv, 0); }\nfloat4 among(Texture2D<float4> a[4], uint i) { return a[i].Load(int3(0, 0, 0)); }\n"
#define BODY "[numthreads(8, 1, 1)] void main(uint3 id : SV_DispatchThreadID) { uint n = id.x; "
static const struct { const char *name, *text; } runs[] = {
    {"heap", "static const SamplerState k = s[at[1]];\n" BODY "o[n] = t[0].SampleLevel(k, float2(5, 5), 0); }"},
    {"textures", BODY "o[n] = t[NonUniformResourceIndex(n & 3)].Load(int3(0, 0, 0)); }"},
    {"samplers", BODY "o[n] = t[1].SampleLevel(s[NonUniformResourceIndex(n % 3)], float2(5, 5), 0); }"},
    {"both", BODY "uint k = at[n]; o[n] = t[NonUniformResourceIndex(k)].SampleLevel(s[NonUniformResourceIndex(n % 3)], float2(n < 4 ? 0.5 : 5, 0.5), 0); }"},
    {"buffers", BODY "o[n] = b[NonUniformResourceIndex(n & 3)][n >> 2] + asfloat(r[NonUniformResourceIndex(n & 1)].Load4(16)) + f[NonUniformResourceIndex(n >> 2)][1]; }"},
    {"grid", BODY "o[n] = g[NonUniformResourceIndex(n & 1)][NonUniformResourceIndex(n >> 2)].Load(int3(0, 0, 0)) + g[1][NonUniformResourceIndex(n & 1)].Load(int3(0, 0, 0)) * 100; }"},
    {"loop", BODY "float4 a = 0; for (uint i = 0; i < (n & 3) + 1; i++) a += t[i].Load(int3(0, 0, 0)); o[n] = a; }"},
    {"passed", BODY "Texture2D<float4> z = t[NonUniformResourceIndex(n & 3)]; o[n] = pick(z, s[0], float2(0.5, 0.5)) + among(t, NonUniformResourceIndex(3 - (n & 3))) * 100; }"},
    {"constants", BODY "o[n] = c[NonUniformResourceIndex(n % 3)].a + c[NonUniformResourceIndex(n % 3)].b[n & 1] * 100 + c[2].b[1] * 10000; }"},
    {"writes", BODY "w[NonUniformResourceIndex(n & 1)][n] = n + 1; uint was; InterlockedAdd(w[NonUniformResourceIndex(n & 1)][9], n + 1, was); x[NonUniformResourceIndex(n & 1)].Store(n * 4, n + 20); AllMemoryBarrierWithGroupSync(); o[n] = float4(w[0][n], w[1][n], w[NonUniformResourceIndex(n & 1)][9], x[NonUniformResourceIndex(n & 1)].Load(n * 4)); }"},
    {"fixed", BODY "o[n] = t[2].Load(int3(0, 0, 0)) + b[3][n & 1] + t[1].SampleLevel(s[2], float2(5, 5), 0) + c[1].a; }"}};
#define OUT(p) __uuidof(**(&p)), (void **)&p
static ID3D12Resource *buffer(ID3D12Device *d, D3D12_HEAP_TYPE kind, UINT64 size, D3D12_RESOURCE_FLAGS flags, D3D12_RESOURCE_STATES state)
{
    D3D12_HEAP_PROPERTIES heap = {kind}; D3D12_RESOURCE_DESC desc = {D3D12_RESOURCE_DIMENSION_BUFFER, 0, size, 1, 1, 1, DXGI_FORMAT_UNKNOWN, {1, 0}, D3D12_TEXTURE_LAYOUT_ROW_MAJOR, flags};
    ID3D12Resource *r = nullptr; d->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, nullptr, OUT(r)); return r;
}
static void run()
{
    ID3D12Device *d = nullptr; HRESULT hr = D3D12CreateDevice(nullptr, D3D_FEATURE_LEVEL_11_0, OUT(d)); if (!d) { printf("设备 %08lx\n", hr); return; }
    ID3D12CommandQueue *q = nullptr; D3D12_COMMAND_QUEUE_DESC qd = {}; d->CreateCommandQueue(&qd, OUT(q)); ID3D12CommandAllocator *room = nullptr; d->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, OUT(room));
    ID3D12GraphicsCommandList *l = nullptr; d->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, room, nullptr, OUT(l)); ID3D12Fence *fence = nullptr; d->CreateFence(0, D3D12_FENCE_FLAG_NONE, OUT(fence)); UINT64 turn = 0;
    // 数：一整块缓冲，每个视图看自己的 256 字节
    ID3D12Resource *data = buffer(d, D3D12_HEAP_TYPE_UPLOAD, 65536, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ); float *p = nullptr; data->Map(0, nullptr, (void **)&p);
    for (UINT i = 0; i < 32 * 64; i++) p[i] = (float)(i / 64) + (i % 64) / 64.0f; UINT *at = (UINT *)(p + 20 * 64); const UINT order[] = {2, 1, 3, 0, 1, 3, 2, 0}; memcpy(at, order, sizeof(order));
    for (UINT i = 0; i < 8; i++) { float *to = p + 8192 + i * 64; to[0] = 10.0f + i; to[1] = 20.0f + i; to[2] = 30.0f + i; to[3] = 1; }
    ID3D12DescriptorHeap *views = nullptr, *samplers = nullptr; D3D12_DESCRIPTOR_HEAP_DESC hd = {D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, 40, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE}; d->CreateDescriptorHeap(&hd, OUT(views)); hd.Type = D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER; hd.NumDescriptors = 3; d->CreateDescriptorHeap(&hd, OUT(samplers));
    const UINT step = d->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV), sstep = d->GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER);
    auto slot = [&](UINT i) { D3D12_CPU_DESCRIPTOR_HANDLE h = views->GetCPUDescriptorHandleForHeapStart(); h.ptr += i * step; return h; };
    for (UINT i = 0; i < 8; i++) { // 0～7：八张 1×1 的贴图
        D3D12_HEAP_PROPERTIES heap = {D3D12_HEAP_TYPE_DEFAULT}; D3D12_RESOURCE_DESC desc = {D3D12_RESOURCE_DIMENSION_TEXTURE2D, 0, 1, 1, 1, 1, DXGI_FORMAT_R32G32B32A32_FLOAT, {1, 0}}; ID3D12Resource *t = nullptr; d->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, nullptr, OUT(t));
        D3D12_TEXTURE_COPY_LOCATION to = {t, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX}, from = {data, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT}; to.SubresourceIndex = 0; from.PlacedFootprint.Offset = 32768 + i * 256; from.PlacedFootprint.Footprint = {DXGI_FORMAT_R32G32B32A32_FLOAT, 1, 1, 1, 256};
        if (i & 1) from.PlacedFootprint.Offset = 32768 + i * 256; l->CopyTextureRegion(&to, 0, 0, 0, &from, nullptr); D3D12_RESOURCE_BARRIER b = {}; b.Transition = {t, 0, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE}; l->ResourceBarrier(1, &b); d->CreateShaderResourceView(t, nullptr, slot(i));
    }
    D3D12_SHADER_RESOURCE_VIEW_DESC v = {DXGI_FORMAT_UNKNOWN, D3D12_SRV_DIMENSION_BUFFER, D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING};
    for (UINT i = 0; i < 4; i++) { v.Buffer = {i * 16, 8, 16, D3D12_BUFFER_SRV_FLAG_NONE}; d->CreateShaderResourceView(data, &v, slot(8 + i)); } // 结构化缓冲
    v.Format = DXGI_FORMAT_R32_TYPELESS; for (UINT i = 0; i < 2; i++) { v.Buffer = {(8 + i) * 64, 64, 0, D3D12_BUFFER_SRV_FLAG_RAW}; d->CreateShaderResourceView(data, &v, slot(12 + i)); }
    v.Format = DXGI_FORMAT_UNKNOWN; v.Buffer = {20 * 64, 8, 4, D3D12_BUFFER_SRV_FLAG_NONE}; d->CreateShaderResourceView(data, &v, slot(14));
    v.Format = DXGI_FORMAT_R32G32B32A32_FLOAT; for (UINT i = 0; i < 2; i++) { v.Buffer = {(12 + i) * 16, 16, 0, D3D12_BUFFER_SRV_FLAG_NONE}; d->CreateShaderResourceView(data, &v, slot(15 + i)); }
    for (UINT i = 0; i < 3; i++) { D3D12_CONSTANT_BUFFER_VIEW_DESC c = {data->GetGPUVirtualAddress() + (24 + i) * 256, 256}; d->CreateConstantBufferView(&c, slot(17 + i)); }
    ID3D12Resource *out = buffer(d, D3D12_HEAP_TYPE_DEFAULT, 4096, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS), *back = buffer(d, D3D12_HEAP_TYPE_READBACK, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
    D3D12_UNORDERED_ACCESS_VIEW_DESC u = {DXGI_FORMAT_UNKNOWN, D3D12_UAV_DIMENSION_BUFFER}; u.Buffer = {0, 16, 16, 0, D3D12_BUFFER_UAV_FLAG_NONE}; d->CreateUnorderedAccessView(out, nullptr, &u, slot(20));
    for (UINT i = 0; i < 2; i++) { u.Buffer = {(1 + i) * 64, 64, 4, 0, D3D12_BUFFER_UAV_FLAG_NONE}; d->CreateUnorderedAccessView(out, nullptr, &u, slot(21 + i)); } u.Format = DXGI_FORMAT_R32_TYPELESS; for (UINT i = 0; i < 2; i++) { u.Buffer = {(3 + i) * 64, 64, 0, 0, D3D12_BUFFER_UAV_FLAG_RAW}; d->CreateUnorderedAccessView(out, nullptr, &u, slot(23 + i)); }
    for (UINT i = 0; i < 3; i++) { D3D12_SAMPLER_DESC s = {D3D12_FILTER_MIN_MAG_MIP_POINT, i ? D3D12_TEXTURE_ADDRESS_MODE_BORDER : D3D12_TEXTURE_ADDRESS_MODE_CLAMP, D3D12_TEXTURE_ADDRESS_MODE_CLAMP, D3D12_TEXTURE_ADDRESS_MODE_CLAMP, 0, 1, D3D12_COMPARISON_FUNC_ALWAYS}; if (i == 2) s.BorderColor[0] = s.BorderColor[1] = s.BorderColor[2] = s.BorderColor[3] = 1; s.MaxLOD = 9; D3D12_CPU_DESCRIPTOR_HANDLE h = samplers->GetCPUDescriptorHandleForHeapStart(); h.ptr += i * sstep; d->CreateSampler(&s, h); }
    D3D12_DESCRIPTOR_RANGE ranges[] = {{D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 8, 0, 1, 0}, {D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 9, 0, 2, 8}, {D3D12_DESCRIPTOR_RANGE_TYPE_CBV, 3, 1, 2, 17}, {D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 5, 0, 0, 20}}, one = {D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER, 3, 0, 0, 0};
    D3D12_ROOT_PARAMETER params[2] = {}; params[0].DescriptorTable = {4, ranges}; params[1].DescriptorTable = {1, &one}; D3D12_ROOT_SIGNATURE_DESC rd = {2, params}; ID3DBlob *blob = nullptr, *said = nullptr; D3D12SerializeRootSignature(&rd, D3D_ROOT_SIGNATURE_VERSION_1, &blob, &said); ID3D12RootSignature *root = nullptr; hr = d->CreateRootSignature(0, blob->GetBufferPointer(), blob->GetBufferSize(), OUT(root)); printf("根 %08lx\n", hr);
    bool first = true;
    for (auto &t : runs) {
        char text[8192]; snprintf(text, sizeof(text), "%s%s", COMMON, t.text); ID3DBlob *code = nullptr; said = nullptr; hr = D3DCompile(text, strlen(text), nullptr, nullptr, nullptr, "main", "cs_5_1", 0, 0, &code, &said); printf("%s 编 %08lx", t.name, hr); if (!code) { printf("\n%s\n", said ? (char *)said->GetBufferPointer() : ""); continue; }
        D3D12_COMPUTE_PIPELINE_STATE_DESC pd = {root, {code->GetBufferPointer(), code->GetBufferSize()}}; ID3D12PipelineState *pipe = nullptr; hr = d->CreateComputePipelineState(&pd, OUT(pipe)); printf(" 建 %08lx\n", hr); if (!pipe) continue;
        if (!first) { room->Reset(); l->Reset(room, nullptr); } first = false; ID3D12DescriptorHeap *heaps[] = {views, samplers}; l->SetDescriptorHeaps(2, heaps); l->SetComputeRootSignature(root); l->SetComputeRootDescriptorTable(0, views->GetGPUDescriptorHandleForHeapStart()); l->SetComputeRootDescriptorTable(1, samplers->GetGPUDescriptorHandleForHeapStart()); l->SetPipelineState(pipe); l->Dispatch(1, 1, 1);
        D3D12_RESOURCE_BARRIER b = {}; b.Transition = {out, 0, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE}; l->ResourceBarrier(1, &b); l->CopyResource(back, out); b.Transition.StateBefore = D3D12_RESOURCE_STATE_COPY_SOURCE; b.Transition.StateAfter = D3D12_RESOURCE_STATE_UNORDERED_ACCESS; l->ResourceBarrier(1, &b); l->Close();
        ID3D12CommandList *all[] = {l}; q->ExecuteCommandLists(1, all); q->Signal(fence, ++turn); HANDLE rang = CreateEventW(nullptr, FALSE, FALSE, nullptr); fence->SetEventOnCompletion(turn, rang); WaitForSingleObject(rang, 20000); CloseHandle(rang);
        float *got = nullptr; back->Map(0, nullptr, (void **)&got); for (UINT i = 0; i < 8; i++) printf("  %g %g %g %g\n", got[i * 4], got[i * 4 + 1], got[i * 4 + 2], got[i * 4 + 3]); back->Unmap(0, nullptr);
    }
    printf("设备还在 %08lx\n", d->GetDeviceRemovedReason());
}
int main(int argc, char **argv)
{
    setvbuf(stdout, nullptr, _IONBF, 0); const char *what = argc > 1 ? argv[1] : "list"; const bool code = !strcmp(what, "asm");
    if (!strcmp(what, "run")) { run(); TerminateProcess(GetCurrentProcess(), 0); }
    if (!strncmp(what, "inside", 6)) { auto &t = crash[what[6] != 0]; show(t.name, t.profile, t.text, true, 0); TerminateProcess(GetCurrentProcess(), 0); }
    for (auto &t : tests) show(t.name, t.profile, t.text, code, !strcmp(what, "open") ? D3DCOMPILE_ENABLE_UNBOUNDED_DESCRIPTOR_TABLES : 0);
    TerminateProcess(GetCurrentProcess(), 0); return 0;
}
