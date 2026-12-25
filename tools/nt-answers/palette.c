/* SPDX-License-Identifier: MIT
 * 调色板（文档「CreatePalette」「LOGPALETTE」「PALETTEENTRY」「GetPaletteEntries」「SetPaletteEntries」「ResizePalette」「AnimatePalette」
 * 「SelectPalette」「RealizePalette」「UnrealizeObject」「GetNearestPaletteIndex」「GetSystemPaletteEntries」「CreateHalftonePalette」
 * 「PALETTEINDEX」「PALETTERGB」）：收什么、答什么、错误码，选进 DC 以后颜色怎么换，真彩的屏幕上「实现」答几。
 * 库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>

static LOGPALETTE *pal(WORD version, WORD count)
{
    static BYTE room[8 + 4 * 70000]; LOGPALETTE *p = (LOGPALETTE *)room; int i;
    p->palVersion = version; p->palNumEntries = count;
    for (i = 0; i < 70000; i++) { PALETTEENTRY e = {(BYTE)(i * 3), (BYTE)(255 - i), (BYTE)(i * 7), (BYTE)(i % 3 == 2 ? 4 : i % 3)}; p->palPalEntry[i] = e; }
    return p;
}
static DWORD sum(const PALETTEENTRY *e, int n) { DWORD s = 0; int i; for (i = 0; i < n; i++) s = s * 31 + *(const DWORD *)&e[i]; return s; }
static WORD size_of(HPALETTE h) { WORD w = 0xeeee; if (GetObjectW(h, 2, &w) != 2) return 0xeeee; return w; }
static DWORD err(void) { DWORD e = GetLastError(); SetLastError(0xdead); return e; }
static HBITMAP dib(HDC dc, int bpp, void **bits, UINT usage)
{
    struct { BITMAPINFOHEADER h; union { RGBQUAD c[256]; WORD n[256]; } t; } b; int i;
    memset(&b, 0, sizeof b); b.h.biSize = sizeof b.h; b.h.biWidth = 16; b.h.biHeight = -4; b.h.biPlanes = 1; b.h.biBitCount = (WORD)bpp;
    for (i = 0; i < 256; i++) if (usage == DIB_PAL_COLORS) b.t.n[i] = (WORD)i; else *(DWORD *)&b.t.c[i] = (DWORD)i * 0x010101;
    return CreateDIBSection(dc, (BITMAPINFO *)&b, usage, bits, NULL, 0);
}

int main(void)
{
    static const int counts[] = {0, 1, 2, 16, 20, 256, 257, 1024, 1025, 4096, 32768, 65535};
    static const WORD versions[] = {0x300, 0, 0x200, 0x301, 0x100, 0xffff};
    PALETTEENTRY got[1100]; HPALETTE p, q, old; HDC screen = GetDC(NULL), mem = CreateCompatibleDC(NULL); unsigned i; UINT n; int k; void *bits; HBITMAP b, was;
    SetLastError(0xdead);
    for (i = 0; i < sizeof counts / sizeof *counts; i++) {
        p = CreatePalette(pal(0x300, (WORD)counts[i]));
        printf("Palette/make_%d\tok=%d err=%lx", counts[i], p != NULL, err());
        if (p) printf(" type=%lu size=%u need=%d all=%u", GetObjectType(p), size_of(p), GetObjectW(p, 0, NULL), GetPaletteEntries(p, 0, 0, NULL));
        if (p) { DeleteObject(p); } printf("\n"); err();
    }
    for (i = 0; i < sizeof versions / sizeof *versions; i++) { p = CreatePalette(pal(versions[i], 4)); printf("Palette/version_%x\tok=%d err=%lx\n", versions[i], p != NULL, err()); DeleteObject(p); err(); }
    p = CreatePalette(NULL); printf("Palette/make_null\tok=%d err=%lx\n", p != NULL, err());

    /* 读写 */
    p = CreatePalette(pal(0x300, 16));
#define GET(name, h, start, count, to) { memset(got, 0xcc, sizeof got); n = GetPaletteEntries(h, start, count, to); printf("Palette/get_%s\tn=%u err=%lx sum=%08lx\n", name, n, err(), sum(got, 24)); }
    GET("all", p, 0, 16, got) GET("null", p, 0, 16, NULL) GET("null_from", p, 5, 3, NULL) GET("more", p, 0, 20, got) GET("mid", p, 4, 5, got) GET("tail", p, 12, 100, got)
    GET("at_end", p, 16, 1, got) GET("past", p, 17, 1, got) GET("none", p, 3, 0, got) GET("far", p, 0x10002, 2, got) GET("huge", p, 0, 0x10003, got) GET("null_past", p, 99, 1, NULL)
    GET("bad", (HPALETTE)(ULONG_PTR)0x1234, 0, 4, got) GET("nul_handle", NULL, 0, 4, got) GET("brush", (HPALETTE)GetStockObject(WHITE_BRUSH), 0, 4, got)
    GET("stock", GetStockObject(DEFAULT_PALETTE), 0, 256, got)
    printf("Palette/get_stock_list\t"); GetPaletteEntries(GetStockObject(DEFAULT_PALETTE), 0, 256, got); for (i = 0; i < 20; i++) printf("%08lx ", *(DWORD *)&got[i]); printf("\n");
    { PALETTEENTRY e[8]; for (i = 0; i < 8; i++) { e[i].peRed = (BYTE)(0x10 + i); e[i].peGreen = 0x20; e[i].peBlue = 0x30; e[i].peFlags = (BYTE)(0xf0 + i); }
#define SET(name, h, start, count, from) { n = SetPaletteEntries(h, start, count, from); printf("Palette/set_%s\tn=%u err=%lx", name, n, err()); memset(got, 0, sizeof got); GetPaletteEntries(h, 0, 32, got); printf(" sum=%08lx\n", sum(got, 32)); err(); }
      SET("mid", p, 2, 3, e) SET("tail", p, 12, 8, e) SET("past", p, 16, 1, e) SET("none", p, 0, 0, e) SET("null", p, 0, 2, NULL) SET("stock", GetStockObject(DEFAULT_PALETTE), 0, 2, e)
      SET("bad", (HPALETTE)(ULONG_PTR)0x1234, 0, 1, e)
      k = AnimatePalette(p, 0, 8, e); printf("Palette/animate\tok=%d err=%lx", k, err()); GetPaletteEntries(p, 0, 16, got); for (i = 0; i < 16; i++) printf(" %08lx", *(DWORD *)&got[i]); printf("\n");
      k = AnimatePalette(p, 20, 1, e); printf("Palette/animate_past\tok=%d err=%lx\n", k, err());
      k = AnimatePalette(GetStockObject(DEFAULT_PALETTE), 0, 1, e); printf("Palette/animate_stock\tok=%d err=%lx\n", k, err()); }

    /* 改大小 */
    { static const UINT to[] = {20, 4, 8, 0, 1024, 1025, 65536, 65537};
      for (i = 0; i < 8; i++) { k = ResizePalette(p, to[i]); printf("Palette/resize_%u\tok=%d err=%lx size=%u", to[i], k, err(), size_of(p)); memset(got, 0xcc, sizeof got); n = GetPaletteEntries(p, 0, 24, got); printf(" n=%u sum=%08lx last=%08lx\n", n, sum(got, 24), n ? *(DWORD *)&got[n - 1] : 0); err(); } }
    k = ResizePalette(GetStockObject(DEFAULT_PALETTE), 30); printf("Palette/resize_stock\tok=%d err=%lx size=%u\n", k, err(), size_of(GetStockObject(DEFAULT_PALETTE))); err();
    k = UnrealizeObject(p); printf("Palette/unrealize\t%d err=%lx", k, err()); k = UnrealizeObject(GetStockObject(DEFAULT_PALETTE)); printf(" stock=%d err=%lx", k, err());
    k = UnrealizeObject(GetStockObject(WHITE_BRUSH)); printf(" brush=%d err=%lx", k, err()); k = UnrealizeObject((HGDIOBJ)(ULONG_PTR)0x1234); printf(" bad=%d err=%lx", k, err()); k = UnrealizeObject(NULL); printf(" null=%d err=%lx\n", k, err());
    DeleteObject(p); err();

    /* 最近的 */
    p = CreatePalette(pal(0x300, 16)); q = CreatePalette(pal(0x300, 256));
    { static const COLORREF c[] = {0, 0xffffff, 0x123456, 0x03fe07, 0x808080, 0xff, PALETTEINDEX(3), PALETTEINDEX(15), PALETTEINDEX(16), PALETTEINDEX(300), PALETTERGB(9, 250, 20), 0x03ff0000, 0x10ff0001, 0x10ff0005, CLR_INVALID};
      HPALETTE t[3]; t[0] = p; t[1] = q; t[2] = GetStockObject(DEFAULT_PALETTE);
      for (k = 0; k < 3; k++) { printf("Palette/nearest_index_%d\t", k); for (i = 0; i < sizeof c / sizeof *c; i++) printf("%x ", GetNearestPaletteIndex(t[k], c[i])); printf("err=%lx\n", err()); }
      printf("Palette/nearest_index_bad\t%x err=%lx", GetNearestPaletteIndex((HPALETTE)(ULONG_PTR)0x1234, 0), err()); printf(" %x err=%lx\n", GetNearestPaletteIndex(NULL, 0), err());

      /* 选进 DC */
      for (k = 0; k < 4; k++) {
          static const char *names[] = {"screen", "mem", "mem32", "mem8"}; HDC dc = k ? mem : screen; COLORREF r; b = NULL; was = NULL;
          if (k >= 2) { b = dib(mem, k == 2 ? 32 : 8, &bits, DIB_RGB_COLORS); was = SelectObject(mem, b); }
          err(); old = SelectPalette(dc, p, FALSE);
          printf("Palette/select_%s\told_stock=%d err=%lx cur=%d", names[k], old == GetStockObject(DEFAULT_PALETTE), err(), GetCurrentObject(dc, OBJ_PAL) == p);
          n = RealizePalette(dc); printf(" realize=%x err=%lx", n, err()); n = RealizePalette(dc); printf(" again=%x", n); printf(" update=%d err=%lx\n", UpdateColors(dc), err());
          printf("Palette/colors_%s\t", names[k]); for (i = 0; i < sizeof c / sizeof *c; i++) printf("%lx ", GetNearestColor(dc, c[i])); printf("err=%lx\n", err());
          if (k) { printf("Palette/pixels_%s\t", names[k]); for (i = 0; i < sizeof c / sizeof *c; i++) { r = SetPixel(dc, 1, 1, c[i]); printf("%lx/%lx ", r, GetPixel(dc, 1, 1)); } printf("err=%lx\n", err()); }
          if (k) { printf("Palette/brush_%s\t", names[k]); for (i = 0; i < sizeof c / sizeof *c; i++) { HBRUSH br = CreateSolidBrush(c[i]); RECT rc = {0, 0, 4, 4}; LOGBRUSH lb = {0}; GetObjectW(br, sizeof lb, &lb); FillRect(dc, &rc, br); printf("%lx:%lx ", lb.lbColor, GetPixel(dc, 1, 1)); DeleteObject(br); } printf("\n"); }
          if (k) { printf("Palette/pen_%s\t", names[k]); for (i = 0; i < sizeof c / sizeof *c; i++) { HPEN pen = CreatePen(PS_SOLID, 1, c[i]), op = SelectObject(dc, pen); MoveToEx(dc, 0, 1, NULL); LineTo(dc, 8, 1); printf("%lx ", GetPixel(dc, 1, 1)); SelectObject(dc, op); DeleteObject(pen); } printf("\n"); }
          if (k) { RECT rc = {0, 0, 4, 4}; printf("Palette/back_%s\t", names[k]); for (i = 0; i < sizeof c / sizeof *c; i++) { r = SetBkColor(dc, c[i]); ExtTextOutW(dc, 0, 0, ETO_OPAQUE, &rc, L"", 0, NULL); printf("%lx:%lx ", GetBkColor(dc), GetPixel(dc, 1, 1)); } SetBkColor(dc, 0xffffff); printf("\n"); }
          if (k >= 2) { printf("Palette/dcbrush_%s\t", names[k]); for (i = 0; i < 9; i++) { RECT rc = {0, 0, 4, 4}; SetDCBrushColor(dc, c[i]); FillRect(dc, &rc, GetStockObject(DC_BRUSH)); printf("%lx:%lx ", GetDCBrushColor(dc), GetPixel(dc, 1, 1)); } printf("\n"); }
          err(); k = k; q = SelectPalette(dc, q, TRUE); printf("Palette/swap_%s\told=%d", names[k], q == p); q = SelectPalette(dc, p, TRUE);
          i = SaveDC(dc); SelectPalette(dc, old, FALSE); RestoreDC(dc, (int)i); printf(" saved=%d", GetCurrentObject(dc, OBJ_PAL) == p);
          { HGDIOBJ o = SelectObject(dc, p); printf(" selectobject=%d err=%lx", o != NULL, err()); }
          printf(" delete=%d err=%lx", DeleteObject(p), err()); printf(" type=%lu cur=%d", GetObjectType(p), GetCurrentObject(dc, OBJ_PAL) == p); err();
          { HPALETTE back = SelectPalette(dc, old, FALSE); printf(" back=%d err=%lx type=%lu\n", back == p, err(), GetObjectType(p)); }
          if (!GetObjectType(p)) p = CreatePalette(pal(0x300, 16));
          if (b) { SelectObject(mem, was); DeleteObject(b); } err();
      } }
    printf("Palette/select_bad\t%d err=%lx", SelectPalette(mem, (HPALETTE)(ULONG_PTR)0x1234, FALSE) != NULL, err()); printf(" null=%d err=%lx", SelectPalette(mem, NULL, FALSE) != NULL, err());
    printf(" brush=%d err=%lx", SelectPalette(mem, (HPALETTE)GetStockObject(WHITE_BRUSH), FALSE) != NULL, err()); printf(" nodc=%d err=%lx", SelectPalette(NULL, p, FALSE) != NULL, err());
    printf(" realize=%x err=%lx\n", RealizePalette(NULL), err());

    /* 两个 DC 选同一个；DIB 的表照选着的调色板的下标 */
    { HDC two = CreateCompatibleDC(NULL); RGBQUAD t[256]; HPALETTE o1 = SelectPalette(mem, q, FALSE), o2 = SelectPalette(two, q, FALSE); printf("Palette/two\t%d %d", o1 != NULL, o2 != NULL); printf(" cur=%d\n", GetCurrentObject(two, OBJ_PAL) == q); SelectPalette(two, o2, FALSE); DeleteDC(two);
      b = dib(mem, 8, &bits, DIB_PAL_COLORS); was = SelectObject(mem, b); n = GetDIBColorTable(mem, 0, 256, t); printf("Palette/dib_table\tok=%d n=%u", b != NULL, n); for (i = 0; i < 8; i++) printf(" %06lx", *(DWORD *)&t[i]); printf(" last=%06lx\n", *(DWORD *)&t[255]);
      { PALETTEENTRY e = {1, 2, 3, 0}; SetPaletteEntries(q, 0, 1, &e); GetDIBColorTable(mem, 0, 2, t); printf("Palette/dib_table_later\t%06lx\n", *(DWORD *)&t[0]); }
      SelectObject(mem, was); DeleteObject(b);
      SelectPalette(mem, p, FALSE); b = dib(mem, 8, &bits, DIB_PAL_COLORS); was = SelectObject(mem, b); n = GetDIBColorTable(mem, 0, 256, t); printf("Palette/dib_table_short\tn=%u", n); for (i = 12; i < 24; i++) printf(" %06lx", *(DWORD *)&t[i]); printf(" last=%06lx\n", *(DWORD *)&t[255]);
      { struct { BITMAPINFOHEADER h; WORD n[256]; } bi; BYTE px[16]; memset(&bi, 0, sizeof bi); bi.h.biSize = sizeof bi.h; bi.h.biWidth = 4; bi.h.biHeight = 1; bi.h.biPlanes = 1; bi.h.biBitCount = 8; for (i = 0; i < 256; i++) bi.n[i] = (WORD)(255 - i); for (i = 0; i < 16; i++) px[i] = (BYTE)(240 + i);
        SelectObject(mem, was); DeleteObject(b); b = dib(mem, 32, &bits, DIB_RGB_COLORS); was = SelectObject(mem, b); k = SetDIBitsToDevice(mem, 0, 0, 4, 1, 0, 0, 0, 1, px, (BITMAPINFO *)&bi, DIB_PAL_COLORS); printf("Palette/dib_to_device\t%d", k); for (i = 0; i < 4; i++) printf(" %lx", GetPixel(mem, (int)i, 0)); printf("\n"); }
      SelectObject(mem, was); DeleteObject(b); SelectPalette(mem, GetStockObject(DEFAULT_PALETTE), FALSE); }

    /* PC_EXPLICIT：低 16 位是「硬件调色板」的第几个 */
    { LOGPALETTE *l = pal(0x300, 256); HPALETTE x; RGBQUAD t[256]; for (i = 0; i < 256; i++) { PALETTEENTRY e = {(BYTE)i, (BYTE)(i == 200), 0, PC_EXPLICIT}; l->palPalEntry[i] = e; } x = CreatePalette(l); SelectPalette(mem, x, FALSE); RealizePalette(mem);
      b = dib(mem, 8, &bits, DIB_PAL_COLORS); was = SelectObject(mem, b); n = GetDIBColorTable(mem, 0, 256, t); for (k = 0; k < 256; k += 32) { printf("Palette/explicit_%d\t", k); for (i = 0; i < 32; i++) printf("%06lx ", *(DWORD *)&t[k + (int)i]); printf("\n"); }
      SelectObject(mem, was); DeleteObject(b); b = dib(mem, 32, &bits, DIB_RGB_COLORS); was = SelectObject(mem, b); printf("Palette/explicit_color\t"); for (i = 0; i < 40; i++) printf("%lx/%lx ", GetNearestColor(mem, PALETTEINDEX(i)), SetPixel(mem, 0, 0, PALETTEINDEX(i))); printf("near=%x %x\n", GetNearestPaletteIndex(x, 5), GetNearestPaletteIndex(x, 0xffffff));
      SelectObject(mem, was); DeleteObject(b); SelectPalette(mem, GetStockObject(DEFAULT_PALETTE), FALSE); DeleteObject(x); }

    /* 屏幕的、半色调的 */
    err(); memset(got, 0xcc, sizeof got); n = GetSystemPaletteEntries(screen, 0, 256, got); printf("Palette/system\tn=%u err=%lx sum=%08lx", n, err(), sum(got, 256)); n = GetSystemPaletteEntries(screen, 0, 256, NULL); printf(" null=%u err=%lx", n, err());
    memset(got, 0xcc, sizeof got); n = GetSystemPaletteEntries(mem, 0, 256, got); printf(" mem=%u err=%lx", n, err()); n = GetSystemPaletteEntries(NULL, 0, 256, got); printf(" none=%u err=%lx use=%u", n, err(), GetSystemPaletteUse(screen)); printf(" set=%u err=%lx\n", SetSystemPaletteUse(screen, 2), err());
    printf("Palette/caps\tsize=%d reserved=%d colorres=%d raster_palette=%d\n", GetDeviceCaps(screen, SIZEPALETTE), GetDeviceCaps(screen, NUMRESERVED), GetDeviceCaps(screen, COLORRES), (GetDeviceCaps(screen, RASTERCAPS) & RC_PALETTE) != 0);
    { HDC dcs[3]; dcs[0] = screen; dcs[1] = mem; dcs[2] = NULL; for (k = 0; k < 3; k++) { HPALETTE h; err(); h = CreateHalftonePalette(dcs[k]); printf("Palette/halftone_%d\tok=%d err=%lx size=%u", k, h != NULL, err(), size_of(h)); n = GetPaletteEntries(h, 0, 256, got); printf(" sum=%08lx\n", sum(got, 256));
        if (!k) { int j; for (j = 0; j < 256; j += 16) { printf("Palette/halftone_list_%d\t", j); for (i = 0; i < 16; i++) printf("%08lx ", *(DWORD *)&got[j + i]); printf("\n"); } } DeleteObject(h); } }
    printf("Palette/END\tok\n"); return 0;
}
