// SPDX-License-Identifier: LGPL-2.1-or-later
// 点很多的路径（折线图一类）：收口、画、问点在不在里面、面积、长度、简化、三角化、求外形、和矩形相交
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <initializer_list>
#include <d3d11.h>
#include <d2d1_1.h>
#ifdef __GNUC__   // 不链 C++ 运行库也编得过
extern "C" { void *_ZTVN10__cxxabiv120__si_class_type_infoE[8]; void *_ZTVN10__cxxabiv117__class_type_infoE[8]; void __cxa_pure_virtual() {} }
#endif
static ID2D1Factory1 *f; static ID2D1DeviceContext *c; static ID2D1Bitmap1 *t, *r; static ID2D1SolidColorBrush *red;
static LARGE_INTEGER F; static int timing;
static double now() { LARGE_INTEGER n; QueryPerformanceCounter(&n); return n.QuadPart * 1000. / F.QuadPart; }
struct Count : ID2D1SimplifiedGeometrySink { UINT figs, lines, curves; Count() : figs(0), lines(0), curves(0) {} STDMETHODIMP QueryInterface(REFIID, void **) { return E_NOINTERFACE; } STDMETHODIMP_(ULONG) AddRef() { return 1; } STDMETHODIMP_(ULONG) Release() { return 1; }
    STDMETHODIMP_(void) SetFillMode(D2D1_FILL_MODE) {} STDMETHODIMP_(void) SetSegmentFlags(D2D1_PATH_SEGMENT) {} STDMETHODIMP_(void) BeginFigure(D2D1_POINT_2F, D2D1_FIGURE_BEGIN) { figs++; } STDMETHODIMP_(void) AddLines(const D2D1_POINT_2F *, UINT32 n) { lines += n; } STDMETHODIMP_(void) AddBeziers(const D2D1_BEZIER_SEGMENT *, UINT32 n) { curves += n; } STDMETHODIMP_(void) EndFigure(D2D1_FIGURE_END) {} STDMETHODIMP Close() { return S_OK; } };
struct Tris : ID2D1TessellationSink { double area; UINT n; Tris() : area(0), n(0) {} STDMETHODIMP QueryInterface(REFIID, void **) { return E_NOINTERFACE; } STDMETHODIMP_(ULONG) AddRef() { return 1; } STDMETHODIMP_(ULONG) Release() { return 1; }
    STDMETHODIMP_(void) AddTriangles(const D2D1_TRIANGLE *q, UINT32 k) { n += k; while (k--) { area += fabs(((double)q->point2.x - q->point1.x) * ((double)q->point3.y - q->point1.y) - ((double)q->point3.x - q->point1.x) * ((double)q->point2.y - q->point1.y)) / 2; q++; } } STDMETHODIMP Close() { return S_OK; } };
static unsigned seed; static unsigned roll() { seed = seed * 1103515245 + 12345; return (seed >> 16) & 0x7fff; }
// 形状：chart 折线图（左右单调、上下乱跳）；star 一笔画成的乱线（自己和自己乱交）；wave 圆滑的曲线图；comb 梳子
static ID2D1PathGeometry *make(const char *kind, int n, HRESULT *hr, int mode)
{
    ID2D1PathGeometry *p; ID2D1GeometrySink *s; f->CreatePathGeometry(&p); p->Open(&s); seed = 7; if (mode) s->SetFillMode(D2D1_FILL_MODE_WINDING);
    if (!strcmp(kind, "chart")) { s->BeginFigure({0, 60}, D2D1_FIGURE_BEGIN_FILLED); for (int i = 0; i < n; i++) s->AddLine({i * 90.f / (n - 1), 4 + roll() % 4800 / 100.f}); s->AddLine({90, 60}); }
    else if (!strcmp(kind, "star")) { s->BeginFigure({45, 30}, D2D1_FIGURE_BEGIN_FILLED); for (int i = 0; i < n; i++) s->AddLine({roll() % 9000 / 100.f, roll() % 6000 / 100.f}); }
    else if (!strcmp(kind, "comb")) { s->BeginFigure({0, 60}, D2D1_FIGURE_BEGIN_FILLED); for (int i = 0; i < n; i++) s->AddLine({i * 90.f / (n - 1), i & 1 ? 8.f : 40.f}); s->AddLine({90, 60}); }
    else { float y = 30; s->BeginFigure({0, 60}, D2D1_FIGURE_BEGIN_FILLED); s->AddLine({0, y}); for (int i = 0; i < n; i++) { float a = i * 90.f / n, b = (i + 1) * 90.f / n, e = 4 + roll() % 4800 / 100.f; s->AddBezier({{(a + b) / 2, y}, {(a + b) / 2, e}, {b, e}}); y = e; } s->AddLine({90, 60}); }
    s->EndFigure(D2D1_FIGURE_END_CLOSED); double was = now(); *hr = s->Close(); was = now() - was; if (timing) printf("  close %.2f ms\n", was); s->Release(); return p;
}
static void draw(const char *what, ID2D1Geometry *g, int stroke)
{
    c->BeginDraw(); c->Clear(); double was = now(); if (stroke) c->DrawGeometry(g, red, .5f); else c->FillGeometry(g, red); HRESULT hr = c->EndDraw(); was = now() - was; if (timing) printf("  %s %.2f ms\n", what, was);
    D2D1_POINT_2U o = {0, 0}; D2D1_RECT_U u = {0, 0, 96, 64}; r->CopyFromBitmap(&o, t, &u); D2D1_MAPPED_RECT m; r->Map(D2D1_MAP_OPTIONS_READ, &m); double sum = 0; char row[9]; for (int y = 0; y < 64; y++) for (int x = 0; x < 96; x++) sum += ((DWORD *)(m.bits + y * m.pitch))[x] >> 24;
    for (int i = 0; i < 8; i++) { double q = 0; for (int y = i * 8; y < i * 8 + 8; y++) for (int x = 0; x < 96; x++) q += ((DWORD *)(m.bits + y * m.pitch))[x] >> 24; row[i] = '0' + (int)(q / 255 / 96 / 8 * 9.49); } row[8] = 0; r->Unmap(); printf("%s %08lx cover %.0f rows %s\n", what, hr, floor(sum / 255 / 40 + .5) * 40, row);
}
int main(int argc, char **argv)
{
    // 题单把「chart 335」当一个参数给，这里拆开
    static char *split[8]; int parts = 1; split[0] = argv[0];
    for (int i = 1; i < argc; i++) for (char *p = strtok(argv[i], " "); p && parts < 8; p = strtok(0, " ")) split[parts++] = p;
    argc = parts; argv = split;
    const char *kind = argc > 1 && argv[1][0] ? argv[1] : "chart"; int n = argc > 2 ? atoi(argv[2]) : 335, mode = argc > 3 ? atoi(argv[3]) : 0; timing = argc > 4; if (timing && !strcmp(argv[3], "x")) mode = 0;
    setvbuf(stdout, NULL, _IONBF, 0); QueryPerformanceFrequency(&F); ID3D11Device *dev = NULL; ID3D11DeviceContext *ctx = NULL; HRESULT hr = E_FAIL; for (auto k : {D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP}) if (FAILED(hr)) hr = D3D11CreateDevice(NULL, k, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &dev, NULL, &ctx);
    IDXGIDevice *x; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&x); D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), NULL, (void **)&f); ID2D1Device *d; f->CreateDevice(x, &d); d->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &c);
    D2D1_BITMAP_PROPERTIES1 p = {}; p.pixelFormat = {DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}; p.dpiX = p.dpiY = 96; p.bitmapOptions = D2D1_BITMAP_OPTIONS_TARGET; c->CreateBitmap({96, 64}, NULL, 0, &p, &t); p.bitmapOptions = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW; c->CreateBitmap({96, 64}, NULL, 0, &p, &r); c->SetTarget(t); c->CreateSolidColorBrush(D2D1::ColorF(1, 0, 0, 1), &red);
    ID2D1PathGeometry *g = make(kind, n, &hr, mode); printf("%s %d mode %d close %08lx\n", kind, n, mode, hr); UINT32 a = 9, b = 9; hr = g->GetFigureCount(&a); g->GetSegmentCount(&b); printf("figures %08lx %u segments %u\n", hr, a, b);
    draw("fill", g, 0); draw("stroke", g, 1); double was = now();
#define DONE(name) do { if (timing) printf("  %s %.2f ms\n", name, now() - was); } while (0)
    int in = 0; for (int i = 0; i < 400; i++) { BOOL h = FALSE; D2D1_POINT_2F q = {(i % 20) * 4.5f + 2.13f, (i / 20) * 3.f + 1.37f}; hr = g->FillContainsPoint(q, NULL, .25f, &h); in += h; } printf("inside %08lx %d\n", hr, in); DONE("inside"); was = now();
    float v = -1; hr = g->ComputeArea(NULL, .25f, &v); printf("area %08lx %.0f\n", hr, v); DONE("area"); was = now(); v = -1; hr = g->ComputeLength(NULL, .25f, &v); printf("length %08lx %.0f\n", hr, v); DONE("length"); was = now();
    D2D1_RECT_F bo = {}; hr = g->GetBounds(NULL, &bo); printf("bounds %08lx %.1f %.1f %.1f %.1f\n", hr, bo.left, bo.top, bo.right, bo.bottom); hr = g->GetWidenedBounds(1, NULL, NULL, .25f, &bo); printf("widened %08lx %.0f %.0f %.0f %.0f\n", hr, bo.left, bo.top, bo.right, bo.bottom); DONE("widened"); was = now();
    Count k; hr = g->Simplify(D2D1_GEOMETRY_SIMPLIFICATION_OPTION_CUBICS_AND_LINES, NULL, .25f, &k); printf("simplify %08lx %u %u %u\n", hr, k.figs, k.lines, k.curves); DONE("simplify"); was = now();
    Tris tr; hr = g->Tessellate(NULL, .25f, &tr); printf("tessellate %08lx area %.0f\n", hr, tr.area); if (timing) printf("  triangles %u ms\n", tr.n); DONE("tessellate"); was = now();
    ID2D1PathGeometry *o; ID2D1GeometrySink *s; f->CreatePathGeometry(&o); o->Open(&s); hr = g->Outline(NULL, .25f, s); HRESULT hc = s->Close(); printf("outline %08lx %08lx", hr, hc); DONE("outline"); was = now(); v = -1; o->ComputeArea(NULL, .25f, &v); printf(" area %.0f\n", v); DONE("outline area"); was = now();
    ID2D1RectangleGeometry *q; f->CreateRectangleGeometry({10, 10, 70, 50}, &q); ID2D1PathGeometry *w; for (auto op : {D2D1_COMBINE_MODE_UNION, D2D1_COMBINE_MODE_INTERSECT, D2D1_COMBINE_MODE_XOR, D2D1_COMBINE_MODE_EXCLUDE}) { f->CreatePathGeometry(&w); w->Open(&s); hr = g->CombineWithGeometry(q, op, NULL, .25f, s); hc = s->Close(); v = -1; w->ComputeArea(NULL, .25f, &v); printf("combine %d %08lx %08lx area %.0f\n", op, hr, hc, v); DONE("combine"); was = now(); }
    D2D1_GEOMETRY_RELATION re = (D2D1_GEOMETRY_RELATION)9; hr = g->CompareWithGeometry(q, NULL, .25f, &re); printf("compare %08lx %d\n", hr, re); DONE("compare"); was = now();
    f->CreatePathGeometry(&w); w->Open(&s); hr = g->Widen(.5f, NULL, NULL, .25f, s); hc = s->Close(); printf("widen %08lx %08lx\n", hr, hc); DONE("widen");
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
