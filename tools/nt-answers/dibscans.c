/* SPDX-License-Identifier: MIT
 * 据 SetDIBitsToDevice 和 Window/dib_to_device、al_setdev_rgb、clip_exclude。
 * 只给连续几条扫描线，核对裁剪后的颜色。图外极端坐标的返回值另问真机。链接 -lgdi32。 */
#include <windows.h>
#include <limits.h>
#include <stdio.h>

enum { W = 8, H = 5, PITCH = 11 };
static const DWORD background = 0x87123456;

static BITMAPINFO header(int width, int height)
{
    BITMAPINFO info = {0};
    info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    return info;
}

static void clear(DWORD *out)
{
    for (int i = 0; i < W * H; ++i) out[i] = background;
}

/* 行号从上往下数。值只看整图坐标，和程序按哪个方向给行无关。 */
static DWORD color(int x, int y)
{
    return 0xc0112200u + y * PITCH + x;
}

static int rows(HDC dc, DWORD *out, int top, int first, int count, int dx, int hole)
{
    BITMAPINFO info = header(PITCH, top ? -H : H);
    DWORD src[PITCH * H];
    int bad = 0;
    for (int k = 0; k < count; ++k) {
        int row = top ? first + k : H - 1 - first - k;
        for (int x = 0; x < PITCH; ++x) src[k * PITCH + x] = color(x, row);
    }
    clear(out);
    int ret = SetDIBitsToDevice(dc, dx, 0, 6, H, 3, 0, first, count, src, &info, DIB_RGB_COLORS);
    GdiFlush();
    for (int y = 0; y < H; ++y) {
        int scan = top ? y : H - 1 - y;
        for (int x = 0; x < W; ++x) {
            DWORD want = background;
            if (scan >= first && scan < first + count && x >= dx && x < dx + 6 &&
                !(hole && x >= 3 && x < 6 && y >= 1 && y < 4))
                want = color(3 + x - dx, y);
            if (out[y * W + x] != want) ++bad;
        }
    }
    if (bad || ret != count)
        printf("rows top=%d first=%d count=%d dx=%d hole=%d ret=%d bad=%d\n", top, first, count, dx, hole, ret, bad);
    return bad || ret != count;
}

static void far_source(HDC dc, DWORD *out, int x, int y, int height)
{
    BITMAPINFO info = header(2, 2);
    DWORD src[4] = {1, 2, 3, 4};
    int changed = 0;
    clear(out);
    SetLastError(0x1234);
    int ret = SetDIBitsToDevice(dc, 1, 1, 2, height, x, y, 0, 2, src, &info, DIB_RGB_COLORS);
    DWORD error = GetLastError();
    GdiFlush();
    for (int i = 0; i < W * H; ++i) changed += out[i] != background;
    printf("far x=%d y=%d height=%d ret=%d error=%lu changed=%d\n", x, y, height, ret, error, changed);
}

int main(void)
{
    HDC dc = CreateCompatibleDC(NULL);
    BITMAPINFO info = header(W, -H);
    DWORD *out = NULL;
    HBITMAP bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)&out, NULL, 0);
    HGDIOBJ old = dc && bmp ? SelectObject(dc, bmp) : NULL;
    int total = 0, bad = 0;
    if (!old || !out) return 2;
    for (int hole = 0; hole < 2; ++hole) {
        if (hole && ExcludeClipRect(dc, 3, 1, 6, 4) == ERROR) return 2;
        for (int top = 0; top < 2; ++top)
            for (int first = 0; first < H; ++first)
                for (int count = 1; first + count <= H; ++count)
                    for (int dx = -2; dx <= 4; ++dx) {
                        bad += rows(dc, out, top, first, count, dx, hole);
                        ++total;
                    }
    }
    printf("rows total=%d bad=%d\n", total, bad);
    if (SelectClipRgn(dc, NULL) == ERROR) return 2;
    far_source(dc, out, INT_MIN + 1, 0, 2);
    far_source(dc, out, 0, INT_MAX, 2);
    far_source(dc, out, 0, -INT_MAX, INT_MAX);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    return bad != 0;
}
