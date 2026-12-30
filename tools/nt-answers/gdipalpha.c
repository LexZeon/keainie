/* SPDX-License-Identifier: MIT
 * GDI+ 往内存 DC 里画（文档「Graphics.FromHDC」「GdipCreateFromHDC」），画过的点第四个字节（透明度）是几：选着 32 位的 CreateCompatibleBitmap、CreateDIBSection，
 * 底先涂成透明度 0。窗口的玻璃上（文档「DwmExtendFrameIntoClientArea」）全看这个字节：0 的混成玻璃，255 的照原样。GDI 自己的 FillRect、TextOut 也比一比。
 * --pixels 输出每个点的 ARGB，--clip 换成半透明底并加裁剪框。无参数照旧。
 * --layout 在相同底色上比较短框、长框及 NoClip。
 * 每格：画过的点里最小、最大的透明度，画上了几成。库：-lgdiplus -lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define P __stdcall
typedef struct { float x, y, w, h; } RF;
int P GdiplusStartup(ULONG_PTR *, const void *, void *); int P GdipCreateFromHDC(HDC, void **); int P GdipDeleteGraphics(void *); int P GdipSetCompositingMode(void *, int); int P GdipSetSmoothingMode(void *, int); int P GdipSetTextRenderingHint(void *, int);
int P GdipCreateSolidFill(DWORD, void **); int P GdipDeleteBrush(void *); int P GdipFillRectangleI(void *, void *, int, int, int, int); int P GdipFillEllipseI(void *, void *, int, int, int, int); int P GdipCreatePen1(DWORD, float, int, void **); int P GdipDrawLineI(void *, void *, int, int, int, int); int P GdipGraphicsClear(void *, DWORD);
int P GdipCreateFontFromDC(HDC, void **); int P GdipDrawString(void *, const WCHAR *, int, void *, const RF *, void *, void *);
int P GdipDeleteFont(void *); int P GdipDeletePen(void *); void P GdiplusShutdown(ULONG_PTR);
int P GdipSetClipRectI(void *, int, int, int, int, int);
static DWORD px[64 * 32];
static void look(const char *kind, const char *name, HBITMAP b, int pixels)
{
    BITMAPINFO i = {{sizeof(BITMAPINFOHEADER), 64, -32, 1, 32}}; int k, n = 0, lo = 255, hi = 0; HDC s = GetDC(NULL);
    GdiFlush();
    if (GetDIBits(s, b, 0, 32, px, &i, DIB_RGB_COLORS) != 32) {
        printf("GdipAlpha/%s_%s\tGetDIBits failed\n", kind, name);
        ReleaseDC(NULL, s);
        return;
    }
    ReleaseDC(NULL, s);
    /* 真机原卷只记极值。另问平滑边缘的每个点、字的颜色和裁剪框外的底。 */
    if (pixels) {
        printf("GdipAlpha/%s_%s\t", kind, name);
        for (k = 0; k < 64 * 32; k++) printf("%08lx", px[k]);
        putchar('\n');
        return;
    }
    for (k = 0; k < 64 * 32; k++) if ((px[k] & 0xffffff) != 0x102030) { int a = px[k] >> 24; n++; if (a < lo) lo = a; if (a > hi) hi = a; }
    printf("GdipAlpha/%s_%s\t%d-%d %s ground=%lu\n", kind, name, n ? lo : -1, n ? hi : -1, n == 0 ? "none" : n == 64 * 32 ? "all" : "some", (unsigned long)(px[64 * 31 + 63] >> 24)); fflush(stdout);
}
int P GdipCreateStringFormat(int, LANGID, void **); int P GdipDeleteStringFormat(void *);

/* 文档 Graphics::DrawString、StringFormatFlagsNoClip、Graphics::SetClip。
 * 短框横穿第一行，未设 NoClip 时下半截应保留底色。再用显式裁剪核两种框的交集。 */
static int layout(void)
{
    const DWORD ground = 0x40102030;
    BITMAPINFO info = {{sizeof(BITMAPINFOHEADER), 64, -32, 1, 32}};
    DWORD full[64 * 32];
    int kind, half, hint, pass, k;
    for (kind = 0; kind < 2; kind++) for (half = 0; half < 2; half++) for (hint = 0; hint < 6; hint++) {
        HDC s = GetDC(NULL), mem = CreateCompatibleDC(s);
        void *bits, *g, *br, *f, *fmt;
        HBITMAP b = kind ? CreateDIBSection(NULL, &info, 0, &bits, NULL, 0) : CreateCompatibleBitmap(s, 64, 32);
        int above = 0, below = 0, restored = 0, bad[3] = {0};
        if (!s || !mem || !b || !SelectObject(mem, GetStockObject(DEFAULT_GUI_FONT)) ||
            GdipCreateFontFromDC(mem, &f) || GdipCreateSolidFill(half ? 0x80ff8040 : 0xffff8040, &br) ||
            GdipCreateStringFormat(0x4000, 0, &fmt)) return 1;
        for (pass = 0; pass < 4; pass++) {
            RF at = {4, 4, 56, pass ? 8 : 24};
            HGDIOBJ old;
            for (k = 0; k < 64 * 32; k++) px[k] = ground;
            if (SetDIBits(s, b, 0, 32, px, &info, DIB_RGB_COLORS) != 32) return 1;
            old = SelectObject(mem, b);
            if (!old || GdipCreateFromHDC(mem, &g) || GdipSetTextRenderingHint(g, hint) ||
                (pass == 3 && GdipSetClipRectI(g, 13, 9, 17, 10, 0)) ||
                GdipDrawString(g, L"Home", -1, f, &at, pass == 2 ? fmt : NULL, br) ||
                GdipDeleteGraphics(g)) return 1;
            if (PtVisible(mem, 20, 15)) restored++;
            GdiFlush();
            SelectObject(mem, old);
            if (GetDIBits(s, b, 0, 32, px, &info, DIB_RGB_COLORS) != 32) return 1;
            for (k = 0; k < 64 * 32; k++) {
                int x = k % 64, y = k / 64;
                int in = x >= 4 && x < 60 && y >= 4 && y < 12;
                if (!pass) {
                    full[k] = px[k];
                    if (px[k] != ground) {
                        if (in) above++;
                        else below++;
                    }
                } else {
                    if (pass == 3) in = in && x >= 13 && x < 30 && y >= 9;
                    if (px[k] != (in || pass == 2 ? full[k] : ground)) bad[pass - 1]++;
                }
            }
        }
        printf("Layout/%s_%d_%d\tink=%d/%d short=%d noclip=%d both=%d restored=%d\n",
               kind ? "dib" : "ddb", half, hint, above, below, bad[0], bad[1], bad[2], restored);
        GdipDeleteStringFormat(fmt); GdipDeleteBrush(br); GdipDeleteFont(f);
        DeleteDC(mem); DeleteObject(b); ReleaseDC(NULL, s);
    }
    return 0;
}

int main(int argc, char **argv)
{
    int clip = argc == 2 && !strcmp(argv[1], "--clip");
    int boxes = argc == 2 && !strcmp(argv[1], "--layout");
    if (argc != 1 && !boxes && !clip && (argc != 2 || strcmp(argv[1], "--pixels"))) return 2;
    struct { UINT32 v; void *cb; BOOL a, b; } in = {1, NULL, 0, 0}; ULONG_PTR token; int kind, what;
    if (GdiplusStartup(&token, &in, NULL)) return 1;
    if (boxes) { int result = layout(); GdiplusShutdown(token); return result; }
    for (kind = 0; kind < 2; kind++) for (what = 0; what < 14; what++) {
        static const char *names[] = {"fill", "fill_copy", "fill_half", "fill_half_copy", "ellipse", "ellipse_smooth", "line", "line_smooth", "clear", "text", "text_cleartype", "text_anti", "gdi_fill", "gdi_text"};
        BITMAPINFO i = {{sizeof(BITMAPINFOHEADER), 64, -32, 1, 32}};
        void *bits, *g, *br, *pen, *f;
        HDC s = GetDC(NULL), mem = CreateCompatibleDC(s);
        HBITMAP b = kind ? CreateDIBSection(NULL, &i, 0, &bits, NULL, 0) : CreateCompatibleBitmap(s, 64, 32);
        int k;
        RF at = {4, 4, 50, 24};
        RECT r = {8, 8, 40, 24};
        HGDIOBJ old;
        for (k = 0; k < 64 * 32; k++) px[k] = clip ? 0x40102030 : 0x102030;
        if (!s || !mem || !b || SetDIBits(s, b, 0, 32, px, &i, DIB_RGB_COLORS) != 32) return 1;
        old = SelectObject(mem, b);
        if (!old || GdipCreateFromHDC(mem, &g) ||
            GdipCreateSolidFill(what == 2 || what == 3 ? 0x80ff8040 : 0xffff8040, &br) ||
            GdipCreatePen1(0xffff8040, 3, 2, &pen)) return 1;
        SelectObject(mem, GetStockObject(DEFAULT_GUI_FONT));
        if (GdipCreateFontFromDC(mem, &f)) return 1;
        /* 文档 Graphics::SetClip，半透明底上只画中间一块。普通 GDI 两项不经 Graphics。 */
        if (clip && GdipSetClipRectI(g, 13, 9, 17, 10, 0)) return 1;
        if (what == 1 || what == 3) GdipSetCompositingMode(g, 1);
        if (what == 5 || what == 7) GdipSetSmoothingMode(g, 2);
        if (what == 10) GdipSetTextRenderingHint(g, 5);
        if (what == 11) GdipSetTextRenderingHint(g, 4);
        if (what < 4) GdipFillRectangleI(g, br, 8, 8, 32, 16);
        if (what == 4 || what == 5) GdipFillEllipseI(g, br, 8, 8, 32, 16);
        if (what == 6 || what == 7) GdipDrawLineI(g, pen, 8, 8, 40, 20);
        if (what == 8) GdipGraphicsClear(g, 0xffff8040);
        if (what >= 9 && what <= 11) GdipDrawString(g, L"Home", -1, f, &at, NULL, br);
        if (what == 12) { HBRUSH h = CreateSolidBrush(RGB(255, 128, 64)); FillRect(mem, &r, h); DeleteObject(h); }
        if (what == 13) { SetBkMode(mem, TRANSPARENT); SetTextColor(mem, RGB(255, 128, 64)); TextOutW(mem, 4, 4, L"Home", 4); }
        GdipDeleteFont(f); GdipDeletePen(pen); GdipDeleteBrush(br); GdipDeleteGraphics(g);
        SelectObject(mem, old);
        look(kind ? "dib" : "ddb", names[what], b, argc == 2);
        DeleteDC(mem); DeleteObject(b); ReleaseDC(NULL, s);
    }
    GdiplusShutdown(token);
    printf("GdipAlpha/END\tok\n"); return 0;
}
