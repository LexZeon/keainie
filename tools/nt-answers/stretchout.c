/* SPDX-License-Identifier: MIT
 * 微软 StretchBlt、BitBlt、StretchDIBits。stretchclip.c 的来源都在图外极远处。这里问来源在图外一点、
 * 一半在外、宽高是负的、坐标相加越界时答几、错误码几、改了几个点。来源 4 乘 3，链接 -lgdi32。 */
#include <windows.h>
#include <limits.h>
#include <stdio.h>

static BITMAPINFO header(int w, int h)
{
    BITMAPINFO info = {0};
    info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    return info;
}

int main(void)
{
    static const int at[] = {-100, -3, -2, -1, 0, 3, 4, 5, 100, INT_MIN, INT_MIN + 1, INT_MAX - 2, INT_MAX - 1, INT_MAX};
    static const int size[] = {1, 2, -1, -2, 9};
    BITMAPINFO in = header(4, 3), wide = header(8, 6);
    HDC src = CreateCompatibleDC(NULL), dst = CreateCompatibleDC(NULL);
    DWORD *s = NULL, *d = NULL;
    HBITMAP a = CreateDIBSection(src, &in, DIB_RGB_COLORS, (void **)&s, NULL, 0);
    HBITMAP b = CreateDIBSection(dst, &wide, DIB_RGB_COLORS, (void **)&d, NULL, 0);
    if (!s || !d || !SelectObject(src, a) || !SelectObject(dst, b) || !SetStretchBltMode(dst, COLORONCOLOR)) return 2;
    for (int i = 0; i < 12; ++i) s[i] = i + 1;
    for (int kind = 0; kind < 4; ++kind)
        for (int down = 0; down < 2; ++down)
            for (int i = 0; i < 14; ++i) {
                static const char *const names[] = {"same", "large", "dib", "diblarge"};
                printf("StretchOut/%s_%c_%d\t", names[kind], down ? 'y' : 'x', at[i]);
                for (int k = 0; k < 5; ++k) {
                    int x = down ? 0 : at[i], y = down ? at[i] : 0, w = down ? 2 : size[k], h = down ? size[k] : 2;
                    int to_w = kind & 1 ? 5 : w, to_h = kind & 1 ? 4 : h, changed = 0;
                    for (int n = 0; n < 48; ++n) d[n] = 0xaabbccdd;
                    SetLastError(0x1234);
                    int ret = kind >= 2 ? StretchDIBits(dst, 2, 2, to_w, to_h, x, y, w, h, s, &in, DIB_RGB_COLORS, SRCCOPY)
                                        : StretchBlt(dst, 2, 2, to_w, to_h, src, x, y, w, h, SRCCOPY);
                    DWORD error = GetLastError();
                    GdiFlush();
                    for (int n = 0; n < 48; ++n) changed += d[n] != 0xaabbccdd;
                    printf(" %d,%lu,%d", ret, error == 0x1234 ? 0 : error, changed);
                }
                putchar('\n');
            }
    /* BitBlt、不要来源的、宽高有一个是 0 */
    for (int i = 0; i < 14; ++i) {
        for (int n = 0; n < 48; ++n) d[n] = 0xaabbccdd;
        SetLastError(0x1234);
        int blt = BitBlt(dst, 0, 0, 2, 2, src, at[i], 0, SRCCOPY);
        DWORD error = GetLastError();
        int white = StretchDIBits(dst, 0, 0, 2, 2, at[i], 0, 2, 2, s, &in, DIB_RGB_COLORS, WHITENESS);
        int zero = StretchDIBits(dst, 0, 0, 0, 2, at[i], 0, 2, 2, s, &in, DIB_RGB_COLORS, SRCCOPY);
        int none = StretchDIBits(dst, 0, 0, 2, 2, at[i], 0, 0, 2, s, &in, DIB_RGB_COLORS, SRCCOPY);
        int out = StretchDIBits(dst, 100, 0, 2, 2, at[i], 0, 2, 2, s, &in, DIB_RGB_COLORS, SRCCOPY);
        printf("StretchOut/more_%d\tblt=%d,%lu white=%d zero=%d none=%d out=%d\n", at[i], blt, error == 0x1234 ? 0 : error,
               white, zero, none, out);
    }
    return 0;
}
