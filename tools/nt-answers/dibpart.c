/* SPDX-License-Identifier: MIT
 * 微软 SetDIBitsToDevice、SetDIBits。dibscans.c 量出从上往下存的图只给几条扫描线时，真机把它们摆在另一头，
 * 可是那边只取整张图。这里来源起点、高度、起始条、条数各取几种，印目标每一行落下的是程序给的第几条（. 是没动）。
 * 链接 -lgdi32。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { W = 2, H = 9, ROWS = 5, MOST = 8 };
static const DWORD paper = 0x00654321;

static BITMAPINFO header(int w, int h)
{
    BITMAPINFO info = {0};
    info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    return info;
}

static void show(const DWORD *out, int rows)
{
    GdiFlush();
    putchar(' ');
    for (int y = 0; y < rows; ++y) {
        DWORD v = out[y * W] & 0xffffff;
        putchar(v == paper ? '.' : v >= 1 && v <= MOST ? '0' + (int)v - 1 : '?');
    }
}

int main(void)
{
    static const int from[] = {0, 1, 2, 4, -1, -3}, high[] = {1, 3, 5, 7}, first[] = {0, 1, 2, 4, 5}, count[] = {1, 2, 3, 5, 7};
    HDC dc = CreateCompatibleDC(NULL);
    BITMAPINFO info = header(W, -H);
    DWORD *out = NULL, src[W * MOST];
    HBITMAP bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)&out, NULL, 0);
    HGDIOBJ old = dc && bmp ? SelectObject(dc, bmp) : NULL;
    if (!old || !out) return 2;
    for (int i = 0; i < W * MOST; ++i) src[i] = i / W + 1;
    for (int top = 0; top < 2; ++top) {
        info = header(W, top ? -ROWS : ROWS);
        for (int a = 0; a < 6; ++a)
            for (int b = 0; b < 4; ++b)
                for (int c = 0; c < 5; ++c) {
                    printf("DibPart/%s_%d_%d_%d\t", top ? "down" : "up", from[a], high[b], first[c]);
                    for (int d = 0; d < 5; ++d) {
                        for (int i = 0; i < W * H; ++i) out[i] = paper;
                        int ret = SetDIBitsToDevice(dc, 0, 1, W, high[b], 0, from[a], first[c], count[d], src, &info, DIB_RGB_COLORS);
                        show(out, H);
                        printf(",%d", ret);
                    }
                    putchar('\n');
                }
    }
    SelectObject(dc, old);
    /* SetDIBits：位图 4、5、7 行，图 5 行 */
    for (int top = 0; top < 2; ++top)
        for (int rows = 4; rows <= 7; rows += rows == 4 ? 1 : 2) {
            BITMAPINFO shape = header(W, -rows);
            DWORD *bits = NULL;
            HBITMAP to = CreateDIBSection(dc, &shape, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
            if (!to || !bits) return 2;
            info = header(W, top ? -ROWS : ROWS);
            for (int c = 0; c < 5; ++c) {
                printf("DibPart/set_%s_%d_%d\t", top ? "down" : "up", rows, first[c]);
                for (int d = 0; d < 5; ++d) {
                    for (int i = 0; i < W * rows; ++i) bits[i] = paper;
                    int ret = SetDIBits(dc, to, first[c], count[d], src, &info, DIB_RGB_COLORS);
                    show(bits, rows);
                    printf(",%d", ret);
                }
                putchar('\n');
            }
            DeleteObject(to);
        }
    DeleteObject(bmp);
    DeleteDC(dc);
    return 0;
}
