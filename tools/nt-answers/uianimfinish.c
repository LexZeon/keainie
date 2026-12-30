// SPDX-License-Identifier: MIT
// 依据 Microsoft Learn 的 Finish、GetCurve、AddCubic。第二卷 1056～1073
// 只有半秒直线的八段。改变截止时间和过渡类型，核对分段数和手推帧。
// gcc -O1 -static uianimfinish.c -lole32 -luuid -o uianimfinish.exe
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <uianimation.h>
#include <dcompanimation.h>
#include <stdio.h>

typedef IDCompositionAnimation Curve;
#define call(p,f,...) ((p)->lpVtbl->f(p, ##__VA_ARGS__))
#define drop(p) do { if (p) call(p,Release); } while (0)
#define need(expr) do { hr=(expr); if (FAILED(hr)) { printf("%s %08lx\n",#expr,hr); goto done; } } while (0)

static LONG refs;
static ULONG WINAPI add(Curve *p) { return InterlockedIncrement(&refs)+1; }
static ULONG WINAPI release(Curve *p) { return InterlockedDecrement(&refs)+1; }
static HRESULT WINAPI query(Curve *p,REFIID iid,void **out)
{
    if (!out) return E_POINTER;
    *out=NULL;
    if (!IsEqualIID(iid,&IID_IUnknown) && !IsEqualIID(iid,&IID_IDCompositionAnimation)) return E_NOINTERFACE;
    *out=p;
    add(p);
    return S_OK;
}
static HRESULT WINAPI reset(Curve *p) { puts("reset"); return S_OK; }
static HRESULT WINAPI absolute(Curve *p,LARGE_INTEGER t)
{ printf("absolute zero=%d\n",t.QuadPart==0); return S_OK; }
static HRESULT WINAPI cubic(Curve *p,double t,float x,float v,float a,float b)
{ printf("cubic %.12g %.9g %.9g %.9g %.9g\n",t,x,v,a,b); return S_OK; }
static HRESULT WINAPI sine(Curve *p,double t,float x,float a,float w,float phase)
{ printf("sine %.12g %.9g %.9g %.9g %.9g\n",t,x,a,w,phase); return S_OK; }
static HRESULT WINAPI repeat(Curve *p,double t,double d)
{ printf("repeat %.12g %.12g\n",t,d); return S_OK; }
static HRESULT WINAPI end(Curve *p,double t,float x)
{ printf("end %.12g %.9g\n",t,x); return S_OK; }
static IDCompositionAnimationVtbl vt={query,add,release,reset,absolute,cubic,sine,repeat,end};
static Curve curve={&vt};

static void sample(IUIAnimationTransitionLibrary2 *l,int kind,double deadline)
{
    IUIAnimationManager2 *m=NULL;
    IUIAnimationVariable2 *v=NULL;
    IUIAnimationStoryboard2 *b=NULL;
    IUIAnimationTransition2 *t=NULL,*tail=NULL;
    HRESULT hr;
    int i;
    printf("kind=%d deadline=%g\n",kind,deadline);
    need(CoCreateInstance(&CLSID_UIAnimationManager2,NULL,CLSCTX_INPROC_SERVER,
                          &IID_IUIAnimationManager2,(void **)&m));
    need(call(m,SetAnimationMode,UI_ANIMATION_MODE_ENABLED));
    need(call(m,CreateAnimationVariable,1,&v));
    need(call(m,CreateStoryboard,&b));
    if (kind==1) need(call(l,CreateCubicTransition,2,5,-1,&t));
    else if (kind==2) need(call(l,CreateLinearTransition,1,3,&t));
    else need(call(l,CreateLinearTransition,2,5,&t));
    need(call(b,AddTransition,v,t));
    if (kind==2)
    {
        need(call(l,CreateLinearTransition,1,5,&tail));
        need(call(b,AddTransition,v,tail));
    }
    need(call(b,Schedule,0,NULL));
    need(call(m,Update,.5,NULL));
    need(call(b,Finish,deadline));
    for (i=0;i<=8;i++)
    {
        double x=-99,now=.5+deadline*i/8;
        if (i) need(call(m,Update,now,NULL));
        need(call(v,GetValue,&x));
        printf("time=%.12g x=%.12g\n",now,x);
        if (i==0 || i==3) printf("curve=%08lx\n",call(v,GetCurve,&curve));
    }
done:
    if (m) call(m,Shutdown);
    drop(tail); drop(t); drop(b); drop(v); drop(m);
    printf("refs=%ld\n",refs);
}
int main(void)
{
    IUIAnimationTransitionLibrary2 *l=NULL;
    HRESULT hr=CoInitialize(NULL);
    if (FAILED(hr)) return 1;
    need(CoCreateInstance(&CLSID_UIAnimationTransitionLibrary2,NULL,CLSCTX_INPROC_SERVER,
                          &IID_IUIAnimationTransitionLibrary2,(void **)&l));
    sample(l,0,.125);
    sample(l,0,.5);
    sample(l,0,1);
    sample(l,1,.5);
    sample(l,2,.5);
done:
    drop(l);
    CoUninitialize();
    return FAILED(hr) || refs!=0;
}
