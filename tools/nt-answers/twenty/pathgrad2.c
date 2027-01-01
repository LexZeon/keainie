// pathgrad2：路径渐变画刷的焦点、伽马、平铺，形状和变换换着来
#include <windows.h>
#include <stdio.h>
#include <string.h>
typedef float R; typedef struct { R x, y; } PF; typedef struct { UINT32 v; void *cb; BOOL a, b; } SI;
#define F(n, ...) static int (WINAPI *n)(__VA_ARGS__);
#define ALL F(GdiplusStartup, ULONG_PTR *, const SI *, void *) F(GdipCreateFromHDC, HDC, void **) F(GdipCreatePath, int, void **) F(GdipDeletePath, void *) F(GdipAddPathRectangle, void *, R, R, R, R) F(GdipAddPathEllipse, void *, R, R, R, R) F(GdipAddPathPolygon, void *, const PF *, int) F(GdipCreatePathGradientFromPath, void *, void **) F(GdipSetPathGradientCenterPoint, void *, const PF *) F(GdipSetPathGradientCenterColor, void *, UINT32) F(GdipSetPathGradientSurroundColorsWithCount, void *, const UINT32 *, int *) F(GdipFillRectangle, void *, void *, R, R, R, R) F(GdipDeleteBrush, void *) F(GdipSetPathGradientFocusScales, void *, R, R) F(GdipGetPathGradientFocusScales, void *, R *, R *) F(GdipSetPathGradientWrapMode, void *, int) F(GdipSetPathGradientBlend, void *, const R *, const R *, int) F(GdipSetPathGradientPresetBlend, void *, const UINT32 *, const R *, int) F(GdipSetPathGradientGammaCorrection, void *, BOOL) F(GdipScalePathGradientTransform, void *, R, R, int) F(GdipRotatePathGradientTransform, void *, R, int) F(GdipTranslatePathGradientTransform, void *, R, R, int) F(GdipScaleWorldTransform, void *, R, R, int) F(GdipResetWorldTransform, void *) F(GdipCreateLineBrush, const PF *, const PF *, UINT32, UINT32, int, void **) F(GdipSetLineGammaCorrection, void *, BOOL) F(GdipSetLineBlend, void *, const R *, const R *, int) F(GdipSetLinePresetBlend, void *, const UINT32 *, const R *, int) F(GdipCreatePathGradient, const PF *, int, int, void **)
ALL
#undef F
enum { W = 72, H = 40 };
static UINT32 *bits; static void *g; static UINT32 red = 0xffff0000, blue = 0xff0000ff;
static void fill(const char *what, void *b)
{
    for (int i = 0; i < W * H; i++) bits[i] = 0xff102030; int s = GdipFillRectangle(g, b, 0, 0, W, H); GdiFlush(); printf("  %s\t%d\n", what, s);
    for (int y = 2; y < H; y += 5) { printf("   "); for (int x = 1; x < W; x += 7) printf(" %06x", (unsigned)(bits[y * W + x] & 0xffffff)); printf("\n"); } GdipDeleteBrush(b);
}
static void *from2(void *p, UINT32 inner, UINT32 outer) { void *b = 0; GdipCreatePathGradientFromPath(p, &b); GdipDeletePath(p); int n = 1; GdipSetPathGradientCenterColor(b, inner); GdipSetPathGradientSurroundColorsWithCount(b, &outer, &n); return b; }
static void *from(void *p) { return from2(p, blue, red); }
static void *path(int kind)
{
    void *p; GdipCreatePath(0, &p); static const PF tri[] = {{36, 2}, {68, 38}, {4, 38}}, dia[] = {{36, 1}, {70, 20}, {36, 39}, {2, 20}};
    if (kind == 0) GdipAddPathEllipse(p, 2, 2, 66, 36); else if (kind == 1) GdipAddPathPolygon(p, tri, 3); else if (kind == 2) GdipAddPathPolygon(p, dia, 4); else if (kind == 3) GdipAddPathRectangle(p, 0, 0, W, H); else if (kind == 4) GdipAddPathRectangle(p, 10, 6, 20, 10); else if (kind == 5) GdipAddPathRectangle(p, 10.5f, 6.25f, 20.5f, 10.25f); else GdipAddPathEllipse(p, 10, 6, 20, 12);
    return p;
}
int main(int argc, char **argv)
{
    const char *p = argc > 1 ? argv[1] : "focus"; setvbuf(stdout, 0, _IONBF, 0); HMODULE m = LoadLibraryA("gdiplus.dll"); char t[60];
#define F(n, ...) *(FARPROC *)&n = GetProcAddress(m, #n); if (!n) printf("no " #n "\n");
    ALL
    SI si = {1}; ULONG_PTR k; GdiplusStartup(&k, &si, 0); printf("%s\n", p); BITMAPINFO bi = {{sizeof(bi.bmiHeader), W, -H, 1, 32}}; HDC dc = CreateCompatibleDC(0); SelectObject(dc, CreateDIBSection(dc, &bi, 0, (void **)&bits, 0, 0)); GdipCreateFromHDC(dc, &g);
    if (!strcmp(p, "focus")) for (int i = 0; i < 3; i++) { static const R f[][2] = {{0.5f, 0.5f}, {0.8f, 0.2f}, {0, 0.6f}}; for (int j = 0; j < 3; j++) { void *b = from(path(i)); GdipSetPathGradientFocusScales(b, f[j][0], f[j][1]); sprintf(t, "shape %d focus %g %g", i, f[j][0], f[j][1]); fill(t, b); } }
    else if (!strcmp(p, "scales")) { static const R f[][2] = {{1, 1}, {1.5f, 0.5f}, {-0.5f, 0.5f}, {1, 0}, {0, 1}, {0.99f, 0.99f}}; for (int j = 0; j < 6; j++) { void *b = from(path(3)); R x = 7, y = 7; int s = GdipSetPathGradientFocusScales(b, f[j][0], f[j][1]); GdipGetPathGradientFocusScales(b, &x, &y); printf("  set %g %g\t%d now %g %g\n", f[j][0], f[j][1], s, x, y); fill("fill", b); } }
    else if (!strcmp(p, "mixed")) { R v[] = {0, 1, 0.2f}, at[] = {0, 0.4f, 1}; UINT32 c[] = {0xff000000, 0xffff0000, 0xffffffff}; PF off = {20, 12}; void *b = from(path(3)); GdipSetPathGradientBlend(b, v, at, 3); GdipSetPathGradientFocusScales(b, 0.5f, 0.5f); fill("blend", b); b = from(path(3)); GdipSetPathGradientPresetBlend(b, c, at, 3); GdipSetPathGradientFocusScales(b, 0.5f, 0.5f); fill("preset", b); b = from(path(3)); GdipSetPathGradientCenterPoint(b, &off); GdipSetPathGradientFocusScales(b, 0.5f, 0.25f); fill("centre", b); b = from(path(3)); int n = 4; UINT32 four[] = {0xffff0000, 0xff00ff00, 0xff0000ff, 0xffffff00}; GdipSetPathGradientSurroundColorsWithCount(b, four, &n); GdipSetPathGradientCenterColor(b, 0xffffffff); GdipSetPathGradientFocusScales(b, 0.5f, 0.5f); fill("colours", b); }
    else if (!strcmp(p, "gamma")) { static const UINT32 c[][2] = {{0xff0000ff, 0xffff0000}, {0xff808080, 0xff202020}, {0xffc08040, 0xff4080c0}, {0x80ffffff, 0xff000000}, {0x00ffffff, 0xff336699}}; for (int j = 0; j < 5; j++) { void *b = from2(path(3), c[j][0], c[j][1]); GdipSetPathGradientGammaCorrection(b, 1); sprintf(t, "colours %d", j); fill(t, b); } R v[] = {0, 1, 0.2f}, at[] = {0, 0.4f, 1}; UINT32 q[] = {0xff102030, 0xffc08040, 0xffffffff}; void *b = from(path(3)); GdipSetPathGradientPresetBlend(b, q, at, 3); GdipSetPathGradientGammaCorrection(b, 1); fill("preset", b); b = from(path(3)); GdipSetPathGradientBlend(b, v, at, 3); GdipSetPathGradientGammaCorrection(b, 1); fill("blend", b); }
    else if (!strcmp(p, "line")) { static const UINT32 c[][2] = {{0xff0000ff, 0xffff0000}, {0xff808080, 0xff202020}, {0xffc08040, 0xff4080c0}, {0x80ffffff, 0xff000000}}; PF a = {0, 0}, z = {W, 0}; for (int j = 0; j < 4; j++) for (int on = 0; on < 2; on++) { void *b = 0; GdipCreateLineBrush(&a, &z, c[j][0], c[j][1], 0, &b); GdipSetLineGammaCorrection(b, on); for (int i = 0; i < W * H; i++) bits[i] = 0xff102030; int s = GdipFillRectangle(g, b, 0, 0, W, H); GdiFlush(); printf("  line %d gamma %d\t%d\n   ", j, on, s); for (int x = 1; x < W; x += 5) printf(" %06x", (unsigned)(bits[x] & 0xffffff)); printf("\n"); GdipDeleteBrush(b); } }
    else if (!strcmp(p, "tiles")) for (int i = 4; i < 7; i++) for (int w = 0; w < 5; w += i == 4 ? 4 : 3) { void *b = from(path(i)); GdipSetPathGradientWrapMode(b, w); sprintf(t, "shape %d wrap %d", i, w); fill(t, b); }
    else if (!strcmp(p, "turned")) { void *b = from(path(4)); GdipSetPathGradientWrapMode(b, 0); GdipScalePathGradientTransform(b, 1.5f, 2, 0); fill("scaled", b); b = from(path(4)); GdipSetPathGradientWrapMode(b, 3); GdipTranslatePathGradientTransform(b, 3, 2, 0); fill("moved", b); b = from(path(4)); GdipSetPathGradientWrapMode(b, 0); GdipRotatePathGradientTransform(b, 90, 0); fill("quarter", b); b = from(path(4)); GdipSetPathGradientWrapMode(b, 0); GdipScaleWorldTransform(g, 2, 2, 0); fill("world", b); GdipResetWorldTransform(g); b = from(path(4)); GdipSetPathGradientWrapMode(b, 0); GdipRotatePathGradientTransform(b, 30, 0); fill("turned", b); }
    TerminateProcess(GetCurrentProcess(), 0); return 0;
}
