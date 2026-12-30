/* SPDX-License-Identifier: MIT
 * Window/al_to_mono 问了 BitBlt，Window/ro_mono 问了单色来源。
 * 反过来用 TransparentBlt 画到单色目标，透明色和背景色各比哪几个字节？
 * 只问结果。左两点是背景色，右两点是另一色，每对的最高字节不同。
 * x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror -static transmono.c -o transmono.exe -lgdi32 -lmsimg32
 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static int ask(HDC dst, HDC src, BYTE initial, COLORREF key)
{
    BYTE bits[2] = {initial, 0};
    HBITMAP mono = CreateBitmap(4, 1, 1, 1, bits);
    if (!mono) return 0;
    HGDIOBJ old = SelectObject(dst, mono);
    if (!old) {
        DeleteObject(mono);
        return 0;
    }
    SetLastError(57005);
    BOOL ok = TransparentBlt(dst, 0, 0, 4, 1, src, 0, 0, 4, 1, key);
    DWORD error = GetLastError();
    BOOL read = GdiFlush() && SelectObject(dst, old) && GetBitmapBits(mono, 2, bits) == 2;
    DeleteObject(mono);
    if (!read) return 0;
    printf("TransMono/%02x_%06lx\tok=%d error=%lu bits=%02x\n", initial, key, ok, error, bits[0] & 0xf0);
    return 1;
}

int main(void)
{
    static const DWORD pixels[] = {0x00708090, 0xff708090, 0x80123456, 0x00123456};
    static const BYTE initial[] = {0x20, 0xd0};
    static const COLORREF keys[] = {RGB(0x12, 0x34, 0x56), RGB(0x70, 0x80, 0x90), RGB(1, 2, 3)};
    BITMAPINFO bi = {.bmiHeader = {sizeof(BITMAPINFOHEADER), 4, -1, 1, 32, BI_RGB}};
    HDC src = CreateCompatibleDC(NULL), dst = CreateCompatibleDC(NULL);
    void *data = NULL;
    HBITMAP dib = CreateDIBSection(src, &bi, DIB_RGB_COLORS, &data, NULL, 0);
    int result = 1;
    if (src && dst && dib && data && SelectObject(src, dib) &&
        SetBkColor(src, RGB(0x70, 0x80, 0x90)) != CLR_INVALID && GdiFlush()) {
        memcpy(data, pixels, sizeof(pixels));
        for (unsigned i = 0; i < sizeof(initial) / sizeof(initial[0]); ++i)
            for (unsigned k = 0; k < sizeof(keys) / sizeof(keys[0]); ++k)
                if (!ask(dst, src, initial[i], keys[k])) goto done;
        result = fflush(stdout) != 0;
    }
done:
    if (src) DeleteDC(src);
    if (dst) DeleteDC(dst);
    if (dib) DeleteObject(dib);
    return result;
}
