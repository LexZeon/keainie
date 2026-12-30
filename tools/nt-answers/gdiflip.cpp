// SPDX-License-Identifier: MIT
// 据微软 Graphics::DrawImage 的公开文档。翻面、来源倒着给、来源伸到图外、斜着缩很多、平铺着缩，各画出多少点、
// 在哪一块、平均是什么颜色。编：mingw 链接 gdiplus，或 ASK_CL=1。
#include <windows.h>
#include <objidl.h>
#include <gdiplus.h>
#include <stdio.h>
#include <string.h>
#pragma comment(lib, "gdiplus.lib")
using namespace Gdiplus;
static DWORD src[256 * 256], whole[200 * 200];
static const int modes[] = { InterpolationModeBilinear, InterpolationModeBicubic, InterpolationModeNearestNeighbor, InterpolationModeHighQualityBilinear, InterpolationModeHighQualityBicubic };
struct shape { int w, h, wrap, offset; float angle; RectF to; float sx, sy, sw, sh; };
static Status paint(DWORD *out, int mode, const shape &s)
{
    memset(out, 0, sizeof whole);
    Bitmap from(s.w, s.h, s.w * 4, PixelFormat32bppARGB, (BYTE *)src), to(200, 200, 800, PixelFormat32bppPARGB, (BYTE *)out);
    Graphics g(&to);
    ImageAttributes tiled;
    if (s.wrap >= 0) tiled.SetWrapMode((WrapMode)s.wrap);
    g.SetInterpolationMode((InterpolationMode)mode);
    g.SetPixelOffsetMode((PixelOffsetMode)s.offset);
    g.TranslateTransform(100, 100);
    g.RotateTransform(s.angle);
    Status status = g.DrawImage(&from, s.to, s.sx, s.sy, s.sw, s.sh, UnitPixel, s.wrap >= 0 ? &tiled : NULL);
    g.Flush(FlushIntentionSync);
    return status;
}
static void look(const char *name, int mode, const shape &s)
{
    Status status = paint(whole, mode, s);
    int n = 0, left = 200, top = 200, right = -1, bottom = -1;
    unsigned sum[4] = { 0 };
    for (int i = 0; i < 200 * 200; i++) if (whole[i]) {
        int x = i % 200, y = i / 200;
        n++;
        if (x < left) left = x;
        if (x > right) right = x;
        if (y < top) top = y;
        if (y > bottom) bottom = y;
        for (int c = 0; c < 4; c++) sum[c] += whole[i] >> 8 * c & 255;
    }
    printf("%s m%d status %d drawn %d box %d %d %d %d mean", name, mode, status, n, left, top, right, bottom);
    for (int c = 3; c >= 0; c--) printf(" %u", n ? (sum[c] + n / 2) / n : 0);
    printf("\n");
}
int main()
{
    ULONG_PTR token;
    GdiplusStartupInput in;
    GdiplusStartup(&token, &in, NULL);
    for (int i = 0; i < 256 * 256; i++) src[i] = 0xff000000 | (i % 256) << 16 | (i / 256) << 8 | ((i % 256 ^ i / 256) & 1 ? 200 : 40);
    for (int mode : modes) {
        look("flip across", mode, { 60, 40, -1, 0, 0, RectF(30, -20, -60, 40), 0, 0, 60, 40 });
        look("flip and shrink", mode, { 60, 40, -1, 0, 0, RectF(10, 8, -20, -16), 0, 0, 60, 40 });
        look("source backwards", mode, { 60, 40, -1, 0, 0, RectF(-30, -20, 60, 40), 60, 0, -60, 40 });
        look("source upside down", mode, { 60, 40, -1, 0, 0, RectF(-15, -10, 30, 20), 0, 40, 60, -40 });
        look("source part outside", mode, { 60, 40, -1, 0, 0, RectF(-30, -20, 60, 40), -10, -10, 80, 60 });
        look("source part outside tiled", mode, { 60, 40, 3, 0, 0, RectF(-30, -20, 60, 40), -10, -10, 80, 60 });
        look("turned to a dot", mode, { 256, 256, -1, 4, 30, RectF(-2, -2, 4, 4), 0, 0, 256, 256 });
        look("turned small", mode, { 256, 256, -1, 4, 30, RectF(-10, -8, 20, 16), 0, 0, 256, 256 });
        look("turned small tiled", mode, { 256, 256, 3, 4, 30, RectF(-10, -8, 20, 16), 0, 0, 256, 256 });
        look("turned part", mode, { 256, 256, 3, 4, 30, RectF(-10, -8, 20, 16), 101, 53, 100, 90 });
    }
    return 0;
}
