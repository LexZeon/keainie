/* SPDX-License-Identifier: MIT
 * GDI+ 往内存 DC 里画（文档「Graphics.FromHDC」「GdipCreateFromHDC」），画过的点第四个字节（透明度）是几：选着 32 位的 CreateCompatibleBitmap、CreateDIBSection，
 * 底先涂成透明度 0。窗口的玻璃上（文档「DwmExtendFrameIntoClientArea」）全看这个字节：0 的混成玻璃，255 的照原样。GDI 自己的 FillRect、TextOut 也比一比。
 * 每格：画过的点里最小、最大的透明度，画上了几成。库：-lgdiplus -lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
#define P __stdcall
typedef struct { float x, y, w, h; } RF;
int P GdiplusStartup(ULONG_PTR *, const void *, void *); int P GdipCreateFromHDC(HDC, void **); int P GdipDeleteGraphics(void *); int P GdipSetCompositingMode(void *, int); int P GdipSetSmoothingMode(void *, int); int P GdipSetTextRenderingHint(void *, int);
int P GdipCreateSolidFill(DWORD, void **); int P GdipDeleteBrush(void *); int P GdipFillRectangleI(void *, void *, int, int, int, int); int P GdipFillEllipseI(void *, void *, int, int, int, int); int P GdipCreatePen1(DWORD, float, int, void **); int P GdipDrawLineI(void *, void *, int, int, int, int); int P GdipGraphicsClear(void *, DWORD);
int P GdipCreateFontFromDC(HDC, void **); int P GdipDrawString(void *, const WCHAR *, int, void *, const RF *, void *, void *);
static DWORD px[64 * 32];
static void look(const char *kind, const char *name, HDC mem, HBITMAP b)
{
    BITMAPINFO i = {{sizeof(BITMAPINFOHEADER), 64, -32, 1, 32}}; int k, n = 0, lo = 255, hi = 0; HDC s = GetDC(NULL); (void)mem; GdiFlush(); GetDIBits(s, b, 0, 32, px, &i, DIB_RGB_COLORS); ReleaseDC(NULL, s);
    for (k = 0; k < 64 * 32; k++) if ((px[k] & 0xffffff) != 0x102030) { int a = px[k] >> 24; n++; if (a < lo) lo = a; if (a > hi) hi = a; }
    printf("GdipAlpha/%s_%s\t%d-%d %s ground=%lu\n", kind, name, n ? lo : -1, n ? hi : -1, n == 0 ? "none" : n == 64 * 32 ? "all" : "some", (unsigned long)(px[64 * 31 + 63] >> 24)); fflush(stdout);
}
int main(void)
{
    struct { UINT32 v; void *cb; BOOL a, b; } in = {1, NULL, 0, 0}; ULONG_PTR token; int kind, what; GdiplusStartup(&token, &in, NULL);
    for (kind = 0; kind < 2; kind++) for (what = 0; what < 14; what++) {
        static const char *names[] = {"fill", "fill_copy", "fill_half", "fill_half_copy", "ellipse", "ellipse_smooth", "line", "line_smooth", "clear", "text", "text_cleartype", "text_anti", "gdi_fill", "gdi_text"};
        BITMAPINFO i = {{sizeof(BITMAPINFOHEADER), 64, -32, 1, 32}}; void *bits, *g, *br, *pen, *f; HDC s = GetDC(NULL), mem = CreateCompatibleDC(s); HBITMAP b = kind ? CreateDIBSection(NULL, &i, 0, &bits, NULL, 0) : CreateCompatibleBitmap(s, 64, 32); int k; RF at = {4, 4, 50, 24}; RECT r = {8, 8, 40, 24}; HGDIOBJ old;
        for (k = 0; k < 64 * 32; k++) px[k] = 0x102030; SetDIBits(s, b, 0, 32, px, &i, DIB_RGB_COLORS); old = SelectObject(mem, b); GdipCreateFromHDC(mem, &g); GdipCreateSolidFill(what == 2 || what == 3 ? 0x80ff8040 : 0xffff8040, &br); GdipCreatePen1(0xffff8040, 3, 2, &pen); SelectObject(mem, GetStockObject(DEFAULT_GUI_FONT)); GdipCreateFontFromDC(mem, &f);
        if (what == 1 || what == 3) GdipSetCompositingMode(g, 1); if (what == 5 || what == 7) GdipSetSmoothingMode(g, 2); if (what == 10) GdipSetTextRenderingHint(g, 5); if (what == 11) GdipSetTextRenderingHint(g, 4);
        if (what < 4) GdipFillRectangleI(g, br, 8, 8, 32, 16); if (what == 4 || what == 5) GdipFillEllipseI(g, br, 8, 8, 32, 16); if (what == 6 || what == 7) GdipDrawLineI(g, pen, 8, 8, 40, 20); if (what == 8) GdipGraphicsClear(g, 0xffff8040); if (what >= 9 && what <= 11) GdipDrawString(g, L"Home", -1, f, &at, NULL, br);
        if (what == 12) { HBRUSH h = CreateSolidBrush(RGB(255, 128, 64)); FillRect(mem, &r, h); DeleteObject(h); } if (what == 13) { SetBkMode(mem, TRANSPARENT); SetTextColor(mem, RGB(255, 128, 64)); TextOutW(mem, 4, 4, L"Home", 4); }
        GdipDeleteGraphics(g); SelectObject(mem, old); look(kind ? "dib" : "ddb", names[what], mem, b); DeleteDC(mem); DeleteObject(b); ReleaseDC(NULL, s);
    }
    printf("GdipAlpha/END\tok\n"); return 0;
}
