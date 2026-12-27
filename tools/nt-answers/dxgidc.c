// SPDX-License-Identifier: MIT
// 微软 Learn「IDXGISurface1」「D3D11_RESOURCE_MISC_FLAG」「IDXGIDevice4」
// 「ID2D1GdiInteropRenderTarget」「ID2D1EffectContext2」。只问返回码和采样点。
// gcc -std=gnu11 -O2 -static dxgidc.c -o dxgidc.exe -ld3d11 -ld2d1 -ldwrite -ldxguid -luuid -lole32 -lgdi32 -luser32
#define COBJMACROS
#include <stdio.h>
#include <initguid.h>
#include <d3d11.h>
#include <dxgi1_5.h>
#include <d2d1_3.h>
#include <dwrite.h>
#include "d2dauthor.h"

#define CALL(p,m,...) ((p)->lpVtbl->m(p, ##__VA_ARGS__))
#define DROP(p) do { if (p) IUnknown_Release((IUnknown *)(p)); } while (0)
#define QI(p,id,out) IUnknown_QueryInterface((IUnknown *)(p),&(id),(void **)&(out))
#define SAY(s,h) printf(s " %08lx\n",(HRESULT)(h))
static ID3D11Device *dev;
static ID3D11DeviceContext *ctx;
static const D3D11_TEXTURE2D_DESC base = {32,16,1,1,DXGI_FORMAT_B8G8R8A8_UNORM,
        {1,0},D3D11_USAGE_DEFAULT,D3D11_BIND_RENDER_TARGET,0,D3D11_RESOURCE_MISC_GDI_COMPATIBLE};

static void surface(ID3D11Texture2D *t)
{
    IDXGISurface1 *s=NULL;
    D3D11_TEXTURE2D_DESC td;
    DXGI_SURFACE_DESC sd={0};
    HDC dc=NULL;
    CALL(t,GetDesc,&td);
    printf(" flags=%x bind=%x usage=%u qi=%08lx",td.MiscFlags,td.BindFlags,td.Usage,QI(t,IID_IDXGISurface1,s));
    if (!s) return;
    HRESULT hr=CALL(s,GetDesc,&sd);
    printf(" desc=%08lx %ux%u f%u x%u get=%08lx",hr,sd.Width,sd.Height,sd.Format,
           sd.SampleDesc.Count,CALL(s,GetDC,FALSE,&dc));
    if (dc) printf(" release=%08lx",CALL(s,ReleaseDC,NULL));
    DROP(s);
}

static void texture(const char *key,D3D11_TEXTURE2D_DESC d)
{
    ID3D11Texture2D *t=NULL;
    DWORD zero[32*16]={0};
    D3D11_SUBRESOURCE_DATA init={zero,128,sizeof zero};
    printf("%s create=%08lx",key,CALL(dev,CreateTexture2D,&d,d.Usage==D3D11_USAGE_IMMUTABLE?&init:NULL,&t));
    if (t) surface(t);
    puts("");
    DROP(t);
}

static void textures(void)
{
    D3D11_TEXTURE2D_DESC d=base;
    texture("bgra",d);
#define TRY(key,change) do { d=base; change; texture(key,d); } while (0)
    TRY("plain",d.MiscFlags=0);
    TRY("bgrx",d.Format=DXGI_FORMAT_B8G8R8X8_UNORM);
    TRY("srgb",d.Format=DXGI_FORMAT_B8G8R8A8_UNORM_SRGB);
    TRY("typeless",d.Format=DXGI_FORMAT_B8G8R8A8_TYPELESS);
    TRY("rgba",d.Format=DXGI_FORMAT_R8G8B8A8_UNORM);
    TRY("10bit",d.Format=DXGI_FORMAT_R10G10B10A2_UNORM);
    TRY("none",d.BindFlags=0);
    TRY("srv",d.BindFlags=D3D11_BIND_SHADER_RESOURCE);
    TRY("rt+srv",d.BindFlags|=D3D11_BIND_SHADER_RESOURCE);
    TRY("immutable",d.Usage=D3D11_USAGE_IMMUTABLE; d.BindFlags=D3D11_BIND_SHADER_RESOURCE);
    TRY("dynamic",d.Usage=D3D11_USAGE_DYNAMIC; d.BindFlags=D3D11_BIND_SHADER_RESOURCE; d.CPUAccessFlags=D3D11_CPU_ACCESS_WRITE);
    TRY("stage",d.Usage=D3D11_USAGE_STAGING; d.BindFlags=0; d.CPUAccessFlags=D3D11_CPU_ACCESS_READ);
    TRY("mips",d.MipLevels=2);
    TRY("array",d.ArraySize=2);
    TRY("msaa",d.SampleDesc.Count=4);
    TRY("shared",d.MiscFlags|=D3D11_RESOURCE_MISC_SHARED);
    TRY("keyed",d.MiscFlags|=D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX);
    TRY("clamp",d.MiscFlags|=D3D11_RESOURCE_MISC_RESOURCE_CLAMP);
#undef TRY
}

static void swapchains(IDXGIDevice *dx)
{
    IDXGIAdapter *a=NULL;
    IDXGIFactory *f=NULL;
    HWND w=CreateWindowW(L"static",L"",WS_POPUP,0,0,32,16,NULL,NULL,NULL,NULL);
    if (!w || FAILED(CALL(dx,GetAdapter,&a)) || FAILED(CALL(a,GetParent,&IID_IDXGIFactory,(void **)&f)))
        puts("没有测试窗口或工厂");
    else for (UINT i=0;i<2;i++)
    {
        DXGI_SWAP_CHAIN_DESC d={0};
        IDXGISwapChain *sc=NULL;
        ID3D11Texture2D *t=NULL;
        d.BufferDesc.Width=32; d.BufferDesc.Height=16; d.BufferDesc.Format=base.Format;
        d.SampleDesc=base.SampleDesc; d.BufferUsage=DXGI_USAGE_RENDER_TARGET_OUTPUT;
        d.BufferCount=1; d.OutputWindow=w; d.Windowed=TRUE;
        d.Flags=i?DXGI_SWAP_CHAIN_FLAG_GDI_COMPATIBLE:0;
        printf("swap%u create=%08lx",i,CALL(f,CreateSwapChain,(IUnknown *)dev,&d,&sc));
        if (sc) printf(" buffer=%08lx",CALL(sc,GetBuffer,0,&IID_ID3D11Texture2D,(void **)&t));
        if (t) surface(t);
        puts("");
        DROP(t); DROP(sc);
    }
    DROP(f); DROP(a);
    if (w) DestroyWindow(w);
}

// GetPixel 是 COLORREF，读回是 AARRGGBB。正高度和负高度各读一次，第一行和最后一行颜色不同。
static void bitmap(HDC dc)
{
    HBITMAP bm=GetCurrentObject(dc,OBJ_BITMAP);
    DIBSECTION info={0};
    int n=GetObjectW(bm,sizeof info,&info);
    printf("DC %lu bpp=%d size=%dx%d bitmap=%d/%d %ldx%ld bpp=%u height=%ld\n",
           GetObjectType(dc),GetDeviceCaps(dc,BITSPIXEL),GetDeviceCaps(dc,HORZRES),GetDeviceCaps(dc,VERTRES),
           !!bm,n,info.dsBm.bmWidth,info.dsBm.bmHeight,info.dsBm.bmBitsPixel,info.dsBmih.biHeight);
    if (!bm) return;
    // Learn「GetDIBits」：读的时候位图不能选在 DC 里。
    HBITMAP spare=CreateCompatibleBitmap(dc,1,1);
    if (!spare || !SelectObject(dc,spare))
    {
        puts("不能换下位图");
        if (spare) DeleteObject(spare);
        return;
    }
    for (int sign=-1;sign<=1;sign+=2)
    {
        BITMAPINFO bi={0};
        DWORD bits[32*16]={0};
        bi.bmiHeader=(BITMAPINFOHEADER){sizeof(BITMAPINFOHEADER),32,sign*16,1,32,BI_RGB,0,0,0,0,0};
        int rows=GetDIBits(dc,bm,0,16,bits,&bi,DIB_RGB_COLORS);
        printf("DIB %d rows=%d %08lx %08lx\n",sign,rows,bits[0],bits[15*32]);
    }
    SelectObject(dc,bm);
    DeleteObject(spare);
}

static void readback(const char *key,ID3D11Texture2D *t)
{
    D3D11_MAPPED_SUBRESOURCE m;
    HRESULT hr=CALL(ctx,Map,(ID3D11Resource *)t,0,D3D11_MAP_READ,0,&m);
    printf("%s %08lx",key,hr);
    if (SUCCEEDED(hr))
    {
        printf(" %08lx %08lx %08lx",*(DWORD *)m.pData,*(DWORD *)((BYTE *)m.pData+15*m.RowPitch),
                ((DWORD *)m.pData)[20]);
        CALL(ctx,Unmap,(ID3D11Resource *)t,0);
    }
    puts("");
}

static void pixels(ID3D11Texture2D *t)
{
    IDXGISurface1 *s=NULL;
    ID3D11RenderTargetView *rt=NULL,*bound=NULL;
    ID3D11Texture2D *stage=NULL;
    D3D11_TEXTURE2D_DESC d=base;
    const float blue[]={0,0,1,.5f},green[]={0,1,0,1};
    RECT dirty={0,0,4,2},empty={0};
    RECT *areas[]={NULL,&dirty,&empty};
    d.Usage=D3D11_USAGE_STAGING; d.CPUAccessFlags=D3D11_CPU_ACCESS_READ; d.BindFlags=d.MiscFlags=0;
    if (FAILED(QI(t,IID_IDXGISurface1,s)) || FAILED(CALL(dev,CreateTexture2D,&d,NULL,&stage)) ||
        FAILED(CALL(dev,CreateRenderTargetView,(ID3D11Resource *)t,NULL,&rt))) goto done;
    SAY("没拿就还",CALL(s,ReleaseDC,NULL));
    for (UINT i=0;i<7;i++)
    {
        HDC dc=NULL,other=NULL;
        CALL(ctx,OMSetRenderTargets,1,&rt,NULL);
        CALL(ctx,ClearRenderTargetView,rt,blue);
        printf("discard=%u rect=%u get=%08lx",i%2,i/2,CALL(s,GetDC,i%2,&dc));
        if (!dc) { puts(""); continue; }
        CALL(ctx,OMGetRenderTargets,1,&bound,NULL);
        printf(" bound=%d before=%08lx\n",!!bound,GetPixel(dc,0,0));
        DROP(bound);
        SetPixel(dc,0,0,RGB(255,0,0));
        SetPixel(dc,0,15,RGB(0,255,0));
        GdiFlush();
        if (!i) bitmap(dc);
        // Learn 要求先还再发 D3D 命令。这组故意越界，放到正常样本之后。
        if (i==6)
        {
            DXGI_MAPPED_RECT m;
            SAY("再拿",CALL(s,GetDC,FALSE,&other));
            if (other) SAY("还第二个",CALL(s,ReleaseDC,NULL));
            HRESULT hr=CALL(s,Map,&m,DXGI_MAP_READ);
            SAY("拿着 Map",hr);
            if (SUCCEEDED(hr)) CALL(s,Unmap);
            CALL(ctx,CopyResource,(ID3D11Resource *)stage,(ID3D11Resource *)t);
            CALL(ctx,ClearRenderTargetView,rt,green);
            printf("拿着画 %08lx\n",GetPixel(dc,20,0));
        }
        SAY("还",CALL(s,ReleaseDC,i==6?&dirty:areas[i/2]));
        if (i==6) readback("拿着复制",stage);
        CALL(ctx,CopyResource,(ID3D11Resource *)stage,(ID3D11Resource *)t);
        readback("贴图",stage);
    }
    CALL(ctx,OMSetRenderTargets,0,NULL,NULL);
done:
    DROP(stage); DROP(rt); DROP(s);
}

static void devices(ID3D11Texture2D *t)
{
    const GUID *ids[]={&IID_IDXGIDevice,&IID_IDXGIDevice1,&IID_IDXGIDevice2,&IID_IDXGIDevice3,&IID_IDXGIDevice4};
    IDXGIDevice4 *v=NULL;
    IDXGIResource *r=NULL;
    for (UINT i=0;i<5;i++)
    {
        IUnknown *p=NULL;
        printf("device%u %08lx\n",i,QI(dev,*ids[i],p));
        if (i==4) v=(IDXGIDevice4 *)p;
        else DROP(p);
    }
    if (!v) return;
    DXGI_RECLAIM_RESOURCE_RESULTS result;
    SAY("空 offer",CALL(v,OfferResources1,0,NULL,DXGI_OFFER_RESOURCE_PRIORITY_NORMAL,0));
    SAY("空 reclaim",CALL(v,ReclaimResources1,0,NULL,NULL));
    if (t && SUCCEEDED(QI(t,IID_IDXGIResource,r)))
    {
        const UINT priority[]={0,4,2,2,2,2,2,2,2,1},flags[]={0,0,2,3,4,8,0x80000000,0,1,0};
        SAY("零个 offer",CALL(v,OfferResources1,0,&r,DXGI_OFFER_RESOURCE_PRIORITY_NORMAL,0));
        SAY("零个 reclaim",CALL(v,ReclaimResources1,0,&r,NULL));
        for (UINT i=0;i<10;i++)
        {
            HRESULT hr=CALL(v,OfferResources1,1,&r,priority[i],flags[i]);
            printf("offer %u %u %08lx",priority[i],flags[i],hr);
            if (SUCCEEDED(hr))
            {
                result=(DXGI_RECLAIM_RESOURCE_RESULTS)99;
                hr=CALL(v,ReclaimResources1,1,&r,i==9?NULL:&result);
                printf(" reclaim=%08lx",hr);
                if (i!=9) printf(" %u",result);
                // 不给结果表收不回来，贴图还算交出去的：后面取不了 DC。
                else
                {
                    IDXGISurface1 *s=NULL; HDC dc=NULL;
                    if (SUCCEEDED(QI(t,IID_IDXGISurface1,s))) printf(" 交着 get=%08lx",CALL(s,GetDC,FALSE,&dc));
                    DROP(s);
                    printf(" 交两回=%08lx",CALL(v,OfferResources1,1,&r,2,0));
                    printf(" 收=%08lx",CALL(v,ReclaimResources1,1,&r,&result));
                    printf(" %u",result);
                    printf(" 收两回=%08lx",CALL(v,ReclaimResources1,1,&r,&result));
                    printf(" %u",result);
                }
            }
            puts("");
        }
        DROP(r);
    }
    DROP(v);
}

// 同 d2dcolor1.c，按 Learn 的继承顺序接 MinGW 的 C 声明。新接口号一并由 QI 核对。
static const GUID ctx1={0x84ab595a,0xfc81,0x4546,{0xba,0xcd,0xe8,0xef,0x4d,0x8a,0xbe,0x7a}};
static const GUID ctx2={0x577ad2a0,0x9fc7,0x4dda,{0x8b,0x18,0xda,0xb8,0x10,0x14,0x00,0x52}};
#define SLOT(p,n,...) ((HRESULT (WINAPI *)(void *,__VA_ARGS__))(*(void ***)(p))[n])
static HRESULT WINAPI initialize(Impl *self,Context *c,Graph *g)
{
    const GUID *ids[]={&IID_ID2D1EffectContext,&ctx1,&ctx2};
    (void)self;
    for (UINT i=0;i<3;i++)
    {
        IUnknown *p=NULL;
        printf("Initialize context%u %08lx\n",i,QI(c,*ids[i],p));
        if (!p) continue;
        if (i==1)
        {
            UINT size[]={2,2,2},stride[]={8,16};
            BYTE data[32]={0};
            for (UINT k=0;k<2;k++)
            {
                ID2D1LookupTable3D *lut=NULL;
                HRESULT hr=SLOT(p,24,D2D1_BUFFER_PRECISION,const UINT *,const BYTE *,UINT,const UINT *,ID2D1LookupTable3D **)
                    (p,D2D1_BUFFER_PRECISION_8BPC_UNORM,size,data,32-k,stride,&lut);
                printf("lut %u %08lx\n",32-k,hr);
                DROP(lut);
            }
        }
        if (i==2)
        {
            for (UINT k=0;k<26;k++)
            {
                ID2D1ColorContext1 *color=NULL;
                UINT space=k==25?0xffffffffu:k;
                HRESULT hr=SLOT(p,25,UINT,ID2D1ColorContext1 **)(p,space,&color);
                printf("dxgi %u %08lx\n",space,hr);
                DROP(color);
            }
            for (UINT k=0;k<3;k++)
            {
                D2D1_SIMPLE_COLOR_PROFILE profile={{.64f,.33f},{.30f,.60f},{.15f,.06f},{.95047f,1.08883f},k};
                ID2D1ColorContext1 *color=NULL;
                HRESULT hr=SLOT(p,26,const D2D1_SIMPLE_COLOR_PROFILE *,ID2D1ColorContext1 **)(p,&profile,&color);
                printf("gamma %u %08lx\n",k,hr);
                DROP(color);
            }
        }
        DROP(p);
    }
    return CALL(g,SetPassthroughGraph,0);
}

struct effect { Impl impl; LONG refs; };
static ULONG WINAPI add(IUnknown *p) { return InterlockedIncrement(&((struct effect *)p)->refs); }
static ULONG WINAPI drop(IUnknown *p)
{
    ULONG n=InterlockedDecrement(&((struct effect *)p)->refs);
    if (!n) free(p);
    return n;
}
static HRESULT WINAPI query(IUnknown *p,REFIID id,void **out)
{
    *out=NULL;
    if (!IsEqualIID(id,&IID_IUnknown) && !IsEqualIID(id,&IID_ID2D1EffectImpl)) return E_NOINTERFACE;
    add(p);
    *out=p;
    return S_OK;
}
static HRESULT WINAPI prepare(Impl *p,D2D1_CHANGE_TYPE change) { (void)p; (void)change; return S_OK; }
static HRESULT WINAPI graph(Impl *p,Graph *g) { (void)p; return CALL(g,SetPassthroughGraph,0); }
static HRESULT WINAPI create(IUnknown **out)
{
    static ID2D1EffectImplVtbl methods={{query,add,drop},initialize,prepare,graph};
    struct effect *e=calloc(1,sizeof *e);
    if (!e) return E_OUTOFMEMORY;
    e->impl.lpVtbl=&methods;
    e->refs=1;
    *out=(IUnknown *)e;
    return S_OK;
}

static void effect(ID2D1Factory1 *f,IDXGIDevice *dx)
{
    static const GUID id={0xe5119922,0x6564,0x42cc,{0x91,0xa4,0x55,0x88,0x77,0x11,0x22,0x30}};
    const WCHAR xml[]=L"<?xml version='1.0'?><Effect>"
        L"<Property name='DisplayName' type='string' value='DC'/>"
        L"<Property name='Author' type='string' value='Probe'/>"
        L"<Property name='Category' type='string' value='Test'/>"
        L"<Property name='Description' type='string' value='Test'/>"
        L"<Inputs><Input name='A'/></Inputs></Effect>";
    ID2D1Device *d=NULL;
    ID2D1DeviceContext *c=NULL;
    ID2D1Effect *e=NULL;
    HRESULT hr=ID2D1Factory1_CreateDevice(f,dx,&d);
    if (SUCCEEDED(hr)) hr=ID2D1Device_CreateDeviceContext(d,0,&c);
    if (SUCCEEDED(hr)) hr=CALL(f,RegisterEffectFromString,&id,xml,NULL,0,create);
    SAY("登记",hr);
    if (SUCCEEDED(hr))
    {
        SAY("创建",ID2D1DeviceContext_CreateEffect(c,&id,&e));
        DROP(e);
        CALL(f,UnregisterEffect,&id);
    }
    DROP(c); DROP(d);
}

static void paint(ID2D1DCRenderTarget *d,HDC dc,const RECT *r,IDWriteTextFormat *font,int mode)
{
    ID2D1RenderTarget *t=(ID2D1RenderTarget *)d;
    ID2D1SolidColorBrush *b=NULL;
    D2D1_RECT_F box={0,0,10,10},line={12,0,60,24};
    D2D1_COLOR_F blue={0,0,1,1},red={1,0,0,.5f};
    PatBlt(dc,0,0,64,32,WHITENESS);
    HRESULT hr=ID2D1DCRenderTarget_BindDC(d,dc,r);
    printf("bind %ld,%ld-%ld,%ld %08lx\n",r->left,r->top,r->right,r->bottom,hr);
    if (FAILED(hr)) return;
    ID2D1RenderTarget_BeginDraw(t);
    ID2D1RenderTarget_Clear(t,&blue);
    if (mode<0)
    {
        SAY("画刷",ID2D1RenderTarget_CreateSolidColorBrush(t,&red,NULL,&b));
        if (b)
        {
            ID2D1RenderTarget_FillRectangle(t,&box,(ID2D1Brush *)b);
            if (font) ID2D1RenderTarget_DrawText(t,L"DC",2,font,&line,(ID2D1Brush *)b,0,0);
            DROP(b);
        }
    }
    else
    {
        ID2D1GdiInteropRenderTarget *g=NULL;
        SAY("interop",QI(t,IID_ID2D1GdiInteropRenderTarget,g));
        if (g)
        {
            HDC h=NULL;
            printf("mode %d get=%08lx\n",mode,ID2D1GdiInteropRenderTarget_GetDC(g,mode,&h));
            if (h)
            {
                printf("初值 %08lx\n",GetPixel(h,2,2));
                SetPixel(h,2,2,RGB(0,255,0));
                SAY("interop release",ID2D1GdiInteropRenderTarget_ReleaseDC(g,NULL));
            }
            DROP(g);
        }
    }
    SAY("EndDraw",ID2D1RenderTarget_EndDraw(t,NULL,NULL));
    GdiFlush();
    printf("像素 %08lx %08lx %08lx %08lx %08lx\n",GetPixel(dc,0,0),GetPixel(dc,r->left+2,r->top+2),
           GetPixel(dc,r->left+14,r->top+8),GetPixel(dc,40,20),GetPixel(dc,63,31));
}

static void direct2d(IDXGIDevice *dx)
{
    ID2D1Factory1 *f=NULL;
    ID2D1DCRenderTarget *d=NULL;
    IDWriteFactory *dw=NULL;
    IDWriteTextFormat *font=NULL;
    D2D1_RENDER_TARGET_PROPERTIES p={0,{DXGI_FORMAT_B8G8R8A8_UNORM,D2D1_ALPHA_MODE_IGNORE},
        96,96,D2D1_RENDER_TARGET_USAGE_GDI_COMPATIBLE,0};
    RECT areas[]={{4,3,60,29},{0,0,80,40},{6,5,26,21},{0,0,64,32}};
    BITMAPINFO bi={0};
    bi.bmiHeader=(BITMAPINFOHEADER){sizeof(BITMAPINFOHEADER),64,-32,1,32,BI_RGB,0,0,0,0,0};
    SAY("工厂",D2D1CreateFactory(0,&IID_ID2D1Factory1,NULL,(void **)&f));
    if (!f) return;
    SAY("DC 目标",ID2D1Factory_CreateDCRenderTarget((ID2D1Factory *)f,&p,&d));
    if (SUCCEEDED(DWriteCreateFactory(0,&IID_IDWriteFactory,(IUnknown **)&dw)))
        SAY("字体",IDWriteFactory_CreateTextFormat(dw,L"Segoe UI",NULL,400,0,5,16,L"en-us",&font));
    if (d) for (UINT i=0;i<6;i++)
    {
        void *bits;
        HDC dc=CreateCompatibleDC(NULL);
        HBITMAP bm=CreateDIBSection(dc,&bi,DIB_RGB_COLORS,&bits,NULL,0);
        HGDIOBJ old=SelectObject(dc,bm);
        if (old) paint(d,dc,&areas[i<4?i:3],font,(int)i-4);
        if (old) SelectObject(dc,old);
        DeleteObject(bm);
        DeleteDC(dc);
    }
    // 另问目标在 EndDraw 前已经失效时，复制失败会报什么。
    if (d)
    {
        HDC gone=CreateCompatibleDC(NULL);
        HRESULT hr=ID2D1DCRenderTarget_BindDC(d,gone,&areas[3]);
        SAY("失效前绑定",hr);
        if (SUCCEEDED(hr)) ID2D1RenderTarget_BeginDraw((ID2D1RenderTarget *)d);
        DeleteDC(gone);
        if (SUCCEEDED(hr)) SAY("失效后 EndDraw",ID2D1RenderTarget_EndDraw((ID2D1RenderTarget *)d,NULL,NULL));
    }
    DROP(font); DROP(dw); DROP(d);
    effect(f,dx);
    DROP(f);
}

int main(void)
{
    IDXGIDevice *dx=NULL;
    ID3D11Texture2D *t=NULL;
    setbuf(stdout,NULL);
    CoInitialize(NULL);
    for (UINT i=0;i<2;i++)
    {
        HRESULT hr=D3D11CreateDevice(NULL,i?D3D_DRIVER_TYPE_WARP:D3D_DRIVER_TYPE_HARDWARE,NULL,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,NULL,0,D3D11_SDK_VERSION,&dev,NULL,&ctx);
        printf("%s %08lx\n",i?"WARP":"HARDWARE",hr);
        if (SUCCEEDED(hr)) break;
    }
    if (!dev) { puts("HARDWARE 和 WARP 都不可用"); CoUninitialize(); return 1; }
    textures();
    if (SUCCEEDED(QI(dev,IID_IDXGIDevice,dx)))
    {
        swapchains(dx);
        direct2d(dx);
    }
    SAY("采样贴图",CALL(dev,CreateTexture2D,&base,NULL,&t));
    devices(t);
    if (t) pixels(t);
    DROP(t); DROP(dx); DROP(ctx); DROP(dev);
    CoUninitialize();
    puts("END");
    return 0;
}
