/* SPDX-License-Identifier: MIT
 * Learn：DirectComposition，IDCompositionDevice、IDCompositionSurface::BeginDraw、
 * IDCompositionVisual::AddVisual、IDCompositionAnimation。ABI 按 Wine 的 dcomp.idl。
 */
#include "composition-probe.h"
#include "dcomp.h"

/* mingw-w64 的 __uuidof(IDCompositionDevice3)，Wine 的 dcomp.idl 只到 Device2。 */
static const IID IID_IDCompositionDevice3={0x0987cb06,0xf916,0x48bf,{0x8d,0x35,0xce,0x76,0x41,0x78,0x1b,0xd9}};
#define ASK(T) {#T,&IID_##T}
static const struct { const char *name; const IID *id; } interfaces[]={
    ASK(IUnknown),ASK(IDCompositionDevice),ASK(IDCompositionDevice2),ASK(IDCompositionDesktopDevice),ASK(IDCompositionDevice3),
    ASK(IDCompositionVisual),ASK(IDCompositionVisual2),ASK(IDCompositionTarget),ASK(IDCompositionSurface),
    ASK(IDCompositionVirtualSurface),ASK(IDCompositionSurfaceFactory),ASK(IDCompositionClip),
    ASK(IDCompositionRectangleClip),ASK(IDCompositionEffect),ASK(IDCompositionEffectGroup),
    ASK(IDCompositionTransform),ASK(IDCompositionTransform3D),ASK(IDCompositionTranslateTransform),
    ASK(IDCompositionScaleTransform),ASK(IDCompositionRotateTransform),ASK(IDCompositionMatrixTransform),
    ASK(IDCompositionSkewTransform),ASK(IDCompositionTranslateTransform3D),ASK(IDCompositionScaleTransform3D),
    ASK(IDCompositionRotateTransform3D),ASK(IDCompositionMatrixTransform3D),ASK(IDCompositionAnimation),
    ASK(IDXGISurface),ASK(IDXGISwapChain1),ASK(IDXGIDevice),ASK(ID2D1Device)
};
static void inspect(const char *name,void *p)
{
    unsigned k;
    if (!p) return;
    references(name,p);
    for (k=0;k<ARRAYSIZE(interfaces);k++) {
        IUnknown *u=NULL;
        HRESULT hr=IUnknown_QueryInterface((IUnknown *)p,interfaces[k].id,(void **)&u);
        printf("%s qi %s %08lx",name,interfaces[k].name,hr);
        if (u) printf(" release %lu",IUnknown_Release(u));
        puts("");
    }
}
#define TEST(p) inspect(#p,p)
typedef HRESULT (WINAPI *Create)(IUnknown *,REFIID,void **);
static Create create[3];

static void devices(int argc,char **argv)
{
    IUnknown *inputs[]={(IUnknown *)dx,(IUnknown *)d2d,NULL};
    unsigned v,i,k;
    for (v=0;v<3;v++) for (i=0;i<3;i++) for (k=1;k<=4;k++) {
        IUnknown *u=NULL;
        if (argc>1 && !strcmp(argv[1],"devices-null") && i!=2) continue;
        if (argc>2 && atoi(argv[2])!=v+1) continue;
        if (argc>3 && atoi(argv[3])!=i) continue;
        if (argc>4 && atoi(argv[4])!=k) continue;
        printf("v%u %s %s\n",v+1,i==0?"dxgi":i==1?"d2d":"null",interfaces[k].name);
        if (!create[v] || (i<2 && !inputs[i])) { puts("unavailable"); continue; }
        REF(inputs[i]);
        HR(create[v](inputs[i],interfaces[k].id,(void **)&u));
        REF(inputs[i]); TEST(u); DROP(u); REF(inputs[i]);
    }
}

static void commit(IDCompositionDevice *d)
{
    BOOL valid=FALSE;
    DCOMPOSITION_FRAME_STATISTICS stats={0};
    CALL(d,Commit);
    CALL(d,WaitForCommitCompletion);
    if (SUCCEEDED(CALL(d,GetFrameStatistics,&stats)))
        printf("rate %u/%u freq-positive %d ordered %d\n",stats.currentCompositionRate.Numerator,
            stats.currentCompositionRate.Denominator,stats.timeFrequency.QuadPart>0,
            stats.lastFrameTime.QuadPart<=stats.nextEstimatedFrameTime.QuadPart);
    CALL(d,CheckDeviceState,&valid);
    printf("valid %d\n",valid);
}

static void draw(IDCompositionSurface *s,RECT *rect,UINT32 color)
{
    POINT p={0};
    IDXGISurface *surface=NULL;
    ID3D11Texture2D *tex=NULL;
    UINT w=rect?rect->right-rect->left:64,h=rect?rect->bottom-rect->top:64,k;
    UINT32 data[64*64];
    printf("draw %u %u\n",w,h);
    if (FAILED(CALL(s,BeginDraw,rect,&IID_IDXGISurface,(void **)&surface,&p))) return;
    printf("offset %ld %ld\n",p.x,p.y);
    REF(surface);
    if (SUCCEEDED(QI(surface,ID3D11Texture2D,tex))) {
        D3D11_BOX box={p.x,p.y,0,p.x+w,p.y+h,1};
        for (k=0;k<w*h;k++) data[k]=color;
        ID3D11DeviceContext_UpdateSubresource(ctx,(ID3D11Resource *)tex,0,&box,data,w*4,0);
        DROP(tex);
    }
    DROP(surface);
    CALL(s,EndDraw);
}

static void transforms(IDCompositionDevice *d,IDCompositionVisual *v,HWND w)
{
    IDCompositionTranslateTransform *move=NULL;
    IDCompositionScaleTransform *scale=NULL;
    IDCompositionTranslateTransform3D *depth=NULL;
    IDCompositionScaleTransform3D *scale3=NULL;
    IDCompositionEffectGroup *fx=NULL;
    IDCompositionTransform *group=NULL;
    IDCompositionTransform3D *g3=NULL;
    IDCompositionRectangleClip *clip=NULL;
    D2D_RECT_F r={1,1,60,60};
    D2D_MATRIX_3X2_F matrix={._11=1,._22=1,._31=2,._32=3};
    CALL(v,SetTransform,&matrix);
    CALL(v,SetClip,&r);
    if (w) { commit(d); pixels(w,"matrix-rect"); }
    CALL(d,CreateTranslateTransform,&move);
    CALL(d,CreateScaleTransform,&scale);
    if (move && scale) {
        IDCompositionTransform *items[]={(IDCompositionTransform *)move,(IDCompositionTransform *)scale};
        TEST(move); TEST(scale);
        CALL(move,SetOffsetX,4); CALL(scale,SetScaleY,0.8f);
        CALL(d,CreateTransformGroup,items,2,&group);
        TEST(group); CALL(v,SetTransformObject,group); REF(group);
    }
    if (w) { commit(d); pixels(w,"group2"); }
    CALL(d,CreateEffectGroup,&fx);
    CALL(d,CreateTranslateTransform3D,&depth);
    CALL(d,CreateScaleTransform3D,&scale3);
    if (fx && depth && scale3) {
        IDCompositionTransform3D *items[]={(IDCompositionTransform3D *)depth,(IDCompositionTransform3D *)scale3};
        TEST(fx); TEST(depth); TEST(scale3);
        CALL(depth,SetOffsetZ,4); CALL(scale3,SetScaleX,0.75f);
        CALL(d,CreateTransform3DGroup,items,2,&g3);
        TEST(g3); CALL(fx,SetTransform3D,g3);
        CALL(fx,SetOpacity,0.5f); CALL(v,SetEffect,(IDCompositionEffect *)fx);
    }
    if (w) { commit(d); pixels(w,"group3-opacity"); }
    CALL(d,CreateRectangleClip,&clip);
    if (clip) {
        TEST(clip);
        CALL(clip,SetLeft,2); CALL(clip,SetTop,2); CALL(clip,SetBottom,56); CALL(clip,SetRight,56);
        CALL(clip,SetTopLeftRadiusX,16); CALL(clip,SetTopLeftRadiusY,16);
        CALL(v,SetClipObject,(IDCompositionClip *)clip);
    }
    CALL(v,SetBitmapInterpolationMode,DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR);
    CALL(v,SetBorderMode,DCOMPOSITION_BORDER_MODE_HARD);
    CALL(v,SetCompositeMode,DCOMPOSITION_COMPOSITE_MODE_SOURCE_OVER);
    DROP(clip); DROP(group); DROP(move); DROP(scale); DROP(g3); DROP(depth); DROP(scale3); DROP(fx);
}

static void animation(IDCompositionDevice *d,IDCompositionVisual *v)
{
    IDCompositionAnimation *a=NULL;
    if (FAILED(CALL(d,CreateAnimation,&a))) return;
    TEST(a);
    CALL(a,AddCubic,0.,0.f,16.f,0.f,0.f);
    CALL(a,AddCubic,-1.,1.f,0.f,0.f,0.f);
    CALL(a,AddSinusoidal,1.,16.f,4.f,1.f,0.f);
    CALL(a,AddRepeat,2.,1.);
    CALL(a,End,3.,16.f);
    CALL(a,AddCubic,4.,0.f,0.f,0.f,0.f);
    CALL(v,SetOffsetXAnimation,a);
    REF(a); DROP(a);
}

static void targets(IDCompositionDevice *d,HWND w,BOOL top)
{
    IDCompositionTarget *same=NULL,*other=NULL,*foreign=NULL;
    HWND desktop=GetShellWindow();
    DWORD pid=0;
    CALL(d,CreateTargetForHwnd,w,top,&same);
    CALL(d,CreateTargetForHwnd,w,!top,&other);
    if (desktop && GetWindowThreadProcessId(desktop,&pid) && pid!=GetCurrentProcessId())
        CALL(d,CreateTargetForHwnd,desktop,top,&foreign);
    else puts("no foreign window");
    TEST(same); TEST(other); TEST(foreign);
    DROP(foreign); DROP(other); DROP(same);
}

static void run(const char *mode,DWORD flags,BOOL top,BOOL child)
{
    IDCompositionDevice *d=NULL;
    IDCompositionTarget *target=NULL;
    IDCompositionVisual *root=NULL,*a=NULL,*b=NULL,*parent=NULL;
    IDCompositionSurface *s=NULL;
    IDCompositionVirtualSurface *vs=NULL;
    IDXGISwapChain1 *sc=NULL,*existing=NULL,*bound=NULL;
    IUnknown *content=NULL;
    HANDLE handle=NULL;
    HWND w=scene(mode,flags,child),source=NULL;
    RECT part={8,8,32,32};
    if (!w) return;
    if (!strcmp(mode,"existing")) existing=chain(w,NULL);
    if (!create[0] || FAILED(HR(create[0]((IUnknown *)dx,&IID_IDCompositionDevice,(void **)&d)))) goto end;
    if (FAILED(CALL(d,CreateTargetForHwnd,w,top,&target))) goto end;
    TEST(target);
    targets(d,w,top);
    CALL(d,CreateVisual,&root); CALL(d,CreateVisual,&a); CALL(d,CreateVisual,&b); CALL(d,CreateVisual,&parent);
    if (!root || !a || !b || !parent) goto end;
    TEST(root); TEST(a); TEST(b);
    CALL(target,SetRoot,root); REF(root);
    CALL(a,SetOffsetX,8); CALL(a,SetOffsetY,8);
    CALL(root,AddVisual,a,FALSE,NULL); REF(a);
    if (!strcmp(mode,"virtual")) {
        CALL(d,CreateVirtualSurface,64,64,DXGI_FORMAT_B8G8R8A8_UNORM,DXGI_ALPHA_MODE_PREMULTIPLIED,&vs);
        TEST(vs);
        if (vs) QI(vs,IDCompositionSurface,s);
    } else CALL(d,CreateSurface,64,64,DXGI_FORMAT_B8G8R8A8_UNORM,DXGI_ALPHA_MODE_PREMULTIPLIED,&s);
    if (s) {
        TEST(s); draw(s,NULL,0xffff0000);
        CALL(a,SetContent,(IUnknown *)s); REF(s);
    }
    if (!strcmp(mode,"handle")) {
        handle=surface_handle();
        if (handle) bound=chain(NULL,handle);
        CALL(d,CreateSurfaceFromHandle,handle,&content);
    } else if (!strcmp(mode,"hwnd")) {
        source=CreateWindowExW(WS_EX_LAYERED,L"STATIC",L"",WS_POPUP|WS_VISIBLE|SS_WHITERECT,
            180,48,64,64,NULL,NULL,GetModuleHandleW(NULL),NULL);
        if (source) SetLayeredWindowAttributes(source,0,255,LWA_ALPHA);
        CALL(d,CreateSurfaceFromHwnd,source,&content);
    }
    if (content) { TEST(content); CALL(a,SetContent,content); REF(content); }
    if (!strcmp(mode,"transform")) transforms(d,a,w);
    if (!strcmp(mode,"animation")) animation(d,a);
    if (!strcmp(mode,"swap")) {
        sc=chain(NULL,NULL);
        TEST(sc); CALL(a,SetContent,(IUnknown *)sc); REF(sc);
    }
    commit(d); pixels(w,"first");
    if (!strcmp(mode,"animation")) { settle(3100); pixels(w,"end"); }
    if (s && (vs || !strcmp(mode,"surface"))) {
        draw(s,&part,0xff00ff00);
        commit(d); pixels(w,"partial");
        CALL(s,Scroll,&part,NULL,8,8);
        commit(d); pixels(w,"scroll");
        CALL(s,EndDraw);
        if (vs) { CALL(vs,Trim,&part,1); CALL(vs,Resize,80,80); }
    }
    if (!strcmp(mode,"tree")) {
        sc=chain(NULL,NULL);
        TEST(sc); CALL(b,SetContent,(IUnknown *)sc); REF(sc);
        CALL(b,SetOffsetX,24); CALL(b,SetOffsetY,24);
        CALL(root,AddVisual,b,TRUE,NULL); REF(b); commit(d); pixels(w,"above-null");
        CALL(parent,AddVisual,b,FALSE,NULL);
        CALL(parent,RemoveVisual,b);
        CALL(root,RemoveVisual,b); REF(b);
        CALL(root,AddVisual,b,FALSE,NULL); commit(d); pixels(w,"below-null");
        CALL(root,RemoveVisual,b);
        CALL(root,AddVisual,b,TRUE,a); commit(d); pixels(w,"above-a");
        CALL(root,RemoveVisual,b);
        CALL(root,AddVisual,b,FALSE,a); commit(d); pixels(w,"below-a");
        CALL(root,RemoveVisual,b); CALL(root,RemoveVisual,b);
        CALL(parent,AddVisual,b,TRUE,NULL); CALL(root,AddVisual,parent,TRUE,a);
        commit(d); pixels(w,"reparent");
        CALL(root,RemoveAllVisuals); REF(a); REF(b);
    }
    CALL(target,SetRoot,NULL); commit(d); REF(root);
end:
    DROP(parent); DROP(b); DROP(a); DROP(root); DROP(target); DROP(content);
    DROP(s); DROP(vs); DROP(sc); DROP(bound); DROP(existing); DROP(d);
    if (handle) CloseHandle(handle);
    if (source) DestroyWindow(source);
    DestroyWindow(w);
}

/* tree、transform、animation 中不画纹理的调用。未显示的窗口只用来登记目标。
 * 先解除根节点再提交空树，连等待、释放也走实际的 DLL。 */
static int objects(void)
{
    IDCompositionDevice *d=NULL;
    IDCompositionTarget *target=NULL,*same=NULL,*other=NULL;
    IDCompositionVisual *root=NULL,*a=NULL,*b=NULL,*parent=NULL;
    HWND w=CreateWindowExW(0,L"STATIC",L"",WS_POPUP,0,0,96,96,NULL,NULL,GetModuleHandleW(NULL),NULL);
    int result=2;
    if (!w || !create[0] || FAILED(create[0](NULL,&IID_IDCompositionDevice,(void **)&d))) goto done;
    if (FAILED(CALL(d,CreateTargetForHwnd,w,TRUE,&target))) goto done;
    TEST(target);
    CALL(d,CreateTargetForHwnd,w,TRUE,&same);
    CALL(d,CreateTargetForHwnd,w,FALSE,&other);
    TEST(same); TEST(other); DROP(other); DROP(same);
    CALL(d,CreateVisual,&root); CALL(d,CreateVisual,&a); CALL(d,CreateVisual,&b); CALL(d,CreateVisual,&parent);
    if (!root || !a || !b || !parent) goto done;
    TEST(root); TEST(a); TEST(b);
    CALL(target,SetRoot,root); REF(root);
    CALL(a,SetOffsetX,8); CALL(a,SetOffsetY,8);
    CALL(root,AddVisual,a,FALSE,NULL); REF(a);
    transforms(d,a,NULL);
    animation(d,a);
    CALL(b,SetOffsetX,24); CALL(b,SetOffsetY,24);
    CALL(root,AddVisual,b,TRUE,NULL); REF(b);
    CALL(parent,AddVisual,b,FALSE,NULL); CALL(parent,RemoveVisual,b);
    CALL(root,RemoveVisual,b); REF(b);
    CALL(root,AddVisual,b,FALSE,NULL); CALL(root,RemoveVisual,b);
    CALL(root,AddVisual,b,TRUE,a); CALL(root,RemoveVisual,b);
    CALL(root,AddVisual,b,FALSE,a); CALL(root,RemoveVisual,b); CALL(root,RemoveVisual,b);
    CALL(parent,AddVisual,b,TRUE,NULL); CALL(root,AddVisual,parent,TRUE,a);
    CALL(root,RemoveAllVisuals); REF(a); REF(b);
    CALL(target,SetRoot,NULL);
    CALL(d,Commit); CALL(d,WaitForCommitCompletion); REF(root);
    result=0;
done:
    DROP(parent); DROP(b); DROP(a); DROP(root); DROP(target);
    if (d) IDCompositionDevice_Release(d);
    if (w) DestroyWindow(w);
    return result;
}

int main(int argc,char **argv)
{
    static const char *modes[]={"surface","virtual","tree","transform","animation","handle","hwnd",
        "existing","noredirect","layered","above-child","below-child","swap"};
    HMODULE mod=LoadLibraryW(L"dcomp.dll");
    unsigned k;
    setbuf(stdout,NULL);
    SetProcessDPIAware();
    HR(CoInitializeEx(NULL,COINIT_APARTMENTTHREADED));
    create[0]=(Create)GetProcAddress(mod,"DCompositionCreateDevice");
    create[1]=(Create)GetProcAddress(mod,"DCompositionCreateDevice2");
    create[2]=(Create)GetProcAddress(mod,"DCompositionCreateDevice3");
    /* dcomp devices 的 null 三组不依赖 GPU，沿用同一份调用和输出。 */
    if (argc==2 && !strcmp(argv[1],"devices-null")) {
        devices(argc,argv);
        CoUninitialize();
        return 0;
    }
    if (argc==2 && !strcmp(argv[1],"objects-null")) {
        int result=objects();
        CoUninitialize();
        return result;
    }
    if (!graphics()) return 2;
    if (argc==1 || !strcmp(argv[1],"devices")) devices(argc,argv);
    for (k=0;k<ARRAYSIZE(modes);k++) if (argc==1 || !strcmp(argv[1],modes[k]))
        run(modes[k],k==8?WS_EX_NOREDIRECTIONBITMAP:k==9?WS_EX_LAYERED:0,k!=11,k==10 || k==11);
    release_graphics();
    CoUninitialize();
    return 0;
}
