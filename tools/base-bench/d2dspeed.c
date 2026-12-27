/* SPDX-License-Identifier: MIT
 * Learn「CreateWicBitmapRenderTarget」「EndDraw」：只画离屏目标。
 * x86_64-w64-mingw32-gcc -O2 -static d2dspeed.c -o d2dspeed.exe -ld2d1 -ldxguid -luuid -lole32 -lwindowscodecs
 */
#define COBJMACROS
#include <stdio.h>
#include <math.h>
#include <windows.h>
#include <initguid.h>
#include <d2d1.h>
#include <wincodec.h>

#define CHECK(expr) do { hr=(expr); if (FAILED(hr)) { fprintf(stderr,"%s %08lx\n",#expr,hr); goto done; } } while (0)

int main(void)
{
    IWICImagingFactory *wic=NULL;
    IWICBitmap *image=NULL;
    ID2D1Factory *factory=NULL;
    ID2D1RenderTarget *target=NULL;
    ID2D1SolidColorBrush *solid=NULL;
    ID2D1PathGeometry *path=NULL;
    ID2D1GeometrySink *sink=NULL;
    D2D1_RENDER_TARGET_PROPERTIES desc={0,{DXGI_FORMAT_B8G8R8A8_UNORM,D2D1_ALPHA_MODE_PREMULTIPLIED},96,96,0,0};
    D2D1_COLOR_F white={1,1,1,1}, clear={0};
    D2D1_ELLIPSE circle={{1024,512},500,500};
    D2D1_POINT_2F points[2001];
    LARGE_INTEGER freq,start,submitted,end;
    const char *names[]={"方块","圆角","大圆","折线"};
    HRESULT hr=CoInitializeEx(NULL,COINIT_MULTITHREADED);
    if (FAILED(hr)) return 1;
    SetConsoleOutputCP(CP_UTF8);
    QueryPerformanceFrequency(&freq);
    CHECK(CoCreateInstance(&CLSID_WICImagingFactory,NULL,CLSCTX_INPROC_SERVER,&IID_IWICImagingFactory,(void **)&wic));
    CHECK(IWICImagingFactory_CreateBitmap(wic,2048,1024,&GUID_WICPixelFormat32bppPBGRA,WICBitmapCacheOnLoad,&image));
    CHECK(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED,&IID_ID2D1Factory,NULL,(void **)&factory));
    CHECK(ID2D1Factory_CreateWicBitmapRenderTarget(factory,image,&desc,&target));
    CHECK(ID2D1RenderTarget_CreateSolidColorBrush(target,&white,NULL,&solid));
    CHECK(ID2D1Factory_CreatePathGeometry(factory,&path));
    CHECK(ID2D1PathGeometry_Open(path,&sink));
    for (int i=0;i<=2000;i++) points[i]=(D2D1_POINT_2F){10+i,512+300*sin(i*.03)};
    ID2D1GeometrySink_BeginFigure(sink,points[0],D2D1_FIGURE_BEGIN_HOLLOW);
    ID2D1GeometrySink_AddLines(sink,points+1,2000);
    ID2D1GeometrySink_EndFigure(sink,D2D1_FIGURE_END_OPEN);
    CHECK(ID2D1GeometrySink_Close(sink));
    for (int pass=0;pass<5;pass++) for (int shape=0;shape<4;shape++)
    {
        int n=shape<2?10000:1;
        ID2D1Brush *brush=(ID2D1Brush *)solid;
        ID2D1RenderTarget_BeginDraw(target);
        ID2D1RenderTarget_Clear(target,&clear);
        QueryPerformanceCounter(&start);
        for (int i=0;i<n;i++)
        {
            float x=i%125*16+.25f, y=i/125*12+.25f;
            D2D1_ROUNDED_RECT r={{x,y,x+14,y+12},3,3};
            switch (shape)
            {
                case 0: ID2D1RenderTarget_FillRectangle(target,&r.rect,brush); break;
                case 1: ID2D1RenderTarget_FillRoundedRectangle(target,&r,brush); break;
                case 2: ID2D1RenderTarget_FillEllipse(target,&circle,brush); break;
                case 3: ID2D1RenderTarget_DrawGeometry(target,(ID2D1Geometry *)path,brush,2,NULL); break;
            }
        }
        QueryPerformanceCounter(&submitted);
        CHECK(ID2D1RenderTarget_EndDraw(target,NULL,NULL));
        QueryPerformanceCounter(&end);
        /* 大圆和折线从首回开始印。隔着两万次小图形，第二回仍应能复用。 */
        printf("%d %s %d %.3f ms  Draw %.3f EndDraw %.3f\n",pass+1,names[shape],n,
                (end.QuadPart-start.QuadPart)*1000./freq.QuadPart,
                (submitted.QuadPart-start.QuadPart)*1000./freq.QuadPart,
                (end.QuadPart-submitted.QuadPart)*1000./freq.QuadPart);
    }
done:
    if (sink) ID2D1GeometrySink_Release(sink);
    if (path) ID2D1PathGeometry_Release(path);
    if (solid) ID2D1SolidColorBrush_Release(solid);
    if (target) ID2D1RenderTarget_Release(target);
    if (factory) ID2D1Factory_Release(factory);
    if (image) IWICBitmap_Release(image);
    if (wic) IWICImagingFactory_Release(wic);
    CoUninitialize();
    return FAILED(hr);
}
