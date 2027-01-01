/* pathgrad：GDI+ 的路径渐变画刷（PathGradientBrush），画在内存位图上再读回来 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
typedef float R; typedef int S; typedef struct { R x, y; } PF; typedef struct { int x, y; } PI_; typedef struct { R x, y, w, h; } RF;
typedef struct { UINT32 v; void *cb; BOOL a, b; } SI;
#define F(n, ...) static S (WINAPI *n)(__VA_ARGS__);
F(GdiplusStartup, ULONG_PTR *, const SI *, void *) F(GdipCreateFromHDC, HDC, void **) F(GdipDeleteGraphics, void *) F(GdipCreatePath, int, void **) F(GdipDeletePath, void *) F(GdipAddPathRectangle, void *, R, R, R, R) F(GdipAddPathEllipse, void *, R, R, R, R) F(GdipAddPathPolygon, void *, const PF *, int)
F(GdipCreatePathGradientFromPath, void *, void **) F(GdipCreatePathGradient, const PF *, int, int, void **) F(GdipSetPathGradientCenterPoint, void *, const PF *) F(GdipGetPathGradientCenterPoint, void *, PF *) F(GdipSetPathGradientCenterColor, void *, UINT32) F(GdipSetPathGradientSurroundColorsWithCount, void *, const UINT32 *, int *) F(GdipGetPathGradientSurroundColorCount, void *, int *) F(GdipGetPathGradientPointCount, void *, int *) F(GdipGetPathGradientRect, void *, RF *)
F(GdipFillRectangle, void *, void *, R, R, R, R) F(GdipFillPath, void *, void *, void *) F(GdipDeleteBrush, void *) F(GdipSetPathGradientFocusScales, void *, R, R) F(GdipSetPathGradientWrapMode, void *, int) F(GdipSetPathGradientBlend, void *, const R *, const R *, int) F(GdipSetPathGradientPresetBlend, void *, const UINT32 *, const R *, int) F(GdipSetPathGradientSigmaBlend, void *, R, R) F(GdipSetPathGradientLinearBlend, void *, R, R) F(GdipSetPathGradientGammaCorrection, void *, BOOL) F(GdipSetSmoothingMode, void *, int) F(GdipCreatePen1, UINT32, R, int, void **) F(GdipDrawLine, void *, void *, R, R, R, R) F(GdipSetPathGradientTransform, void *, void *) F(GdipCreateMatrix2, R, R, R, R, R, R, void **) F(GdipSetWorldTransform, void *, void *) F(GdipAddPathLine, void *, R, R, R, R) F(GdipAddPathBezier, void *, R, R, R, R, R, R, R, R)
#define W 64
#define H 32
static HDC dc; static UINT32 *bits; static void *g;
static void clean(void) { int i; GdiFlush(); for (i = 0; i < W * H; i++) bits[i] = 0xff102030; }
static void show(const char *what, S s)
{
    int x, y; GdiFlush(); printf("  %s\t%d\n", what, s); for (y = 1; y < H; y += 6) { printf("   "); for (x = 1; x < W; x += 10) printf(" %06x", (unsigned)(bits[y * W + x] & 0xffffff)); printf("\n"); }
}
static void *rect_brush(R x, R y, R w, R h) { void *p, *b = 0; GdipCreatePath(0, &p); GdipAddPathRectangle(p, x, y, w, h); GdipCreatePathGradientFromPath(p, &b); GdipDeletePath(p); return b; }
static void fill(const char *what, void *b) { clean(); show(what, GdipFillRectangle(g, b, 0, 0, W, H)); GdipDeleteBrush(b); }
static UINT32 red = 0xffff0000, colours[5] = {0xffff0000, 0xff00ff00, 0xff0000ff, 0xffffff00, 0xff00ffff};
static void centre(void)
{
    static const struct { const char *n; PF c; } all[] = {{"corner", {0, 0}}, {"far corner", {W, H}}, {"edge", {32, 0}}, {"side", {0, 16}}, {"inside", {20, 10}}, {"outside", {-10, -10}}, {"beyond", {100, 16}}}; int i, n; void *b;
    for (i = 0; i < 7; i++) { PF q = {7, 7}; b = rect_brush(0, 0, W, H); S s = GdipSetPathGradientCenterPoint(b, &all[i].c); GdipGetPathGradientCenterPoint(b, &q); GdipSetPathGradientCenterColor(b, 0xff0000ff); n = 1; GdipSetPathGradientSurroundColorsWithCount(b, &red, &n); printf("  point %s\t%d %g %g\n", all[i].n, s, q.x, q.y); fill(all[i].n, b); }
    b = rect_brush(0, 0, W, H); { PF q; GdipGetPathGradientCenterPoint(b, &q); RF r; int k = 0, m = 0; GdipGetPathGradientRect(b, &r); GdipGetPathGradientSurroundColorCount(b, &k); GdipGetPathGradientPointCount(b, &m); printf("  fresh\t%g %g rect %g %g %g %g colours %d points %d\n", q.x, q.y, r.x, r.y, r.w, r.h, k, m); } fill("fresh", b);
}
static void surround(void)
{
    int n, i; for (i = 1; i <= 5; i++) { char t[30]; void *b = rect_brush(4, 4, 50, 24); GdipSetPathGradientCenterColor(b, 0xffffffff); n = i; S s = GdipSetPathGradientSurroundColorsWithCount(b, colours, &n); sprintf(t, "colours %d", i); printf("  set %d\t%d now %d\n", i, s, n); fill(t, b); }
}
static void shapes(void)
{
    void *p, *b; PF tri[] = {{32, 2}, {60, 30}, {4, 30}}, star[] = {{32, 0}, {40, 31}, {2, 10}, {62, 10}, {22, 31}}; int n = 1; GdipCreatePath(0, &p); GdipAddPathEllipse(p, 2, 2, 58, 28); GdipCreatePathGradientFromPath(p, &b); GdipSetPathGradientCenterColor(b, 0xff0000ff); GdipSetPathGradientSurroundColorsWithCount(b, &red, &n); clean(); show("ellipse", GdipFillPath(g, b, p)); GdipDeleteBrush(b); GdipDeletePath(p);
    GdipCreatePathGradient(tri, 3, 4, &b); GdipSetPathGradientCenterColor(b, 0xff0000ff); n = 1; GdipSetPathGradientSurroundColorsWithCount(b, &red, &n); fill("triangle", b); GdipCreatePathGradient(tri, 3, 0, &b); GdipSetPathGradientCenterColor(b, 0xff0000ff); n = 1; GdipSetPathGradientSurroundColorsWithCount(b, &red, &n); fill("triangle tiled", b);
    GdipCreatePathGradient(star, 5, 4, &b); GdipSetPathGradientCenterColor(b, 0xff0000ff); n = 1; GdipSetPathGradientSurroundColorsWithCount(b, &red, &n); fill("star", b); GdipCreatePath(0, &p); GdipAddPathRectangle(p, 2, 2, 24, 28); GdipAddPathRectangle(p, 34, 2, 24, 28); S s = GdipCreatePathGradientFromPath(p, &b); printf("  two\t%d\n", s); if (!s) { GdipSetPathGradientCenterColor(b, 0xff0000ff); n = 1; GdipSetPathGradientSurroundColorsWithCount(b, &red, &n); fill("two rectangles", b); } GdipDeletePath(p); GdipCreatePath(0, &p); b = (void *)7; s = GdipCreatePathGradientFromPath(p, &b); printf("  empty\t%d %s\n", s, b == (void *)7 ? "untouched" : b ? "made" : "null"); GdipDeletePath(p);
}
static void blends(void)
{
    R f[] = {0, 1, 0}, at[] = {0, 0.5f, 1}; UINT32 c[] = {0xff000000, 0xffff0000, 0xffffffff}; int n = 1; void *b;
#define START b = rect_brush(0, 0, W, H); GdipSetPathGradientCenterColor(b, 0xff0000ff); n = 1; GdipSetPathGradientSurroundColorsWithCount(b, &red, &n);
    START S s = GdipSetPathGradientBlend(b, f, at, 3); printf("  blend\t%d\n", s); fill("blend", b); START s = GdipSetPathGradientPresetBlend(b, c, at, 3); printf("  preset\t%d\n", s); fill("preset", b); START s = GdipSetPathGradientLinearBlend(b, 0.5f, 1); printf("  linear\t%d\n", s); fill("linear", b); START s = GdipSetPathGradientSigmaBlend(b, 0.5f, 1); printf("  sigma\t%d\n", s); fill("sigma", b); START s = GdipSetPathGradientFocusScales(b, 0.5f, 0.5f); printf("  focus\t%d\n", s); fill("focus", b); START s = GdipSetPathGradientFocusScales(b, 0, 0.5f); printf("  focus one\t%d\n", s); fill("focus one", b); START s = GdipSetPathGradientGammaCorrection(b, TRUE); printf("  gamma\t%d\n", s); fill("gamma", b);
}
static void wraps(void)
{
    int i, n; for (i = 0; i < 5; i++) { char t[20]; void *b = rect_brush(10, 6, 20, 10); GdipSetPathGradientCenterColor(b, 0xff0000ff); n = 1; GdipSetPathGradientSurroundColorsWithCount(b, &red, &n); S s = GdipSetPathGradientWrapMode(b, i); sprintf(t, "wrap %d", i); printf("  set %d\t%d\n", i, s); fill(t, b); } void *m, *b = rect_brush(0, 0, 32, 16); GdipCreateMatrix2(2, 0, 0, 2, 0, 0, &m); GdipSetPathGradientCenterColor(b, 0xff0000ff); n = 1; GdipSetPathGradientSurroundColorsWithCount(b, &red, &n); GdipSetPathGradientTransform(b, m); fill("own transform", b); b = rect_brush(0, 0, 32, 16); GdipSetPathGradientCenterColor(b, 0xff0000ff); n = 1; GdipSetPathGradientSurroundColorsWithCount(b, &red, &n); GdipSetWorldTransform(g, m); clean(); show("world transform", GdipFillRectangle(g, b, 0, 0, 32, 16)); GdipDeleteBrush(b);
}
static void clear_(void) { void *b = rect_brush(0, 0, W, H); int n = 1; UINT32 c = 0x80ff0000, z = 0; GdipSetPathGradientCenterColor(b, 0x800000ff); GdipSetPathGradientSurroundColorsWithCount(b, &c, &n); fill("half", b); b = rect_brush(0, 0, W, H); GdipSetPathGradientCenterColor(b, 0xff0000ff); n = 1; GdipSetPathGradientSurroundColorsWithCount(b, &z, &n); fill("to nothing", b); b = rect_brush(0, 0, W, H); GdipSetPathGradientCenterColor(b, 0); n = 1; GdipSetPathGradientSurroundColorsWithCount(b, &red, &n); fill("from nothing", b); }
int main(int argc, char **argv)
{
    const char *p = argc > 1 ? argv[1] : "centre"; setvbuf(stdout, 0, _IONBF, 0); HMODULE m = LoadLibraryA("gdiplus.dll");
#define G(n) *(FARPROC *)&n = GetProcAddress(m, #n); if (!n) printf("no " #n "\n");
    G(GdiplusStartup) G(GdipCreateFromHDC) G(GdipDeleteGraphics) G(GdipCreatePath) G(GdipDeletePath) G(GdipAddPathRectangle) G(GdipAddPathEllipse) G(GdipAddPathPolygon) G(GdipCreatePathGradientFromPath) G(GdipCreatePathGradient) G(GdipSetPathGradientCenterPoint) G(GdipGetPathGradientCenterPoint) G(GdipSetPathGradientCenterColor) G(GdipSetPathGradientSurroundColorsWithCount) G(GdipGetPathGradientSurroundColorCount) G(GdipGetPathGradientPointCount) G(GdipGetPathGradientRect) G(GdipFillRectangle) G(GdipFillPath) G(GdipDeleteBrush) G(GdipSetPathGradientFocusScales) G(GdipSetPathGradientWrapMode) G(GdipSetPathGradientBlend) G(GdipSetPathGradientPresetBlend) G(GdipSetPathGradientSigmaBlend) G(GdipSetPathGradientLinearBlend) G(GdipSetPathGradientGammaCorrection) G(GdipSetSmoothingMode) G(GdipCreatePen1) G(GdipDrawLine) G(GdipSetPathGradientTransform) G(GdipCreateMatrix2) G(GdipSetWorldTransform) G(GdipAddPathLine) G(GdipAddPathBezier)
    SI si = {1}; ULONG_PTR t; printf("%s\n  start\t%d\n", p, GdiplusStartup(&t, &si, 0)); BITMAPINFO bi = {{sizeof(bi.bmiHeader), W, -H, 1, 32}}; dc = CreateCompatibleDC(0); SelectObject(dc, CreateDIBSection(dc, &bi, 0, (void **)&bits, 0, 0)); GdipCreateFromHDC(dc, &g);
    if (!strcmp(p, "centre")) centre(); else if (!strcmp(p, "surround")) surround(); else if (!strcmp(p, "shapes")) shapes(); else if (!strcmp(p, "blends")) blends(); else if (!strcmp(p, "wraps")) wraps(); else if (!strcmp(p, "clear")) clear_(); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
