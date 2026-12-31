// 程序运行时现编着色器：写结构化缓冲、组共享内存、追加和取出、计数器、按字节的原子加减、
// 逐级取图、采样点位置、裁剪距离、保守深度、几何实例……每一样都真跑，把算出来的数打印出来。
// 库：d3d11 d3dcompiler dxguid
#include <initguid.h>
#include <windows.h>
#include <d3d11.h>
#include <d3dcompiler.h>
#include <stdio.h>
#include <string.h>

#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "d3dcompiler.lib")
#pragma comment(lib, "dxguid.lib")

static ID3D11Device *device;
static ID3D11DeviceContext *gpu;
#define DROP(p) do { if (p) { (p)->Release(); (p) = NULL; } } while (0)

static ID3DBlob *compile(const char *name, const char *text, const char *entry, const char *profile)
{
    ID3DBlob *code = NULL, *said = NULL;
    HRESULT hr = D3DCompile(text, strlen(text), NULL, NULL, NULL, entry, profile, 0, 0, &code, &said);
    if (FAILED(hr)) printf("%s：%s 编不过 %08lx\n", name, profile, (unsigned long)hr);
    DROP(said);
    return code;
}

// ---- 计算着色器。每个缓冲的一个元素由一串字母说明：f 小数、u 整数，一个字母四个字节。
enum { PLAIN, APPEND, COUNTER };
static const int COUNT = 8;

static ID3D11Buffer *structured(const char *shape, int base, UINT bind)
{
    unsigned int width = (unsigned int)strlen(shape), data[8 * 32];
    for (unsigned int i = 0; i < COUNT * width; ++i)
    {
        if (shape[i % width] == 'f') { float f = (float)(base + i); memcpy(&data[i], &f, 4); }
        else data[i] = base + i;
    }
    D3D11_BUFFER_DESC desc = {COUNT * width * 4, D3D11_USAGE_DEFAULT, bind, 0, D3D11_RESOURCE_MISC_BUFFER_STRUCTURED, width * 4};
    D3D11_SUBRESOURCE_DATA from = {data};
    ID3D11Buffer *made = NULL;
    device->CreateBuffer(&desc, &from, &made);
    return made;
}

static void show(const char *what, ID3D11Buffer *buffer, const char *shape, unsigned int words)
{
    D3D11_BUFFER_DESC desc;
    buffer->GetDesc(&desc);
    desc.Usage = D3D11_USAGE_STAGING; desc.BindFlags = 0; desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    desc.MiscFlags = 0; desc.StructureByteStride = 0;
    ID3D11Buffer *copy = NULL;
    D3D11_MAPPED_SUBRESOURCE map;
    if (FAILED(device->CreateBuffer(&desc, NULL, &copy))) { printf("  %s 抄不出来\n", what); return; }
    gpu->CopyResource(copy, buffer);
    if (SUCCEEDED(gpu->Map(copy, 0, D3D11_MAP_READ, 0, &map)))
    {
        unsigned int width = (unsigned int)strlen(shape);
        printf("  %s", what);
        for (unsigned int i = 0; i < words; ++i)
        {
            if (width > 1 && !(i % width)) printf(" |");
            if (shape[i % width] == 'f') printf(" %g", ((float *)map.pData)[i]);
            else printf(" %d", ((int *)map.pData)[i]);
        }
        printf("\n");
        gpu->Unmap(copy, 0);
    }
    DROP(copy);
}

static ID3D11ShaderResourceView *picture, *layers, *ramp;
static ID3D11SamplerState *point_sampler, *compare_sampler, *trilinear;

static void compute(const char *name, const char *profile, const char *text, const char *shape1, int kind1, int count1,
        const char *shape2 = NULL, int kind2 = PLAIN, int count2 = 0)
{
    ID3DBlob *code = compile(name, text, "main", profile);
    if (!code) return;
    ID3D11ComputeShader *shader = NULL;
    HRESULT hr = device->CreateComputeShader(code->GetBufferPointer(), code->GetBufferSize(), NULL, &shader);
    DROP(code);
    if (FAILED(hr)) { printf("%s：建不成 %08lx\n", name, (unsigned long)hr); return; }

    ID3D11UnorderedAccessView *views[4] = {0};
    ID3D11ShaderResourceView *from = NULL, *raw = NULL;
    ID3D11Buffer *out = NULL, *one = NULL, *two = NULL, *in = NULL, *counts = NULL, *bytes = NULL;
    ID3D11Texture2D *grid = NULL;
    unsigned int zero[64] = {0}, start[4] = {0, (unsigned int)count1, (unsigned int)count2, 0}, table[16];
    D3D11_SUBRESOURCE_DATA zeros = {zero}, tables = {table};
    for (unsigned int i = 0; i < 16; ++i) table[i] = 1000 + i;

    D3D11_BUFFER_DESC desc = {sizeof(zero), D3D11_USAGE_DEFAULT, D3D11_BIND_UNORDERED_ACCESS, 0, D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS, 0};
    D3D11_UNORDERED_ACCESS_VIEW_DESC view = {DXGI_FORMAT_R32_TYPELESS, D3D11_UAV_DIMENSION_BUFFER};
    view.Buffer.NumElements = 64; view.Buffer.Flags = D3D11_BUFFER_UAV_FLAG_RAW;
    device->CreateBuffer(&desc, &zeros, &out);
    device->CreateUnorderedAccessView(out, &view, &views[0]);
    device->CreateBuffer(&desc, &zeros, &counts);

    desc.ByteWidth = sizeof(table); desc.BindFlags = D3D11_BIND_SHADER_RESOURCE;
    device->CreateBuffer(&desc, &tables, &bytes);
    D3D11_SHADER_RESOURCE_VIEW_DESC rawview = {DXGI_FORMAT_R32_TYPELESS, D3D11_SRV_DIMENSION_BUFFEREX};
    rawview.BufferEx.NumElements = 16; rawview.BufferEx.Flags = D3D11_BUFFEREX_SRV_FLAG_RAW;
    device->CreateShaderResourceView(bytes, &rawview, &raw);

    memset(&view, 0, sizeof(view));
    view.ViewDimension = D3D11_UAV_DIMENSION_BUFFER; view.Buffer.NumElements = COUNT;
    one = structured(shape1, 1, D3D11_BIND_UNORDERED_ACCESS);
    view.Buffer.Flags = kind1 == APPEND ? D3D11_BUFFER_UAV_FLAG_APPEND : kind1 == COUNTER ? D3D11_BUFFER_UAV_FLAG_COUNTER : 0;
    device->CreateUnorderedAccessView(one, &view, &views[1]);
    if (shape2)
    {
        two = structured(shape2, 501, D3D11_BIND_UNORDERED_ACCESS);
        view.Buffer.Flags = kind2 == APPEND ? D3D11_BUFFER_UAV_FLAG_APPEND : kind2 == COUNTER ? D3D11_BUFFER_UAV_FLAG_COUNTER : 0;
        device->CreateUnorderedAccessView(two, &view, &views[2]);
    }
    in = structured(shape1, 101, D3D11_BIND_SHADER_RESOURCE);
    device->CreateShaderResourceView(in, NULL, &from);

    float cells[16];
    for (int i = 0; i < 16; ++i) cells[i] = i + 0.5f;
    D3D11_SUBRESOURCE_DATA cell = {cells, 16, 0};
    D3D11_TEXTURE2D_DESC tex = {4, 4, 1, 1, DXGI_FORMAT_R32_FLOAT, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_UNORDERED_ACCESS};
    device->CreateTexture2D(&tex, &cell, &grid);
    device->CreateUnorderedAccessView(grid, NULL, &views[3]);

    ID3D11ShaderResourceView *srvs[4] = {from, picture, layers, raw};
    gpu->CSSetShader(shader, NULL, 0);
    gpu->CSSetShaderResources(0, 4, srvs);
    gpu->CSSetSamplers(0, 1, &point_sampler);
    gpu->CSSetUnorderedAccessViews(0, 4, views, start);
    gpu->Dispatch(1, 1, 1);
    if (views[1]) gpu->CopyStructureCount(counts, 0, views[1]);
    if (views[2]) gpu->CopyStructureCount(counts, 4, views[2]);
    gpu->ClearState();

    printf("%s\n", name);
    show("出", out, "u", 24);
    show("一", one, shape1, COUNT * (unsigned int)strlen(shape1));
    if (two) show("二", two, shape2, COUNT * (unsigned int)strlen(shape2));
    if (kind1 || kind2) show("数到", counts, "u", 2);

    for (auto &v : views) DROP(v);
    DROP(from); DROP(raw); DROP(out); DROP(one); DROP(two); DROP(in); DROP(counts); DROP(bytes); DROP(grid); DROP(shader);
}

// ---- 画。4×4 的画布，四个分量都是 32 位小数；samples 不是 1 时先画到多重采样的，再逐个采样点读出来。
#define TRIANGLE "struct V { float4 p : SV_Position; float2 t : T; };\n" \
    "V vs(uint i : SV_VertexID) { V o; o.t = float2(i == 1 ? 2 : 0, i == 2 ? 2 : 0); o.p = float4(o.t.x * 2 - 1, 1 - o.t.y * 2, 0.5, 1); return o; }\n"

static void draw(const char *name, const char *ps_profile, const char *text, int samples = 1, int cells = 16,
        const char *vs_profile = "vs_4_0", const char *gs_profile = NULL, D3D11_COMPARISON_FUNC compare = D3D11_COMPARISON_ALWAYS)
{
    ID3DBlob *v = compile(name, text, "vs", vs_profile), *p = compile(name, text, "ps", ps_profile), *g = NULL;
    ID3D11VertexShader *vs = NULL; ID3D11PixelShader *ps = NULL; ID3D11GeometryShader *gs = NULL;
    HRESULT hr = S_OK;
    if (gs_profile) g = compile(name, text, "gs", gs_profile);
    if (!v || !p || (gs_profile && !g)) { DROP(v); DROP(p); DROP(g); return; }
    if (FAILED(hr = device->CreateVertexShader(v->GetBufferPointer(), v->GetBufferSize(), NULL, &vs))) printf("%s：顶点建不成 %08lx\n", name, (unsigned long)hr);
    if (FAILED(hr = device->CreatePixelShader(p->GetBufferPointer(), p->GetBufferSize(), NULL, &ps))) printf("%s：像素建不成 %08lx\n", name, (unsigned long)hr);
    if (g && FAILED(hr = device->CreateGeometryShader(g->GetBufferPointer(), g->GetBufferSize(), NULL, &gs))) printf("%s：几何建不成 %08lx\n", name, (unsigned long)hr);
    DROP(v); DROP(p); DROP(g);

    ID3D11Texture2D *canvas = NULL, *depth = NULL, *copy = NULL, *plain = NULL;
    ID3D11RenderTargetView *target = NULL, *flat = NULL;
    ID3D11DepthStencilView *dsv = NULL;
    ID3D11ShaderResourceView *many = NULL;
    ID3D11DepthStencilState *state = NULL;
    ID3D11RasterizerState *raster = NULL;
    D3D11_TEXTURE2D_DESC desc = {4, 4, 1, 1, DXGI_FORMAT_R32G32B32A32_FLOAT, {(UINT)samples, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE};
    device->CreateTexture2D(&desc, NULL, &canvas);
    device->CreateRenderTargetView(canvas, NULL, &target);
    device->CreateShaderResourceView(canvas, NULL, &many);
    desc.Format = DXGI_FORMAT_D32_FLOAT; desc.BindFlags = D3D11_BIND_DEPTH_STENCIL;
    device->CreateTexture2D(&desc, NULL, &depth);
    device->CreateDepthStencilView(depth, NULL, &dsv);
    D3D11_DEPTH_STENCIL_DESC ds = {TRUE, D3D11_DEPTH_WRITE_MASK_ALL, compare};
    device->CreateDepthStencilState(&ds, &state);
    D3D11_RASTERIZER_DESC rs = {D3D11_FILL_SOLID, D3D11_CULL_NONE};
    rs.DepthClipEnable = TRUE; rs.MultisampleEnable = samples > 1;
    device->CreateRasterizerState(&rs, &raster);

    static const float back[4] = {-1, -1, -1, -1};
    gpu->ClearRenderTargetView(target, back);
    gpu->ClearDepthStencilView(dsv, D3D11_CLEAR_DEPTH, 0.5f, 0);
    D3D11_VIEWPORT port = {0, 0, 4, 4, 0, 1};
    ID3D11ShaderResourceView *srvs[4] = {NULL, picture, layers, ramp};
    ID3D11SamplerState *samplers[3] = {point_sampler, compare_sampler, trilinear};
    gpu->RSSetViewports(1, &port); gpu->RSSetState(raster);
    gpu->OMSetRenderTargets(1, &target, dsv); gpu->OMSetDepthStencilState(state, 0);
    gpu->IASetPrimitiveTopology(gs ? D3D11_PRIMITIVE_TOPOLOGY_POINTLIST : D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    gpu->VSSetShader(vs, NULL, 0); gpu->GSSetShader(gs, NULL, 0); gpu->PSSetShader(ps, NULL, 0);
    gpu->PSSetShaderResources(0, 4, srvs); gpu->PSSetSamplers(0, 3, samplers);
    gpu->Draw(gs ? 1 : 3, 0);
    gpu->ClearState();

    printf("%s\n", name);
    for (int s = 0; s < samples; ++s)
    {
        desc.Format = DXGI_FORMAT_R32G32B32A32_FLOAT; desc.SampleDesc.Count = 1; desc.BindFlags = D3D11_BIND_RENDER_TARGET;
        desc.Usage = D3D11_USAGE_DEFAULT; desc.CPUAccessFlags = 0;
        if (!plain) { device->CreateTexture2D(&desc, NULL, &plain); device->CreateRenderTargetView(plain, NULL, &flat); }
        if (samples > 1)
        {
            char read[512];
            sprintf(read, TRIANGLE "Texture2DMS<float4> m; float4 ps(V i) : SV_Target { return m.Load(int2(i.p.xy), %d); }", s);
            ID3DBlob *rv = compile("读", read, "vs", "vs_5_0"), *rp = compile("读", read, "ps", "ps_5_0");
            ID3D11VertexShader *a = NULL; ID3D11PixelShader *b = NULL;
            if (rv) device->CreateVertexShader(rv->GetBufferPointer(), rv->GetBufferSize(), NULL, &a);
            if (rp) device->CreatePixelShader(rp->GetBufferPointer(), rp->GetBufferSize(), NULL, &b);
            rs.MultisampleEnable = FALSE;
            gpu->RSSetViewports(1, &port); gpu->OMSetRenderTargets(1, &flat, NULL); gpu->RSSetState(raster);
            gpu->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            gpu->VSSetShader(a, NULL, 0); gpu->PSSetShader(b, NULL, 0); gpu->PSSetShaderResources(0, 1, &many);
            gpu->Draw(3, 0);
            gpu->ClearState();
            DROP(a); DROP(b); DROP(rv); DROP(rp);
        }
        else gpu->CopyResource(plain, canvas);

        desc.BindFlags = 0; desc.Usage = D3D11_USAGE_STAGING; desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        if (!copy) device->CreateTexture2D(&desc, NULL, &copy);
        gpu->CopyResource(copy, plain);
        D3D11_MAPPED_SUBRESOURCE map;
        if (FAILED(gpu->Map(copy, 0, D3D11_MAP_READ, 0, &map))) continue;
        printf("  %d:", s);
        for (int i = 0; i < cells; ++i)
        {
            const float *f = (const float *)((const char *)map.pData + i / 4 * map.RowPitch) + i % 4 * 4;
            printf(" (%.3f %.3f %.3f %.3f)", f[0], f[1], f[2], f[3]);
        }
        printf("\n");
        gpu->Unmap(copy, 0);
    }
    DROP(canvas); DROP(depth); DROP(copy); DROP(plain); DROP(target); DROP(flat); DROP(dsv); DROP(many);
    DROP(state); DROP(raster); DROP(vs); DROP(ps); DROP(gs);
}

static ID3D11ShaderResourceView *texture(int size, int levels, int slices)
{
    static float texels[3][4][8 * 8][4];
    D3D11_SUBRESOURCE_DATA data[12];
    for (int k = 0; k < slices; ++k) for (int m = 0; m < levels; ++m)
    {
        int w = size >> m;
        for (int i = 0; i < w * w; ++i)
        {
            float *f = texels[k][m][i];
            f[0] = (float)(i % w); f[1] = (float)(i / w); f[2] = (float)m; f[3] = (float)k;
        }
        data[k * levels + m].pSysMem = texels[k][m]; data[k * levels + m].SysMemPitch = w * 16; data[k * levels + m].SysMemSlicePitch = 0;
    }
    D3D11_TEXTURE2D_DESC desc = {(UINT)size, (UINT)size, (UINT)levels, (UINT)slices, DXGI_FORMAT_R32G32B32A32_FLOAT, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE};
    ID3D11Texture2D *made = NULL; ID3D11ShaderResourceView *view = NULL;
    device->CreateTexture2D(&desc, data, &made);
    device->CreateShaderResourceView(made, NULL, &view);
    DROP(made);
    return view;
}

// 只有一个分量的，比较取样用：第几列就是几。
static ID3D11ShaderResourceView *single()
{
    float texels[64];
    for (int i = 0; i < 64; ++i) texels[i] = (float)(i % 8);
    D3D11_SUBRESOURCE_DATA data = {texels, 32, 0};
    D3D11_TEXTURE2D_DESC desc = {8, 8, 1, 1, DXGI_FORMAT_R32_FLOAT, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE};
    ID3D11Texture2D *made = NULL; ID3D11ShaderResourceView *view = NULL;
    device->CreateTexture2D(&desc, &data, &made);
    device->CreateShaderResourceView(made, NULL, &view);
    DROP(made);
    return view;
}

#define HEAD "RWByteAddressBuffer o : register(u0);\n"

static void writes()
{
    compute("写标量、按元素", "cs_5_0", HEAD "RWStructuredBuffer<uint> u : register(u1); [numthreads(4,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ u[k.x] = k.x * 2 + 100; u[k.x + 4] += k.x; }", "u", PLAIN, 0);
    compute("写向量里隔开的几格", "cs_5_0", HEAD "RWStructuredBuffer<float4> u : register(u1); [numthreads(4,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ u[k.x].xw = float2(k.x, -1); u[k.x + 4].wy = float2(70, 80); }", "ffff", PLAIN, 0);
    compute("写结构里的一项", "cs_5_0", HEAD "struct P { float3 at; float age; uint id; }; RWStructuredBuffer<P> u : register(u1); [numthreads(4,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ u[k.x].at = k + 0.5; u[k.x + 4].at.y = -3; u[k.x + 4].id = u[k.x].id + 1000; u[k.x].age *= 2; }", "ffffu", PLAIN, 0);
    compute("整个结构搬过去", "cs_5_0", HEAD "struct P { float2 a[2]; uint b; float c; }; RWStructuredBuffer<P> u : register(u1); StructuredBuffer<P> s : register(t0);"
        "[numthreads(4,1,1)] void main(uint3 k : SV_DispatchThreadID) { P p = s[k.x]; p.c = -p.c; u[k.x] = p; u[k.x + 4] = s[7 - k.x]; }", "ffffuf", PLAIN, 0);
    compute("结构里的数组，下标现算", "cs_5_0", HEAD "struct P { float a[3]; int2 b[2]; }; RWStructuredBuffer<P> u : register(u1); StructuredBuffer<P> s : register(t0);"
        "[numthreads(4,1,1)] void main(uint3 k : SV_DispatchThreadID) { u[k.x].b[k.x & 1].y = 9; u[k.x + 4].a[k.x % 3] = -1; u[k.x + 4].b[1] = s[k.x].b[k.x >> 1]; o.Store(k.x * 4, s[k.x].b[k.x & 1].x); }", "fffuuuu", PLAIN, 0);
    compute("矩阵按列放", "cs_5_0", HEAD "RWStructuredBuffer<float3x2> u : register(u1); [numthreads(2,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ float3x2 m = {1, 2, 3, 4, 5, 6}; u[k.x] = m * (k.x + 1); u[k.x + 2][1] = float2(-7, -8); u[k.x + 4]._m20_m01 = float2(-1, -2); u[k.x + 6][k.x][1] = -5; }", "ffffff", PLAIN, 0);
    compute("矩阵按行放", "cs_5_0", HEAD "struct M { row_major float3x2 m; }; RWStructuredBuffer<M> u : register(u1); [numthreads(2,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ float3x2 m = {1, 2, 3, 4, 5, 6}; u[k.x].m = m * (k.x + 1); u[k.x + 2].m[1] = float2(-7, -8); u[k.x + 4].m._m20_m01 = float2(-1, -2); u[k.x + 6].m[k.x][1] = -5; }", "ffffff", PLAIN, 0);
    compute("读一列、读一行", "cs_5_0", HEAD "struct M { float4x4 m; float2 t; }; RWStructuredBuffer<float4> u : register(u1); StructuredBuffer<float4x4> s : register(t0);"
        "[numthreads(2,1,1)] void main(uint3 k : SV_DispatchThreadID) { u[k.x] = float4(k.x, 1, 2, 3); u[k.x + 2].yz = u[k.x + 4].wx; }", "ffff", PLAIN, 0);
    compute("布尔和一半", "cs_5_0", HEAD "struct P { bool b; half h; min16float m; uint n; }; RWStructuredBuffer<P> u : register(u1); [numthreads(2,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ u[k.x].b = k.x != 0; u[k.x].h = 1.5; u[k.x].n = u[k.x + 1].b ? 5 : 6; u[k.x + 4].b = true; }", "uffu", PLAIN, 0);
}

static void shared()
{
    compute("组共享的数组", "cs_5_0", HEAD "RWStructuredBuffer<uint> u : register(u1); groupshared uint g[16]; groupshared float4 v[4]; [numthreads(8,1,1)] void main(uint k : SV_GroupIndex)"
        "{ g[k] = k * k; if (k < 4) { v[k] = k + 0.25; } GroupMemoryBarrierWithGroupSync(); u[k] = g[7 - k] + g[k ^ 1]; o.Store(k * 4, asuint(v[k & 3].z * 4)); }", "u", PLAIN, 0);
    compute("组共享的结构", "cs_5_0", HEAD "struct P { float2 a; uint b[2]; }; RWStructuredBuffer<P> u : register(u1); groupshared P g[8]; [numthreads(8,1,1)] void main(uint k : SV_GroupIndex)"
        "{ P p; p.a = k; p.b[0] = k + 1; p.b[1] = k + 2; g[k] = p; GroupMemoryBarrierWithGroupSync(); g[k].a.y = -1; GroupMemoryBarrierWithGroupSync(); P q = g[7 - k]; q.b[1] += g[k].b[k & 1]; u[k] = q; }", "ffuu", PLAIN, 0);
    compute("组共享的矩阵和单个的", "cs_5_0", HEAD "RWStructuredBuffer<float4> u : register(u1); groupshared float4x3 g[2]; groupshared struct { float2 a; int b[3]; } q; groupshared float3 w; [numthreads(8,1,1)] void main(uint k : SV_GroupIndex)"
        "{ if (k < 2) { float4x3 m = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12}; g[k] = m * (k + 1); } if (k == 2) { q.a = float2(0.5, 1.5); q.b[k] = 30; } if (k == 3) { q.b[1] = 20; w = float3(100, 200, 300); }"
        "GroupMemoryBarrierWithGroupSync(); u[k] = float4(g[k & 1][k >> 1], q.a.y + q.b[2] + q.b[1] + w[k % 3]); }", "ffff", PLAIN, 0);
    compute("组共享的原子加减", "cs_5_0", HEAD "struct P { uint a; int b; }; RWStructuredBuffer<uint> u : register(u1); groupshared P g[2]; groupshared uint h; [numthreads(8,1,1)] void main(uint k : SV_GroupIndex)"
        "{ if (!k) { h = 0; } if (k < 2) { g[k].a = 0; g[k].b = -3; } GroupMemoryBarrierWithGroupSync(); uint was; InterlockedAdd(g[k & 1].a, k + 1, was); InterlockedMax(g[k & 1].b, (int)k - 4); InterlockedOr(h, 1u << k); GroupMemoryBarrierWithGroupSync();"
        "u[k] = k < 2 ? g[k].a : k < 4 ? (uint)g[k & 1].b : h; }", "u", PLAIN, 0);
}

static void counters()
{
    compute("追加", "cs_5_0", HEAD "struct P { float2 a; uint b; }; AppendStructuredBuffer<P> u : register(u1); [numthreads(4,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ if (k.x == 2) { P p; p.a = float2(0.5, 1.5); p.b = 77; u.Append(p); } uint n, s; u.GetDimensions(n, s); o.Store(0, n); o.Store(4, s); }", "ffu", APPEND, 3);
    compute("取出来再追加", "cs_5_0", HEAD "ConsumeStructuredBuffer<uint2> u : register(u1); AppendStructuredBuffer<float> a : register(u2); [numthreads(1,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ uint2 x = u.Consume(); uint2 y = u.Consume(); o.Store4(0, uint4(x, y)); a.Append(x.x); a.Append(y.y); }", "uu", APPEND, 5, "f", APPEND, 1);
    compute("计数器", "cs_5_0", HEAD "RWStructuredBuffer<uint> u : register(u1); RWStructuredBuffer<uint> d : register(u2); [numthreads(4,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ uint n = u.IncrementCounter(); u[n] = 900; uint m = d.DecrementCounter(); d[m] = 800; }", "u", COUNTER, 2, "u", COUNTER, 6);
}

static void bytes()
{
    compute("按字节读写", "cs_5_0", HEAD "RWStructuredBuffer<uint> u : register(u1); ByteAddressBuffer r : register(t3); [numthreads(1,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ o.Store(0, r.Load(12)); o.Store2(4, r.Load2(8)); o.Store3(12, r.Load3(20)); o.Store4(24, r.Load4(32)); o.Store(40, o.Load(4) + 1); o.Store3(44, o.Load3(12)); uint n; r.GetDimensions(n); o.Store(60, n); o.GetDimensions(n); o.Store(64, n); }", "u", PLAIN, 0);
    compute("按字节原子加减", "cs_5_0", HEAD "RWStructuredBuffer<uint> u : register(u1); [numthreads(1,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ uint w; o.InterlockedAdd(0, 5); o.InterlockedAdd(0, 6, w); u[0] = w; o.InterlockedExchange(4, 9, w); o.InterlockedOr(4, 6, w); u[1] = w; o.InterlockedCompareStore(8, 0, 44); o.InterlockedCompareExchange(8, 44, 45, w); u[2] = w;"
        "int s; o.InterlockedMin(12, -5, s); o.InterlockedMax(12, -2, s); u[3] = s; o.InterlockedMax(16, 0xfffffff0u, w); o.InterlockedXor(20, 0xff, w); o.InterlockedAnd(20, 0xf0); }", "u", PLAIN, 0);
    compute("结构化原子加减", "cs_5_0", HEAD "struct P { uint a; int b[2]; }; RWStructuredBuffer<P> u : register(u1); [numthreads(4,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ uint w; int s; InterlockedAdd(u[0].a, k.x + 1); InterlockedMin(u[1].b[1], -(int)k.x); InterlockedExchange(u[k.x + 2].b[k.x & 1], 60 + k.x, s); o.Store(k.x * 4, s); InterlockedCompareExchange(u[k.x + 2].a, 7, 1, w); o.Store(16 + k.x * 4, w); }", "uuu", PLAIN, 0);
    compute("各样东西多大", "cs_5_0", HEAD "struct P { float3 a; }; RWStructuredBuffer<P> u : register(u1); StructuredBuffer<P> s : register(t0); Texture2D<float4> p : register(t1); Texture2DArray<float4> l : register(t2); RWTexture2D<float> g : register(u3);"
        "[numthreads(1,1,1)] void main(uint3 k : SV_DispatchThreadID) { uint a, b, c, d; u.GetDimensions(a, b); o.Store2(0, uint2(a, b)); s.GetDimensions(a, b); o.Store2(8, uint2(a, b)); p.GetDimensions(a, b); o.Store2(16, uint2(a, b)); p.GetDimensions(1, a, b, c); o.Store3(24, uint3(a, b, c));"
        "l.GetDimensions(a, b, c); o.Store3(36, uint3(a, b, c)); l.GetDimensions(1, a, b, c, d); o.Store4(48, uint4(a, b, c, d)); float x, y; g.GetDimensions(x, y); o.Store2(64, asuint(float2(x, y) * 1)); o.Store(72, asuint(s.Load(2).a.y)); }", "fff", PLAIN, 0);
    compute("能写的贴图读、逐级取图", "cs_5_0", HEAD "RWStructuredBuffer<float4> u : register(u1); Texture2D<float4> p : register(t1); Texture2DArray<float4> l : register(t2); RWTexture2D<float> g : register(u3); [numthreads(4,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ u[k.x] = p.mips[k.x][uint2(k.x > 2 ? 0 : 1, 0)]; u[k.x + 4] = l.mips[k.x & 1][uint3(1, k.x & 1, k.x >> 1)]; o.Store(k.x * 4, g.Load(int2(k.x, 1)) * 2); o.Store(k.x * 4 + 16, g[int2(k.x, 2)] * 2); }", "ffff", PLAIN, 0);
    compute("位的事", "cs_5_0", HEAD "RWStructuredBuffer<uint2> u : register(u1); [numthreads(4,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ uint x = 0x00f12300u >> k.x; u[k.x] = uint2(reversebits(x), countbits(x)); u[k.x + 4] = uint2(firstbithigh(x), firstbitlow(x)); int y = -(int)x; o.Store2(k.x * 8, uint2(firstbithigh(y), reversebits(k.x))); }", "uu", PLAIN, 0);
    compute("globallycoherent", "cs_5_0", HEAD "globallycoherent RWStructuredBuffer<uint> u : register(u1); [numthreads(4,1,1)] void main(uint3 k : SV_DispatchThreadID)"
        "{ if (!k.x) u[0] = 5; AllMemoryBarrierWithGroupSync(); o.Store(k.x * 4, u[0]); }", "u", PLAIN, 0);
}

static void drawing()
{
    draw("该取第几级", "ps_4_1", TRIANGLE "Texture2D<float4> p : register(t1); SamplerState s : register(s2); float4 ps(V i) : SV_Target"
        "{ return float4(p.CalculateLevelOfDetail(s, i.t), p.CalculateLevelOfDetailUnclamped(s, i.t * 0.25), p.CalculateLevelOfDetail(s, i.t * 0.25), p.CalculateLevelOfDetailUnclamped(s, i.t * 2)); }", 1, 2);
    draw("带层的该取第几级", "ps_5_0", TRIANGLE "Texture2DArray<float4> l : register(t2); SamplerState s : register(s2); float4 ps(V i) : SV_Target"
        "{ return float4(l.CalculateLevelOfDetail(s, i.t * 1.5), l.CalculateLevelOfDetailUnclamped(s, i.t * 8), 0, 0); }", 1, 2);
    draw("像素里逐级取图", "ps_4_0", TRIANGLE "Texture2D<float4> p : register(t1); float4 ps(V i) : SV_Target { uint2 c = i.p.xy; return p.mips[1][c] + p.mips[c.x & 1][c >> 1].zzzz * 100; }", 1, 8);
    draw("比较取样带偏移", "ps_4_0", TRIANGLE "Texture2D<float> p : register(t3); SamplerComparisonState s : register(s1); float4 ps(V i) : SV_Target"
        "{ return float4(p.SampleCmp(s, i.t, 3.5), p.SampleCmp(s, i.t, 3.5, int2(2, 0)), p.SampleCmpLevelZero(s, i.t, 3.5, int2(-2, 0)), 1); }", 1, 4);
    draw("采样点在哪", "ps_4_1", TRIANGLE "Texture2DMS<float4> m : register(t0); float4 ps(V i, uint n : SV_SampleIndex) : SV_Target"
        "{ return float4(GetRenderTargetSamplePosition(n), GetRenderTargetSampleCount(), n); }", 4, 1);
    draw("在采样点上插值", "ps_5_0", TRIANGLE "float4 ps(V i) : SV_Target { return float4(EvaluateAttributeAtSample(i.t, 1).x, EvaluateAttributeAtSample(i.t, 2).yx, EvaluateAttributeCentroid(i.t).x); }", 4, 2);
    draw("sample 修饰", "ps_4_1", "struct V { float4 p : SV_Position; sample float2 t : T; }; V vs(uint i : SV_VertexID) { V o; o.t = float2(i == 1 ? 2 : 0, i == 2 ? 2 : 0); o.p = float4(o.t.x * 2 - 1, 1 - o.t.y * 2, 0.5, 1); return o; }"
        "float4 ps(V i) : SV_Target { return i.t.xyxy; }", 4, 2, "vs_4_1");
    draw("裁剪距离", "ps_4_0", "struct V { float4 p : SV_Position; float2 t : T; float c : SV_ClipDistance0; float d : SV_ClipDistance1; };"
        "V vs(uint i : SV_VertexID) { V o; o.t = float2(i == 1 ? 2 : 0, i == 2 ? 2 : 0); o.p = float4(o.t.x * 2 - 1, 1 - o.t.y * 2, 0.5, 1); o.c = o.t.x - 0.25; o.d = 0.75 - o.t.y; return o; }"
        "float4 ps(V i) : SV_Target { return float4(i.t, i.c, i.d); }", 1, 16);
    draw("裁剪距离写成数组和向量", "ps_4_0", "struct V { float4 p : SV_Position; float2 t : T; float c[2] : SV_ClipDistance; };"
        "V vs(uint i : SV_VertexID) { V o; o.t = float2(i == 1 ? 2 : 0, i == 2 ? 2 : 0); o.p = float4(o.t.x * 2 - 1, 1 - o.t.y * 2, 0.5, 1); o.c[0] = o.t.x - 0.25; o.c[1] = 0.5 - o.t.y; return o; }"
        "float4 ps(V i) : SV_Target { return float4(i.t, i.c[0], i.c[1]); }", 1, 16);
    draw("整个剔掉的距离", "ps_4_0", "struct V { float4 p : SV_Position; float3 c : SV_CullDistance; }; V vs(uint i : SV_VertexID) { V o; float2 t = float2(i == 1 ? 2 : 0, i == 2 ? 2 : 0); o.p = float4(t.x * 2 - 1, 1 - t.y * 2, 0.5, 1); o.c = float3(1, i ? 1 : -1, -1); return o; }"
        "float4 ps(V i) : SV_Target { return 1; }", 1, 2);
    draw("没全在外面就不剔", "ps_4_0", "struct V { float4 p : SV_Position; float3 c : SV_CullDistance; }; V vs(uint i : SV_VertexID) { V o; float2 t = float2(i == 1 ? 2 : 0, i == 2 ? 2 : 0); o.p = float4(t.x * 2 - 1, 1 - t.y * 2, 0.5, 1); o.c = float3(1, i ? 1 : -1, i == 1 ? 1 : -1); return o; }"
        "float4 ps(V i) : SV_Target { return i.c.x; }", 1, 2);
#define DEEP(way) "struct V { noperspective centroid float4 p : SV_Position; float2 t : T; }; V vs(uint i : SV_VertexID) { V o; o.t = float2(i == 1 ? 2 : 0, i == 2 ? 2 : 0); o.p = float4(o.t.x * 2 - 1, 1 - o.t.y * 2, 0.25, 1); return o; }" \
        "float4 ps(V i, out float d : " way ") : SV_Target { d = i.t.x; return float4(i.t, i.p.z, 1); }"
    draw("深度只会更大", "ps_5_0", DEEP("SV_DepthGreaterEqual"), 1, 4, "vs_5_0", NULL, D3D11_COMPARISON_LESS);
    draw("深度只会更小", "ps_5_0", DEEP("SV_DepthLessEqual"), 1, 4, "vs_5_0", NULL, D3D11_COMPARISON_LESS);
    draw("几何实例", "ps_5_0", "struct V { float4 p : SV_Position; float4 c : C; }; float4 vs(uint i : SV_VertexID) : P { return 0; }"
        "[instance(3)] [maxvertexcount(3)] void gs(point float4 a[1] : P, uint n : SV_GSInstanceID, inout TriangleStream<V> s) { for (int i = 0; i < 3; ++i) { V o; o.p = float4(-1 + n * 0.5 + (i == 1 ? 0.5 : 0), i == 2 ? -3 : 1, 0.5, 1); o.c = float4(n, 0, 0, 1); s.Append(o); } }"
        "float4 ps(V i) : SV_Target { return i.c; }", 1, 4, "vs_5_0", "gs_5_0");
}

int main(int n, char **v)
{
    D3D_FEATURE_LEVEL level = D3D_FEATURE_LEVEL_11_0;
    const char *what = n > 1 ? v[1] : "";
    setvbuf(stdout, NULL, _IONBF, 0);
    if (FAILED(D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, &level, 1, D3D11_SDK_VERSION, &device, NULL, &gpu))
            && FAILED(D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_WARP, NULL, 0, &level, 1, D3D11_SDK_VERSION, &device, NULL, &gpu)))
        return printf("没有显卡\n"), 1;
    picture = texture(8, 4, 1);
    layers = texture(4, 2, 3);
    ramp = single();
    D3D11_SAMPLER_DESC desc = {D3D11_FILTER_MIN_MAG_MIP_POINT, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE_ADDRESS_CLAMP, 0, 1, D3D11_COMPARISON_NEVER, {0}, 0, D3D11_FLOAT32_MAX};
    device->CreateSamplerState(&desc, &point_sampler);
    desc.Filter = D3D11_FILTER_MIN_MAG_MIP_LINEAR;
    device->CreateSamplerState(&desc, &trilinear);
    desc.Filter = D3D11_FILTER_COMPARISON_MIN_MAG_MIP_POINT; desc.ComparisonFunc = D3D11_COMPARISON_LESS;
    device->CreateSamplerState(&desc, &compare_sampler);

    if (!*what || strchr(what, 'w')) writes();
    if (!*what || strchr(what, 's')) shared();
    if (!*what || strchr(what, 'c')) counters();
    if (!*what || strchr(what, 'b')) bytes();
    if (!*what || strchr(what, 'd')) drawing();
    DROP(picture); DROP(layers); DROP(ramp); DROP(point_sampler); DROP(compare_sampler); DROP(trilinear); DROP(gpu); DROP(device);
    printf("完\n");
    return 0;
}
