/* SPDX-License-Identifier: MIT
 * 边很多的图形互相比关系：离得远、一个在另一个的缺口里、只碰一个顶点、包含、相交。
 * 据微软 ID2D1Geometry::CompareWithGeometry 和 D2D1_GEOMETRY_RELATION。每行一问，照样能问真机。
 * 用时写到标准错误。MinGW-w64 -std=c11 -O1 -static -ld2d1 -lole32 -luuid */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <d2d1.h>
#include <math.h>
#include <stdio.h>

static ID2D1Factory *factory;
typedef struct { ID2D1PathGeometry *path; ID2D1GeometrySink *sink; } Draw;

static Draw begin(void)
{
    Draw d={0};
    ID2D1Factory_CreatePathGeometry(factory,&d.path);
    ID2D1PathGeometry_Open(d.path,&d.sink);
    return d;
}
static ID2D1Geometry *finish(Draw d)
{
    HRESULT hr=ID2D1GeometrySink_Close(d.sink);
    if (FAILED(hr)) printf("close=%08lx\n",hr);
    ID2D1GeometrySink_Release(d.sink);
    return (ID2D1Geometry *)d.path;
}
static D2D1_POINT_2F at(float x,float y,double r,double turn)
{
    D2D1_POINT_2F p={x+(float)(r*cos(turn)),y+(float)(r*sin(turn))};
    return p;
}
/* 一圈 n 个点，半径在 r 和比 r 小一点之间来回，近乎一个圆。第一个点正好在 x+r。 */
static ID2D1Geometry *star(float x,float y,double r,UINT n)
{
    Draw d=begin();
    D2D1_POINT_2F p={x+(float)r,y};
    UINT i;
    ID2D1GeometrySink_BeginFigure(d.sink,p,D2D1_FIGURE_BEGIN_FILLED);
    for (i=1; i<n; ++i) ID2D1GeometrySink_AddLine(d.sink,at(x,y,i%2 ? r*(1-.1/n) : r,6.283185307179586*i/n));
    ID2D1GeometrySink_EndFigure(d.sink,D2D1_FIGURE_END_CLOSED);
    return finish(d);
}
/* 缺口朝右的环，内圈半径 r，外圈 2r */
static ID2D1Geometry *ring(float x,float y,double r,UINT n)
{
    Draw d=begin();
    UINT i,half=n/2;
    ID2D1GeometrySink_BeginFigure(d.sink,at(x,y,2*r,.2),D2D1_FIGURE_BEGIN_FILLED);
    for (i=1; i<half; ++i) ID2D1GeometrySink_AddLine(d.sink,at(x,y,2*r,.2+5.8*i/(half-1)));
    for (i=0; i<half; ++i) ID2D1GeometrySink_AddLine(d.sink,at(x,y,r,6.-5.8*i/(half-1)));
    ID2D1GeometrySink_EndFigure(d.sink,D2D1_FIGURE_END_CLOSED);
    return finish(d);
}
static ID2D1Geometry *box(float l,float t,float r,float b)
{
    D2D1_RECT_F rc={l,t,r,b};
    ID2D1RectangleGeometry *g;
    ID2D1Factory_CreateRectangleGeometry(factory,&rc,&g);
    return (ID2D1Geometry *)g;
}

static void ask(const char *name,UINT n,ID2D1Geometry *a,ID2D1Geometry *b,int times)
{
    D2D1_GEOMETRY_RELATION one=99,two=99;
    HRESULT hr=S_OK,back;
    DWORD start=GetTickCount();
    int i;
    for (i=0; i<times && SUCCEEDED(hr); ++i) hr=ID2D1Geometry_CompareWithGeometry(a,b,NULL,.25f,&one);
    start=GetTickCount()-start;
    back=ID2D1Geometry_CompareWithGeometry(b,a,NULL,.25f,&two);
    printf("Rough/%s_%u\thr=%08lx %u back=%08lx %u\n",name,n,hr,one,back,two);
    fprintf(stderr,"%s_%u %d times %lu ms\n",name,n,times,start);
    ID2D1Geometry_Release(a);
    ID2D1Geometry_Release(b);
}

int main(void)
{
    static const UINT sizes[]={12,600,5000,6000};
    UINT i;
    setvbuf(stdout,NULL,_IONBF,0);
    CoInitializeEx(NULL,COINIT_MULTITHREADED);
    if (FAILED(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED,&IID_ID2D1Factory,NULL,(void **)&factory))) return 1;
    for (i=0; i<ARRAYSIZE(sizes); ++i)
    {
        UINT n=sizes[i];
        ask("far",n,star(0,0,100,n),star(1000,1000,100,n),20);
        ask("side",n,star(0,0,100,n),star(1000,0,100,n),20);
        ask("notch",n,star(0,0,90,n),ring(0,0,100,n),3);
        ask("touch",n,star(0,0,100,n),box(100,-50,200,50),3);
        ask("inside",n,star(0,0,100,n),star(0,0,200,n),3);
        ask("cross",n,star(0,0,100,n),star(30,0,100,n),3);
    }
    printf("END\n");
    return 0;
}
