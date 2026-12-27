// SPDX-License-Identifier: MIT
// Learn「ID2D1TransformGraph」「ID2D1RenderInfo」「Adding a pixel shader to a custom effect」。
// 另问多输入、嵌套和改线。两次画用同一组输入，环放最后，逐题刷新。
// gcc -O2 -static d2dnest2.c -o d2dnest2.exe -ld2d1 -ld3d11 -ldxguid -lole32 -ld3dcompiler
#define D2D_COUNT_COVERAGE
#include "d2dpixels.h"
#include "d2dauthor.h"

HRESULT WINAPI D3DCompile(const void *,SIZE_T,LPCSTR,const D3D_SHADER_MACRO *,ID3DInclude *,
                          LPCSTR,LPCSTR,UINT,UINT,ID3DBlob **,ID3DBlob **);
enum How { LEAF, MIDDLE, DEEP, TRIPLE, DIAMOND, OCCUPIED, REMOVE, SWITCH, CHANGE, MIXED, COMPUTE, CYCLE, HOWS };
static const char *names[]={"leaf","middle","deep","triple","diamond","occupied","remove","switch","change","mixed","compute","cycle"};
static enum How how;
static GUID guid(UINT n) {
    GUID id={0x72e1b53d,0x13b5,0x49cd,{0x83,0x67,0xe7,0x31,0x18,0xaa,0x33,0}};
    id.Data4[7]=(BYTE)n;
    return id;
}
static void say(const char *what, HRESULT hr) {
    printf("%s/%s\t%08lx\n",names[how],what,hr);
    fflush(stdout);
}

struct Transform { const struct TransformMethods *vt; LONG refs; BOOL compute; };
static ULONG WINAPI add_node(IUnknown *p) { return InterlockedIncrement(&((Transform *)p)->refs); }
static ULONG WINAPI drop_node(IUnknown *p) {
    ULONG refs=InterlockedDecrement(&((Transform *)p)->refs);
    if (!refs) free(p);
    return refs;
}
static HRESULT WINAPI query_node(IUnknown *p, REFIID id, void **out) {
    *out=NULL;
    if (!IsEqualIID(id,&IID_IUnknown) && !IsEqualIID(id,&IID_ID2D1TransformNode) &&
        !IsEqualIID(id,&IID_ID2D1Transform) && !IsEqualIID(id,((Transform *)p)->compute ? &compute_iid : &IID_ID2D1DrawTransform)) return E_NOINTERFACE;
    *out=p;
    add_node(p);
    return S_OK;
}
static UINT WINAPI count(Transform *t) { return t->compute ? 1 : 3; }
static HRESULT WINAPI backward(Transform *t,const D2D1_RECT_L *out,D2D1_RECT_L *in,UINT n) {
    printf("%s/backward\t%u\n",names[how],n);
    for (UINT i=0;i<n;i++) in[i]=*out;
    return n==count(t) ? S_OK : E_INVALIDARG;
}
static HRESULT WINAPI forward(Transform *t,const D2D1_RECT_L *in,const D2D1_RECT_L *opaque,
                              UINT n,D2D1_RECT_L *out,D2D1_RECT_L *solid) {
    (void)opaque;
    if (n!=count(t)) return E_INVALIDARG;
    *out=in[0];
    *solid=(D2D1_RECT_L){0};
    return S_OK;
}
static HRESULT WINAPI invalid(Transform *t,UINT i,D2D1_RECT_L r,D2D1_RECT_L *out) {
    (void)t; (void)i;
    *out=r;
    return S_OK;
}
static HRESULT WINAPI set_info(Transform *t,Info *info) {
    GUID id=guid(100);
    if (t->compute) {
        ComputeInfo *ci=(ComputeInfo *)info;
        id=guid(101);
        return CALL(ci,SetComputeShader,&id);
    }
    for (UINT i=0;i<3;i++) {
        D2D1_INPUT_DESCRIPTION desc={i ? D2D1_FILTER_MIN_MAG_MIP_LINEAR : D2D1_FILTER_MIN_MAG_MIP_POINT,i==2};
        char key[32];
        snprintf(key,sizeof key,"description/%u",i);
        say(key,CALL(info,SetInputDescription,i,desc));
    }
    return CALL(info,SetPixelShader,&id,D2D1_PIXEL_OPTIONS_NONE);
}
static HRESULT WINAPI groups(Transform *t,const D2D1_RECT_L *r,UINT *x,UINT *y,UINT *z) {
    (void)t;
    *x=r->right-r->left;
    *y=r->bottom-r->top;
    *z=1;
    printf("%s/groups\t%u %u %u\n",names[how],*x,*y,*z);
    return S_OK;
}
static const struct TransformMethods transform={{query_node,add_node,drop_node},count,backward,forward,invalid,set_info,groups};

// Learn「ID2D1ComputeTransform」和 d2dcustom/compute。另问从 t0 取图写到 u0。
static HRESULT shader_node(Context *ctx,Graph *graph,BOOL compute) {
    static const char cs[]=
        "Texture2D<float4> a:register(t0); RWTexture2D<float4> dst:register(u0);"
        "[numthreads(1,1,1)] void main(uint3 i:SV_DispatchThreadID){dst[i.xy]=a.Load(int3(i.xy,0)).bgra;}";
    static const char code[]=
        "Texture2D a:register(t0),b:register(t1),c:register(t2);"
        "SamplerState s:register(s0),t:register(s1),u:register(s2);"
        "float4 main(float4 p:SV_POSITION,float4 q:SCENE_POSITION,float4 x:TEXCOORD0,"
        "float4 y:TEXCOORD1,float4 z:TEXCOORD2):SV_Target{"
        "return .25*a.Sample(s,x.xy)+.25*b.Sample(t,y.xy)+.5*c.SampleLevel(u,z.xy,1);}";
    GUID id=guid(compute ? 101 : 100);
    const char *src=compute ? cs : code;
    ID3DBlob *blob=NULL;
    HRESULT hr=D3DCompile(src,strlen(src),NULL,NULL,NULL,"main",compute ? "cs_5_0" : "ps_4_0",0,0,&blob,NULL);
    say("compile",hr);
    if (FAILED(hr)) return hr;
    if (compute) hr=CALL(ctx,LoadComputeShader,&id,ID3D10Blob_GetBufferPointer(blob),ID3D10Blob_GetBufferSize(blob));
    else hr=CALL(ctx,LoadPixelShader,&id,ID3D10Blob_GetBufferPointer(blob),ID3D10Blob_GetBufferSize(blob));
    DROP(blob);
    say("load",hr);
    if (FAILED(hr)) return hr;
    Transform *t=calloc(1,sizeof *t);
    if (!t) return E_OUTOFMEMORY;
    t->compute=compute;
    t->vt=&transform;
    t->refs=1;
    hr=CALL(graph,SetSingleTransformNode,(Node *)t);
    DROP(t);
    return hr;
}

typedef struct { Impl impl; LONG refs; enum How kind; } Effect;
static ID2D1Effect *kept;
static Graph *editing;
static Node *first;
static HRESULT matrix(ID2D1Effect *e,float r,float g,float b) {
    D2D1_MATRIX_5X4_F m={{{r,0,0,0, 0,g,0,0, 0,0,b,0, 0,0,0,1, 0,0,0,0}}};
    return CALL(e,SetValue,0,D2D1_PROPERTY_TYPE_MATRIX_5X4,(BYTE *)&m,sizeof m);
}

#define STEP(name,call) do { hr=(call); say(name,hr); if (FAILED(hr)) goto done; } while (0)
// Learn「ID2D1BlendTransform」「ID2D1BoundsAdjustmentTransform」。
// 三张图合成以后再平移、扩边，最后只声明一个有限的输出框。
static HRESULT mixed(Context *ctx,Graph *graph) {
    ID2D1BlendTransform *blend=NULL;
    ID2D1OffsetTransform *move=NULL;
    ID2D1BorderTransform *edge=NULL;
    ID2D1BoundsAdjustmentTransform *box=NULL;
    D2D1_BLEND_DESCRIPTION desc={D2D1_BLEND_ONE,D2D1_BLEND_INV_SRC_ALPHA,D2D1_BLEND_OPERATION_ADD,
        D2D1_BLEND_ONE,D2D1_BLEND_INV_SRC_ALPHA,D2D1_BLEND_OPERATION_ADD,{0}};
    D2D1_POINT_2L by={5,7};
    D2D1_RECT_L bounds={-4,-6,41,42};
    HRESULT hr;
    STEP("blend",CALL(ctx,CreateBlendTransform,3,&desc,&blend));
    STEP("move",CALL(ctx,CreateOffsetTransform,by,&move));
    STEP("edge",CALL(ctx,CreateBorderTransform,D2D1_EXTEND_MODE_WRAP,D2D1_EXTEND_MODE_MIRROR,&edge));
    STEP("box",CALL(ctx,CreateBoundsAdjustmentTransform,&bounds,&box));
    Node *nodes[]={(Node *)blend,(Node *)move,(Node *)edge,(Node *)box};
    for (UINT i=0;i<4;i++) {
        STEP("add",CALL(graph,AddNode,nodes[i]));
        if (i) STEP("connect",CALL(graph,ConnectNode,nodes[i-1],nodes[i],0));
    }
    for (UINT i=0;i<3;i++) STEP("input",CALL(graph,ConnectToEffectInput,i,nodes[0],i));
    STEP("output",CALL(graph,SetOutputNode,nodes[3]));
done:
    DROP(box); DROP(edge); DROP(move); DROP(blend);
    return hr;
}

static HRESULT WINAPI initialize(Impl *self,Context *ctx,Graph *graph) {
    enum How k=((Effect *)self)->kind;
    GUID inner=guid(k==DEEP ? MIDDLE : LEAF);
    Node *n[4]={0};
    ID2D1Effect *e[4]={0};
    UINT num=k==DIAMOND ? 4 : k==OCCUPIED ? 3 : k==REMOVE || k==SWITCH || k==CYCLE ? 2 : 1;
    HRESULT hr=S_OK;
    if (k==TRIPLE || k==COMPUTE) return shader_node(ctx,graph,k==COMPUTE);
    if (k==MIXED) return mixed(ctx,graph);
    for (UINT i=0;i<num;i++) {
        const CLSID *id=k==MIDDLE || k==DEEP ? &inner : i==3 ? &CLSID_D2D1Composite : &CLSID_D2D1ColorMatrix;
        STEP("effect",CALL(ctx,CreateEffect,id,&e[i]));
        if (id==&CLSID_D2D1ColorMatrix)
            STEP("matrix",matrix(e[i],i==0?.25f:1,i==1?.5f:1,i==2?.75f:1));
        STEP("node",CALL(ctx,CreateTransformNodeFromEffect,e[i],&n[i]));
        STEP("add",CALL(graph,AddNode,n[i]));
    }
    if (k==CYCLE) {
        STEP("ab",CALL(graph,ConnectNode,n[0],n[1],0));
        say("ba",CALL(graph,ConnectNode,n[1],n[0],0));
    } else {
        STEP("input",CALL(graph,ConnectToEffectInput,0,n[0],0));
        if (k==DIAMOND) {
            STEP("ab",CALL(graph,ConnectNode,n[0],n[1],0));
            STEP("ac",CALL(graph,ConnectNode,n[0],n[2],0));
            STEP("bd",CALL(graph,ConnectNode,n[1],n[3],0));
            STEP("cd",CALL(graph,ConnectNode,n[2],n[3],1));
        } else if (k==OCCUPIED) {
            STEP("input2",CALL(graph,ConnectToEffectInput,0,n[1],0));
            STEP("ac",CALL(graph,ConnectNode,n[0],n[2],0));
            say("bc",CALL(graph,ConnectNode,n[1],n[2],0));
        } else if (num==2) STEP("ab",CALL(graph,ConnectNode,n[0],n[1],0));
    }
    STEP("output",CALL(graph,SetOutputNode,n[num-1]));
    if (k==CHANGE) {
        kept=e[0];
        IUnknown_AddRef((IUnknown *)kept);
    }
    if (k==REMOVE || k==SWITCH) {
        editing=graph;
        first=n[0];
        IUnknown_AddRef((IUnknown *)editing);
        IUnknown_AddRef((IUnknown *)first);
    }
done:
    for (UINT i=0;i<num;i++) { DROP(n[i]); DROP(e[i]); }
    return hr;
}
static HRESULT WINAPI prepare(Impl *self,D2D1_CHANGE_TYPE change) {
    printf("%s/prepare/%s\t%d\n",names[how],names[((Effect *)self)->kind],change);
    return S_OK;
}
static HRESULT WINAPI graph_changed(Impl *self,Graph *g) { (void)self; (void)g; return E_NOTIMPL; }
static ULONG WINAPI add_effect(IUnknown *p) { return InterlockedIncrement(&((Effect *)p)->refs); }
static ULONG WINAPI drop_effect(IUnknown *p) {
    ULONG refs=InterlockedDecrement(&((Effect *)p)->refs);
    if (!refs) free(p);
    return refs;
}
static HRESULT WINAPI query_effect(IUnknown *p,REFIID id,void **out) {
    *out=NULL;
    if (!IsEqualIID(id,&IID_IUnknown) && !IsEqualIID(id,&IID_ID2D1EffectImpl)) return E_NOINTERFACE;
    *out=p;
    add_effect(p);
    return S_OK;
}
static ID2D1EffectImplVtbl methods={{query_effect,add_effect,drop_effect},initialize,prepare,graph_changed};
static HRESULT create(IUnknown **out,enum How which) {
    Effect *fx=calloc(1,sizeof *fx);
    if (!fx) return E_OUTOFMEMORY;
    fx->impl.lpVtbl=&methods; fx->refs=1; fx->kind=which;
    *out=(IUnknown *)fx;
    return S_OK;
}
static HRESULT WINAPI new_effect(IUnknown **out) { return create(out,how); }
static HRESULT WINAPI leaf(IUnknown **out) { return create(out,LEAF); }
static HRESULT WINAPI middle(IUnknown **out) { return create(out,MIDDLE); }

static HRESULT enrol(const GUID *id, UINT n, PD2D1_EFFECT_FACTORY make_it) {
    WCHAR xml[1024];
    swprintf(xml,ARRAYSIZE(xml),
        L"<?xml version='1.0'?><Effect>"
        L"<Property name='DisplayName' type='string' value='Nest'/><Property name='Author' type='string' value='Nest'/>"
        L"<Property name='Category' type='string' value='Test'/><Property name='Description' type='string' value='Test'/>"
        L"<Inputs><Input name='A'/>%ls</Inputs></Effect>",n==3 ? L"<Input name='B'/><Input name='C'/>" : L"");
    return CALL(factory,RegisterEffectFromString,id,xml,NULL,0,make_it);
}

static void paint(ID2D1Effect *e, const char *phase) {
    char key[64];
    D2D1_RECT_F r={0};
    ID2D1Image *image=NULL;
    snprintf(key,sizeof key,"%s/%s",names[how],phase);
    CALL(e,GetOutput,&image);
    if (!image) { printf("%s/output\tnull\n",key); return; }
    HRESULT hr=CALL(dc,GetImageLocalBounds,image,&r);
    printf("%s/bounds\t%08lx %g %g %g %g\n",key,hr,r.left,r.top,r.right,r.bottom);
    begin();
    draw(image,16,16,NULL,0);
    readback(key,end(key));
    DROP(image);
}

int main(void) {
    BOOL ready=start() && surfaces("nest",DXGI_FORMAT_B8G8R8A8_UNORM);
    for (how=LEAF; ready && how<HOWS; how++) {
        UINT n=how==TRIPLE || how==MIXED ? 3 : 1;
        GUID id=guid(how);
        ID2D1Effect *e=NULL;
        say("register",enrol(&id,n,how==LEAF ? leaf : how==MIDDLE ? middle : new_effect));
        if (how<DEEP) continue;
        HRESULT hr=CALL(dc,CreateEffect,&id,&e);
        say("create",hr);
        if (SUCCEEDED(hr) && e) {
            for (UINT i=0;i<n;i++) CALL(e,SetInput,i,(ID2D1Image *)input[i%2],TRUE);
            paint(e,"first");
            if (how==CHANGE && kept) say("change",matrix(kept,1,0,1));
            if (how==REMOVE && editing) say("remove",CALL(editing,RemoveNode,first));
            if (how==SWITCH && editing) say("switch",CALL(editing,SetOutputNode,first));
            if (kept || editing) paint(e,"second");
        }
        DROP(first); first=NULL;
        DROP(editing); editing=NULL;
        DROP(kept); kept=NULL;
        DROP(e);
        fflush(stdout);
    }
    if (dc) cleanup();
    return finish();
}
