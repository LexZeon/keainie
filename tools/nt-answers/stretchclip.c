/* SPDX-License-Identifier: MIT
 * 据 Window/stretch_mirror、stretch_rop 和 stretch_dibits。用两张内存图问真机，
 * 来源整块在图外时答几、留什么错误、有没有改目标。链接 -lgdi32。 */
#include <windows.h>
#include <limits.h>
#include <stdio.h>

struct sample {
    const char *name;
    int x, y, w, h, width, height;
};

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
    static const struct sample cases[] = {
        {"mirror", 4, 0, -4, 1, 8, 1}, {"shrink", 0, 0, 4, 3, 3, 2},
        {"left", INT_MIN, 0, 2, 1, 4, 2}, {"right", INT_MAX, 0, 2, 1, 4, 2},
        {"below", 0, INT_MIN, 2, 1, 4, 2}, {"same", INT_MIN + 1, 0, 2, 1, 2, 1},
        {"negative", INT_MIN, 0, -2, 1, 4, 2}
    };
    const DWORD bg = 0xaabbccdd;
    BITMAPINFO in = header(4, 3), out = header(8, 4);
    HDC src = CreateCompatibleDC(NULL), dst = CreateCompatibleDC(NULL);
    DWORD *s = NULL, *d = NULL;
    HBITMAP a = CreateDIBSection(src, &in, DIB_RGB_COLORS, (void **)&s, NULL, 0);
    HBITMAP b = CreateDIBSection(dst, &out, DIB_RGB_COLORS, (void **)&d, NULL, 0);
    HGDIOBJ olda = src && a ? SelectObject(src, a) : NULL;
    HGDIOBJ oldb = dst && b ? SelectObject(dst, b) : NULL;
    if (!olda || !oldb || !s || !d || !SetStretchBltMode(dst, COLORONCOLOR)) return 2;
    for (int i = 0; i < 12; ++i) s[i] = i + 1;
    for (size_t i = 0; i < sizeof(cases) / sizeof(cases[0]); ++i) {
        const struct sample q = cases[i];
        for (int dib = 0; dib < 2; ++dib) {
            int x = i == 0 ? 0 : 1, changed = 0;
            for (int k = 0; k < 32; ++k) d[k] = bg;
            SetLastError(0x1234);
            int ret = dib ? StretchDIBits(dst, x, 1, q.width, q.height, q.x, q.y, q.w, q.h,
                                          s, &in, DIB_RGB_COLORS, SRCCOPY)
                          : StretchBlt(dst, x, 1, q.width, q.height, src, q.x, q.y, q.w, q.h, SRCCOPY);
            DWORD error = GetLastError();
            GdiFlush();
            for (int k = 0; k < 32; ++k) changed += d[k] != bg;
            printf("%s %s ret=%d error=%lu changed=%d", dib ? "dib" : "dc", q.name, ret, error, changed);
            for (int k = 0; k < 32; ++k)
                if (d[k] != bg) printf(" %d=%08lx", k, d[k]);
            putchar('\n');
        }
    }
    SelectObject(src, olda);
    SelectObject(dst, oldb);
    DeleteObject(a);
    DeleteObject(b);
    DeleteDC(src);
    DeleteDC(dst);
    return 0;
}
