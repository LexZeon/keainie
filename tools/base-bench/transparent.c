/* SPDX-License-Identifier: MIT
 * Window/be_transparent、be_transparent_down：透明色只比 RGB，留下的目标保留最高字节，画上的清零。
 * 两张方向相反的 32 位 DIB，预热后每批计到 GdiFlush，计时外按中点公式逐点验整张图。
 * Window/ro_mono：另用一张黑白相间的单色位图，黑色透明，白色换成目标背景色。
 * x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Werror -static transparent.c -o transparent.exe -lgdi32 -lmsimg32
 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { W = 1024, H = 256, KEY = 0x123456 };
struct trial {
    const char *name;
    int w, h, sw, sh, count, mono;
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
    return 0x80603010u + i * 0x9e3779b9u;
}

static int check(const struct trial *t, const DWORD *s, const DWORD *d, DWORD *hash)
{
    *hash = 0;
    for (int y = 0; y < H; ++y) {
        for (int x = 0; x < W; ++x) {
            int i = (H - 1 - y) * W + x;
            DWORD want = initial(i);
            if (x < t->w && y < t->h) {
                int u = (2 * x + 1) * t->sw / (2 * t->w);
                int v = (2 * y + 1) * t->sh / (2 * t->h);
                if (t->mono) {
                    if (u & 1) want = 0x00ff00;
                } else {
                    DWORD rgb = s[v * W + u] & 0xffffff;
                    if (rgb != KEY) want = rgb;
                }
            }
            if (d[i] != want) {
                fprintf(stderr, "%s (%d,%d) %08lx != %08lx\n", t->name, x, y, d[i], want);
                return 0;
            }
            *hash = (*hash ^ d[i]) * 16777619u;
        }
    }
    return 1;
}

int main(void)
{
    static const struct trial trials[] = {
        {"icon", 16, 16, 16, 16, 4000, 0}, {"tile", 128, 128, 128, 128, 400, 0},
        {"copy", W, H, W, H, 30, 0}, {"up", W, H, 513, 125, 30, 0}, {"down", 313, 79, W, H, 30, 0},
        {"mono", 128, 128, 128, 128, 400, 1}
    };
    DWORD *s, *d, hash;
    HDC src = image(&s, -H), dst = image(&d, H);
    HDC mono = CreateCompatibleDC(NULL);
    BYTE bits[128 * 128 / 8];
    LARGE_INTEGER freq, start, end;
    memset(bits, 0x55, sizeof(bits));
    HBITMAP stripes = CreateBitmap(128, 128, 1, 1, bits);
    if (!mono || !stripes || !SelectObject(mono, stripes) || SetBkColor(dst, RGB(0, 255, 0)) == CLR_INVALID)
        return 1;
    if (!src || !dst || !QueryPerformanceFrequency(&freq) || !GdiFlush()) return 1;
    for (unsigned i = 0; i < W * H; ++i) {
        DWORD p = i * 0x5e734375u;
        s[i] = p & 0x400000 ? p : ((p & 0xff000000) | KEY);
    }
    for (int pass = 0; pass < 6; ++pass) {
        for (unsigned k = 0; k < sizeof(trials) / sizeof(trials[0]); ++k) {
            const struct trial *t = &trials[k];
            HDC from = t->mono ? mono : src;
            COLORREF key = t->mono ? RGB(0, 255, 0) : RGB(0x12, 0x34, 0x56);
            for (unsigned i = 0; i < W * H; ++i) d[i] = initial(i);
            if (!QueryPerformanceCounter(&start)) return 2;
            for (int n = 0; n < t->count; ++n)
                if (!TransparentBlt(dst, 0, 0, t->w, t->h, from, 0, 0, t->sw, t->sh, key))
                    return 3;
            if (!GdiFlush() || !QueryPerformanceCounter(&end)) return 4;
            if (!check(t, s, d, &hash)) return 5;
            if (pass) printf("%s %.1f %08lx\n", t->name,
                             (end.QuadPart - start.QuadPart) * 1e9 / freq.QuadPart / t->count, hash);
        }
    }
    return fflush(stdout) != 0;
}
