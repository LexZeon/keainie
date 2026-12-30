/* SPDX-License-Identifier: MIT
 * D3D11.3 §8.9、§13.5、§14、§20.4.9～10。默认问 WARP，参数 hw 问硬件。
 * 用 -ld3d11 -ld3dcompiler 链接。只编自己的 HLSL，不开窗口。 */
#define COBJMACROS
#include <stdio.h>
#include <string.h>
#include <d3d11.h>
#include <d3dcompiler.h>

static ID3D11Device *dev;
static ID3D11DeviceContext *ctx;
static const char source[] =
    "struct V {uint4 a:DATA;};"
    "V vs(uint id:SV_VertexID){V v; v.a=uint4(id,10+id,20+id,30+id);return v;}"
    "[maxvertexcount(8)] void emitStrip(point V p[1],inout TriangleStream<V> s){"
    " V v=p[0]; [unroll] for(uint i=0;i<5;i++){v.a.x=10*p[0].a.x+i;s.Append(v);}"
    " s.RestartStrip(); v.a.x=50;s.Append(v);v.a.x=51;s.Append(v);v.a.x=52;s.Append(v);}"
    "struct B {uint4 b:MORE;};"
    "[maxvertexcount(3)] void multi(point V p[1],inout PointStream<V> s,inout PointStream<B> t){"
    " B v; v.b=p[0].a+100;t.Append(v);s.Append(p[0]);v.b+=100;t.Append(v);}"
    "float4 positionVS(uint id:SV_VertexID):SV_Position{"
    " return float4(id==1?3:-1,id==2?-3:1,0,1);}"
    "float4 paint():SV_Target{return float4(1,0,0,1);}"
    "V copy(uint x:INPUT){V v;v.a=uint4(x+1,0,0,0);return v;}";
#define PTR(b) ID3D10Blob_GetBufferPointer(b)
#define LEN(b) ID3D10Blob_GetBufferSize(b)
static ID3DBlob *compile(const char *entry, const char *profile) {
    ID3DBlob *b = NULL, *err = NULL;
    HRESULT h = D3DCompile(source, sizeof(source)-1, NULL, NULL, NULL, entry, profile, 0, 0, &b, &err);
    if (FAILED(h)) printf("%s 编译 %08lx %s\n", entry, h, err ? (char *)PTR(err) : "");
    if (err) ID3D10Blob_Release(err);
    return b;
}
static HRESULT buffer(UINT n, ID3D11Buffer **out, int readback) {
    D3D11_BUFFER_DESC d = {0};
    unsigned char bytes[256];
    if (n > sizeof(bytes)) return E_INVALIDARG;
    memset(bytes, 0xcd, sizeof(bytes));
    D3D11_SUBRESOURCE_DATA data = {bytes, 0, 0};
    d.ByteWidth = n;
    if (readback) {
        d.Usage = D3D11_USAGE_STAGING;
        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    } else d.BindFlags = D3D11_BIND_STREAM_OUTPUT | D3D11_BIND_VERTEX_BUFFER;
    return ID3D11Device_CreateBuffer(dev, &d, readback ? NULL : &data, out);
}
static void dump(const char *name, UINT slot, ID3D11Buffer *b, UINT n) {
    ID3D11Buffer *tmp = NULL;
    D3D11_MAPPED_SUBRESOURCE m;
    HRESULT h = buffer(n, &tmp, 1);
    printf("%s 槽%u %u字节 ", name, slot, n);
    if (SUCCEEDED(h)) {
        ID3D11DeviceContext_CopyResource(ctx, (ID3D11Resource *)tmp, (ID3D11Resource *)b);
        h = ID3D11DeviceContext_Map(ctx, (ID3D11Resource *)tmp, 0, D3D11_MAP_READ, 0, &m);
        if (SUCCEEDED(h)) {
            for (UINT i=0;i<n;i++) printf("%02x", ((unsigned char *)m.pData)[i]);
            ID3D11DeviceContext_Unmap(ctx, (ID3D11Resource *)tmp, 0);
        }
        ID3D11Buffer_Release(tmp);
    }
    if (FAILED(h)) printf("读回 %08lx", h);
    puts("");
}
static const D3D11_QUERY kinds[] = {
    D3D11_QUERY_SO_STATISTICS, D3D11_QUERY_SO_OVERFLOW_PREDICATE,
    D3D11_QUERY_SO_STATISTICS_STREAM0, D3D11_QUERY_SO_OVERFLOW_PREDICATE_STREAM0,
    D3D11_QUERY_SO_STATISTICS_STREAM1, D3D11_QUERY_SO_OVERFLOW_PREDICATE_STREAM1
};
static void queries(const char *name, ID3D11Query **q, int begin) {
    for (UINT i=0;i<6;i++) {
        D3D11_QUERY_DESC d = {kinds[i], 0};
        HRESULT h;
        if (begin) {
            if (i%2) {
                ID3D11Predicate *p = NULL;
                h = ID3D11Device_CreatePredicate(dev, &d, &p);
                q[i] = (ID3D11Query *)p;
            } else h = ID3D11Device_CreateQuery(dev, &d, &q[i]);
            if (SUCCEEDED(h)) ID3D11DeviceContext_Begin(ctx, (ID3D11Asynchronous *)q[i]);
            else printf("%s 建查询%u %08lx\n", name, i, h);
        } else if (q[i]) ID3D11DeviceContext_End(ctx, (ID3D11Asynchronous *)q[i]);
    }
    if (begin) return;
    for (UINT i=0;i<6;i++) if (q[i]) {
        D3D11_QUERY_DATA_SO_STATISTICS stats = {0};
        BOOL over = FALSE;
        HRESULT h;
        DWORD start = GetTickCount();
        do {
            h = ID3D11DeviceContext_GetData(ctx, (ID3D11Asynchronous *)q[i],
                i%2 ? (void *)&over : (void *)&stats, i%2 ? sizeof(over) : sizeof(stats), 0);
            if (h == S_FALSE) Sleep(1);
        } while (h == S_FALSE && GetTickCount()-start < 5000);
        printf("%s 查询%u ", name, i);
        if (h != S_OK) printf("读 %08lx\n", h);
        else if (i%2) printf("溢出 %d\n", over);
        else printf("写入 %llu 需要 %llu\n", stats.NumPrimitivesWritten, stats.PrimitivesStorageNeeded);
        ID3D11Query_Release(q[i]);
    }
}
#define CHECK(expr) do { HRESULT hr_=(expr); if (FAILED(hr_)) { \
    printf("%s 行%d %08lx\n",name,__LINE__,hr_); goto done; } } while(0)
enum { SPLIT, STRIP, FULL, MULTI, AUTO, RESET, SHORT_SLOT, VSSTRIP, CHAIN, GAP, MISSING, INSTANCED };
static void run(const char *name, int mode) {
    int tri = mode==STRIP || mode==FULL;
    int auto_draw = mode==AUTO || mode==CHAIN;
    ID3DBlob *producer = NULL;
    ID3D11VertexShader *producer_vs = NULL;
    ID3D11GeometryShader *producer_so = NULL;
    ID3DBlob *vs = compile(auto_draw ? "copy" : "vs", "vs_5_0");
    ID3DBlob *gs = tri || mode==MULTI ? compile(tri ? "emitStrip" : "multi", "gs_5_0") : NULL;
    ID3DBlob *code = gs ? gs : vs;
    ID3D11VertexShader *vertex = NULL;
    ID3D11GeometryShader *shader = NULL;
    ID3D11InputLayout *ia = NULL;
    ID3D11Buffer *b[2] = {NULL,NULL}, *input = NULL;
    ID3D11Query *q[6] = {0};
    UINT n[] = {mode==FULL ? 44 : 64, mode==MULTI ? 36 : 48};
    UINT strides[] = {4,8}, offsets[] = {0,0}, slots = 1, entries = 1;
    D3D11_SO_DECLARATION_ENTRY decl[] = {
        {0,"DATA",0,0,1,0}, {0,NULL,0,0,1,0}, {0,"DATA",0,2,2,0}, {0,"DATA",0,1,1,1}
    };
    if (!vs || ((tri || mode==MULTI) && !gs)) goto done;
    if (mode==SPLIT || mode==SHORT_SLOT) {
        slots=2; entries=4; strides[0]=20; offsets[0]=4; offsets[1]=8;
        if (mode==SHORT_SLOT) n[1]=20;
    }
    if (mode==GAP) {
        entries=3; decl[1].ComponentCount=5; strides[0]=32;
    }
    if (mode==MISSING) {
        slots=entries=2;
        decl[1]=(D3D11_SO_DECLARATION_ENTRY){0,"DATA",0,1,1,1};
    }
    if (mode==MULTI) {
        slots=entries=2;
        decl[1]=(D3D11_SO_DECLARATION_ENTRY){1,"MORE",0,1,1,1};
    }
    CHECK(ID3D11Device_CreateVertexShader(dev,PTR(vs),LEN(vs),NULL,&vertex));
    CHECK(ID3D11Device_CreateGeometryShaderWithStreamOutput(dev,PTR(code),LEN(code),decl,entries,
        strides,slots,D3D11_SO_NO_RASTERIZED_STREAM,NULL,&shader));
    if (mode==MISSING) slots=1;
    for (UINT i=0;i<slots;i++) CHECK(buffer(n[i],&b[i],0));
    ID3D11DeviceContext_IASetPrimitiveTopology(ctx,mode==VSSTRIP ? D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP :
                                              D3D11_PRIMITIVE_TOPOLOGY_POINTLIST);
    ID3D11DeviceContext_VSSetShader(ctx,vertex,NULL,0);
    ID3D11DeviceContext_GSSetShader(ctx,shader,NULL,0);
    if (auto_draw) {
        D3D11_INPUT_ELEMENT_DESC e = {"INPUT",0,DXGI_FORMAT_R32_UINT,0,0,D3D11_INPUT_PER_VERTEX_DATA,0};
        UINT filled=20, stride=4, off=8;
        CHECK(ID3D11Device_CreateInputLayout(dev,&e,1,PTR(vs),LEN(vs),&ia));
        CHECK(buffer(64,&input,0));
        if (mode==CHAIN) {
            producer=compile("vs","vs_5_0");
            if (!producer) goto done;
            CHECK(ID3D11Device_CreateVertexShader(dev,PTR(producer),LEN(producer),NULL,&producer_vs));
            CHECK(ID3D11Device_CreateGeometryShaderWithStreamOutput(dev,PTR(producer),LEN(producer),
                decl,1,&stride,1,D3D11_SO_NO_RASTERIZED_STREAM,NULL,&producer_so));
            ID3D11DeviceContext_VSSetShader(ctx,producer_vs,NULL,0);
            ID3D11DeviceContext_GSSetShader(ctx,producer_so,NULL,0);
            filled=4;
        }
        ID3D11DeviceContext_SOSetTargets(ctx,1,&input,&filled);
        if (mode==CHAIN) {
            ID3D11DeviceContext_Draw(ctx,4,7);
            ID3D11DeviceContext_VSSetShader(ctx,vertex,NULL,0);
            ID3D11DeviceContext_GSSetShader(ctx,shader,NULL,0);
        }
        ID3D11DeviceContext_SOSetTargets(ctx,0,NULL,NULL);
        ID3D11DeviceContext_IASetInputLayout(ctx,ia);
        ID3D11DeviceContext_IASetVertexBuffers(ctx,0,1,&input,&stride,&off);
    }
    queries(name,q,1);
    ID3D11DeviceContext_SOSetTargets(ctx,slots,b,offsets);
    if (auto_draw) ID3D11DeviceContext_DrawAuto(ctx);
    else if (mode==INSTANCED) ID3D11DeviceContext_DrawInstanced(ctx,3,2,4,5);
    else if (mode==RESET || mode==SPLIT) {
        ID3D11DeviceContext_Draw(ctx,1,1);
        ID3D11DeviceContext_Draw(ctx,1,2);
        if (mode==SPLIT) {
            ID3D11DeviceContext_SOSetTargets(ctx,0,NULL,NULL);
            offsets[0]=offsets[1]=~0u;
        }
        ID3D11DeviceContext_SOSetTargets(ctx,slots,b,offsets);
        ID3D11DeviceContext_Draw(ctx,1,3);
    } else ID3D11DeviceContext_Draw(ctx,tri ? 1 : mode==VSSTRIP ? 5 : 3,0);
    ID3D11DeviceContext_SOSetTargets(ctx,0,NULL,NULL);
    queries(name,q,0);
    for (UINT i=0;i<slots;i++) dump(name,i,b[i],n[i]);
done:
    ID3D11DeviceContext_ClearState(ctx);
    if (producer) ID3D10Blob_Release(producer);
    if (producer_vs) ID3D11VertexShader_Release(producer_vs);
    if (producer_so) ID3D11GeometryShader_Release(producer_so);
    if (ia) ID3D11InputLayout_Release(ia);
    if (input) ID3D11Buffer_Release(input);
    for (UINT i=0;i<2;i++) if (b[i]) ID3D11Buffer_Release(b[i]);
    if (shader) ID3D11GeometryShader_Release(shader);
    if (vertex) ID3D11VertexShader_Release(vertex);
    if (gs) ID3D10Blob_Release(gs);
    if (vs) ID3D10Blob_Release(vs);
}
/* §14.7。保持像素着色器和目标绑定，只换光栅化选择，比较同一像素和同一槽。 */
static void raster(const char *name, UINT stream) {
    ID3DBlob *v = compile("positionVS","vs_5_0"), *p = compile("paint","ps_5_0");
    ID3D11VertexShader *vs = NULL;
    ID3D11PixelShader *ps = NULL;
    ID3D11GeometryShader *so = NULL;
    ID3D11RenderTargetView *rt = NULL;
    ID3D11Texture2D *image = NULL, *copy = NULL;
    ID3D11Buffer *b = NULL;
    D3D11_SO_DECLARATION_ENTRY entry = {0,"SV_POSITION",0,0,1,0};
    D3D11_TEXTURE2D_DESC desc = {1,1,1,1,DXGI_FORMAT_R8G8B8A8_UNORM,{1,0},D3D11_USAGE_DEFAULT,
                                 D3D11_BIND_RENDER_TARGET,0,0};
    D3D11_VIEWPORT viewport = {0,0,1,1,0,1};
    D3D11_MAPPED_SUBRESOURCE m;
    const float clear[4] = {0};
    UINT stride=4, offset=0;
    if (!v || !p) goto done;
    CHECK(ID3D11Device_CreateVertexShader(dev,PTR(v),LEN(v),NULL,&vs));
    CHECK(ID3D11Device_CreatePixelShader(dev,PTR(p),LEN(p),NULL,&ps));
    CHECK(ID3D11Device_CreateGeometryShaderWithStreamOutput(dev,PTR(v),LEN(v),&entry,1,
                                                            &stride,1,stream,NULL,&so));
    CHECK(buffer(16,&b,0));
    CHECK(ID3D11Device_CreateTexture2D(dev,&desc,NULL,&image));
    CHECK(ID3D11Device_CreateRenderTargetView(dev,(ID3D11Resource *)image,NULL,&rt));
    desc.Usage=D3D11_USAGE_STAGING;
    desc.BindFlags=0;
    desc.CPUAccessFlags=D3D11_CPU_ACCESS_READ;
    CHECK(ID3D11Device_CreateTexture2D(dev,&desc,NULL,&copy));
    ID3D11DeviceContext_ClearRenderTargetView(ctx,rt,clear);
    ID3D11DeviceContext_OMSetRenderTargets(ctx,1,&rt,NULL);
    ID3D11DeviceContext_RSSetViewports(ctx,1,&viewport);
    ID3D11DeviceContext_VSSetShader(ctx,vs,NULL,0);
    ID3D11DeviceContext_PSSetShader(ctx,ps,NULL,0);
    ID3D11DeviceContext_GSSetShader(ctx,so,NULL,0);
    ID3D11DeviceContext_IASetPrimitiveTopology(ctx,D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ID3D11DeviceContext_SOSetTargets(ctx,1,&b,&offset);
    ID3D11DeviceContext_Draw(ctx,3,0);
    ID3D11DeviceContext_ClearState(ctx);
    dump(name,0,b,16);
    ID3D11DeviceContext_CopyResource(ctx,(ID3D11Resource *)copy,(ID3D11Resource *)image);
    CHECK(ID3D11DeviceContext_Map(ctx,(ID3D11Resource *)copy,0,D3D11_MAP_READ,0,&m));
    printf("%s 像素 ",name);
    for (UINT i=0;i<4;i++) printf("%02x",((unsigned char *)m.pData)[i]);
    puts("");
    ID3D11DeviceContext_Unmap(ctx,(ID3D11Resource *)copy,0);
done:
    if (v) ID3D10Blob_Release(v);
    if (p) ID3D10Blob_Release(p);
    if (vs) ID3D11VertexShader_Release(vs);
    if (ps) ID3D11PixelShader_Release(ps);
    if (so) ID3D11GeometryShader_Release(so);
    if (rt) ID3D11RenderTargetView_Release(rt);
    if (image) ID3D11Texture2D_Release(image);
    if (copy) ID3D11Texture2D_Release(copy);
    if (b) ID3D11Buffer_Release(b);
}
int main(int argc, char **argv) {
    int hw = argc>1 && !strcmp(argv[1],"hw");
    D3D_FEATURE_LEVEL level = D3D_FEATURE_LEVEL_11_0;
    HRESULT h = D3D11CreateDevice(NULL,hw ? D3D_DRIVER_TYPE_HARDWARE : D3D_DRIVER_TYPE_WARP,
        NULL,0,&level,1,D3D11_SDK_VERSION,&dev,NULL,&ctx);
    printf("%s %u位 %08lx\n",hw ? "硬件" : "WARP",(UINT)(8*sizeof(void *)),h);
    if (FAILED(h)) return 1;
    run("分槽续写",SPLIT); run("短槽",SHORT_SLOT); run("同址重置",RESET);
    run("顶点带",VSSTRIP); run("几何带",STRIP); run("差一个顶点",FULL);
    run("双流",MULTI); run("大空洞",GAP); run("缺槽",MISSING);
    run("实例",INSTANCED); run("只设偏移自动",AUTO); run("写后自动",CHAIN);
    raster("光栅关",D3D11_SO_NO_RASTERIZED_STREAM); raster("光栅开",0);
    ID3D11DeviceContext_Release(ctx);
    ID3D11Device_Release(dev);
    return 0;
}
