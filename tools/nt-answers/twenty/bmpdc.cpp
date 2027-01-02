// SPDX-License-Identifier: MIT
// GDI+：从位图的 Graphics 借 HDC（GetHDC / ReleaseHDC 文档）。借出来的画布里有没有位图原来的内容、是几位的，
// 在上面画完还回去，哪些点写进位图、透明度是什么。
#include <windows.h>
#include <gdiplus.h>
#include <stdio.h>
#include <string.h>
using namespace Gdiplus;
static void dib(const char *what, HDC dc)
{
    DIBSECTION d; memset(&d, 0, sizeof d); int n = GetObjectW(GetCurrentObject(dc, OBJ_BITMAP), sizeof d, &d); RECT r; int k = GetClipBox(dc, &r);
    printf(" %s: dib %d %ldx%ld bits %d own %d type %lu clip %d %ld,%ld,%ld,%ld pixel %06lx %06lx mode %d", what, n == sizeof d, d.dsBm.bmWidth, d.dsBm.bmHeight, d.dsBm.bmBitsPixel, d.dsBm.bmBits != 0, GetObjectType(dc), k, r.left, r.top, r.right, r.bottom, GetPixel(dc, 3, 3), GetPixel(dc, 30, 20), GetGraphicsMode(dc));
    if (n == sizeof d && d.dsBm.bmBits && d.dsBm.bmBitsPixel == 32) printf(" raw %08lx", *(DWORD *)d.dsBm.bmBits);
}
int main(int argc, char **argv)
{
    GdiplusStartupInput in; ULONG_PTR tok; GdiplusStartup(&tok, &in, 0); const char *k = argc > 1 ? argv[1] : "see"; int f, c, x, y;
    static const struct { PixelFormat f; const char *n; } F[] = { { PixelFormat24bppRGB, "24rgb" }, { PixelFormat32bppRGB, "32rgb" }, { PixelFormat32bppARGB, "32argb" }, { PixelFormat32bppPARGB, "32pargb" }, { PixelFormat16bppRGB565, "565" }, { PixelFormat16bppRGB555, "555" }, { PixelFormat48bppRGB, "48rgb" }, { PixelFormat64bppARGB, "64argb" }, { PixelFormat64bppPARGB, "64pargb" } };
    static const ARGB C[] = { 0xffffffff, 0xff336699, 0x80ff0000, 0 };
    for (f = 0; f < 9; f++) for (c = 0; c < 4; c++) {
        Bitmap b(64, 40, F[f].f); Graphics g(&b); g.Clear(Color(C[c])); printf("%s %08lx:", F[f].n, C[c]);
        if (!strcmp(k, "clip")) { g.SetClip(Rect(10, 5, 30, 20)); g.TranslateTransform(4, 3); }
        HDC dc = g.GetHDC(); if (!dc) { printf(" none %d\n", g.GetLastStatus()); continue; }
        if (!strcmp(k, "see") || !strcmp(k, "clip")) dib("lent", dc);
        if (!strcmp(k, "draw") || !strcmp(k, "clip")) {
            RECT r = { 20, 10, 30, 15 }; HBRUSH h = CreateSolidBrush(RGB(10, 200, 30)); FillRect(dc, &r, h); SetPixel(dc, 1, 1, RGB(0, 0, 0)); SetPixel(dc, 2, 1, RGB(13, 11, 12)); SetPixel(dc, 3, 1, RGB(1, 2, 3)); DeleteObject(h);
            BitBlt(dc, 40, 20, 5, 5, 0, 0, 0, DSTINVERT); g.ReleaseHDC(dc);
            static const int P[][2] = { { 0, 0 }, { 1, 1 }, { 2, 1 }, { 3, 1 }, { 25, 12 }, { 42, 22 }, { 12, 7 } }; for (x = 0; x < 7; x++) { Color o; b.GetPixel(P[x][0], P[x][1], &o); printf(" %08lx", o.GetValue()); }
        } else if (!strncmp(k, "text", 4)) { /* 平滑的字：还回去以后有没有半深不浅的点 */
            HFONT h = CreateFontW(-24, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, k[4] == 'a' ? ANTIALIASED_QUALITY : k[4] == 'n' ? NONANTIALIASED_QUALITY : CLEARTYPE_QUALITY, 0, L"Arial"); SelectObject(dc, h); SetBkMode(dc, TRANSPARENT); SetTextColor(dc, RGB(250, 20, 20)); TextOutW(dc, 4, 4, L"Oo", 2); g.ReleaseHDC(dc);
            int same = 0, ink = 0, soft = 0, clear = 0, darker = 0; for (y = 0; y < 40; y++) for (x = 0; x < 64; x++) { Color o, z; b.GetPixel(x, y, &o); b.GetPixel(63, 39, &z); if (o.GetA() != 255 && o.GetValue() != z.GetValue()) clear++; if (o.GetValue() == z.GetValue()) same++; else if (o.GetR() >= 246 && o.GetG() <= 24 && o.GetB() <= 24) ink++; else { soft++; if (o.GetR() < 40) darker++; } }
            printf(" soft %d darker %d notopaque %d", soft > 0, darker > 0, clear > 0);
        } else g.ReleaseHDC(dc);
        printf("\n"); fflush(stdout); }
    TerminateProcess(GetCurrentProcess(), 0); return 0;
}
