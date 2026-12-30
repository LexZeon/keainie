/* SPDX-License-Identifier: MIT
 * 微软 StretchDIBits。来源起点是 (0, 0)、两边一样大时 stretchout.c 照出答的行数不同，那是另一条近路。
 * 从上往下存的图只画一部分时，近路取上面几行还是下面几行？逐点印目标落下来源的第几个点（行、列各一位），
 * 换起点、大小、位数、光栅操作、坐标变换各问一遍。来源 5 乘 4，链接 -lgdi32。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { W = 7, H = 6 };
static DWORD *out;
static HDC dc;
static BYTE bits[1024];
static struct { BITMAPINFOHEADER h; DWORD m[256]; } info;

/* 第 y 行（从上往下）第 x 个点是什么 */
static DWORD dot(int x, int y) { return (DWORD)((y + 1) * 0x280000 | (x + 1) * 0x2800 | 0x08); }

static void source(int bpp, int top, int fields)
{
    int pitch = (5 * bpp + 31) / 32 * 4;
    memset(&info, 0, sizeof(info));
    memset(bits, 0, sizeof(bits));
    info.h = (BITMAPINFOHEADER){sizeof(info.h), 5, top ? -4 : 4, 1, (WORD)bpp, fields ? BI_BITFIELDS : BI_RGB, 0, 0, 0, 0, 0};
    if (fields) { info.m[0] = 0xff0000; info.m[1] = 0xff00; info.m[2] = 0xff; }
    if (bpp == 8) for (int i = 0; i < 20; ++i) info.m[i] = dot(i % 5, i / 5);
    for (int y = 0; y < 4; ++y)
        for (int x = 0; x < 5; ++x) {
            BYTE *p = bits + (top ? y : 3 - y) * pitch;
            DWORD v = dot(x, y);
            if (bpp == 8) p[x] = (BYTE)(y * 5 + x);
            else if (bpp == 16) { WORD w = (WORD)((v >> 19 & 31) << 10 | (v >> 11 & 31) << 5 | 1); memcpy(p + x * 2, &w, 2); }
            else memcpy(p + x * bpp / 8, &v, bpp / 8);
        }
}

static void ask(const char *name, const int *t, const int *s, DWORD rop)
{
    DWORD before = rop == SRCCOPY ? 0xffffff : 0;
    for (int i = 0; i < W * H; ++i) out[i] = before;
    int ret = StretchDIBits(dc, t[0], t[1], t[2], t[3], s[0], s[1], s[2], s[3], bits, (BITMAPINFO *)&info, DIB_RGB_COLORS, rop);
    GdiFlush();
    printf("StretchRow/%s_%d.%d.%d.%d_%d.%d.%d.%d\t%d", name, t[0], t[1], t[2], t[3], s[0], s[1], s[2], s[3], ret);
    for (int y = 0; y < H; ++y) {
        putchar(' ');
        for (int x = 0; x < W; ++x) {
            DWORD v = out[y * W + x] & 0xffffff;
            int found = 0;
            if (rop == NOTSRCCOPY) v ^= 0xffffff;
            for (int i = 0; i < 20 && !found; ++i) {
                DWORD want = dot(i % 5, i / 5);
                if ((v & 0xf8f800) == (want & 0xf8f800)) { printf("%d%d", i / 5, i % 5); found = 1; }
            }
            if (!found) printf("..");
        }
    }
    putchar('\n');
}

int main(void)
{
    static const int to[][4] = {{1, 1, 5, 2}, {1, 1, 3, 2}, {1, 1, 5, 4}, {1, 1, 5, 5}, {0, 0, 7, 3}, {1, 1, 5, 1}, {-1, -1, 5, 3}};
    static const int from[][2] = {{0, 0}, {1, 0}, {0, 1}, {-1, 0}, {0, -1}, {0, 2}};
    BITMAPINFO shape = {{sizeof(BITMAPINFOHEADER), W, -H, 1, 32, BI_RGB, 0, 0, 0, 0, 0}, {{0}}};
    char name[64];
    dc = CreateCompatibleDC(NULL);
    HBITMAP bmp = CreateDIBSection(dc, &shape, DIB_RGB_COLORS, (void **)&out, NULL, 0);
    if (!bmp || !SelectObject(dc, bmp)) return 2;
    SetStretchBltMode(dc, COLORONCOLOR);
    /* 一样大：起点换着来 */
    for (int top = 1; top >= 0; --top) {
        source(32, top, 0);
        for (int i = 0; i < 7; ++i)
            for (int k = 0; k < 6; ++k) {
                const int s[4] = {from[k][0], from[k][1], to[i][2], to[i][3]};
                ask(top ? "down" : "up", to[i], s, SRCCOPY);
            }
    }
    /* 位数、掩码、光栅操作 */
    static const int part[4] = {1, 1, 5, 2}, begin[4] = {0, 0, 5, 2}, off[4] = {0, 1, 5, 2}, wide[4] = {1, 1, 6, 2}, tall[4] = {1, 1, 5, 4};
    static const int depth[] = {8, 16, 24, 32};
    for (int i = 0; i < 5; ++i) {
        int bpp = i == 4 ? 32 : depth[i];
        source(bpp, 1, i == 4);
        sprintf(name, i == 4 ? "fields%d" : "bpp%d", bpp);
        ask(name, part, begin, SRCCOPY);
        ask(name, part, off, SRCCOPY);
        ask(name, part, begin, NOTSRCCOPY);
        ask(name, part, begin, SRCPAINT);
        ask(name, wide, begin, SRCCOPY);
        ask(name, tall, begin, SRCCOPY);
    }
    source(32, 1, 0);
    /* 翻着的、缩放方式、坐标变换 */
    static const int mirror[4] = {6, 1, -5, 2}, over[4] = {1, 3, 5, -2}, back[4] = {5, 0, -5, 2}, down[4] = {0, 2, 5, -2};
    ask("mirror_to", mirror, begin, SRCCOPY);
    ask("over_to", over, begin, SRCCOPY);
    ask("mirror_from", part, back, SRCCOPY);
    ask("over_from", part, down, SRCCOPY);
    ask("both", mirror, back, SRCCOPY);
    ask("both_over", over, down, SRCCOPY);
    SetStretchBltMode(dc, BLACKONWHITE); ask("mode1", part, begin, SRCCOPY);
    SetStretchBltMode(dc, HALFTONE); ask("mode4", part, begin, SRCCOPY);
    SetStretchBltMode(dc, COLORONCOLOR);
    SetViewportOrgEx(dc, 1, 1, NULL);
    static const int zero[4] = {0, 0, 5, 2};
    ask("shifted", zero, begin, SRCCOPY);
    SetViewportOrgEx(dc, 0, 0, NULL);
    IntersectClipRect(dc, 2, 0, 4, 6);
    ask("clipped", part, begin, SRCCOPY);
    SelectClipRgn(dc, NULL);
    SetMapMode(dc, MM_ANISOTROPIC); SetWindowExtEx(dc, 2, 2, NULL); SetViewportExtEx(dc, 1, 1, NULL);
    static const int twice[4] = {2, 2, 10, 4}, same[4] = {0, 0, 10, 4};
    ask("half", twice, begin, SRCCOPY);
    ask("half_same", part, begin, SRCCOPY);
    ask("half_large", twice, same, SRCCOPY);
    SetMapMode(dc, MM_TEXT);
    /* 窗口里也这样吗：兼容位图 */
    HDC screen = GetDC(NULL);
    HBITMAP made = CreateCompatibleBitmap(screen, W, H);
    HDC other = CreateCompatibleDC(screen);
    HGDIOBJ old = SelectObject(other, made);
    PatBlt(other, 0, 0, W, H, WHITENESS);
    int ret = StretchDIBits(other, 1, 1, 5, 2, 0, 0, 5, 2, bits, (BITMAPINFO *)&info, DIB_RGB_COLORS, SRCCOPY);
    printf("StretchRow/device\t%d %06lx %06lx %06lx\n", ret, GetPixel(other, 1, 1), GetPixel(other, 1, 2), GetPixel(other, 1, 3));
    SelectObject(other, old);
    ReleaseDC(NULL, screen);
    return 0;
}
