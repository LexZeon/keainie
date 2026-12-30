/* SPDX-License-Identifier: MIT
 * 顶点着色器出来的流输出，写到哪里开画前就算得出来的那几种（D3D11.3 §8.9、§14、§20.4.9～10）：
 * 起点、续写、两个槽带空洞、装不下、凑不齐的尾巴、几个实例、查询，和同一个目标上写了就画、画了又改写。
 * 用 -ld3d11 -ld3dcompiler 链接。只编自己的 HLSL，不开窗口。先硬件，没有就用 WARP。 */
#define COBJMACROS
#include <stdio.h>
#include <string.h>
#include <d3d11.h>
#include <d3dcompiler.h>

static ID3D11Device *dev;
static ID3D11DeviceContext *ctx;
static const char source[] =
    "struct V {uint4 a:DATA; uint2 b:MORE;};"
    "V vs(uint id:SV_VertexID,uint in_:SV_InstanceID){V v; v.a=uint4(id,100*in_+id,0x55,7*id);v.b=uint2(~id,in_);return v;}"
    "V copy(uint x:INPUT,uint id:SV_VertexID){V v;v.a=uint4(x,x+1,id,3);v.b=uint2(x,x);return v;}"
    "cbuffer C:register(b0){float4 place; float4 color;};"
    "struct P {float4 p:SV_Position; float4 c:COLOR;};"
    /* 一列一个像素宽的长条，由流输出摆位置 */
    "P skin(uint id:SV_VertexID){P o; o.p=float4(place.x+(id%2)*place.y, id>=2&&id<5?-1:1, 0.5,1); o.c=color; return o;}"
    "P plain(float4 p:POS,float4 c:COL){P o;o.p=p;o.c=c;return o;}"
    "float4 paint(P i):SV_Target{return i.c;}";
#define PTR(b) ID3D10Blob_GetBufferPointer(b)
#define LEN(b) ID3D10Blob_GetBufferSize(b)
static ID3DBlob *compile(const char *entry, const char *profile) {
    ID3DBlob *b = NULL, *err = NULL;
    HRESULT h = D3DCompile(source, sizeof(source) - 1, NULL, NULL, NULL, entry, profile, 0, 0, &b, &err);
    if (FAILED(h)) printf("%s 编译 %08lx %s\n", entry, h, err ? (char *)PTR(err) : "");
    if (err) ID3D10Blob_Release(err);
    return b;
}
static ID3D11Buffer *buffer(UINT n, UINT bind, const void *init, int readback) {
    static unsigned char fill[4096];
    D3D11_BUFFER_DESC d = {0};
    D3D11_SUBRESOURCE_DATA data = {init ? init : fill, 0, 0};
    ID3D11Buffer *b = NULL;
    memset(fill, 0xcd, sizeof(fill));
    d.ByteWidth = n;
    d.BindFlags = bind;
    if (readback) d.Usage = D3D11_USAGE_STAGING, d.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    if (FAILED(ID3D11Device_CreateBuffer(dev, &d, readback ? NULL : &data, &b))) printf("建不出 %u 字节的缓冲\n", n);
    return b;
}
static void dump(const char *name, UINT slot, ID3D11Buffer *b, UINT n) {
    ID3D11Buffer *tmp = buffer(n, 0, NULL, 1);
    D3D11_MAPPED_SUBRESOURCE m;
    ID3D11DeviceContext_CopyResource(ctx, (ID3D11Resource *)tmp, (ID3D11Resource *)b);
    if (SUCCEEDED(ID3D11DeviceContext_Map(ctx, (ID3D11Resource *)tmp, 0, D3D11_MAP_READ, 0, &m))) {
        for (UINT i = 0; i < n; i += 32) {
            printf("%s 槽%u %3u ", name, slot, i);
            for (UINT j = i; j < n && j < i + 32; j++) printf("%s%02x", j % 4 ? "" : " ", ((unsigned char *)m.pData)[j]);
            printf("\n");
        }
        ID3D11DeviceContext_Unmap(ctx, (ID3D11Resource *)tmp, 0);
    }
    ID3D11Buffer_Release(tmp);
}
static ID3D11Query *query(D3D11_QUERY kind) {
    D3D11_QUERY_DESC d = {kind, 0};
    ID3D11Query *q = NULL;
    ID3D11Device_CreateQuery(dev, &d, &q);
    return q;
}
static ID3D11VertexShader *vs, *copyVS, *skinVS, *passVS;
static ID3D11PixelShader *paintPS;
static ID3D11GeometryShader *so, *soCopy, *soSkin;
static ID3D11InputLayout *input, *quads;

/* 目标：槽 0 每个顶点 28 字节（一个空洞、a.xy、a.w），槽 1 每个顶点 12 字节（b、步长多 4） */
static void run(const char *name, UINT n0, UINT n1, UINT at0, UINT at1, D3D11_PRIMITIVE_TOPOLOGY topology,
                UINT count, UINT instances, UINT start, int again) {
    ID3D11Buffer *b[2] = {n0 ? buffer(n0, D3D11_BIND_STREAM_OUTPUT | D3D11_BIND_VERTEX_BUFFER, NULL, 0) : NULL,
                          n1 ? buffer(n1, D3D11_BIND_STREAM_OUTPUT | D3D11_BIND_VERTEX_BUFFER, NULL, 0) : NULL};
    UINT at[2] = {at0, at1}, keep[2] = {~0u, ~0u};
    ID3D11Buffer *none[2] = {0};
    ID3D11Query *stat = query(D3D11_QUERY_SO_STATISTICS), *over = query(D3D11_QUERY_SO_OVERFLOW_PREDICATE);
    D3D11_QUERY_DATA_SO_STATISTICS s = {0};
    BOOL o = 7;
    ID3D11DeviceContext_VSSetShader(ctx, vs, NULL, 0);
    ID3D11DeviceContext_GSSetShader(ctx, so, NULL, 0);
    ID3D11DeviceContext_IASetInputLayout(ctx, NULL);
    ID3D11DeviceContext_IASetPrimitiveTopology(ctx, topology);
    ID3D11DeviceContext_SOSetTargets(ctx, 2, b, at);
    ID3D11DeviceContext_Begin(ctx, (ID3D11Asynchronous *)stat);
    ID3D11DeviceContext_Begin(ctx, (ID3D11Asynchronous *)over);
    for (int i = 0; i <= again; i++) {
        if (i) {
            ID3D11DeviceContext_SOSetTargets(ctx, 2, none, at);
            ID3D11DeviceContext_SOSetTargets(ctx, 2, b, keep);
        }
        if (instances == 1) ID3D11DeviceContext_Draw(ctx, count, start + i);
        else ID3D11DeviceContext_DrawInstanced(ctx, count, instances, start + i, 5);
    }
    ID3D11DeviceContext_End(ctx, (ID3D11Asynchronous *)stat);
    ID3D11DeviceContext_End(ctx, (ID3D11Asynchronous *)over);
    ID3D11DeviceContext_SOSetTargets(ctx, 2, none, at);
    while (ID3D11DeviceContext_GetData(ctx, (ID3D11Asynchronous *)stat, &s, sizeof(s), 0) == S_FALSE) Sleep(0);
    while (ID3D11DeviceContext_GetData(ctx, (ID3D11Asynchronous *)over, &o, sizeof(o), 0) == S_FALSE) Sleep(0);
    printf("%s 写入 %llu 需要 %llu 溢出 %d\n", name, s.NumPrimitivesWritten, s.PrimitivesStorageNeeded, o);
    if (b[0]) dump(name, 0, b[0], n0);
    if (b[1]) dump(name, 1, b[1], n1);
    for (int i = 0; i < 2; i++) if (b[i]) ID3D11Buffer_Release(b[i]);
    ID3D11Query_Release(stat);
    ID3D11Query_Release(over);
}

/* 从顶点缓冲读，起点不是 0；写完拿 DrawAuto 再写一遍 */
static void chained(void) {
    UINT in[8] = {11, 22, 33, 44, 55, 66, 77, 88}, stride = 4, zero = 0, step = 28;
    ID3D11Buffer *src = buffer(sizeof(in), D3D11_BIND_VERTEX_BUFFER, in, 0), *none = NULL;
    ID3D11Buffer *mid = buffer(140, D3D11_BIND_STREAM_OUTPUT | D3D11_BIND_VERTEX_BUFFER, NULL, 0);
    ID3D11Buffer *last = buffer(140, D3D11_BIND_STREAM_OUTPUT | D3D11_BIND_VERTEX_BUFFER, NULL, 0);
    ID3D11Buffer *two[2] = {mid, NULL};
    UINT at[2] = {0, 0};
    ID3D11DeviceContext_IASetPrimitiveTopology(ctx, D3D11_PRIMITIVE_TOPOLOGY_POINTLIST);
    ID3D11DeviceContext_IASetInputLayout(ctx, input);
    ID3D11DeviceContext_VSSetShader(ctx, copyVS, NULL, 0);
    ID3D11DeviceContext_GSSetShader(ctx, soCopy, NULL, 0);
    ID3D11DeviceContext_IASetVertexBuffers(ctx, 0, 1, &src, &stride, &zero);
    ID3D11DeviceContext_SOSetTargets(ctx, 2, two, at);
    ID3D11DeviceContext_Draw(ctx, 3, 2);
    dump("接着写 头一遍", 0, mid, 140);
    ID3D11DeviceContext_SOSetTargets(ctx, 1, &none, at);
    two[0] = last;
    ID3D11DeviceContext_SOSetTargets(ctx, 2, two, at);
    ID3D11DeviceContext_IASetVertexBuffers(ctx, 0, 1, &mid, &step, &(UINT){4});
    ID3D11DeviceContext_DrawAuto(ctx);
    ID3D11DeviceContext_SOSetTargets(ctx, 1, &none, at);
    dump("接着写 自动画", 0, last, 140);
    ID3D11DeviceContext_IASetVertexBuffers(ctx, 0, 1, &none, &step, &zero);
    ID3D11Buffer_Release(src);
    ID3D11Buffer_Release(mid);
    ID3D11Buffer_Release(last);
}

/* 骨骼动画的样子：一趟里写了就画，画了又往同一块改写，来回很多次。每列的颜色是哪一回画的 */
#define COLUMNS 40
static void frames(const char *name, int buffers, int own_target) {
    D3D11_TEXTURE2D_DESC d = {COLUMNS, 4, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT,
                              D3D11_BIND_RENDER_TARGET, 0, 0};
    ID3D11Texture2D *image = NULL, *back = NULL;
    ID3D11RenderTargetView *view = NULL, *no_view = NULL;
    ID3D11Buffer *b[2], *constants = buffer(32, D3D11_BIND_CONSTANT_BUFFER, NULL, 0), *none = NULL;
    D3D11_VIEWPORT port = {0, 0, COLUMNS, 4, 0, 1};
    D3D11_MAPPED_SUBRESOURCE m;
    float black[4] = {0};
    UINT stride = 32, zero = 0;
    for (int i = 0; i < 2; i++) b[i] = buffer(6 * 32, D3D11_BIND_STREAM_OUTPUT | D3D11_BIND_VERTEX_BUFFER, NULL, 0);
    ID3D11Device_CreateTexture2D(dev, &d, NULL, &image);
    ID3D11Device_CreateRenderTargetView(dev, (ID3D11Resource *)image, NULL, &view);
    d.Usage = D3D11_USAGE_STAGING, d.BindFlags = 0, d.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    ID3D11Device_CreateTexture2D(dev, &d, NULL, &back);
    ID3D11DeviceContext_ClearRenderTargetView(ctx, view, black);
    ID3D11DeviceContext_RSSetViewports(ctx, 1, &port);
    ID3D11DeviceContext_VSSetConstantBuffers(ctx, 0, 1, &constants);
    for (int i = 0; i < COLUMNS; i++) {
        float c[8] = {-1 + 2.0f * i / COLUMNS, 2.0f / COLUMNS, 0, 0, (i + 1) / 255.0f, (255 - i) / 255.0f, (i * 5) / 255.0f, 1};
        ID3D11Buffer *now = b[i % buffers];
        ID3D11DeviceContext_UpdateSubresource(ctx, (ID3D11Resource *)constants, 0, NULL, c, 0, 0);
        ID3D11DeviceContext_OMSetRenderTargets(ctx, 1, own_target ? &no_view : &view, NULL);
        ID3D11DeviceContext_IASetInputLayout(ctx, NULL);
        ID3D11DeviceContext_IASetVertexBuffers(ctx, 0, 1, &none, &stride, &zero);
        ID3D11DeviceContext_IASetPrimitiveTopology(ctx, D3D11_PRIMITIVE_TOPOLOGY_POINTLIST);
        ID3D11DeviceContext_VSSetShader(ctx, skinVS, NULL, 0);
        ID3D11DeviceContext_GSSetShader(ctx, soSkin, NULL, 0);
        ID3D11DeviceContext_PSSetShader(ctx, NULL, NULL, 0);
        ID3D11DeviceContext_SOSetTargets(ctx, 1, &now, &zero);
        ID3D11DeviceContext_Draw(ctx, 6, 0);
        ID3D11DeviceContext_SOSetTargets(ctx, 1, &none, &zero);
        ID3D11DeviceContext_OMSetRenderTargets(ctx, 1, &view, NULL);
        ID3D11DeviceContext_GSSetShader(ctx, NULL, NULL, 0);
        ID3D11DeviceContext_VSSetShader(ctx, passVS, NULL, 0);
        ID3D11DeviceContext_PSSetShader(ctx, paintPS, NULL, 0);
        ID3D11DeviceContext_IASetInputLayout(ctx, quads);
        ID3D11DeviceContext_IASetVertexBuffers(ctx, 0, 1, &now, &stride, &zero);
        ID3D11DeviceContext_IASetPrimitiveTopology(ctx, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        ID3D11DeviceContext_Draw(ctx, 4, 0);
    }
    ID3D11DeviceContext_CopyResource(ctx, (ID3D11Resource *)back, (ID3D11Resource *)image);
    if (SUCCEEDED(ID3D11DeviceContext_Map(ctx, (ID3D11Resource *)back, 0, D3D11_MAP_READ, 0, &m))) {
        for (int i = 0; i < COLUMNS; i += 8) {
            printf("%s 第 %2d 列起", name, i);
            for (int j = i; j < i + 8; j++) printf(" %08x", ((UINT *)((char *)m.pData + 1 * m.RowPitch))[j]);
            printf("\n");
        }
        ID3D11DeviceContext_Unmap(ctx, (ID3D11Resource *)back, 0);
    }
    for (int i = 0; i < 2; i++) ID3D11Buffer_Release(b[i]);
    ID3D11Buffer_Release(constants);
    ID3D11RenderTargetView_Release(view);
    ID3D11Texture2D_Release(image);
    ID3D11Texture2D_Release(back);
}
int main(void) {
    D3D_FEATURE_LEVEL want = D3D_FEATURE_LEVEL_11_0, got;
    D3D11_SO_DECLARATION_ENTRY both[] = {{0, NULL, 0, 0, 1, 0}, {0, "DATA", 0, 0, 2, 0}, {0, NULL, 0, 0, 3, 0},
                                         {0, "DATA", 0, 3, 1, 0}, {0, "MORE", 0, 0, 2, 1}};
    D3D11_SO_DECLARATION_ENTRY quad[] = {{0, "SV_Position", 0, 0, 4, 0}, {0, "COLOR", 0, 0, 4, 0}};
    UINT strides[2] = {28, 12}, one = 32;
    D3D11_INPUT_ELEMENT_DESC in = {"INPUT", 0, DXGI_FORMAT_R32_UINT, 0, 0, D3D11_INPUT_PER_VERTEX_DATA, 0};
    D3D11_INPUT_ELEMENT_DESC on[] = {{"POS", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 0, D3D11_INPUT_PER_VERTEX_DATA, 0},
                                     {"COL", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 16, D3D11_INPUT_PER_VERTEX_DATA, 0}};
    HRESULT h = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, &want, 1, D3D11_SDK_VERSION, &dev, &got, &ctx);
    if (FAILED(h)) h = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_WARP, NULL, 0, &want, 1, D3D11_SDK_VERSION, &dev, &got, &ctx);
    if (FAILED(h)) return printf("建不出设备 %08lx\n", h), 1;
    ID3DBlob *a = compile("vs", "vs_5_0"), *c = compile("copy", "vs_5_0"), *s = compile("skin", "vs_5_0"), *p = compile("plain", "vs_5_0"),
             *f = compile("paint", "ps_5_0");
    if (!a || !c || !s || !p || !f) return 1;
    ID3D11Device_CreateVertexShader(dev, PTR(a), LEN(a), NULL, &vs);
    ID3D11Device_CreateVertexShader(dev, PTR(c), LEN(c), NULL, &copyVS);
    ID3D11Device_CreateVertexShader(dev, PTR(s), LEN(s), NULL, &skinVS);
    ID3D11Device_CreateVertexShader(dev, PTR(p), LEN(p), NULL, &passVS);
    ID3D11Device_CreatePixelShader(dev, PTR(f), LEN(f), NULL, &paintPS);
    printf("建流输出 %08lx %08lx %08lx\n",
           ID3D11Device_CreateGeometryShaderWithStreamOutput(dev, PTR(a), LEN(a), both, 5, strides, 2, D3D11_SO_NO_RASTERIZED_STREAM, NULL, &so),
           ID3D11Device_CreateGeometryShaderWithStreamOutput(dev, PTR(c), LEN(c), both, 4, strides, 1, D3D11_SO_NO_RASTERIZED_STREAM, NULL, &soCopy),
           ID3D11Device_CreateGeometryShaderWithStreamOutput(dev, PTR(s), LEN(s), quad, 2, &one, 1, D3D11_SO_NO_RASTERIZED_STREAM, NULL, &soSkin));
    if (!so || !soCopy || !soSkin) return 1;
    ID3D11Device_CreateInputLayout(dev, &in, 1, PTR(c), LEN(c), &input);
    ID3D11Device_CreateInputLayout(dev, on, 2, PTR(p), LEN(p), &quads);

    run("点", 112, 48, 0, 0, D3D11_PRIMITIVE_TOPOLOGY_POINTLIST, 4, 1, 0, 0);
    run("点 起点不是零", 140, 60, 28, 8, D3D11_PRIMITIVE_TOPOLOGY_POINTLIST, 3, 1, 6, 0);
    run("点 续写两回", 168, 84, 0, 0, D3D11_PRIMITIVE_TOPOLOGY_POINTLIST, 2, 1, 0, 2);
    run("点 槽 0 装不下", 100, 96, 0, 0, D3D11_PRIMITIVE_TOPOLOGY_POINTLIST, 6, 1, 0, 0);
    run("点 槽 1 装不下", 196, 40, 0, 0, D3D11_PRIMITIVE_TOPOLOGY_POINTLIST, 6, 1, 0, 1);
    run("点 没绑槽 1", 112, 0, 0, 0, D3D11_PRIMITIVE_TOPOLOGY_POINTLIST, 3, 1, 0, 0);
    run("点 三个实例", 196, 84, 0, 0, D3D11_PRIMITIVE_TOPOLOGY_POINTLIST, 2, 3, 1, 0);
    run("线", 168, 72, 0, 0, D3D11_PRIMITIVE_TOPOLOGY_LINELIST, 4, 1, 0, 0);
    run("线 多一个点", 168, 72, 0, 0, D3D11_PRIMITIVE_TOPOLOGY_LINELIST, 5, 1, 0, 0);
    run("三角", 224, 96, 0, 0, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, 6, 1, 0, 0);
    run("三角 多两个点", 224, 96, 0, 0, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, 5, 1, 0, 0);
    run("三角 装得下一个半", 140, 96, 0, 0, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, 6, 1, 0, 0);
    run("三角 两个实例", 196, 84, 0, 0, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, 3, 2, 0, 0);
    run("三角 两个实例都多一个点", 196, 84, 0, 0, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, 4, 2, 0, 0);
    run("三角带", 280, 120, 0, 0, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP, 5, 1, 0, 0);
    chained();
    frames("一块缓冲来回", 1, 0);
    frames("两块缓冲轮着", 2, 0);
    frames("没有画布时写", 1, 1);
    return 0;
}
