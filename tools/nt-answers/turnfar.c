// SPDX-License-Identifier: MIT
/* 库：-lgdi32
 * 转过、斜过的 IntersectClipRect、ExcludeClipRect 给到很大的数：从多大起答失败，失败以后裁剪动没动，GetClipBox 答哪一种。
 * 没转过的在 farpos.c 的 clip_*。 */
#include <windows.h>
#include <stdio.h>
static HDC d;
static const struct { const char *name; XFORM x; } ways[] = {
    {"turn45", {0.70710678f, 0.70710678f, -0.70710678f, 0.70710678f, 30, 30}},
    {"turn30", {0.8660254f, 0.5f, -0.5f, 0.8660254f, 30, 30}},
    {"leanx", {1, 0, 0.5f, 1, 0, 0}},
    {"leany", {1, 0.5f, 0, 1, 0, 0}},
    {"small", {0.25f, 0.25f, -0.25f, 0.25f, 0, 0}},
};
static int cut(int out, int l, int t, int r, int b)
{
    SelectClipRgn(d, NULL);
    return out ? ExcludeClipRect(d, l, t, r, b) : IntersectClipRect(d, l, t, r, b);
}
/* 界限前后各问一个：高（转过以后有几行）从 12582912 起不肯，宽多少都行 */
static int tall(int n) { return cut(0, -50, -n, 50, n); }
static int wide(int n) { return cut(0, -n, -50, n, 50); }
static void box(const char *way, const char *what, int r)
{
    RECT b = {9, 9, 9, 9};
    int k = GetClipBox(d, &b);
    printf("Turnfar/%s_%s\t%d box %d %ld,%ld,%ld,%ld\n", way, what, r, k, b.left, b.top, b.right, b.bottom);
}
int main(void)
{
    for (unsigned i = 0; i < sizeof ways / sizeof *ways; i++) {
        HBITMAP b = CreateBitmap(64, 64, 1, 32, NULL);
        const char *w = ways[i].name;
        HRGN whole = CreateRectRgn(-5, -5, 100, 100);
        d = CreateCompatibleDC(NULL);
        SelectObject(d, b);
        SetGraphicsMode(d, GM_ADVANCED);
        SetWorldTransform(d, &ways[i].x);
        box(w, "fresh", 0);
        box(w, "far", cut(0, -0x7fffffff, -0x7fffffff, 0x7fffffff, 0x7fffffff));
        box(w, "farout", cut(1, -0x7fffffff, -0x7fffffff, 0x7fffffff, 0x7fffffff));
        box(w, "none", SelectClipRgn(d, NULL));
        box(w, "whole", SelectClipRgn(d, whole));
        box(w, "again", SelectClipRgn(d, NULL));
        box(w, "near", cut(0, -1000, -1000, 999, 999));
        box(w, "nearout", cut(1, -1000, -1000, 999, 999));
        if (i == 0) printf("Turnfar/%s_edge\t%d %d %d %d\n", w, cut(0, -4440000, -4440000, 4440000, 4440000), cut(0, -4460000, -4460000, 4460000, 4460000), cut(1, -4440000, -4440000, 4440000, 4440000), cut(1, -4460000, -4460000, 4460000, 4460000));
        if (i == 2) printf("Turnfar/%s_edge\ttall %d %d %d wide %d\n", w, tall(6200000), tall(6291440), tall(6400000), wide(30000000));
        if (i == 3) printf("Turnfar/%s_edge\ttall %d %d wide %d %d\n", w, tall(6200000), tall(6400000), wide(12000000), wide(13000000));
        DeleteDC(d); DeleteObject(b); DeleteObject(whole);
    }
    return 0;
}
