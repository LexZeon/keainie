/* SPDX-License-Identifier: MIT
 * Learn「CreateDIBSection」「GdiFlush」：两张离屏 32 位图，预热一轮，每次计完再读整张目标（含最高字节）。
 * x86_64-w64-mingw32-gcc -O2 -Wall -static gdispeed.c -o gdispeed.exe -lgdi32 -lmsimg32
 * 不带参数报每次纳秒。带 dump 把每项单画一次后的原始像素依次写到标准输出，末尾再附四张边界题，供 cmp。
 */
#include <windows.h>
#include <stdio.h>
#include <io.h>
#include <fcntl.h>

enum { W = 1024, H = 256 };
static HDC dst, src;
static HBRUSH brush;
static WCHAR text[120];
static SIZE extent;

static HDC image(DWORD **bits, int height)
{
    BITMAPINFO info = { .bmiHeader = {sizeof(BITMAPINFOHEADER), W, height, 1, 32, BI_RGB} };
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)bits, NULL, 0);
    return dc && bitmap && SelectObject(dc, bitmap) ? dc : NULL;
}

static BOOL draw(int which)
{
    RECT all = {0, 0, W, H}, small = {7, 9, 23, 25};
    BLENDFUNCTION blend = {AC_SRC_OVER, 0, 192, AC_SRC_ALPHA};
    switch (which) {
    case 0: return TextOutW(dst, 3, 5, text, 7);
    case 1: return TextOutW(dst, 3, 5, text, 120);
    case 2: return GetTextExtentPoint32W(dst, text, 120, &extent);
    case 3: return FillRect(dst, &small, brush);
    case 4: return FillRect(dst, &all, brush);
    case 5: return BitBlt(dst, 0, 0, W, H, src, 0, 0, SRCCOPY);
    case 6: return StretchBlt(dst, 0, 0, W, H, src, 0, 0, 600, 160, SRCCOPY);
    default: return AlphaBlend(dst, 0, 0, W, H, src, 0, 0, W, H, blend);
    }
}

static int snapshot(const DWORD *bits)
{
    return GdiFlush() && fwrite(bits, sizeof(*bits), W * H, stdout) == W * H;
}

/* Window/memdc_dib_up、stretch_wide、text_extent_ex、be_alpha_pixel、dibdraw_text_*。
 * 目标从下往上，错开起点，保留未画区域。每一步都和改动前逐字节比。 */
static int edges(void)
{
    DWORD *bits;
    HDC dc = image(&bits, H);
    HFONT f = CreateFontW(-23, 0, 0, 0, FW_NORMAL, 1, 1, 1, DEFAULT_CHARSET, 0, 0, 0, 0, L"Arial");
    RECT clip = {16, 7, 877, 25}, fill = {-13, 101, 800, 236};
    BLENDFUNCTION alpha = {AC_SRC_OVER, 0, 255, AC_SRC_ALPHA}, constant = {AC_SRC_OVER, 0, 127, 0};
    if (!dc || !f || !SelectObject(dc, f) || !GdiFlush()) return 0;
    for (unsigned i = 0; i < W * H; i++) bits[i] = i * 0x5e734375u;
    if (!SetViewportOrgEx(dc, 7, -3, NULL) || SetTextColor(dc, RGB(12, 135, 37)) == CLR_INVALID
        || !ExtTextOutW(dc, -4, 2, ETO_CLIPPED | ETO_OPAQUE, &clip, text, 120, NULL)
        || !SetBkMode(dc, TRANSPARENT) || !TextOutW(dc, W - 58, H - 13, text, 7) || !snapshot(bits)) return 0;
    if (!BitBlt(dc, 17, 22, 831, 161, dc, 0, 5, SRCCOPY)
        || !StretchBlt(dc, -33, 177, 479, 95, src, 0, 0, 709, 222, SRCCOPY) || !snapshot(bits)) return 0;
    if (!AlphaBlend(dc, 7, 5, 800, 99, src, 3, 9, 800, 99, alpha)
        || !AlphaBlend(dc, 27, 122, 1001, 101, src, 0, 0, 523, 149, constant) || !snapshot(bits)) return 0;
    return ExcludeClipRect(dc, 43, 13, 371, 204) == COMPLEXREGION
        && FillRect(dc, &fill, brush) && BitBlt(dc, 17, 20, 477, 75, src, 0, 0, SRCCOPY)
        && TextOutW(dc, 9, 43, text, 120) && snapshot(bits);
}

int main(int argc, char **argv)
{
    const char *names[] = {"TextOut7", "TextOut120", "Extent120", "Fill16", "FillRect", "BitBlt", "StretchBlt", "AlphaBlend"};
    const int counts[] = {1000, 100, 2000, 5000, 100, 100, 40, 20};
    int dump = argc > 1 && !strcmp(argv[1], "dump");
    LARGE_INTEGER freq, start, end;
    DWORD *s, *d;
    src = image(&s, -H);
    dst = image(&d, -H);
    HFONT font = CreateFontW(-16, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, L"Arial");
    brush = CreateSolidBrush(RGB(17, 75, 199));
    if (!src || !dst || !brush || !font || !SelectObject(dst, font) || !SetBkMode(dst, TRANSPARENT)
        || !SetStretchBltMode(dst, COLORONCOLOR) || !QueryPerformanceFrequency(&freq)) return 1;
    for (int i = 0; i < 120; i++) text[i] = 32 + (i * 17) % 95;
    if (!GdiFlush()) return 3;
    for (unsigned i = 0; i < W * H; i++) {
        unsigned a = (i * 71) & 255;
        s[i] = (a << 24) | ((a / 2) << 16) | ((a & (i >> 9)) << 8) | (a & (i >> 7));
    }
    if (dump) _setmode(_fileno(stdout), _O_BINARY);
    for (int pass = 0; pass < (dump ? 1 : 6); pass++) {
        for (int k = 0; k < 8; k++) {
            int n = dump ? 1 : counts[k];
            for (unsigned i = 0; i < W * H; i++) d[i] = i * 0x9e3779b9u;
            QueryPerformanceCounter(&start);
            for (int i = 0; i < n; i++) if (!draw(k)) return 2;
            if (!GdiFlush()) return 3;
            QueryPerformanceCounter(&end);
            if (dump) {
                if (!snapshot(d)) return 4;
            } else if (pass) {
                DWORD hash = 0;
                for (int i = 0; i < W * H; i++) hash = (hash ^ d[i]) * 16777619u;
                printf("%s %.1f %08lx %ldx%ld\n", names[k],
                       (end.QuadPart - start.QuadPart) * 1e9 / freq.QuadPart / n, hash, extent.cx, extent.cy);
            }
        }
    }
    if (dump && !edges()) return 5;
    return fflush(stdout) != 0;
}
