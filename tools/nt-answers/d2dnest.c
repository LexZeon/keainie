// SPDX-License-Identifier: MIT
// Learn「ID2D1EffectContext::CreateTransformNodeFromEffect」：自己写的特效里拿别的特效当节点。
// 每种摆法登记成一个特效，印建节点的返回值、节点认得哪些接口、外框和画出来的像素。
// gcc -O2 -static d2dnest.c -o d2dnest.exe -ld2d1 -ld3d11 -ldxguid -lole32 -ld3dcompiler
#define D2D_COUNT_COVERAGE
#include "d2dpixels.h"
#include "d2dauthor.h"

enum How { ONE, SINGLE, CHAIN, PAIR, TWICE, FLOOD, BLUR, INNER, PRESET, LATE, OFFSET, GROW, FROMDC, SAMENODE,
           BARE, HOWS };
static const char *names[] = {"one","single","chain","pair","twice","flood","blur","inner","preset","late",
    "offset","grow","fromdc","samenode","bare"};
static enum How how;
typedef struct { ID2D1EffectImpl impl; LONG refs; ID2D1Effect *kept; enum How how; } Effect;

static GUID guid(UINT n) {
    GUID id={0x5b1f2a30,0x7c11,0x4e0b,{0x9a,0x10,0x44,0x3e,0x5d,0x21,0x60,0}};
    id.Data4[7]=(BYTE)n;
    return id;
}
static void say(const char *what, HRESULT hr) { printf("%s/%s\t%08lx\n",names[how],what,hr); }

static void matrix(ID2D1Effect *e, float r, float g, float b) {
    D2D1_MATRIX_5X4_F m={{{r,0,0,0, 0,g,0,0, 0,0,b,0, 0,0,0,1, 0,0,0,0}}};
    CALL(e,SetValue,D2D1_COLORMATRIX_PROP_COLOR_MATRIX,D2D1_PROPERTY_TYPE_MATRIX_5X4,(BYTE *)&m,sizeof m);
}

// 节点认得哪些接口、几个输入、特效的引用数怎么变
static void inspect(ID2D1Effect *e, Node *node) {
    static const struct { const char *name; const IID *id; } ids[]={
        {"TransformNode",&IID_ID2D1TransformNode},{"Transform",&IID_ID2D1Transform},
        {"DrawTransform",&IID_ID2D1DrawTransform},{"ConcreteTransform",&IID_ID2D1ConcreteTransform},
        {"Effect",&IID_ID2D1Effect},{"Image",&IID_ID2D1Image},{"OffsetTransform",&IID_ID2D1OffsetTransform},
        {"Unknown",&IID_IUnknown}};
    printf("%s/inputs\t%u\n",names[how],CALL(node,GetInputCount));
    for (UINT i=0; i<ARRAYSIZE(ids); i++) {
        IUnknown *p=NULL;
        HRESULT hr=IUnknown_QueryInterface((IUnknown *)node,ids[i].id,(void **)&p);
        printf("%s/query/%s\t%08lx same=%d effect=%d\n",names[how],ids[i].name,hr,
               p==(IUnknown *)node,p==(IUnknown *)e);
        DROP(p);
    }
}

static HRESULT make(Context *ctx, const CLSID *id, ID2D1Effect **e, Node **node) {
    HRESULT hr=how==FROMDC ? CALL(dc,CreateEffect,id,e) : CALL(ctx,CreateEffect,id,e);
    say("CreateEffect",hr);
    if (FAILED(hr)) return hr;
    if (how==BARE) return hr;
    hr=CALL(ctx,CreateTransformNodeFromEffect,*e,node);
    say("CreateTransformNodeFromEffect",hr);
    return hr;
}

static HRESULT WINAPI initialize(ID2D1EffectImpl *self, Context *ctx, Graph *graph) {
    Effect *fx=(Effect *)self;
    ID2D1Effect *a=NULL, *b=NULL;
    Node *na=NULL, *nb=NULL;
    HRESULT hr=S_OK;
    enum How was=how;
    GUID nested=guid(ONE);
    how=fx->how;
#define TRY(x) do { if (FAILED(hr=(x))) goto done; } while (0)
#define STEP(method,...) do { hr=CALL(graph,method,__VA_ARGS__); say(#method,hr); if (FAILED(hr)) goto done; } while (0)
    TRY(make(ctx,how==PAIR ? &CLSID_D2D1Composite : how==FLOOD ? &CLSID_D2D1Flood : how==BLUR ? &CLSID_D2D1GaussianBlur :
             how==INNER ? &nested : how==GROW ? &CLSID_D2D1Composite : &CLSID_D2D1ColorMatrix,&a,&na));
    if (how==BARE) {
        // 空的、放掉以后再建、同一个特效建两回
        hr=CALL(ctx,CreateTransformNodeFromEffect,a,&na); say("first",hr);
        Node *again=NULL;
        say("again",CALL(ctx,CreateTransformNodeFromEffect,a,&again));
        printf("bare/same\t%d\n",na==again);
        DROP(again);
        goto done;
    }
    if (how==ONE) inspect(a,na);
    if (how!=PAIR && how!=FLOOD && how!=BLUR && how!=INNER && how!=GROW) matrix(a,1,.5f,.25f);
    if (how==PRESET) CALL(a,SetInput,0,(ID2D1Image *)input[1],TRUE);
    if (how==BLUR) { float s=2.5f; CALL(a,SetValue,0,D2D1_PROPERTY_TYPE_FLOAT,(BYTE *)&s,sizeof s); }
    if (how==FLOOD) { D2D1_VECTOR_4F c={.5f,0,0,.5f}; CALL(a,SetValue,0,D2D1_PROPERTY_TYPE_VECTOR4,(BYTE *)&c,sizeof c); }
    if (how==GROW) {
        say("SetInputCount",CALL(a,SetInputCount,3));
        printf("grow/inputs\t%u effect %u\n",CALL(na,GetInputCount),CALL(a,GetInputCount));
    }
    if (how==LATE) { IUnknown_AddRef((IUnknown *)a); fx->kept=a; }
    if (how==SINGLE) { STEP(SetSingleTransformNode,na); goto done; }
    STEP(AddNode,na);
    if (how==SAMENODE) say("AddNode2",CALL(graph,AddNode,na));
    if (how==CHAIN || how==TWICE || how==FLOOD) {
        const CLSID *id=how==CHAIN ? &CLSID_D2D1ColorMatrix : &CLSID_D2D1Composite;
        TRY(make(ctx,id,&b,&nb));
        if (how==CHAIN) matrix(b,.25f,1,1);
        STEP(AddNode,nb);
        if (how==FLOOD) { STEP(ConnectNode,na,nb,0); STEP(ConnectToEffectInput,0,nb,1); }
        else {
            STEP(ConnectToEffectInput,0,na,0);
            STEP(ConnectNode,na,nb,0);
            // 同一个输入口用两回：真的只留最后一个还是两个都接
            if (how==TWICE) STEP(ConnectToEffectInput,0,nb,1);
        }
        STEP(SetOutputNode,nb);
        goto done;
    }
    if (how==OFFSET) {
        ID2D1OffsetTransform *move=NULL;
        D2D1_POINT_2L by={5,7};
        TRY(CALL(ctx,CreateOffsetTransform,by,&move));
        nb=(Node *)move;
        STEP(AddNode,nb);
        STEP(ConnectToEffectInput,0,nb,0);
        STEP(ConnectNode,nb,na,0);
        STEP(SetOutputNode,na);
        goto done;
    }
    STEP(ConnectToEffectInput,0,na,0);
    if (how==PAIR || how==GROW) STEP(ConnectToEffectInput,1,na,1);
    STEP(SetOutputNode,na);
done:
    // 节点自己拿住特效：这里都放掉，画的时候还得在
    DROP(na); DROP(nb); DROP(a); DROP(b);
    how=was;
    return hr;
}
static HRESULT WINAPI prepare(ID2D1EffectImpl *self, D2D1_CHANGE_TYPE change) {
    Effect *fx=(Effect *)self;
    printf("%s/prepare\t%d\n",names[fx->how],change);
    if (fx->kept) matrix(fx->kept,0,1,0);
    return S_OK;
}
static HRESULT WINAPI graph_changed(ID2D1EffectImpl *self, Graph *graph) { (void)self; (void)graph; return E_NOTIMPL; }
static ULONG WINAPI add_effect(IUnknown *p) { return InterlockedIncrement(&((Effect *)p)->refs); }
static ULONG WINAPI drop_effect(IUnknown *p) {
    Effect *fx=(Effect *)p;
    ULONG n=InterlockedDecrement(&fx->refs);
    if (!n) { DROP(fx->kept); free(fx); }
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
static HRESULT create(IUnknown **out, enum How which) {
    Effect *fx=calloc(1,sizeof *fx);
    if (!fx) return E_OUTOFMEMORY;
    fx->impl.lpVtbl=&methods; fx->refs=1; fx->how=which;
    *out=(IUnknown *)fx;
    return S_OK;
}
static HRESULT WINAPI new_effect(IUnknown **out) { return create(out,how); }
static HRESULT WINAPI new_one(IUnknown **out) { return create(out,ONE); }

static HRESULT enrol(const GUID *id, UINT n, PD2D1_EFFECT_FACTORY make_it) {
    WCHAR xml[1024];
    swprintf(xml,ARRAYSIZE(xml),
        L"<?xml version='1.0'?><Effect>"
        L"<Property name='DisplayName' type='string' value='Nest'/><Property name='Author' type='string' value='Nest'/>"
        L"<Property name='Category' type='string' value='Test'/><Property name='Description' type='string' value='Test'/>"
        L"<Inputs><Input name='A'/>%ls</Inputs></Effect>",n==2 ? L"<Input name='B'/>" : L"");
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
    GUID one=guid(ONE);
    if (factory) say("RegisterOne",enrol(&one,1,new_one));
    for (how=ONE; factory && ready && how<HOWS; how++) {
        GUID id=guid(how);
        ID2D1Effect *e=NULL;
        UINT n=how==PAIR || how==GROW ? 2 : 1;
        if (how!=ONE) say("Register",enrol(&id,n,new_effect));
        HRESULT hr=CALL(dc,CreateEffect,&id,&e);
        say("Create",hr);
        if (SUCCEEDED(hr) && e) {
            for (UINT j=0; j<n; j++) CALL(e,SetInput,j,(ID2D1Image *)input[j],TRUE);
            paint(e,"first");
            CALL(e,SetInput,0,(ID2D1Image *)input[1],TRUE);
            paint(e,"other");
        }
        DROP(e);
        fflush(stdout);
    }
    how=ONE;
    if (dc) cleanup();
    return finish();
}
