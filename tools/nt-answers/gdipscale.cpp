// SPDX-License-Identifier: MIT
// 据微软 Graphics::DrawImage、InterpolationMode、PixelOffsetMode、ImageAttributes::SetWrapMode 的公开文档。
// GDI+ 缩放、挪半格、转角度时，每个目标点到底从哪几个来源点各取几分。
// weights 每回只亮一列来源点，亮度就是这一列占的份数；noise 是随机颜色；place 是来源只取一截、目标落在半格上；
// turn 是转着画；average 数一个目标点用到几个来源点，看多大的图会先平均。编：ASK_CL=1，或 mingw 链接 gdiplus。
#include <windows.h>
#include <objidl.h>
#include <gdiplus.h>
#include <stdio.h>
#include <string.h>
#pragma comment(lib, "gdiplus.lib")
using namespace Gdiplus;

static DWORD src[700 * 700], dst[700 * 700];
static BYTE part[64][700], alpha[64];
static const int modes[] = { InterpolationModeBilinear, InterpolationModeBicubic, InterpolationModeHighQualityBilinear, InterpolationModeHighQualityBicubic };
static const int offsets[] = { PixelOffsetModeNone, PixelOffsetModeHalf };

struct draw {
    int mode, offset, wrap;
    float sx, sw, dx, dw;
};

static void paint(int w, int h, int d, int e, const draw &how)
{
    memset(dst, 0, d * e * 4);
    Bitmap from(w, h, w * 4, PixelFormat32bppARGB, (BYTE *)src), to(d, e, d * 4, PixelFormat32bppPARGB, (BYTE *)dst);
    Graphics g(&to);
    ImageAttributes tiled;
    tiled.SetWrapMode(WrapModeTileFlipXY);
    g.SetInterpolationMode((InterpolationMode)how.mode);
    g.SetPixelOffsetMode((PixelOffsetMode)how.offset);
    g.DrawImage(&from, RectF(how.dx, 0, how.dw, (float)e), how.sx, 0, how.sw, (float)h, UnitPixel, how.wrap ? &tiled : NULL);
    g.Flush(FlushIntentionSync);
}

static void light(int w, int h, int column)
{
    for (int i = 0; i < w * h; i++) src[i] = i % w == column ? 0xffffffff : 0xff000000;
}

static void weights(const char *name, int w, int d, const draw &how)
{
    const int h = 4;
    for (int s = 0; s < w; s++) {
        light(w, h, s);
        paint(w, h, d, h, how);
        for (int i = 0; i < d; i++) part[i][s] = dst[d * 2 + i] & 255, alpha[i] = dst[d * 2 + i] >> 24;
    }
    for (int i = 0; i < d; i++) {
        int first = 0, last = w - 1;
        if (i > 3 && i < d - 3) continue;
        while (first < w && !part[i][first]) first++;
        while (last >= first && !part[i][last]) last--;
        printf("%s m%d o%d w%d %d+%g>%g+%g x%d alpha %02x from %d", name, how.mode, how.offset, how.wrap, w, how.sx, how.dx, how.dw, i,
            alpha[i], first < w ? first : -1);
        for (int s = first; s <= last && s < first + 24; s++) printf(" %02x", part[i][s]);
        printf("\n");
    }
}

static unsigned seed;
static unsigned next() { return (seed = seed * 1103515245u + 12345u) >> 16; }

static void scatter(int count, bool clear)
{
    seed = 1;
    for (int i = 0; i < count; i++) {
        unsigned r = next() & 255, g = next() & 255, b = next() & 255, a = next() & 255;
        src[i] = (clear ? a : 255) << 24 | r << 16 | g << 8 | b;
    }
}

static void noise(const int *size, bool clear, int mode, int offset)
{
    int w = size[0], h = size[1], d = size[2], e = size[3];
    draw how = { mode, offset, 0, 0, (float)w, 0, (float)d };
    scatter(w * h, clear);
    paint(w, h, d, e, how);
    for (int y = 0; y < e; y++) {
        printf("noise m%d o%d a%d %dx%d>%dx%d y%d", mode, offset, clear, w, h, d, e, y);
        for (int x = 0; x < d; x++) printf(" %08lx", dst[y * d + x]);
        printf("\n");
    }
}

static void turn(int size, int d, float scale, float angle, int mode, int offset)
{
    scatter(size * size, false);
    memset(dst, 0, d * d * 4);
    {
        Bitmap from(size, size, size * 4, PixelFormat32bppARGB, (BYTE *)src), to(d, d, d * 4, PixelFormat32bppPARGB, (BYTE *)dst);
        Graphics g(&to);
        g.SetInterpolationMode((InterpolationMode)mode);
        g.SetPixelOffsetMode((PixelOffsetMode)offset);
        if (angle == 90) {
            Matrix quarter(0, scale, -scale, 0, (float)d, 0);
            g.SetTransform(&quarter);
        } else {
            g.TranslateTransform(d / 2.f, d / 2.f);
            g.RotateTransform(angle);
            g.ScaleTransform(scale, scale);
            g.TranslateTransform(-size / 2.f, -size / 2.f);
        }
        g.DrawImage(&from, Rect(0, 0, size, size), 0, 0, size, size, UnitPixel);
        g.Flush(FlushIntentionSync);
    }
    for (int y = d / 2 - 4; y < d / 2 + 4; y++) {
        printf("turn m%d o%d %d>%d by %g y%d", mode, offset, size, d, angle, y);
        for (int x = d / 2 - 4; x < d / 2 + 4; x++) printf(" %08lx", dst[y * d + x]);
        printf("\n");
    }
}

static void average(int w, int h, int d, int e, int mode)
{
    draw how = { mode, PixelOffsetModeHalf, 0, 0, (float)w, 0, (float)d };
    int used = 0;
    for (int s = 0; s < w && s < w * 5 / d + 8; s++) {
        light(w, h, s);
        paint(w, h, d, e, how);
        if (dst[(e / 2) * d + 1] & 255) used++;
    }
    printf("average m%d %dx%d>%dx%d uses %d\n", mode, w, h, d, e, used);
}

int main()
{
    static const int lengths[][2] = { { 30, 4 }, { 20, 5 }, { 20, 7 }, { 20, 10 }, { 20, 13 }, { 20, 19 }, { 6, 6 }, { 5, 13 }, { 4, 8 }, { 100, 3 }, { 600, 40 } };
    static const int sizes[][4] = { { 16, 12, 5, 4 }, { 40, 30, 6, 4 }, { 5, 4, 8, 7 }, { 12, 10, 9, 7 } };
    static const draw places[] = { { 0, 0, 0, 5, 10, 1.5f, 20 }, { 0, 0, 0, 0, 20, 2.5f, 20 }, { 0, 0, 0, 4.5f, 11, 0, 5 }, { 0, 0, 1, 0, 20, 0, 7 } };
    static const int large[][4] = { { 419, 4, 52, 4 }, { 420, 4, 52, 4 }, { 300, 300, 40, 40 }, { 300, 419, 40, 419 }, { 300, 420, 40, 420 }, { 420, 300, 42, 30 }, { 600, 60, 200, 6 }, { 600, 4, 600, 4 }, { 600, 4, 400, 4 } };
    ULONG_PTR token;
    GdiplusStartupInput in;
    GdiplusStartup(&token, &in, NULL);
    for (int mode : modes) for (int offset : offsets) {
        for (auto &l : lengths) weights("weights", l[0], l[1], { mode, offset, 0, 0, (float)l[0], 0, (float)l[1] });
        for (draw p : places) {
            p.mode = mode;
            p.offset = offset;
            weights("place", 20, 24, p);
        }
        for (auto &s : sizes) noise(s, false, mode, offset), noise(s, true, mode, offset);
        turn(24, 12, .5f, 90, mode, offset);
        turn(24, 24, 1, 90, mode, offset);
        turn(24, 12, .5f, 30, mode, offset);
        turn(24, 24, 1, 30, mode, offset);
        turn(24, 24, 2, 30, mode, offset);
        turn(200, 20, .1f, 30, mode, offset);
    }
    for (int m = 0; m < 2; m++) for (auto &l : large) average(l[0], l[1], l[2], l[3], modes[m]);
    return 0;
}
