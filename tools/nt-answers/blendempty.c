/* SPDX-License-Identifier: MIT
 * 文档「AlphaBlend」「TransparentBlt」「LPtoDP」、Window/be_alpha_bad：逻辑宽高正常，
 * 来源映射后只剩一行、一列或一个点的边界时，记录返回、错误码和目标的八个点。
 * 两张内存 DC。--control 只跑来源仍有面积的一组。编法见 docs/research/questions-for-windows.md。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HBITMAP image(HDC dc, DWORD **bits)
{
    BITMAPINFO info = {.bmiHeader = {sizeof(BITMAPINFOHEADER), 4, -2, 1, 32, BI_RGB}};
    return CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)bits, NULL, 0);
}

int main(int argc, char **argv)
{
    const int control = argc == 2 && !strcmp(argv[1], "--control");
    const int sizes[][2] = {{8, 4}, {1, 4}, {8, 1}, {1, 1}, {0, 4}, {8, 0}, {0, 0}};
    BLENDFUNCTION blend = {AC_SRC_OVER, 0, 255, AC_SRC_ALPHA};
    DWORD *s = NULL, *d = NULL;
    HDC src = CreateCompatibleDC(NULL), dst = CreateCompatibleDC(NULL);
    if (!src || !dst) return 1;
    HBITMAP a = image(src, &s), b = image(dst, &d);
    if (!a || !b || !s || !d) return 2;
    HGDIOBJ old_a = SelectObject(src, a), old_b = SelectObject(dst, b);
    if (!old_a || !old_b || !SetMapMode(src, MM_ANISOTROPIC)
        || !SetWindowExtEx(src, 4, 4, NULL) || !SetViewportExtEx(src, 1, 1, NULL) || !GdiFlush()) return 3;
    for (int i = 0; i < 8; ++i) s[i] = 0xff203040u + i;
    for (int rtl = 0; rtl <= 1; ++rtl) {
        if (SetLayout(dst, rtl ? LAYOUT_RTL : 0) == GDI_ERROR) return 4;
        for (unsigned k = 0; k < sizeof(sizes) / sizeof(sizes[0]); ++k) {
            int w = sizes[k][0], h = sizes[k][1];
            POINT p[2] = {{0, 0}, {w, h}};
            if (!LPtoDP(src, p, 2)) return 5;
            for (int alpha = 0; alpha <= 1; ++alpha) {
                if (!GdiFlush()) return 6;
                for (int i = 0; i < 8; ++i) d[i] = 0x7f001100u + i;
                SetLastError(57005);
                BOOL ok = alpha ? GdiAlphaBlend(dst, 1, 0, 2, 1, src, 0, 0, w, h, blend)
                                : GdiTransparentBlt(dst, 1, 0, 2, 1, src, 0, 0, w, h, RGB(255, 255, 255));
                DWORD error = GetLastError();
                if (!GdiFlush()) return 7;
                printf("BlendEmpty/%s/%d/%dx%d\t%ld,%ld,%ld,%ld ok=%d err=%lu",
                       alpha ? "alpha" : "key", rtl, w, h, p[0].x, p[0].y, p[1].x, p[1].y, ok, error);
                for (int i = 0; i < 8; ++i) printf(" %08lX", d[i]);
                putchar('\n');
            }
            if (control) break;
        }
    }
    SelectObject(src, old_a);
    SelectObject(dst, old_b);
    DeleteObject(a);
    DeleteObject(b);
    DeleteDC(src);
    DeleteDC(dst);
    return 0;
}
