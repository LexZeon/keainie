/* SPDX-License-Identifier: MIT
 * Learn：DirectComposition、DXGI 1.3、BitBlt、PrintWindow、DwmFlush。
 * 每个场景新建 96×96 客户区，按 RGB 顺序记两条读回路径，真机结果决定哪条能看见合成层。
 */
#define COBJMACROS
#define CONST_VTABLE
#include "initguid.h"
#include <stdio.h>
#include "windows.h"
#include "dwmapi.h"
#include "dxgi1_3.h"
#include "dcomptypes.h"
#include "d3d11.h"
#include "d2d1_1.h"

static HRESULT report(const char *name,HRESULT hr)
{
    printf("%s %08lx\n",name,hr);
    return hr;
}
#define HR(x) report(#x,(x))
#define CALL(p,m,...) report(#p "." #m,(p)->lpVtbl->m(p,##__VA_ARGS__))
#define QI(p,T,v) report(#p " QI " #T,IUnknown_QueryInterface((IUnknown *)(p),&IID_##T,(void **)&(v)))
#define DROP(p) do { if (p) { ULONG r=IUnknown_Release((IUnknown *)(p)); printf(#p " release %lu\n",r); (p)=NULL; } } while(0)

static void references(const char *name,void *p)
{
    IUnknown *u=p;
    ULONG n;
    if (!p) return;
    n=IUnknown_AddRef(u);
    printf("%s add %lu release %lu\n",name,n,IUnknown_Release(u));
}
#define REF(p) references(#p,p)

static ID3D11Device *gpu;
static ID3D11DeviceContext *ctx;
static IDXGIDevice *dx;
static ID2D1Device *d2d;
static IDXGIFactory2 *factory;
static int graphics(void)
{
    IDXGIAdapter *adapter=NULL;
    if (FAILED(HR(D3D11CreateDevice(NULL,D3D_DRIVER_TYPE_HARDWARE,NULL,D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        NULL,0,D3D11_SDK_VERSION,&gpu,NULL,&ctx))) &&
        FAILED(HR(D3D11CreateDevice(NULL,D3D_DRIVER_TYPE_WARP,NULL,D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        NULL,0,D3D11_SDK_VERSION,&gpu,NULL,&ctx)))) return 0;
    if (FAILED(QI(gpu,IDXGIDevice,dx))) return 0;
    HR(D2D1CreateDevice(dx,NULL,&d2d));
    if (SUCCEEDED(CALL(dx,GetAdapter,&adapter))) {
        CALL(adapter,GetParent,&IID_IDXGIFactory2,(void **)&factory);
        DROP(adapter);
    }
    return !!factory;
}
static void release_graphics(void)
{
    DROP(factory); DROP(d2d); DROP(dx); DROP(ctx); DROP(gpu);
}

/* Learn：DCompositionCreateSurfaceHandle 用 COMPOSITIONOBJECT_ALL_ACCESS。 */
static HANDLE surface_handle(void)
{
    typedef HRESULT (WINAPI *Create)(DWORD,SECURITY_ATTRIBUTES *,HANDLE *);
    Create create=(Create)GetProcAddress(LoadLibraryW(L"dcomp.dll"),"DCompositionCreateSurfaceHandle");
    HANDLE h=NULL;
    if (create) HR(create(COMPOSITIONOBJECT_ALL_ACCESS,NULL,&h));
    else puts("no DCompositionCreateSurfaceHandle");
    return h;
}
static IDXGISwapChain1 *chain(HWND hwnd,HANDLE h)
{
    IDXGISwapChain1 *sc=NULL;
    IDXGIFactoryMedia *media=NULL;
    DXGI_SWAP_CHAIN_DESC1 desc={0};
    ID3D11Texture2D *tex=NULL;
    ID3D11RenderTargetView *view=NULL;
    const FLOAT blue[]={0,0,1,1};
    desc.Width=desc.Height=64;
    desc.Format=DXGI_FORMAT_B8G8R8A8_UNORM;
    desc.SampleDesc.Count=1;
    desc.BufferUsage=DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.BufferCount=2;
    desc.SwapEffect=DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
    desc.Scaling=DXGI_SCALING_STRETCH;
    desc.AlphaMode=hwnd?DXGI_ALPHA_MODE_IGNORE:DXGI_ALPHA_MODE_PREMULTIPLIED;
    if (hwnd) CALL(factory,CreateSwapChainForHwnd,(IUnknown *)gpu,hwnd,&desc,NULL,NULL,&sc);
    else if (!h) CALL(factory,CreateSwapChainForComposition,(IUnknown *)gpu,&desc,NULL,&sc);
    else if (SUCCEEDED(QI(factory,IDXGIFactoryMedia,media))) {
        CALL(media,CreateSwapChainForCompositionSurfaceHandle,(IUnknown *)gpu,h,&desc,NULL,&sc);
        DROP(media);
    }
    if (sc && SUCCEEDED(CALL(sc,GetBuffer,0,&IID_ID3D11Texture2D,(void **)&tex))) {
        if (SUCCEEDED(CALL(gpu,CreateRenderTargetView,(ID3D11Resource *)tex,NULL,&view))) {
            ID3D11DeviceContext_ClearRenderTargetView(ctx,view,blue);
            DROP(view);
        }
        DROP(tex);
        CALL(sc,Present,1,0);
    }
    REF(sc);
    return sc;
}

static HWND scene(const char *name,DWORD flags,BOOL child)
{
    WNDCLASSW wc={0};
    HWND w;
    wc.lpfnWndProc=DefWindowProcW;
    wc.hInstance=GetModuleHandleW(NULL);
    wc.lpszClassName=L"CompositionProbe";
    wc.hbrBackground=GetStockObject(BLACK_BRUSH);
    RegisterClassW(&wc);
    printf("scene %s\n",name);
    w=CreateWindowExW(flags|WS_EX_TOPMOST|WS_EX_TOOLWINDOW,wc.lpszClassName,L"",WS_POPUP,
        48,48,96,96,NULL,NULL,wc.hInstance,NULL);
    if (!w) { printf("window error %lu\n",GetLastError()); return NULL; }
    if (flags&WS_EX_LAYERED) printf("layered %d\n",SetLayeredWindowAttributes(w,0,255,LWA_ALPHA));
    if (child && !CreateWindowW(L"STATIC",L"",WS_CHILD|WS_VISIBLE|SS_WHITERECT,
        32,32,32,32,w,NULL,wc.hInstance,NULL)) printf("child error %lu\n",GetLastError());
    ShowWindow(w,SW_SHOWNOACTIVATE);
    UpdateWindow(w);
    return w;
}

static void settle(DWORD ms)
{
    MSG msg;
    ULONGLONG end=GetTickCount64()+ms;
    do {
        while (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        MsgWaitForMultipleObjects(0,NULL,FALSE,10,QS_ALLINPUT);
    } while (GetTickCount64()<end);
    HR(DwmFlush());
}

static void pixels(HWND w,const char *stage)
{
    static const int xy[]={1,9,15,17,24,35,48,60,70,79,92};
    POINT origin={0};
    HDC screen,mem;
    HBITMAP bitmap;
    HGDIOBJ prev;
    unsigned x,y,k;
    settle(80);
    ClientToScreen(w,&origin);
    screen=GetDC(NULL);
    mem=CreateCompatibleDC(screen);
    bitmap=CreateCompatibleBitmap(screen,96,96);
    prev=SelectObject(mem,bitmap);
    for (k=0;k<2;k++) {
        BOOL ok;
        PatBlt(mem,0,0,96,96,WHITENESS);
        ok=k?PrintWindow(w,mem,2):BitBlt(mem,0,0,96,96,screen,origin.x,origin.y,SRCCOPY|0x40000000 /* CAPTUREBLT */);
        printf("%s %s ok=%d\n",stage,k?"print":"screen",ok);
        if (!ok) continue;
        for (y=0;y<ARRAYSIZE(xy);y+=2) {
            printf("y%d",xy[y]);
            for (x=0;x<ARRAYSIZE(xy);x++) {
                COLORREF c=GetPixel(mem,xy[x],xy[y]);
                printf(" %02x%02x%02x",GetRValue(c),GetGValue(c),GetBValue(c));
            }
            puts("");
        }
    }
    SelectObject(mem,prev);
    DeleteObject(bitmap);
    DeleteDC(mem);
    ReleaseDC(NULL,screen);
}
