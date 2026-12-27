// SPDX-License-Identifier: MIT
// Learn「Custom effects」「ID2D1EffectImpl」「ID2D1Transform」。每种图单独登记，
// 回调次序和分块由 Direct2D 定，连一次也没调的也印计数。像素容差见 d2dpixels.h。
// gcc -O2 -static d2dcustom.c -o d2dcustom.exe -ld2d1 -ld3d11 -ldxguid -lole32 -ld3dcompiler
#define D2D_COUNT_COVERAGE
#include "d2dpixels.h"
#include "d2dauthor.h"

// Learn「D3DCompile」：不带文件名、包含文件或外部字节码。
HRESULT WINAPI D3DCompile(const void *,SIZE_T,LPCSTR,const D3D_SHADER_MACRO *,ID3DInclude *,
                          LPCSTR,LPCSTR,UINT,UINT,ID3DBlob **,ID3DBlob **);
enum Kind { PIXEL, RESOURCE, PAIR, CHAIN, SOURCE, PASS, BLEND, BORDER, OFFSET, COMPUTE, VERTEX };
static const char *names[] = {"pixel","resource","pair","chain","source","pass","blend",
                              "border","offset","compute","vertex"};
enum Shader { ONE, TEX, TWO, SOLID, CS, VS };
#define INPUT0 "Texture2D a:register(t0); SamplerState sa:register(s0);"
#define GAIN "cbuffer Params:register(b0){float4 gain;};"
// Learn「Adding a pixel shader to a custom effect」：把屏幕位置、场景位置和输入坐标
// 分开声明。旧题按裁剪坐标采样能重现 resource 的整图校验和 6645a047。
// 默认问完整签名。D2D_COORDS=0 保留旧题，2 单独试只加屏幕位置。
#ifndef D2D_COORDS
#define D2D_COORDS 1
#endif
#if D2D_COORDS == 2
#define POS "float4 screen:SV_POSITION,"
#define UV0 "TEXCOORD0"
#define UV1 "TEXCOORD1"
#elif D2D_COORDS == 1
#define POS "float4 screen:SV_POSITION,float4 scene:SCENE_POSITION,"
#define UV0 "TEXCOORD0"
#define UV1 "TEXCOORD1"
#else
#define POS ""
#define UV0 "TEXCOORD0"
#define UV1 "TEXCOORD1"
#endif
static const char *source[] = {
    INPUT0 GAIN "float4 main(" POS "float4 uv:" UV0 "):SV_Target{return a.Sample(sa,uv.xy)*gain;}",
    INPUT0 GAIN "Texture2D lut:register(t1);"
    "float4 main(" POS "float4 uv:" UV0 "):SV_Target{return a.Sample(sa,uv.xy)*lut.Load(int3(0,0,0))*gain;}",
    INPUT0 GAIN "Texture2D b:register(t1); SamplerState sb:register(s1);"
    "float4 main(" POS "float4 u:" UV0 ",float4 v:" UV1 "):SV_Target"
    "{return (a.Sample(sa,u.xy)+b.Sample(sb,v.xy))*0.5*gain;}",
    GAIN "float4 main():SV_Target{return float4(0.25,0.75,0.5,1)*gain;}",
    "RWTexture2D<float4> dst:register(u0); [numthreads(1,1,1)]"
    "void main(uint3 i:SV_DispatchThreadID){dst[i.xy]=float4(0.25,0.5,0.75,1);}",
    "float4 main(float2 pos:POSITION):SV_Position{return float4(pos,0,1);}"
};
static ID3DBlob *code[ARRAYSIZE(source)];
static GUID ids[ARRAYSIZE(source)];
static GUID guid(UINT n) {
    return (GUID){0x18162310+n,0x729a,0x4e0c,{0xb2,0x2a,0xef,0x67,0x52,0xab,0x2d,0xc0}};
}
static void compile(void) {
    for (UINT i=0; i<ARRAYSIZE(source); i++) {
        ids[i] = guid(100+i);
        const char *profile = i==CS ? "cs_5_0" : i==VS ? "vs_4_0" : "ps_4_0";
        HRESULT hr = D3DCompile(source[i],strlen(source[i]),NULL,NULL,NULL,"main",
                                profile,0,0,&code[i],NULL);
        printf("compile/%u/%s\t%08lx\n",i,profile,hr);
    }
}

static enum Kind kind;
static UINT seq;
enum Event { INIT, PREPARE, GRAPH, FORWARD, BACK, INVALID, INFO, GROUPS, EVENTS };
static const char *event[] = {"Initialize","PrepareForRender","SetGraph","MapInputRectsToOutputRect",
    "MapOutputRectToInputRects","MapInvalidRect","SetInfo","CalculateThreadgroups"};
static UINT counts[EVENTS];

static void trace(const char *what, HRESULT hr) {
    printf("%s/%04u/%s\t%08lx\n",names[kind],++seq,what,hr);
}
static void callback(enum Event which, UINT node, UINT param) {
    counts[which]++;
    printf("%s/%04u/%s\t%u %u",names[kind],++seq,event[which],node,param);
}
static void rect(const D2D1_RECT_L *r) {
    printf(" [%ld,%ld,%ld,%ld]",r->left,r->top,r->right,r->bottom);
}

// 每个节点单独持有 DrawInfo；图和效果各持有节点，节点不反过来持有效果。
struct Transform {
    const struct TransformMethods *vt;
    LONG refs;
    UINT index, inputs;
    enum Shader shader;
    Info *info;
    Texture *texture;
    Vertices *vb;
};
typedef struct {
    Impl impl;
    LONG refs;
    float gain;
    Transform *nodes[2];
} Effect;

static ULONG WINAPI add_node(IUnknown *p) {
    return InterlockedIncrement(&((Transform *)p)->refs);
}
static ULONG WINAPI drop_node(IUnknown *p) {
    Transform *t = (Transform *)p;
    ULONG n = InterlockedDecrement(&t->refs);
    if (!n) {
        DROP(t->info);
        DROP(t->texture);
        DROP(t->vb);
        free(t);
    }
    return n;
}
static HRESULT WINAPI query_node(IUnknown *p, REFIID id, void **out) {
    Transform *t = (Transform *)p;
    *out = NULL;
    if (!IsEqualIID(id,&IID_IUnknown) && !IsEqualIID(id,&IID_ID2D1TransformNode) &&
        !IsEqualIID(id,&IID_ID2D1Transform) &&
        !IsEqualIID(id,t->shader==CS ? &compute_iid : &IID_ID2D1DrawTransform)) return E_NOINTERFACE;
    *out = p;
    add_node(p);
    return S_OK;
}
static UINT WINAPI inputs(Transform *t) { return t->inputs; }

static HRESULT WINAPI backward(Transform *t, const D2D1_RECT_L *out, D2D1_RECT_L *in, UINT n) {
    callback(BACK,t->index,n);
    rect(out);
    for (UINT i=0; i<n; i++) { in[i]=*out; rect(&in[i]); }
    puts("");
    return S_OK;
}
static HRESULT WINAPI forward(Transform *t, const D2D1_RECT_L *in, const D2D1_RECT_L *opaque,
                              UINT n, D2D1_RECT_L *out, D2D1_RECT_L *solid) {
    callback(FORWARD,t->index,n);
    for (UINT i=0; i<n; i++) { rect(&in[i]); rect(&opaque[i]); }
    *out = n ? in[0] : (D2D1_RECT_L){0,0,32,32};
    *solid = (D2D1_RECT_L){0,0,0,0};
    rect(out);
    rect(solid);
    puts("");
    return S_OK;
}
static HRESULT WINAPI invalid(Transform *t, UINT i, D2D1_RECT_L in, D2D1_RECT_L *out) {
    callback(INVALID,t->index,i);
    *out=in;
    rect(&in);
    rect(out);
    puts("");
    return S_OK;
}
static HRESULT WINAPI groups(Transform *t, const D2D1_RECT_L *r, UINT *x, UINT *y, UINT *z) {
    *x=r->right-r->left;
    *y=r->bottom-r->top;
    *z=1;
    callback(GROUPS,t->index,0);
    rect(r);
    printf(" %u %u %u\n",*x,*y,*z);
    return S_OK;
}
static HRESULT WINAPI set_info(Transform *t, Info *info) {
    callback(INFO,t->index,t->shader);
    puts("");
    if (t->shader==CS) {
        ComputeInfo *ci=(ComputeInfo *)info;
        HRESULT hr=CALL(ci,SetComputeShader,&ids[CS]);
        trace("SetComputeShader",hr);
        return hr;
    }
    IUnknown_AddRef((IUnknown *)info);
    DROP(t->info);
    t->info=info;
    HRESULT hr = CALL(info,SetPixelShader,&ids[t->shader],D2D1_PIXEL_OPTIONS_NONE);
    trace("SetPixelShader",hr);
    if (kind==PIXEL) {
        HRESULT buffer=CALL(info,SetOutputBuffer,D2D1_BUFFER_PRECISION_8BPC_UNORM,D2D1_CHANNEL_DEPTH_4);
        trace("SetOutputBuffer",buffer);
        CALL(info,SetCached,TRUE);
        printf("%s/%04u/SetCached\t1\n",names[kind],++seq);
    }
    if (SUCCEEDED(hr) && t->texture) {
        hr=CALL(info,SetResourceTexture,1,t->texture);
        trace("SetResourceTexture",hr);
    }
    if (SUCCEEDED(hr) && t->vb) {
        D2D1_VERTEX_RANGE range={0,3};
        hr=CALL(info,SetVertexProcessing,t->vb,D2D1_VERTEX_OPTIONS_NONE,NULL,&range,&ids[VS]);
        trace("SetVertexProcessing",hr);
    }
    return hr;
}
static const struct TransformMethods node_methods = {
    {query_node,add_node,drop_node},inputs,backward,forward,invalid,set_info,groups
};

static HRESULT load(Context *ctx, enum Shader shader) {
    ID3DBlob *blob=code[shader];
    if (!blob) return E_FAIL;
    const BYTE *p=CALL(blob,GetBufferPointer);
    UINT n=(UINT)CALL(blob,GetBufferSize);
    if (shader==CS) return CALL(ctx,LoadComputeShader,&ids[shader],p,n);
    if (shader==VS) return CALL(ctx,LoadVertexShader,&ids[shader],p,n);
    return CALL(ctx,LoadPixelShader,&ids[shader],p,n);
}

// Learn「CreateVertexBuffer」「SetVertexProcessing」：自定 POSITION 顶点布局，
// 一个三角形，像素着色器不用纹理坐标，单看覆盖范围。
static HRESULT vertices(Context *ctx, Transform *t) {
    HRESULT hr=load(ctx,VS);
    trace("LoadVertexShader",hr);
    if (FAILED(hr)) return hr;
    float data[]={-1,-1, -1,1, 1,-1};
    D2D1_INPUT_ELEMENT_DESC element={"POSITION",0,DXGI_FORMAT_R32G32_FLOAT,0,0};
    D2D1_VERTEX_BUFFER_PROPERTIES props={1,D2D1_VERTEX_USAGE_STATIC,(BYTE *)data,sizeof data};
    D2D1_CUSTOM_VERTEX_BUFFER_PROPERTIES custom={CALL(code[VS],GetBufferPointer),
        (UINT)CALL(code[VS],GetBufferSize),&element,1,2*sizeof(float)};
    hr=CALL(ctx,CreateVertexBuffer,&props,NULL,&custom,&t->vb);
    trace("CreateVertexBuffer",hr);
    return hr;
}

static HRESULT make_node(Effect *fx, Context *ctx, UINT i, UINT n) {
    Transform *t=calloc(1,sizeof *t);
    if (!t) return E_OUTOFMEMORY;
    fx->nodes[i]=t;
    t->refs=1;
    t->vt=&node_methods;
    t->inputs=n;
    t->index=i;
    t->shader=kind==COMPUTE ? CS : kind==RESOURCE ? TEX : n==0 ? SOLID : n==2 ? TWO : ONE;
    HRESULT hr=load(ctx,t->shader);
    trace(t->shader==CS ? "LoadComputeShader" : "LoadPixelShader",hr);
    if (FAILED(hr)) return hr;
    if (kind==VERTEX) return vertices(ctx,t);
    if (kind==RESOURCE) {
        UINT extents[]={1,1}, stride=4;
        D2D1_EXTEND_MODE modes[]={D2D1_EXTEND_MODE_CLAMP,D2D1_EXTEND_MODE_CLAMP};
        D2D1_RESOURCE_TEXTURE_PROPERTIES props={extents,2,D2D1_BUFFER_PRECISION_8BPC_UNORM,
            D2D1_CHANNEL_DEPTH_4,D2D1_FILTER_MIN_MAG_MIP_POINT,modes};
        BYTE data[]={64,128,255,255};
        hr=CALL(ctx,CreateResourceTexture,NULL,&props,data,&stride,sizeof data,&t->texture);
        trace("CreateResourceTexture",hr);
    }
    return hr;
}

static HRESULT concrete(Context *ctx, Graph *graph) {
    Node *node=NULL;
    HRESULT hr;
    if (kind==OFFSET) {
        ID2D1OffsetTransform *offset=NULL;
        D2D1_POINT_2L delta={5,7};
        hr=CALL(ctx,CreateOffsetTransform,delta,&offset);
        trace("CreateOffsetTransform",hr);
        node=(Node *)offset;
    } else if (kind==BORDER) {
        ID2D1BorderTransform *border=NULL;
        hr=CALL(ctx,CreateBorderTransform,D2D1_EXTEND_MODE_WRAP,D2D1_EXTEND_MODE_MIRROR,&border);
        trace("CreateBorderTransform",hr);
        node=(Node *)border;
    } else {
        ID2D1BlendTransform *blend=NULL;
        D2D1_BLEND_DESCRIPTION desc={D2D1_BLEND_ONE,D2D1_BLEND_INV_SRC_ALPHA,D2D1_BLEND_OPERATION_ADD,
            D2D1_BLEND_ONE,D2D1_BLEND_INV_SRC_ALPHA,D2D1_BLEND_OPERATION_ADD,{0,0,0,0}};
        hr=CALL(ctx,CreateBlendTransform,2,&desc,&blend);
        trace("CreateBlendTransform",hr);
        node=(Node *)blend;
    }
    if (SUCCEEDED(hr)) {
        hr=CALL(graph,SetSingleTransformNode,node);
        trace("SetSingleTransformNode",hr);
    }
    DROP(node);
    return hr;
}

static HRESULT WINAPI graph_changed(Impl *self, Graph *graph) {
    (void)self;
    callback(GRAPH,0,CALL(graph,GetInputCount));
    puts("");
    if (kind!=PASS) return E_NOTIMPL;
    HRESULT hr=CALL(graph,SetPassthroughGraph,0);
    trace("SetPassthroughGraph",hr);
    return hr;
}

static HRESULT WINAPI initialize(Impl *self, Context *ctx, Graph *graph) {
    Effect *fx=(Effect *)self;
    UINT n=CALL(graph,GetInputCount);
    callback(INIT,0,n);
    puts("");
    if (kind==PASS) {
        HRESULT hr=CALL(graph,SetPassthroughGraph,0);
        trace("SetPassthroughGraph",hr);
        return hr;
    }
    if (kind==OFFSET || kind==BORDER || kind==BLEND) return concrete(ctx,graph);
    HRESULT hr=make_node(fx,ctx,0,n);
    if (FAILED(hr)) return hr;
    Node *a=(Node *)fx->nodes[0];
    if (kind!=CHAIN) {
        hr=CALL(graph,SetSingleTransformNode,a);
        trace("SetSingleTransformNode",hr);
        return hr;
    }
    hr=make_node(fx,ctx,1,1);
    if (FAILED(hr)) return hr;
    Node *b=(Node *)fx->nodes[1];
#define STEP(method,...) do { hr=CALL(graph,method,__VA_ARGS__); trace(#method,hr); \
                              if (FAILED(hr)) return hr; } while (0)
    STEP(AddNode,a);
    STEP(AddNode,b);
    STEP(ConnectToEffectInput,0,a,0);
    STEP(ConnectNode,a,b,0);
    STEP(SetOutputNode,b);
#undef STEP
    return hr;
}

static HRESULT WINAPI prepare(Impl *self, D2D1_CHANGE_TYPE change) {
    Effect *fx=(Effect *)self;
    callback(PREPARE,0,change);
    puts("");
    float params[]={fx->gain,fx->gain,fx->gain,1};
    for (UINT i=0; i<2; i++) {
        Transform *t=fx->nodes[i];
        if (!t || !t->info) continue;
        HRESULT hr=CALL(t->info,SetPixelShaderConstantBuffer,(BYTE *)params,sizeof params);
        trace("SetPixelShaderConstantBuffer",hr);
        if (FAILED(hr)) return hr;
    }
    return S_OK;
}
static ULONG WINAPI add_effect(IUnknown *p) {
    return InterlockedIncrement(&((Effect *)p)->refs);
}
static ULONG WINAPI drop_effect(IUnknown *p) {
    Effect *fx=(Effect *)p;
    ULONG n=InterlockedDecrement(&fx->refs);
    if (!n) {
        DROP(fx->nodes[0]);
        DROP(fx->nodes[1]);
        free(fx);
    }
    return n;
}
static HRESULT WINAPI query_effect(IUnknown *p, REFIID id, void **out) {
    *out=NULL;
    if (!IsEqualIID(id,&IID_IUnknown) && !IsEqualIID(id,&IID_ID2D1EffectImpl)) return E_NOINTERFACE;
    *out=p;
    add_effect(p);
    return S_OK;
}
static ID2D1EffectImplVtbl methods={{query_effect,add_effect,drop_effect},initialize,prepare,graph_changed};
static HRESULT WINAPI new_effect(IUnknown **out) {
    Effect *fx=calloc(1,sizeof *fx);
    if (!fx) return E_OUTOFMEMORY;
    fx->impl.lpVtbl=&methods;
    fx->refs=1;
    fx->gain=1;
    *out=(IUnknown *)fx;
    return S_OK;
}
static HRESULT WINAPI set_gain(IUnknown *p, const BYTE *data, UINT size) {
    if (!data || size!=sizeof(float)) return E_INVALIDARG;
    memcpy(&((Effect *)p)->gain,data,size);
    return S_OK;
}
static HRESULT WINAPI get_gain(const IUnknown *p, BYTE *data, UINT size, UINT *actual) {
    if (actual) *actual=sizeof(float);
    if (data && size<sizeof(float)) return HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER);
    if (data) memcpy(data,&((const Effect *)p)->gain,sizeof(float));
    return S_OK;
}

// 「RegisterEffectFromString」：四个系统属性、输入声明、一个可写的浮点属性。
// 只有直通图可改输入数，用 SetInputCount 问 SetGraph 在哪一步调。
static HRESULT register_xml(const GUID *id, UINT n) {
    const WCHAR *in = kind==PASS ? L"<Inputs minimum='1' maximum='2'><Input name='A'/></Inputs>" :
        n==0 ? L"<Inputs/>" : n==1 ? L"<Inputs><Input name='A'/></Inputs>" :
        L"<Inputs><Input name='A'/><Input name='B'/></Inputs>";
    WCHAR xml[1024];
    swprintf(xml,ARRAYSIZE(xml),
        L"<?xml version='1.0'?><Effect>"
        L"<Property name='DisplayName' type='string' value='Probe'/>"
        L"<Property name='Author' type='string' value='Probe'/>"
        L"<Property name='Category' type='string' value='Test'/>"
        L"<Property name='Description' type='string' value='Test'/>"
        L"%ls<Property name='Gain' type='float'>"
        L"<Property name='DisplayName' type='string' value='Gain'/>"
        L"<Property name='Default' type='float' value='1.0'/></Property></Effect>",in);
    D2D1_PROPERTY_BINDING binding={L"Gain",set_gain,get_gain};
    return CALL(factory,RegisterEffectFromString,id,xml,&binding,1,new_effect);
}

static void paint(ID2D1Effect *e, const char *phase) {
    char key[64];
    snprintf(key,sizeof key,"%s/%s",names[kind],phase);
    ID2D1Image *image=NULL;
    CALL(e,GetOutput,&image);
    if (!image) { printf("%s/output\tnull\n",key); return; }
    begin();
    draw(image,16,16,NULL,0);
    readback(key,end(key));
    DROP(image);
}

static void exercise(ID2D1Effect *e, UINT n) {
    for (UINT j=0; j<n; j++) CALL(e,SetInput,j,(ID2D1Image *)input[j],TRUE);
    paint(e,"first");
    if (kind==PASS) {
        HRESULT hr=CALL(e,SetInputCount,2);
        trace("SetInputCount",hr);
        if (SUCCEEDED(hr)) {
            CALL(e,SetInput,1,(ID2D1Image *)input[1],TRUE);
            paint(e,"two");
        }
    }
    if (kind!=PIXEL) return;
    paint(e,"cached");
    D2D1_RECT_F dirty={3,7,23,27};
    trace("InvalidateEffectInputRectangle",CALL(dc,InvalidateEffectInputRectangle,e,0,&dirty));
    UINT count=0;
    HRESULT invalid_hr=CALL(dc,GetEffectInvalidRectangleCount,e,&count);
    printf("pixel/invalid\t%08lx %u\n",invalid_hr,count);
    paint(e,"dirty");
    float gain=0.5f;
    trace("SetValueByName",CALL(e,SetValueByName,L"Gain",D2D1_PROPERTY_TYPE_FLOAT,
                                (BYTE *)&gain,sizeof gain));
    UINT bits=0;
    HRESULT hr=CALL(e,GetValueByName,L"Gain",D2D1_PROPERTY_TYPE_FLOAT,(BYTE *)&bits,sizeof bits);
    printf("pixel/gain\t%08lx %08x\n",hr,bits);
    paint(e,"changed");
}

static void probe(BOOL ready) {
    GUID id=guid(kind);
    seq=0;
    memset(counts,0,sizeof counts);
    UINT n=kind==PAIR || kind==BLEND ? 2 :
           kind==SOURCE || kind==VERTEX || kind==COMPUTE ? 0 : 1;
    HRESULT hr=register_xml(&id,n);
    trace("RegisterEffectFromString",hr);
    if (FAILED(hr)) return;
    if (ready) {
        ID2D1Effect *e=NULL;
        hr=CALL(dc,CreateEffect,&id,&e);
        trace("CreateEffect",hr);
        if (SUCCEEDED(hr) && e) exercise(e,n);
        DROP(e);
        for (UINT j=0; j<EVENTS; j++) printf("%s/count/%s\t%u\n",names[kind],event[j],counts[j]);
    }
    trace("UnregisterEffect",CALL(factory,UnregisterEffect,&id));
}

int main(void) {
    BOOL ready=start() && surfaces("custom",DXGI_FORMAT_B8G8R8A8_UNORM);
    compile();
    if (factory) for (kind=PIXEL; kind<=VERTEX; kind++) probe(ready);
    if (dc) cleanup();
    for (UINT i=0; i<ARRAYSIZE(code); i++) DROP(code[i]);
    return finish();
}
