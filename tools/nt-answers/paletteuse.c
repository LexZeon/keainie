/* SPDX-License-Identifier: MIT
 * DC 选着的调色板管到哪里（文档「GetDIBits」「CreateDIBPatternBrushPt」「CreateDIBSection」「SaveDC」「DIBINDEX」「SelectPalette」）：
 * 读位图的号码、图案画刷的颜色、存着的 DC 设置、录进图元文件再放出来，还有颜色表号码过界、建 DIB section 该失败的。
 * 每行 PalUse/<题>\t<答案>。库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static DWORD err(void) { DWORD e = GetLastError(); SetLastError(0xdead); return e; }
/* 第 i 项是 (i*3, 255-i, i*7) */
static HPALETTE pal(int count)
{
    static struct { WORD version, count; PALETTEENTRY e[256]; } l;
    int i;
    l.version = 0x300, l.count = (WORD)count;
    for (i = 0; i < count; i++) l.e[i].peRed = (BYTE)(i * 3), l.e[i].peGreen = (BYTE)(255 - i), l.e[i].peBlue = (BYTE)(i * 7), l.e[i].peFlags = 0;
    return CreatePalette((LOGPALETTE *)&l);
}
typedef struct { BITMAPINFOHEADER h; union { DWORD c[256]; WORD n[256]; } t; } INFO;
static INFO *info(int bpp, int cx, int cy, int used)
{
    static INFO b;
    memset(&b, 0, sizeof b);
    b.h.biSize = sizeof b.h, b.h.biWidth = cx, b.h.biHeight = -cy, b.h.biPlanes = 1, b.h.biBitCount = (WORD)bpp, b.h.biClrUsed = (DWORD)used;
    return &b;
}
/* 选进 dc 的一张 DIB section；table 1：灰阶，2：调色板的倒着排，3：第 0 项 332211，后面一项比一项亮 */
static HBITMAP canvas(HDC dc, int bpp, int table, BYTE **bits, HBITMAP *was)
{
    INFO *b = info(bpp, 16, 4, 0);
    HBITMAP h;
    int i;
    for (i = 0; i < 256; i++)
        b->t.c[i] = table == 1 ? (DWORD)i * 0x010101 : table == 2 ? (DWORD)((255 - i) * 3 & 255) << 16 | (DWORD)i << 8 | (BYTE)((255 - i) * 7) : ((0x332211 + (DWORD)i * 0x010307) & 0xffffff);
    h = CreateDIBSection(dc, (BITMAPINFO *)b, DIB_RGB_COLORS, (void **)bits, NULL, 0);
    *was = SelectObject(dc, h);
    return h;
}
static void done(HDC dc, HBITMAP h, HBITMAP was) { SelectObject(dc, was); DeleteObject(h); }
static void dump(const BYTE *p, int n) { int i; for (i = 0; i < n; i++) printf("%s%02x", i && !(i & 3) ? " " : "", p[i]); }

/* 读出来的号码：照传给 GetDIBits 的 DC 选着的调色板 */
static void read_bits(void)
{
    HDC dc = CreateCompatibleDC(NULL), plain = CreateCompatibleDC(NULL);
    HPALETTE p[3];
    BYTE *bits, out[64], back[64 * 4];
    HBITMAP h, was;
    INFO b;
    int k, bpp, from, i, n, worst;
    p[0] = GetStockObject(DEFAULT_PALETTE), p[1] = pal(16), p[2] = pal(256);
    for (from = 0; from < 3; from++) {
        /* 真彩的、灰阶 8 位的、调色板倒着排 8 位的 */
        h = canvas(dc, from ? 8 : 32, from ? from : 1, &bits, &was);
        for (i = 0; from && i < 64; i++) bits[i] = (BYTE)i;
        for (k = 0; k < 3; k++) {
            /* 真彩的每个点离选着的调色板里的一项差一点点 */
            for (i = 0; !from && i < 64; i++) {
                PALETTEENTRY e = {0, 0, 0, 0};
                GetPaletteEntries(p[k], (UINT)(i * 3 % (k == 0 ? 20 : k == 1 ? 16 : 256)), 1, &e);
                bits[i * 4] = e.peBlue ^ 1, bits[i * 4 + 1] = e.peGreen, bits[i * 4 + 2] = e.peRed ^ 1, bits[i * 4 + 3] = 0;
            }
            GdiFlush();
            SelectPalette(dc, p[k], FALSE);
            for (bpp = 8; bpp; bpp = bpp == 8 ? 4 : bpp == 4 ? 1 : 0) {
                b = *info(bpp, 16, 4, 0);
                memset(out, 0xcc, sizeof out);
                SelectObject(dc, was), err();
                n = GetDIBits(dc, h, 0, 4, out, (BITMAPINFO *)&b, DIB_PAL_COLORS);
                printf("PalUse/read_%d_%d_%d\tn=%d err=%lx ", from, k, bpp, n, err());
                if (!from && bpp == 8) {
                    /* 真彩找最近的，真 Windows 找得粗，号码不逐个比：照号码找回颜色，看最多差多少 */
                    for (worst = i = 0; i < 64; i++) {
                        PALETTEENTRY e = {0, 0, 0, 0};
                        int d;
                        GetPaletteEntries(p[k], out[i], 1, &e);
                        d = abs(e.peBlue - bits[i * 4]), worst = d > worst ? d : worst;
                        d = abs(e.peGreen - bits[i * 4 + 1]), worst = d > worst ? d : worst;
                        d = abs(e.peRed - bits[i * 4 + 2]), worst = d > worst ? d : worst;
                    }
                    printf("close=%d", worst <= 16);
                    if (worst > 16) printf(",%d", worst);
                } else dump(out, bpp * 2 * 4);
                printf(" table=%x,%x,%x used=%lu\n", b.t.n[0], b.t.n[1], b.t.n[bpp == 1 ? 1 : 15], b.h.biClrUsed);
                SelectObject(dc, h);
            }
            SelectObject(dc, was);
            b = *info(4, 16, 4, 0);
            GetDIBits(plain, h, 0, 1, out, (BITMAPINFO *)&b, DIB_PAL_COLORS);
            printf("PalUse/read_%d_%d_other_dc\t", from, k), dump(out, 8), printf("\n");
            SelectObject(dc, h);
        }
        SelectPalette(dc, p[0], FALSE);
        done(dc, h, was);
    }
    h = CreateBitmap(16, 4, 1, 32, NULL);
    b = *info(8, 16, 4, 0), err();
    n = GetDIBits(NULL, h, 0, 4, out, (BITMAPINFO *)&b, DIB_PAL_COLORS), printf("PalUse/read_nodc\tpal=%d,%lx", n, err());
    b = *info(8, 16, 4, 0);
    n = GetDIBits(NULL, h, 0, 4, out, (BITMAPINFO *)&b, DIB_RGB_COLORS), printf(" rgb=%d,%lx", n, err());
    b = *info(32, 16, 4, 0);
    n = GetDIBits(NULL, h, 0, 4, back, (BITMAPINFO *)&b, DIB_RGB_COLORS), printf(" rgb32=%d,%lx", n, err());
    n = GetDIBits(NULL, h, 0, 0, NULL, (BITMAPINFO *)&b, DIB_RGB_COLORS), printf(" ask=%d,%lx", n, err());
    DeleteDC(plain);
    n = GetDIBits(plain, h, 0, 4, back, (BITMAPINFO *)&b, DIB_RGB_COLORS), printf(" gone=%d,%lx\n", n, err());
    DeleteObject(h), DeleteObject(p[1]), DeleteObject(p[2]);
    DeleteDC(dc);
}

/* 带 DIB_PAL_COLORS 的图案画刷 */
static HBRUSH pattern(int bpp)
{
    static struct { BITMAPINFOHEADER h; WORD n[256]; BYTE px[64]; } d;
    int i, colors = 1 << bpp;
    BYTE *px;
    memset(&d, 0, sizeof d);
    d.h.biSize = sizeof d.h, d.h.biWidth = 8, d.h.biHeight = 8, d.h.biPlanes = 1, d.h.biBitCount = (WORD)bpp;
    for (i = 0; i < colors; i++) d.n[i] = (WORD)(bpp == 1 ? i * 3 + 2 : i + 1);
    px = (BYTE *)(d.n + colors);
    for (i = 0; i < 64; i++) px[i] = (BYTE)(bpp == 8 ? i & 7 : bpp == 4 ? (i & 3) * 0x22 + 1 : 0x55);
    return CreateDIBPatternBrushPt(&d, DIB_PAL_COLORS);
}
static void show(HDC dc, HBRUSH brush, const char *name)
{
    RECT all = {0, 0, 8, 4};
    HGDIOBJ old;
    int i;
    PatBlt(dc, 0, 0, 16, 4, BLACKNESS);
    FillRect(dc, &all, brush);
    printf(" %s:", name);
    for (i = 0; i < 5; i++) printf("%lx,", GetPixel(dc, i, 0));
    old = SelectObject(dc, brush);
    PatBlt(dc, 8, 0, 8, 4, PATCOPY);
    printf("%lx", GetPixel(dc, 9, 0));
    SelectObject(dc, old);
}
static void brushes(void)
{
    HDC dc = CreateCompatibleDC(NULL);
    HPALETTE stock = GetStockObject(DEFAULT_PALETTE), small = pal(16), large = pal(256);
    BYTE *bits;
    HBITMAP was, h = canvas(dc, 32, 1, &bits, &was);
    HBRUSH b;
    int bpp;
    for (bpp = 8; bpp; bpp = bpp == 8 ? 4 : bpp == 4 ? 1 : 0) {
        PALETTEENTRY e[3] = {{1, 2, 3, 0}, {4, 5, 6, 0}, {7, 8, 9, 0}};
        b = pattern(bpp);
        printf("PalUse/brush_%d\tmade=%d", bpp, b != NULL);
        show(dc, b, "stock"), SelectPalette(dc, small, FALSE), show(dc, b, "16"), SelectPalette(dc, large, FALSE), show(dc, b, "256");
        SelectPalette(dc, small, FALSE), show(dc, b, "back");
        SetPaletteEntries(small, 1, 3, e), show(dc, b, "changed");
        DeleteObject(b), b = pattern(bpp), SelectPalette(dc, stock, FALSE), show(dc, b, "made_with"), printf("\n");
        DeleteObject(b), DeleteObject(small), small = pal(16);
    }
    /* 画到 8 位的上面 */
    done(dc, h, was), h = canvas(dc, 8, 1, &bits, &was), b = pattern(8), printf("PalUse/brush_on8\t"), show(dc, b, "stock"), SelectPalette(dc, large, FALSE), show(dc, b, "256"), printf("\n");
    SelectPalette(dc, stock, FALSE), DeleteObject(b), done(dc, h, was), DeleteObject(small), DeleteObject(large), DeleteDC(dc);
}

/* 只有 SaveDC 那一份里还选着 */
static void saved(void)
{
    HDC dc = CreateCompatibleDC(NULL);
    HPALETTE stock = GetStockObject(DEFAULT_PALETTE), p = pal(16);
    BYTE *bits;
    HBITMAP was, h = canvas(dc, 32, 1, &bits, &was);
    int a;
    SelectPalette(dc, p, FALSE), SaveDC(dc), SelectPalette(dc, stock, FALSE), err();
    a = DeleteObject(p), printf("PalUse/saved\tdelete=%d err=%lx type=%lu", a, err(), GetObjectType(p));
    a = RestoreDC(dc, -1), printf(" restore=%d cur=%d color=%lx", a, GetCurrentObject(dc, OBJ_PAL) == p, SetPixel(dc, 0, 0, PALETTEINDEX(5))), err();
    a = DeleteObject(p), printf(" selected=%d,%lx", a, err());
    SelectPalette(dc, stock, FALSE), a = DeleteObject(p), printf(" out=%d,%lx\n", a, err());
    /* 存了两层，恢复到底下一层 */
    p = pal(16), SaveDC(dc), SelectPalette(dc, p, FALSE), SaveDC(dc), SelectPalette(dc, stock, FALSE), err();
    a = DeleteObject(p), printf("PalUse/saved_two\tdelete=%d,%lx", a, err());
    RestoreDC(dc, 1), a = DeleteObject(p), printf(" dropped=%d,%lx\n", a, err());
    p = pal(16), SelectPalette(dc, p, FALSE), SaveDC(dc), SelectPalette(dc, stock, FALSE);
    done(dc, h, was), DeleteDC(dc), err(), a = DeleteObject(p), printf("PalUse/saved_dc_gone\tdelete=%d,%lx\n", a, err());
}

static void sections(void)
{
    static const int depths[] = {1, 4, 8, 16, 24, 32};
    HDC dcs[3];
    int i, k, use;
    dcs[0] = NULL, dcs[1] = CreateCompatibleDC(NULL), dcs[2] = CreateCompatibleDC(NULL), DeleteDC(dcs[2]);
    for (k = 0; k < 3; k++)
        for (use = 0; use < 4; use++) {
            printf("PalUse/section_%s_%d\t", k == 0 ? "null" : k == 1 ? "mem" : "gone", use);
            for (i = 0; i < 6; i++) {
                void *bits = (void *)(ULONG_PTR)0x1234;
                HBITMAP h;
                err(), h = CreateDIBSection(dcs[k], (BITMAPINFO *)info(depths[i], 8, 8, 0), (UINT)use, &bits, NULL, 0);
                printf(" %d:%d,%lx,%s", depths[i], h != NULL, err(), !bits ? "0" : bits == (void *)(ULONG_PTR)0x1234 ? "same" : "bits");
                DeleteObject(h);
            }
            printf("\n");
        }
    DeleteDC(dcs[1]);
}

static void table_index(void)
{
    static const int n[] = {0, 1, 5, 16, 255, 0x100, 0x101, 0x105, 300, 0xffff};
    HDC dc = CreateCompatibleDC(NULL);
    int bpp, i, k;
    for (k = 0; k < 6; k++) {
        static const int depths[] = {1, 4, 8, 32, 1, 0};
        BYTE *bits;
        HBITMAP was = NULL, h = NULL;
        bpp = depths[k];
        if (k == 4) h = CreateBitmap(16, 4, 1, 1, NULL), was = SelectObject(dc, h);
        else if (k < 4) h = canvas(dc, bpp, 3, &bits, &was);
        printf("PalUse/dibindex_%s%d\t", k == 4 ? "mono" : k == 5 ? "none" : "", bpp);
        for (i = 0; i < 10; i++) {
            COLORREF c = 0x10ff0000 | (COLORREF)n[i], near_c = GetNearestColor(dc, c), set = SetPixel(dc, 1, 1, c), got = GetPixel(dc, 1, 1), brushed;
            HBRUSH b = CreateSolidBrush(c);
            RECT r = {2, 0, 5, 3};
            FillRect(dc, &r, b), DeleteObject(b), brushed = GetPixel(dc, 3, 1);
            printf(" %x:%lx/%lx/%lx/%lx", n[i], near_c, set, got, brushed);
        }
        printf("\n");
        if (h) done(dc, h, was);
    }
    DeleteDC(dc);
}

/* 录进图元文件再放：颜色表说了几项的、没说的（biClrUsed 是 0，像素多大也没说） */
static void records(HDC to, HPALETTE p, int size, int realize, int used)
{
    static struct { BITMAPINFOHEADER h; WORD n[256]; } d;
    static BYTE px[360 * 360];
    int i;
    HPALETTE old;
    memset(&d, 0, sizeof d);
    d.h.biSize = sizeof d.h, d.h.biWidth = size, d.h.biHeight = -size, d.h.biPlanes = 1, d.h.biBitCount = 8, d.h.biClrUsed = (DWORD)used;
    for (i = 0; i < 256; i++) d.n[i] = (WORD)i;
    for (i = 0; i < size * size; i++) px[i] = (BYTE)(i % size & 7);
    old = SelectPalette(to, p, FALSE);
    if (realize) RealizePalette(to);
    StretchDIBits(to, 0, 0, 8, 2, 0, 0, 8, 2, px, (BITMAPINFO *)&d, DIB_PAL_COLORS, SRCCOPY);
    SetPixel(to, 9, 1, PALETTEINDEX(4));
    if (old) SelectPalette(to, old, FALSE);
}
static void metafiles(void)
{
    HDC dc = CreateCompatibleDC(NULL), m;
    BYTE *bits;
    HBITMAP was, h = canvas(dc, 32, 1, &bits, &was);
    HPALETTE p = pal(16);
    int size, realize, kind, i;
    for (kind = 0; kind < 2; kind++)
        for (size = 8; size <= 360; size += 352)
            for (realize = 0; realize < 2; realize++) {
                HMETAFILE f;
                PatBlt(dc, 0, 0, 16, 4, WHITENESS);
                m = CreateMetaFileW(NULL), records(m, p, size, realize, kind ? 0 : 256), f = CloseMetaFile(m);
                printf("PalUse/wmf%s_%d_%d\tplay=%d", kind ? "_unused" : "", size, realize, PlayMetaFile(dc, f));
                DeleteMetaFile(f);
                for (i = 0; i < 5; i++) printf(" %lx", GetPixel(dc, i, 0));
                printf(" pixel=%lx", GetPixel(dc, 9, 1));
                printf(" stock=%d\n", GetCurrentObject(dc, OBJ_PAL) == GetStockObject(DEFAULT_PALETTE));
                fflush(stdout);
            }
    /* 坏文件：句柄的号码过了表 */
    {
        static const WORD kinds[] = {0x012d /* SELECTOBJECT */, 0x0234 /* SELECTPALETTE */, 0x01f0 /* DELETEOBJECT */};
        for (i = 0; i < 3; i++) {
            BYTE file[18 + 8 + 6];
            METAHEADER head = {1, 9, 0x300, 9 + 4 + 3, 1, 4, 0};
            WORD rec[7] = {4, 0, 0, 0x7000, 3, 0, 0};
            HMETAFILE f;
            rec[2] = kinds[i];
            memcpy(file, &head, 18), memcpy(file + 18, rec, 14);
            f = SetMetaFileBitsEx(sizeof file, file);
            printf("PalUse/wmf_bad_%x\tmade=%d play=%d\n", kinds[i], f != NULL, PlayMetaFile(dc, f));
            fflush(stdout);
            DeleteMetaFile(f);
        }
    }
    done(dc, h, was), DeleteObject(p), DeleteDC(dc);
}

int main(void)
{
    read_bits(), fflush(stdout);
    brushes(), fflush(stdout);
    saved(), fflush(stdout);
    sections(), fflush(stdout);
    table_index(), fflush(stdout);
    metafiles();
    printf("PalUse/END\tok\n");
    return 0;
}
