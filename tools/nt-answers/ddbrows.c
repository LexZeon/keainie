/* SPDX-License-Identifier: MIT
 * 文档「CreateBitmap」「BITMAP」「GetBitmapBits」「SetBitmapBits」。
 * Window/bitmap_bits 只写了两个整点。设备相关位图只写到第二行第一个字节，余下通道、行尾和下一行还在吗？
 * 对照建图时给足三行和建完再写。只画内存，列出实际位数、行距、每次返回和读回字节。
 * x86_64-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror -static ddbrows.c -lgdi32 -o ddbrows.exe
 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static void dump(HBITMAP bitmap)
{
    BYTE data[128];
    memset(data, 0xee, sizeof(data));
    LONG n = GetBitmapBits(bitmap, sizeof(data), data);
    printf(" read=%ld:", n);
    for (LONG i = 0; i < n && i < (LONG)sizeof(data); ++i) printf("%02x", data[i]);
}

static void ask(int width, int bpp, int init)
{
    BYTE a[128], b[128];
    BITMAP bm = {0};
    for (unsigned i = 0; i < sizeof(a); ++i) {
        a[i] = (BYTE)(0xa5 + i * 37);
        b[i] = (BYTE)(0xf0 - i * 3);
    }
    printf("DdbRows/%d_%d_%d\t", width, bpp, init);
    SetLastError(57005);
    HBITMAP bitmap = CreateBitmap(width, 3, 1, bpp, init ? a : NULL);
    if (!bitmap) {
        printf("create=0 err=%lu\n", GetLastError());
        return;
    }
    if (GetObjectW(bitmap, sizeof(bm), &bm) == sizeof(bm)) {
        LONG row = bm.bmWidthBytes;
        printf("bpp=%u row=%ld size=%ld", (unsigned)bm.bmBitsPixel, row, GetBitmapBits(bitmap, 0, NULL));
        if (row > 0 && row <= (LONG)sizeof(a) / 3) {
            if (!init) printf(" full=%ld", SetBitmapBits(bitmap, row * 3, a));
            dump(bitmap);
            printf(" part=%ld", SetBitmapBits(bitmap, row + 1, b));
            dump(bitmap);
        }
    } else {
        printf("object=0");
    }
    putchar('\n');
    DeleteObject(bitmap);
}

int main(void)
{
    for (int init = 0; init <= 1; ++init) {
        ask(17, 1, init);
        ask(3, 16, init);
        ask(3, 24, init);
        ask(2, 32, init);
    }
    return fflush(stdout) != 0;
}
