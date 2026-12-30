/* SPDX-License-Identifier: MIT
 * 文档「PlgBlt」「SetWorldTransform」和 Window/sh_map_turned、sc_draw_turned。
 * 同一张内存图，先斜着贴，再转过目标 DC 从位图、从内存贴。每组预热一批，再量五批。
 * 每行是组号、每次调用的微秒数、整张目标的校验值（后两组应相同）。
 * x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror -static skewblt.c -o skewblt.exe -lgdi32
 */
#include <windows.h>
#include <stdio.h>

int main(void)
{
    BITMAPINFO a = { .bmiHeader = {sizeof(BITMAPINFOHEADER), 128, -96, 1, 32, BI_RGB} };
    BITMAPINFO b = { .bmiHeader = {sizeof(BITMAPINFOHEADER), 224, -192, 1, 32, BI_RGB} };
    HDC src = CreateCompatibleDC(NULL), dst = CreateCompatibleDC(NULL);
    void *s = NULL, *d = NULL;
    HBITMAP from = CreateDIBSection(src, &a, DIB_RGB_COLORS, &s, NULL, 0);
    HBITMAP to = CreateDIBSection(dst, &b, DIB_RGB_COLORS, &d, NULL, 0);
    POINT corners[] = {{70, 5}, {175, 80}, {16, 86}};
    XFORM x = {0.8f, 0.6f, -0.6f, 0.8f, 70, 5};
    LARGE_INTEGER freq, start, end;
    int status = 1;

    if (!src || !dst || !from || !to || !s || !d || !SelectObject(src, from) || !SelectObject(dst, to)) goto done;
    for (int i = 0; i < 128 * 96; i++) ((DWORD *)s)[i] = i + 1;
    ZeroMemory(d, 224 * 192 * sizeof(DWORD));
    if (!SetGraphicsMode(dst, GM_ADVANCED) || !QueryPerformanceFrequency(&freq)) goto done;
    for (int i = 0; i < 3; i++) {
        if (i == 1 && !SetWorldTransform(dst, &x)) goto done;
        for (int j = 0; j < 6; j++) {
            unsigned sum = 0;
            QueryPerformanceCounter(&start);
            for (int k = 0; k < 8; k++) {
                if (i == 0) {
                    if (!PlgBlt(dst, corners, src, 0, 0, 128, 96, NULL, 0, 0)) goto done;
                } else if (i == 1) {
                    if (!StretchBlt(dst, 0, 0, 128, 96, src, 0, 0, 128, 96, SRCCOPY)) goto done;
                } else if (StretchDIBits(dst, 0, 0, 128, 96, 0, 0, 128, 96, s, &a, DIB_RGB_COLORS, SRCCOPY) != 96) {
                    goto done;
                }
            }
            GdiFlush();
            QueryPerformanceCounter(&end);
            for (int n = 0; n < 224 * 192; n++) sum = sum * 31 + ((DWORD *)d)[n];
            if (j) printf("%d %.2f %x\n", i, (end.QuadPart - start.QuadPart) * 1e6 / freq.QuadPart / 8, sum);
        }
    }
    status = 0;
done:
    if (src) DeleteDC(src);
    if (dst) DeleteDC(dst);
    if (from) DeleteObject(from);
    if (to) DeleteObject(to);
    return status;
}
