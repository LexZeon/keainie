// SPDX-License-Identifier: MIT
// D3DKMTCreateDCFromMemory：拿程序自己的一块内存当位图、开一个画得了的 DC（Direct3D 9、DirectDraw 的 GetDC 走它）。
// 结构照 learn.microsoft.com 的 d3dkmthk.h 文档写的，格式的号和文档「D3DFORMAT」的一样
#include <windows.h>
#include <stdio.h>
#include <string.h>
typedef struct { void *pMemory; UINT Format, Width, Height, Pitch; HDC hDeviceDc; PALETTEENTRY *pColorTable; HDC hDc; HANDLE hBitmap; } Create;
typedef struct { HDC hDc; HANDLE hBitmap; } Destroy;
typedef LONG (WINAPI *Fn)(void *);
static Fn create, destroy;
static unsigned char __attribute__((aligned(4096))) memory[65536];
static LONG make(Create *c, UINT format, UINT w, UINT h, UINT pitch, HDC dc, PALETTEENTRY *p) {
    memset(c, 0, sizeof *c); c->pMemory = memory; c->Format = format; c->Width = w; c->Height = h; c->Pitch = pitch; c->hDeviceDc = dc; c->pColorTable = p;
    c->hDc = (HDC)0x5a5a; c->hBitmap = (HANDLE)0x5a5a; return create(c);
}
static LONG gone(Create *c) { Destroy d = {c->hDc, c->hBitmap}; return destroy(&d); }
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0); HMODULE g = LoadLibraryA("gdi32.dll");
    create = (Fn)(void *)GetProcAddress(g, "D3DKMTCreateDCFromMemory"); destroy = (Fn)(void *)GetProcAddress(g, "D3DKMTDestroyDCFromMemory");
    printf("exports\t%d%d\n", !!create, !!destroy); if (!create || !destroy) return 0;
    HDC dc = CreateCompatibleDC(0); PALETTEENTRY table[256]; Create c;
    for (int i = 0; i < 256; i++) { table[i].peRed = i; table[i].peGreen = 255 - i; table[i].peBlue = i / 2; table[i].peFlags = 0; }
    static const UINT formats[] = {0, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 41, 50, 118};
    for (int i = 0; i < (int)(sizeof formats / sizeof *formats); i++) {
        memset(memory, 0, 4096); LONG s = make(&c, formats[i], 16, 8, 64, dc, table); printf("format_%u\tstatus=%08lx", formats[i], s);
        if (s) { printf(" dc=%s bitmap=%s\n", c.hDc == (HDC)0x5a5a ? "untouched" : "written", c.hBitmap == (HANDLE)0x5a5a ? "untouched" : "written"); continue; }
        DIBSECTION d; memset(&d, 0, sizeof d); int n = GetObjectA(c.hBitmap, sizeof d, &d);
        printf(" size=%d w=%ld h=%ld bytes=%ld bpp=%u bits=%d", n == sizeof d, d.dsBm.bmWidth, d.dsBm.bmHeight, d.dsBm.bmWidthBytes, d.dsBm.bmBitsPixel, d.dsBm.bmBits == memory);
        if (n == sizeof d) printf(" bi_h=%ld comp=%lu masks=%lx,%lx,%lx image=%lu", d.dsBmih.biHeight, d.dsBmih.biCompression, d.dsBitfields[0], d.dsBitfields[1], d.dsBitfields[2], d.dsBmih.biSizeImage);
        printf(" type=%lu,%lu", GetObjectType(c.hDc), GetObjectType(c.hBitmap));
        SetPixel(c.hDc, 1, 1, RGB(0xff, 0x80, 0x10)); GdiFlush(); int bpp = d.dsBm.bmBitsPixel / 8; unsigned char *p = memory + 64 + bpp;
        printf(" row1=%02x%02x%02x%02x get=%06lx selected=%d", p[0], p[1], p[2], p[3], GetPixel(c.hDc, 1, 1), GetCurrentObject(c.hDc, OBJ_BITMAP) == c.hBitmap);
        printf(" destroy=%08lx\n", gone(&c));
    }
    make(&c, 22, 16, 8, 64, dc, 0); LONG first = gone(&c); DWORD t1 = GetObjectType(c.hDc), t2 = GetObjectType(c.hBitmap); LONG again = gone(&c);
    printf("after\tfirst=%08lx dc=%lu bitmap=%lu again=%08lx\n", first, t1, t2, again);
    static const struct { const char *name; UINT format, w, h, pitch; } odd[] = {{"pitch_72", 22, 16, 8, 72}, {"pitch_68", 22, 16, 8, 68}, {"pitch_66", 22, 16, 8, 66}, {"pitch_60", 22, 16, 8, 60}, {"pitch_0", 22, 16, 8, 0}, {"pitch_24bit_52", 20, 16, 8, 52}, {"pitch_24bit_50", 20, 16, 8, 50}, {"pitch_24bit_49", 20, 16, 8, 49}, {"pitch_24bit_15wide", 20, 15, 8, 45}, {"pitch_24bit_15wide_48", 20, 15, 8, 48}, {"pitch_16bit_36", 23, 16, 8, 36}, {"pitch_16bit_34", 23, 16, 8, 34}, {"pitch_16bit_33", 23, 16, 8, 33}, {"pitch_16bit_odd_width", 23, 15, 8, 30}, {"pitch_8bit_20", 41, 16, 8, 20}, {"pitch_8bit_17", 41, 16, 8, 17}, {"pitch_big", 22, 16, 8, 1024}, {"width_0", 22, 0, 8, 64}, {"height_0", 22, 16, 0, 64}};
    for (int i = 0; i < (int)(sizeof odd / sizeof *odd); i++) {
        memset(memory, 0, 16384); LONG s = make(&c, odd[i].format, odd[i].w, odd[i].h, odd[i].pitch, dc, table); printf("%s\tstatus=%08lx", odd[i].name, s);
        if (s) { printf("\n"); continue; }
        BITMAP b; GetObjectA(c.hBitmap, sizeof b, &b); SetPixel(c.hDc, 0, 2, RGB(255, 255, 255)); GdiFlush(); int at = 0; while (at < 16384 && !memory[at]) at++;
        printf(" bytes=%ld w=%ld row2_at=%d", b.bmWidthBytes, b.bmWidth, at); s = gone(&c); printf(" destroy=%08lx\n", s);
    }
    LONG s = make(&c, 22, 16, 8, 64, 0, 0); printf("no_device_dc\tstatus=%08lx\n", s); if (!s) gone(&c);
    s = make(&c, 41, 16, 8, 16, dc, 0); printf("p8_no_table\tstatus=%08lx", s); if (!s) { RGBQUAD q[2] = {{0}}; printf(" n=%u q1=%02x%02x%02x", GetDIBColorTable(c.hDc, 1, 1, q), q[0].rgbRed, q[0].rgbGreen, q[0].rgbBlue); gone(&c); } printf("\n");
    memset(&c, 0, sizeof c); c.Format = 22; c.Width = 16; c.Height = 8; c.Pitch = 64; c.hDeviceDc = dc; printf("no_memory\tstatus=%08lx\n", create(&c));
    make(&c, 22, 16, 8, 64, dc, 0); int r = DeleteDC(c.hDc); t1 = GetObjectType(c.hDc); t2 = GetObjectType(c.hBitmap); s = gone(&c);
    printf("delete_dc\t%d dc=%lu bitmap=%lu destroy=%08lx\n", r, t1, t2, s);
    make(&c, 22, 16, 8, 64, dc, 0); r = DeleteObject(c.hBitmap); t1 = GetObjectType(c.hDc); t2 = GetObjectType(c.hBitmap); s = gone(&c); DWORD t3 = GetObjectType(c.hDc), t4 = GetObjectType(c.hBitmap);
    printf("delete_bitmap\t%d dc=%lu bitmap=%lu destroy=%08lx then_dc=%lu then_bitmap=%lu\n", r, t1, t2, s, t3, t4);
    make(&c, 22, 16, 8, 64, dc, 0); HBITMAP other = CreateBitmap(4, 4, 1, 32, 0); HGDIOBJ was = SelectObject(c.hDc, other); t2 = GetObjectType(c.hBitmap); s = gone(&c); t3 = GetObjectType(c.hDc); t4 = GetObjectType(c.hBitmap);
    printf("select_other\twas_ours=%d bitmap=%lu destroy=%08lx dc=%lu bitmap_after=%lu\n", was == (HGDIOBJ)c.hBitmap, t2, s, t3, t4);
    Create e; make(&c, 22, 16, 8, 64, dc, 0); make(&e, 22, 16, 8, 64, dc, 0); Destroy x = {c.hDc, e.hBitmap}; s = destroy(&x); t1 = GetObjectType(c.hDc); t2 = GetObjectType(e.hBitmap); LONG s1 = gone(&c), s2 = gone(&e);
    printf("mixed_up\tstatus=%08lx dc=%lu bitmap=%lu then=%08lx,%08lx\n", s, t1, t2, s1, s2);
    make(&c, 22, 16, 8, 64, dc, 0); HDC mem = CreateCompatibleDC(0); was = SelectObject(mem, c.hBitmap); printf("select_elsewhere\t%d", was != 0); DeleteDC(mem); s = gone(&c); printf(" destroy=%08lx\n", s);
    HDC plain = CreateCompatibleDC(0); HBITMAP pb = CreateBitmap(4, 4, 1, 32, 0); SelectObject(plain, pb); Destroy y = {plain, pb}; s = destroy(&y); t1 = GetObjectType(plain); t2 = GetObjectType(pb); printf("ordinary_dc\tstatus=%08lx dc=%lu bitmap=%lu\n", s, t1, t2);
    make(&c, 22, 16, 8, 64, dc, 0); COLORREF tx = GetTextColor(c.hDc), bk = GetBkColor(c.hDc); int mode = GetBkMode(c.hDc); printf("defaults\ttext=%06lx back=%06lx mode=%d caps=%d,%d,%d\n", tx, bk, mode, GetDeviceCaps(c.hDc, BITSPIXEL), GetDeviceCaps(c.hDc, TECHNOLOGY), GetDeviceCaps(c.hDc, HORZRES) == GetSystemMetrics(SM_CXSCREEN)); gone(&c);
    unsigned char *pages = VirtualAlloc(0, 0x3000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE); DWORD old;
    static const struct { const char *name; UINT at, protect; } places[] = {{"plus_1", 1, PAGE_READWRITE}, {"plus_2", 2, PAGE_READWRITE}, {"plus_4", 4, PAGE_READWRITE}, {"to_the_end", 0x3000 - 512, PAGE_READWRITE}, {"past_the_end", 0x3000 - 508, PAGE_READWRITE}, {"last_row_past", 0x3000 - 448, PAGE_READWRITE}, {"read_only", 0, PAGE_READONLY}, {"no_access", 0, PAGE_NOACCESS}};
    for (int i = 0; i < (int)(sizeof places / sizeof *places); i++) {
        VirtualProtect(pages, 0x3000, places[i].protect, &old); memset(&c, 0, sizeof c); c.pMemory = pages + places[i].at; c.Format = 22; c.Width = 16; c.Height = 8; c.Pitch = 64; c.hDeviceDc = dc;
        s = create(&c); printf("memory_%s\tstatus=%08lx", places[i].name, s); if (!s) { BITMAP b; GetObjectA(c.hBitmap, sizeof b, &b); printf(" same=%d", b.bmBits == pages + places[i].at); s = gone(&c); printf(" destroy=%08lx", s); } printf("\n");
    }
    s = make(&c, 22, 16, 8, 64, (HDC)0x12345678, 0); printf("bad_device_dc\tstatus=%08lx\n", s); if (!s) gone(&c);
    HDC screen = GetDC(0); s = make(&c, 22, 16, 8, 64, screen, 0); printf("screen_dc\tstatus=%08lx\n", s); if (!s) gone(&c); ReleaseDC(0, screen);
    memset(memory, 0x11, 4096); make(&c, 21, 16, 8, 64, dc, 0); RECT all = {0, 0, 4, 1}; HBRUSH red = CreateSolidBrush(RGB(1, 2, 3)); FillRect(c.hDc, &all, red); BitBlt(c.hDc, 4, 0, 4, 1, c.hDc, 8, 3, SRCCOPY); GdiFlush();
    printf("alpha\tfill=%02x%02x%02x%02x copy=%02x%02x%02x%02x\n", memory[0], memory[1], memory[2], memory[3], memory[16], memory[17], memory[18], memory[19]); gone(&c); DeleteObject(red);
    HDC gone_dc = CreateCompatibleDC(0); HBITMAP gone_bitmap = CreateBitmap(4, 4, 1, 32, 0); DeleteDC(gone_dc); DeleteObject(gone_bitmap); t1 = GetObjectType(gone_dc); t2 = GetObjectType(gone_bitmap); printf("ordinary_deleted\tdc=%lu bitmap=%lu\n", t1, t2);
    // GetBitmapBits、SetBitmapBits、照它的 DC 建一张：最后一格是普通的 DIB section，当对照
    static const UINT kinds[] = {20, 21, 22, 23, 24, 41, 0};
    for (int i = 0; i < (int)(sizeof kinds / sizeof *kinds); i++) {
        HDC on = 0; HBITMAP it = 0; unsigned char *at = memory; static unsigned char buffer[4096];
        if (kinds[i]) { make(&c, kinds[i], 16, 8, 72, dc, table); on = c.hDc; it = c.hBitmap; }
        else { BITMAPINFO bi = {{sizeof bi.bmiHeader, 16, -8, 1, 32}}; it = CreateDIBSection(0, &bi, 0, (void **)&at, 0, 0); on = CreateCompatibleDC(0); SelectObject(on, it); }
        memset(at, 0x11, 512); memset(buffer, 0x22, sizeof buffer); GdiFlush();
        LONG all_of = GetBitmapBits(it, 0, 0), got = GetBitmapBits(it, 512, buffer); int touched = buffer[0] != 0x22; memset(buffer, 0x33, sizeof buffer);
        LONG put = SetBitmapBits(it, 512, buffer); GdiFlush(); int changed = at[0] != 0x11;
        HBITMAP like = CreateCompatibleBitmap(on, 5, 3); DIBSECTION d; memset(&d, 0, sizeof d); int n = GetObjectA(like, sizeof d, &d);
        printf("bits_%u\tsize=%ld get=%ld touched=%d set=%ld changed=%d like=%s bpp=%u w=%ld h=%ld\n", kinds[i], all_of, got, touched, put, changed, n == sizeof d ? "dib" : n == sizeof(BITMAP) ? "ddb" : "none", d.dsBm.bmBitsPixel, d.dsBm.bmWidth, d.dsBm.bmHeight);
        DeleteObject(like); if (kinds[i]) gone(&c); else { DeleteDC(on); DeleteObject(it); }
    }
    Destroy z = {0, 0}; printf("destroy_zero\tstatus=%08lx\n", destroy(&z));
    return 0;
}
