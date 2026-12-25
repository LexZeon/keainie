/* SPDX-License-Identifier: MIT
 * 几条线程同时建、选、查、删各自的 GDI 对象（文档「GDI Objects」：句柄是一个进程合用的一张表）：谁也不许碰到别人的。
 * 只印每一类错了几处，都该是 0。参数是每条线程转几圈（不给是 6000）。库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { BRUSH, PEN, REGION, DC, BMP, DIB, MAPPED, PALETTE, KINDS };
static const char *names[KINDS] = {"brush", "pen", "region", "dc", "bitmap", "dib", "mapped", "palette"};
/* 每一类：建不出来、种类不对、选不进去、里面的东西不是自己的、删不掉 */
static volatile LONG wrong[KINDS][5];
static int rounds = 6000, threads;
#define CHECK(kind, what, ok) (void)((ok) ? 0 : InterlockedIncrement(&wrong[kind][what]))

static HBITMAP dib(HDC dc, HANDLE section, DWORD color, DWORD **bits)
{
    struct { BITMAPINFOHEADER h; DWORD c[256]; } b;
    int i;
    memset(&b, 0, sizeof b);
    b.h.biSize = sizeof b.h, b.h.biWidth = 16, b.h.biHeight = -4, b.h.biPlanes = 1, b.h.biBitCount = 8;
    for (i = 0; i < 256; i++) b.c[i] = (color + i) & 0xffffff;
    return CreateDIBSection(dc, (BITMAPINFO *)&b, DIB_RGB_COLORS, (void **)bits, section, 0);
}

static DWORD WINAPI work(void *arg)
{
    DWORD me = (DWORD)(ULONG_PTR)arg, color, table[2], *bits;
    HDC dc = CreateCompatibleDC(NULL), other;
    HANDLE section = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, NULL);
    HGDIOBJ old, h;
    LOGBRUSH lb;
    LOGPEN lp;
    RECT box;
    BITMAP bm;
    int i;
    for (i = 0; i < rounds; i++) {
        color = (me << 16 | (DWORD)i) & 0xffffff;
        h = CreateSolidBrush(color);
        CHECK(BRUSH, 0, h), CHECK(BRUSH, 1, GetObjectType(h) == OBJ_BRUSH);
        old = SelectObject(dc, h);
        CHECK(BRUSH, 2, old && SelectObject(dc, old) == h);
        CHECK(BRUSH, 3, GetObjectW(h, sizeof lb, &lb) == sizeof lb && lb.lbColor == color);
        CHECK(BRUSH, 4, DeleteObject(h));

        h = CreatePen(PS_SOLID, 3, color);
        CHECK(PEN, 0, h), CHECK(PEN, 1, GetObjectType(h) == OBJ_PEN);
        old = SelectObject(dc, h);
        CHECK(PEN, 2, old && SelectObject(dc, old) == h);
        CHECK(PEN, 3, GetObjectW(h, sizeof lp, &lp) == sizeof lp && lp.lopnColor == color);
        CHECK(PEN, 4, DeleteObject(h));

        h = CreateRectRgn((int)me, i, (int)me + 7, i + 9);
        CHECK(REGION, 0, h), CHECK(REGION, 1, GetObjectType(h) == OBJ_REGION);
        CHECK(REGION, 3, GetRgnBox(h, &box) == SIMPLEREGION && box.left == (int)me && box.top == i);
        CHECK(REGION, 4, DeleteObject(h));

        other = CreateCompatibleDC(NULL);
        CHECK(DC, 0, other), CHECK(DC, 1, GetObjectType(other) == OBJ_MEMDC);
        SetTextColor(other, color);
        CHECK(DC, 3, GetTextColor(other) == color && SelectObject(other, GetStockObject(BLACK_BRUSH)) == GetStockObject(WHITE_BRUSH));
        CHECK(DC, 4, DeleteDC(other));

        h = CreateBitmap(8, 8, 1, 32, NULL);
        CHECK(BMP, 0, h), CHECK(BMP, 1, GetObjectType(h) == OBJ_BITMAP);
        old = SelectObject(dc, h);
        CHECK(BMP, 3, SetPixel(dc, 3, 3, color) == color && GetPixel(dc, 3, 3) == color);
        CHECK(BMP, 2, old && SelectObject(dc, old) == h);
        CHECK(BMP, 3, GetObjectW(h, sizeof bm, &bm) == sizeof bm && bm.bmWidth == 8);
        CHECK(BMP, 4, DeleteObject(h));

        for (int kind = DIB; kind <= MAPPED; kind++) {
            bits = NULL;
            h = dib(dc, kind == MAPPED ? section : NULL, color, &bits);
            CHECK(kind, 0, h && bits), CHECK(kind, 1, GetObjectType(h) == OBJ_BITMAP);
            if (bits) *bits = color; /* 像素放的地方被别人拆了就崩在这里 */
            old = SelectObject(dc, h);
            CHECK(kind, 2, old);
            CHECK(kind, 3, GetDIBColorTable(dc, 5, 2, (RGBQUAD *)table) == 2 && table[1] == ((color + 6) & 0xffffff) && bits && *bits == color);
            CHECK(kind, 2, SelectObject(dc, old) == h);
            CHECK(kind, 4, DeleteObject(h));
        }

        {
            struct { WORD version, count; DWORD e[4]; } l = {0x300, 4, {color, color ^ 0xff, 0, 1}};
            h = CreatePalette((LOGPALETTE *)&l);
            CHECK(PALETTE, 0, h), CHECK(PALETTE, 1, GetObjectType(h) == OBJ_PAL);
            old = SelectPalette(dc, h, FALSE);
            CHECK(PALETTE, 3, GetPaletteEntries(h, 1, 1, (PALETTEENTRY *)table) == 1 && table[0] == (color ^ 0xff) && GetNearestColor(dc, PALETTEINDEX(0)) != CLR_INVALID);
            CHECK(PALETTE, 2, old && SelectPalette(dc, old, FALSE) == h);
            CHECK(PALETTE, 4, DeleteObject(h));
        }
    }
    CloseHandle(section);
    DeleteDC(dc);
    return 0;
}

int main(int argc, char **argv)
{
    static const int counts[] = {1, 4, 8};
    HANDLE t[8];
    int i, k;
    if (argc > 1) rounds = atoi(argv[1]);
    for (k = 0; k < 3; k++) {
        threads = counts[k];
        memset((void *)wrong, 0, sizeof wrong);
        for (i = 0; i < threads; i++) t[i] = CreateThread(NULL, 0, work, (void *)(ULONG_PTR)(i + 1), 0, NULL);
        WaitForMultipleObjects(threads, t, TRUE, INFINITE);
        for (i = 0; i < threads; i++) CloseHandle(t[i]);
        for (i = 0; i < KINDS; i++)
            printf("Race/%d_%s\tcreate=%ld type=%ld select=%ld inside=%ld delete=%ld\n", threads, names[i], wrong[i][0], wrong[i][1], wrong[i][2], wrong[i][3], wrong[i][4]);
        fflush(stdout);
    }
    return 0;
}
