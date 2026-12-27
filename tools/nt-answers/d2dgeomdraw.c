// SPDX-License-Identifier: MIT
// Learn「ID2D1RenderTarget::FillGeometry」「ID2D1Geometry::CombineWithGeometry」「Widen」。
// 与纯 CPU 题分开，验关闭后生成的网格在设备上是否有填充、洞和描边。
// -ld2d1 -ld3d11 -ldxguid -lole32
#define D2D_COUNT_COVERAGE
#include "d2dpixels.h"

int main(void)
{
    D2D1_RECT_F r={8,8,56,56};
    D2D1_ELLIPSE e={{32,32},18,12};
    D2D1_COLOR_F white={1,1,1,1};
    ID2D1RectangleGeometry *rect=NULL;
    ID2D1EllipseGeometry *ellipse=NULL;
    ID2D1SolidColorBrush *brush=NULL;
    ID2D1Factory *f;
    HRESULT hr;
    if (!start()) return finish();
    if (!surfaces("geom",DXGI_FORMAT_B8G8R8A8_UNORM)) goto done;
    f=(ID2D1Factory *)factory;
    hr=ID2D1Factory_CreateRectangleGeometry(f,&r,&rect);
    if (SUCCEEDED(hr)) hr=ID2D1Factory_CreateEllipseGeometry(f,&e,&ellipse);
    if (SUCCEEDED(hr)) hr=ID2D1RenderTarget_CreateSolidColorBrush(rt,&white,NULL,&brush);
    printf("geom/create\t%08lx\n",hr);
    for (int i=0;i<2 && SUCCEEDED(hr);i++)
    {
        const char *key=i?"widen":"exclude";
        ID2D1PathGeometry *path=NULL;
        ID2D1GeometrySink *sink=NULL;
        hr=ID2D1Factory_CreatePathGeometry(f,&path);
        if (SUCCEEDED(hr)) hr=ID2D1PathGeometry_Open(path,&sink);
        if (SUCCEEDED(hr))
        {
            ID2D1SimplifiedGeometrySink *out=(ID2D1SimplifiedGeometrySink *)sink;
            if (i) hr=ID2D1Geometry_Widen((ID2D1Geometry *)ellipse,4,NULL,NULL,.05f,out);
            else hr=ID2D1Geometry_CombineWithGeometry((ID2D1Geometry *)rect,(ID2D1Geometry *)ellipse,
                    D2D1_COMBINE_MODE_EXCLUDE,NULL,.05f,out);
            if (SUCCEEDED(hr)) hr=ID2D1GeometrySink_Close(sink);
        }
        printf("%s/path\t%08lx\n",key,hr);
        if (SUCCEEDED(hr))
        {
            begin();
            ID2D1RenderTarget_FillGeometry(rt,(ID2D1Geometry *)path,(ID2D1Brush *)brush,NULL);
            readback(key,end(key));
        }
        DROP(sink);
        DROP(path);
    }
    DROP(brush);
    DROP(ellipse);
    DROP(rect);
done:
    cleanup();
    return finish();
}
