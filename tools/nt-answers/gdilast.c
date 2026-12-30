// SPDX-License-Identifier: MIT
/* 接 dcmem 的 ordinary_deleted 和 Window/memdc_delete_dc。微软 GetObjectType、GetObjectW、
 * DeleteDC、DeleteObject。只在本进程查刚释放的句柄，核对类型、错误码、重删和新对象。
 * 库 -lgdi32 -luser32。 */
#include <windows.h>
#include <stdio.h>

static void query(const char *what, HGDIOBJ object)
{
    DWORD type, err;
    SetLastError(0xdead);
    type = GetObjectType(object);
    err = GetLastError();
    printf(" %s=%lu/%lx", what, type, err);
}

int main(void)
{
    HDC screen = GetDC(NULL);
    unsigned pass;
    if (!screen) return 1;
    printf("screen");
    query("live", screen);
    printf(" release=%d", ReleaseDC(NULL, screen));
    query("gone", screen);
    putchar('\n');
    for (pass = 0; pass < 2; ++pass) {
        HDC dc = CreateCompatibleDC(NULL), next;
        if (!dc) return 1;
        printf("memdc by_object=%u", pass);
        query("live", dc);
        printf(" delete=%d", pass ? DeleteObject(dc) : DeleteDC(dc));
        query("gone", dc);
        printf(" again=%d", DeleteDC(dc));
        query("last", dc);
        next = CreateCompatibleDC(NULL);
        if (!next) return 1;
        query("old", dc);
        query("new", next);
        printf(" cleanup=%d\n", DeleteDC(next));
    }
    for (pass = 0; pass < 2; ++pass) {
        BITMAPINFO info = {0};
        BITMAP bm;
        void *bits = NULL;
        HBITMAP image, next;
        info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
        info.bmiHeader.biWidth = 4;
        info.bmiHeader.biHeight = 4;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        image = pass ? CreateDIBSection(NULL, &info, DIB_RGB_COLORS, &bits, NULL, 0) : CreateBitmap(4, 4, 1, 32, NULL);
        if (!image) return 1;
        printf("bitmap dib=%u", pass);
        query("live", image);
        printf(" delete=%d", DeleteObject(image));
        query("gone", image);
        printf(" get=%d", GetObjectW(image, sizeof(bm), &bm) != 0);
        printf(" again=%d", DeleteObject(image));
        query("last", image);
        next = CreateBitmap(8, 8, 1, 32, NULL);
        if (!next) return 1;
        query("old", image);
        query("new", next);
        printf(" cleanup=%d\n", DeleteObject(next));
    }
    return 0;
}
