/* SPDX-License-Identifier: MIT
 * Window/be_alpha_stretch、be_alpha_pixel、be_alpha_const、clip_exclude。
 * 两张行序相反的 32 位 DIB。先按中点和逐通道除法核整张图，再预热、计时、报校验值。
 * x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror -static blendscale.c -o blendscale.exe -lgdi32 -lmsimg32
 */
#include <windows.h>
#include <stdio.h>

enum { W = 1024, H = 256 };
struct trial {
    const char *name;
    int sw, sh, x, y, w, h, count;
    BYTE constant, format;
};

static HDC image(DWORD **bits, int height)
{
    BITMAPINFO info = { .bmiHeader = {sizeof(BITMAPINFOHEADER), W, height, 1, 32, BI_RGB} };
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)bits, NULL, 0);
    return dc && bitmap && SelectObject(dc, bitmap) ? dc : NULL;
}

static DWORD initial(unsigned i)
{
    return 0x80402010u + i * 0x9e3779b9u;
}

/* 逐点透明度要分两次取整。乘完常量，透明度为零的点不画。 */
static DWORD mix(DWORD s, DWORD d, unsigned c, BYTE format)
{
    unsigned a = ((s >> 24) * c + 127) / 255;
    DWORD p = 0;
    if (format && !a) return d;
    for (int shift = 0; shift < 32; shift += 8) {
        unsigned u = (s >> shift) & 255, v = (d >> shift) & 255;
        unsigned channel = format ? (u * c + 127) / 255 + (v * (255 - a) + 127) / 255
                                  : (u * c + v * (255 - c) + 127) / 255;
        p += channel << shift;
    }
    return p;
}

static int check(const struct trial *t, const DWORD *s, const DWORD *d, int hole)
{
    for (int y = 0; y < H; ++y) {
        for (int x = 0; x < W; ++x) {
            int i = (H - 1 - y) * W + x;
            int dx = x - t->x, dy = y - t->y;
            DWORD want = initial(i);
            if (dx >= 0 && dx < t->w && dy >= 0 && dy < t->h
                && !(hole && x >= 7 && x < 351 && y >= 9 && y < 117)) {
                int u = (2 * dx + 1) * t->sw / (2 * t->w);
                int v = (2 * dy + 1) * t->sh / (2 * t->h);
                want = mix(s[v * W + u], want, t->constant, t->format);
            }
            if (d[i] != want) {
                fprintf(stderr, "%s hole=%d (%d,%d) %08lx != %08lx\n", t->name, hole, x, y, d[i], want);
                return 0;
            }
        }
    }
    return 1;
}

int main(void)
{
    static const struct trial trials[] = {
        {"icon", 16, 16, 0, 0, 24, 24, 2000, 255, AC_SRC_ALPHA},
        {"same", W, H, 0, 0, W, H, 16, 192, AC_SRC_ALPHA},
        {"double", 512, 128, 0, 0, W, H, 16, 192, AC_SRC_ALPHA},
        {"odd", 513, 125, 0, 0, W, H, 16, 255, AC_SRC_ALPHA},
        {"tall", W, 65, 0, 0, W, H, 16, 127, 0},
        {"down", W, H, 0, 0, 313, 79, 40, 193, AC_SRC_ALPHA},
        {"clip", 673, 211, -19, -7, 1089, 311, 16, 165, 0},
        {"crop", W, H, -31, -53, W, H, 16, 255, AC_SRC_ALPHA},
        {"one", W, H, 5, 3, W - 1, H - 1, 16, 255, 0}
    };
    DWORD *s, *d;
    HDC src = image(&s, -H), dst = image(&d, H);
    LARGE_INTEGER freq, start, end;
    if (!src || !dst || !QueryPerformanceFrequency(&freq) || !GdiFlush()) return 1;
    for (unsigned i = 0; i < W * H; ++i) {
        unsigned a = (i * 71) & 255;
        s[i] = (a << 24) | ((a / 2) << 16) | ((a & (i >> 9)) << 8) | (a & (i >> 7));
    }
    for (int pass = -2; pass < 6; ++pass) {
        if (pass == -2 && ExcludeClipRect(dst, 7, 9, 351, 117) != COMPLEXREGION) return 2;
        if (pass == -1 && SelectClipRgn(dst, NULL) == ERROR) return 2;
        for (unsigned k = 0; k < sizeof(trials) / sizeof(trials[0]); ++k) {
            const struct trial *t = &trials[k];
            BLENDFUNCTION blend = {AC_SRC_OVER, 0, t->constant, t->format};
            for (unsigned i = 0; i < W * H; ++i) d[i] = initial(i);
            int count = pass < 0 ? 1 : t->count;
            if (!QueryPerformanceCounter(&start)) return 3;
            for (int n = 0; n < count; ++n)
                if (!AlphaBlend(dst, t->x, t->y, t->w, t->h, src, 0, 0, t->sw, t->sh, blend)) return 4;
            if (!GdiFlush() || !QueryPerformanceCounter(&end)) return 5;
            if (pass < 0 && !check(t, s, d, pass == -2)) return 6;
            if (pass > 0) {
                DWORD hash = 0;
                for (int i = 0; i < W * H; ++i) hash = (hash ^ d[i]) * 16777619u;
                printf("%s %.1f %08lx\n", t->name,
                       (end.QuadPart - start.QuadPart) * 1e9 / freq.QuadPart / count, hash);
            }
        }
    }
    return fflush(stdout) != 0;
}
