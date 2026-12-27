/* SPDX-License-Identifier: MIT
 * Learn：Windows.UI.Composition、ICompositorInterop。WinRT 的 ABI 照 Wine 的
 * windows.ui.composition.idl。没有把 DesktopWindowTarget 当成它的基类指针。
 */
#include "composition-probe.h"
#define WIDL_using_Windows_UI_Composition
#define WIDL_using_Windows_Foundation
#define WIDL_using_Windows_Foundation_Numerics
#define WIDL_using_Windows_System
#define WIDL_using_Windows_UI
#include "winstring.h"
#include "roapi.h"
#include "dispatcherqueue.h"
#include "windows.ui.composition.interop.h"

/* Learn：Using the Visual Layer with WPF，ICompositorDesktopInterop 的编号与第一个方法。 */
static const GUID desktop_id={0x29e691fa,0x4567,0x4dca,{0xb3,0x19,0xd0,0xf2,0x07,0xeb,0x68,0x07}};
typedef struct Desktop Desktop;
typedef struct {
    IUnknownVtbl base;
    HRESULT (WINAPI *CreateDesktopWindowTarget)(Desktop *,HWND,BOOL,IInspectable **);
} DesktopVtbl;
struct Desktop { const DesktopVtbl *lpVtbl; };

static HSTRING string(const WCHAR *text)
{
    HSTRING value=NULL;
    HR(WindowsCreateString(text,wcslen(text),&value));
    return value;
}
static void ids(const char *name,void *p)
{
    IInspectable *obj=p;
    IID *list=NULL;
    ULONG n=0,k;
    if (!p) return;
    references(name,p);
    if (SUCCEEDED(CALL(obj,GetIids,&n,&list))) for (k=0;k<n;k++) {
        WCHAR text[40]={0};
        IUnknown *u=NULL;
        StringFromGUID2(&list[k],text,40);
        printf("%s %ls ",name,text);
        CALL(obj,QueryInterface,&list[k],(void **)&u);
        DROP(u);
    }
    CoTaskMemFree(list);
}
#define IDS(p) ids(#p,p)

static void registry(void)
{
    static const char *names[]={"Windows.System.DispatcherQueue","Windows.System.DispatcherQueueController",
        "Windows.System.DispatcherQueueTimer","Windows.System.DispatcherQueueShutdownStartingEventArgs",
        "Windows.UI.Composition.Compositor","Windows.UI.Composition.Desktop.DesktopWindowTarget",
        "Windows.UI.Composition.ContainerVisual","Windows.UI.Composition.SpriteVisual",
        "Windows.UI.Composition.CompositionColorBrush","Windows.UI.Composition.CompositionSurfaceBrush",
        "Windows.UI.Composition.CompositionEffectBrush","Windows.UI.Composition.ExpressionAnimation",
        "Windows.UI.Composition.ScalarKeyFrameAnimation","Windows.UI.Composition.CompositionScopedBatch"};
    static const char *values[]={"DllPath","Threading","TrustLevel"};
    unsigned i,j;
    for (i=0;i<ARRAYSIZE(names);i++) {
        char path[256];
        HKEY key;
        LONG rc;
        sprintf(path,"SOFTWARE\\Microsoft\\WindowsRuntime\\ActivatableClassId\\%s",names[i]);
        rc=RegOpenKeyExA(HKEY_LOCAL_MACHINE,path,0,KEY_QUERY_VALUE,&key);
        printf("%s %ld\n",names[i],rc);
        if (rc) continue;
        for (j=0;j<ARRAYSIZE(values);j++) {
            union { DWORD d; char s[1025]; } data={0};
            DWORD type=0,len=sizeof(data.s)-1;
            rc=RegQueryValueExA(key,values[j],NULL,&type,(BYTE *)&data,&len);
            printf("%s %ld type %lu",values[j],rc,type);
            if (!rc && type==REG_DWORD) printf(" %lu",data.d);
            if (!rc && (type==REG_SZ || type==REG_EXPAND_SZ)) printf(" %s",data.s);
            puts("");
        }
        RegCloseKey(key);
    }
}

static void defaults(IVisual *v)
{
    Vector2 size={0},anchor={0};
    Vector3 offset={0},scale={0},center={0};
    boolean visible=0;
    float opacity=0,rotation=0;
    ICompositionClip *clip=NULL;
    CompositionBorderMode border=0;
    CompositionCompositeMode composite=0;
    CALL(v,get_Size,&size); CALL(v,get_AnchorPoint,&anchor); CALL(v,get_Offset,&offset);
    CALL(v,get_Scale,&scale); CALL(v,get_CenterPoint,&center); CALL(v,get_Opacity,&opacity);
    CALL(v,get_IsVisible,&visible); CALL(v,get_RotationAngle,&rotation); CALL(v,get_Clip,&clip);
    CALL(v,get_BorderMode,&border); CALL(v,get_CompositeMode,&composite);
    printf("size %g %g anchor %g %g offset %g %g %g scale %g %g %g center %g %g %g\n",
        size.X,size.Y,anchor.X,anchor.Y,offset.X,offset.Y,offset.Z,scale.X,scale.Y,scale.Z,center.X,center.Y,center.Z);
    printf("opacity %g visible %d angle %g clip %d border %d composite %d\n",opacity,visible,rotation,!!clip,border,composite);
    DROP(clip);
}

static void set_brush(ISpriteVisual *sprite,void *obj)
{
    ICompositionBrush *brush=NULL;
    if (obj && SUCCEEDED(QI(obj,ICompositionBrush,brush))) {
        CALL(sprite,put_Brush,brush);
        REF(brush); DROP(brush);
    }
}

static void surfaces(HWND w,ICompositor *c,ISpriteVisual *sprite)
{
    ICompositorInterop *interop=NULL;
    ICompositionGraphicsDevice *device=NULL;
    ICompositionSurface *surface=NULL;
    ICompositionSurfaceBrush *brush=NULL;
    IDXGISwapChain1 *sc=NULL;
    HANDLE h=NULL;
    int k;
    if (FAILED(QI(c,ICompositorInterop,interop))) return;
    if (!graphics()) goto end;
    for (k=0;k<3;k++) {
        IUnknown *input=k==0?(IUnknown *)dx:k==1?(IUnknown *)d2d:NULL;
        printf("graphics %d\n",k);
        CALL(interop,CreateGraphicsDevice,input,&device);
        IDS(device); DROP(device);
    }
    for (k=0;k<2;k++) {
        if (k) h=surface_handle();
        sc=chain(NULL,h);
        if (k) CALL(interop,CreateCompositionSurfaceForHandle,h,&surface);
        else CALL(interop,CreateCompositionSurfaceForSwapChain,(IUnknown *)sc,&surface);
        IDS(surface);
        if (surface && SUCCEEDED(CALL(c,CreateSurfaceBrushWithSurface,surface,&brush))) {
            CompositionStretch stretch=0;
            CompositionBitmapInterpolationMode interpolation=0;
            float x=0,y=0;
            IDS(brush);
            CALL(brush,get_Stretch,&stretch); CALL(brush,get_BitmapInterpolationMode,&interpolation);
            CALL(brush,get_HorizontalAlignmentRatio,&x); CALL(brush,get_VerticalAlignmentRatio,&y);
            printf("stretch %d interpolation %d ratios %g %g\n",stretch,interpolation,x,y);
            set_brush(sprite,brush);
            pixels(w,k?"handle":"chain");
            CALL(sprite,put_Brush,NULL);
        }
        DROP(brush); DROP(surface); DROP(sc);
        if (h) CloseHandle(h);
    }
end:
    release_graphics();
    DROP(interop);
}

/* Learn：CompositionScopedBatch.Completed。记录事件和 End、采样的相对次序。 */
typedef ITypedEventHandler_IInspectable_CompositionBatchCompletedEventArgs BatchHandler;
static LONG batch_refs=1,batch_finished;
static ULONG WINAPI batch_add(BatchHandler *h) { return InterlockedIncrement(&batch_refs); }
static ULONG WINAPI batch_release(BatchHandler *h) { return InterlockedDecrement(&batch_refs); }
static HRESULT WINAPI batch_qi(BatchHandler *h,REFIID iid,void **out)
{
    *out=NULL;
    if (!IsEqualIID(iid,&IID_IUnknown) && !IsEqualIID(iid,&IID_IAgileObject) &&
        !IsEqualIID(iid,&IID_ITypedEventHandler_IInspectable_CompositionBatchCompletedEventArgs))
        return E_NOINTERFACE;
    *out=h;
    batch_add(h);
    return S_OK;
}
static HRESULT WINAPI batch_complete(BatchHandler *h,IInspectable *sender,ICompositionBatchCompletedEventArgs *args)
{
    puts("batch completed");
    InterlockedExchange(&batch_finished,1);
    return S_OK;
}
static const ITypedEventHandler_IInspectable_CompositionBatchCompletedEventArgsVtbl batch_vt={
    batch_qi,batch_add,batch_release,batch_complete
};
static BatchHandler callback={&batch_vt};

static void animations(HWND w,ICompositor *c,IVisual *v,IVisual *root)
{
    static const WCHAR *expr[]={L"0.5",L"Clamp(k * 2, 0, 1)",L"parent.Opacity * 0.75",
        L"Vector3(parent.Size.X / 4, 8, 0)"};
    ICompositionObject *obj=NULL,*parent=NULL;
    ICompositionScopedBatch *batch=NULL;
    ICompositionCommitBatch *commit=NULL;
    EventRegistrationToken token={0};
    BOOL subscribed=FALSE;
    IScalarKeyFrameAnimation *keys=NULL;
    ICompositionAnimation *anim=NULL;
    HSTRING opacity=string(L"Opacity"),offset=string(L"Offset"),k=string(L"k"),ref=string(L"parent");
    unsigned j;
    boolean active=0,ended=0;
    if (FAILED(QI(v,ICompositionObject,obj)) || FAILED(QI(root,ICompositionObject,parent))) goto end;
    for (j=0;j<ARRAYSIZE(expr);j++) {
        IExpressionAnimation *e=NULL;
        HSTRING s=string(expr[j]),prop=j==3?offset:opacity;
        printf("expression %ls\n",expr[j]);
        CALL(c,CreateExpressionAnimationWithExpression,s,&e);
        IDS(e);
        if (e && SUCCEEDED(QI(e,ICompositionAnimation,anim))) {
            CALL(anim,SetScalarParameter,k,0.125f);
            CALL(anim,SetReferenceParameter,ref,parent);
            CALL(obj,StartAnimation,prop,anim);
            pixels(w,"expression");
            CALL(obj,StopAnimation,prop);
            DROP(anim);
        }
        DROP(e); WindowsDeleteString(s);
    }
    CALL(c,CreateScopedBatch,CompositionBatchTypes_Animation,&batch);
    IDS(batch);
    if (batch) {
        CALL(batch,get_IsActive,&active); CALL(batch,get_IsEnded,&ended);
        printf("batch %d %d\n",active,ended);
        subscribed=SUCCEEDED(CALL(batch,add_Completed,&callback,&token));
        CALL(batch,Suspend); CALL(batch,Resume);
    }
    CALL(c,CreateScalarKeyFrameAnimation,&keys);
    IDS(keys);
    if (keys && SUCCEEDED(QI(keys,ICompositionAnimation,anim))) {
        CALL(keys,InsertKeyFrame,0.f,0.f); CALL(keys,InsertKeyFrame,1.f,1.f);
        CALL(obj,StartAnimation,opacity,anim);
    }
    if (batch) {
        CALL(batch,End); CALL(batch,get_IsEnded,&ended);
        printf("ended %d\n",ended);
    }
    CALL(c,GetCommitBatch,CompositionBatchTypes_Animation,&commit);
    IDS(commit);
    if (commit) {
        CALL(commit,get_IsActive,&active); CALL(commit,get_IsEnded,&ended);
        printf("commit %d %d\n",active,ended);
    }
    pixels(w,"keys");
    if (subscribed) {
        ULONGLONG until=GetTickCount64()+4000;
        while (!InterlockedCompareExchange(&batch_finished,0,0) && GetTickCount64()<until) settle(80);
        CALL(batch,remove_Completed,token);
        printf("batch observed %ld\n",batch_finished);
    } else settle(1200);
    pixels(w,"settled");
    CALL(obj,StopAnimation,opacity);
end:
    DROP(commit); DROP(anim); DROP(keys); DROP(batch); DROP(parent); DROP(obj);
    WindowsDeleteString(opacity); WindowsDeleteString(offset); WindowsDeleteString(k); WindowsDeleteString(ref);
}

static void run(ICompositor *c,const char *mode)
{
    HWND w=scene(mode,0,FALSE);
    Desktop *desktop=NULL;
    IInspectable *window=NULL;
    ICompositionTarget *target=NULL;
    IContainerVisual *container=NULL;
    IVisualCollection *children=NULL;
    IVisual *root=NULL,*v=NULL,*old=NULL;
    ISpriteVisual *sprite=NULL;
    ICompositionBrush *initial=NULL;
    ICompositionColorBrush *brush=NULL;
    IInsetClip *inset=NULL;
    ICompositionClip *clip=NULL;
    Vector2 size={96,96},sprite_size={64,64};
    Vector3 offset={8,8,0};
    Color color={0},red={255,255,0,0};
    INT32 count=0;
    if (!w) return;
    if (SUCCEEDED(CALL(c,QueryInterface,&desktop_id,(void **)&desktop))) {
        CALL(desktop,CreateDesktopWindowTarget,w,TRUE,&window);
        IDS(window);
        if (window) QI(window,ICompositionTarget,target);
    }
    CALL(c,CreateContainerVisual,&container); CALL(c,CreateSpriteVisual,&sprite);
    IDS(container); IDS(sprite);
    if (!container || !sprite || FAILED(QI(container,IVisual,root)) || FAILED(QI(sprite,IVisual,v))) goto end;
    defaults(root); defaults(v);
    CALL(root,put_Size,size); CALL(v,put_Size,sprite_size); CALL(v,put_Offset,offset);
    CALL(sprite,get_Brush,&initial); printf("initial brush %d\n",!!initial); DROP(initial);
    if (SUCCEEDED(CALL(c,CreateColorBrush,&brush))) {
        IDS(brush); CALL(brush,get_Color,&color);
        printf("argb %02x%02x%02x%02x\n",color.A,color.R,color.G,color.B);
        CALL(brush,put_Color,red); set_brush(sprite,brush);
    }
    if (SUCCEEDED(CALL(container,get_Children,&children))) {
        CALL(children,get_Count,&count); printf("children %d\n",count);
        CALL(children,InsertAtTop,v); REF(v);
    }
    if (target) {
        CALL(target,get_Root,&old);
        printf("initial root %d\n",!!old);
        DROP(old);
        CALL(target,put_Root,root);
    }
    pixels(w,"red");
    if (!strcmp(mode,"clip") && SUCCEEDED(CALL(c,CreateInsetClip,&inset))) {
        float left=0;
        IDS(inset); CALL(inset,get_LeftInset,&left); printf("left %g\n",left);
        CALL(inset,put_LeftInset,16.f);
        if (SUCCEEDED(QI(inset,ICompositionClip,clip))) CALL(v,put_Clip,clip);
        pixels(w,"clip");
    }
    if (!strcmp(mode,"surface")) surfaces(w,c,sprite);
    if (!strcmp(mode,"animation")) animations(w,c,v,root);
    if (!strcmp(mode,"implicit") || !strcmp(mode,"effect")) {
        /* Learn：隐式动画和效果图需要 Wine IDL 尚无的接口。真机端用系统 SDK 的类型投影取编号。 */
        typedef HRESULT (__cdecl *Extra)(ICompositor *,ISpriteVisual *,BOOL);
        HMODULE lib=LoadLibraryExW(L"wincomp-extra.dll",NULL,LOAD_LIBRARY_SEARCH_APPLICATION_DIR);
        Extra extra=lib?(Extra)GetProcAddress(lib,"probe"):NULL;
        if (extra) {
            HR(extra(c,sprite,!strcmp(mode,"implicit")));
            pixels(w,mode);
            settle(1100); pixels(w,"settled");
        } else printf("missing wincomp-extra.dll %lu\n",GetLastError());
    }
    if (children) CALL(children,Remove,v);
    if (target) CALL(target,put_Root,NULL);
end:
    DROP(clip); DROP(inset); DROP(brush); DROP(children); DROP(v); DROP(root); DROP(sprite); DROP(container);
    DROP(target); DROP(window); DROP(desktop);
    DestroyWindow(w);
}

int main(int argc,char **argv)
{
    typedef HRESULT (WINAPI *Create)(DispatcherQueueOptions,IDispatcherQueueController **);
    DispatcherQueueOptions options={sizeof(options),DQTYPE_THREAD_CURRENT,DQTAT_COM_NONE};
    IDispatcherQueueController *controller=NULL;
    IInspectable *instance=NULL;
    ICompositor *c=NULL;
    HSTRING cls;
    const char *mode=argc>1?argv[1]:"registry";
    setbuf(stdout,NULL);
    if (!strcmp(mode,"registry")) { registry(); return 0; }
    SetProcessDPIAware();
    HR(RoInitialize(RO_INIT_SINGLETHREADED));
    if (strcmp(mode,"noqueue")) {
        Create create=(Create)GetProcAddress(LoadLibraryW(L"coremessaging.dll"),"CreateDispatcherQueueController");
        if (!create || FAILED(HR(create(options,&controller)))) return 2;
    }
    cls=string(L"Windows.UI.Composition.Compositor");
    HR(RoActivateInstance(cls,&instance));
    WindowsDeleteString(cls);
    IDS(instance);
    if (instance && SUCCEEDED(QI(instance,ICompositor,c)) && strcmp(mode,"noqueue")) run(c,mode);
    DROP(c); DROP(instance);
    if (controller) {
        IAsyncAction *a=NULL;
        IAsyncInfo *info=NULL;
        AsyncStatus status=Started;
        ULONGLONG until=GetTickCount64()+10000;
        if (SUCCEEDED(CALL(controller,ShutdownQueueAsync,&a)) && SUCCEEDED(QI(a,IAsyncInfo,info))) {
            while (GetTickCount64()<until && status==Started) {
                settle(20);
                if (FAILED(CALL(info,get_Status,&status))) break;
            }
            printf("shutdown %d\n",status);
        }
        DROP(info); DROP(a); DROP(controller);
    }
    RoUninitialize();
    return 0;
}
