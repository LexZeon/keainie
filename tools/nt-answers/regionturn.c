/* SPDX-License-Identifier: MIT
 * 微软 ExtCreateRegion、XFORM。extregion.c 只有几种变换，这里拿随机的（固定种子）补：不是整数的挪动和缩放、
 * 转、斜、极扁，来源有一块、几块、带孔的。印包住的矩形、几块、每块坐标的散列，少的整个印出来。链接 -lgdi32。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static unsigned seed = 12345;
static int roll(int n) { seed = seed * 1103515245u + 12345u; return (int)(seed >> 16 & 0x7fff) % n; }

static void ask(int number, const char *kind, const XFORM *map, const RECT *rects, DWORD n)
{
    static union { RGNDATA d; BYTE bytes[sizeof(RGNDATAHEADER) + 4096 * sizeof(RECT)]; } out;
    union { RGNDATA d; BYTE bytes[sizeof(RGNDATAHEADER) + 8 * sizeof(RECT)]; } in = {0};
    DWORD len = n * sizeof(RECT);
    RECT all = rects[0];
    for (DWORD i = 1; i < n; ++i) UnionRect(&all, &all, rects + i);
    in.d.rdh = (RGNDATAHEADER){sizeof(RGNDATAHEADER), RDH_RECTANGLES, n, len, all};
    memcpy(in.bytes + sizeof(RGNDATAHEADER), rects, len);
    HRGN h = ExtCreateRegion(map, sizeof(RGNDATAHEADER) + len, &in.d);
    printf("RegionTurn/%s_%d\t", kind, number);
    if (!h) { puts("none"); return; }
    if (!GetRegionData(h, sizeof(out), &out.d)) { puts("large"); DeleteObject(h); return; }
    const RECT *r = (const RECT *)(out.bytes + sizeof(RGNDATAHEADER));
    unsigned hash = 2166136261u;
    for (DWORD i = 0; i < out.d.rdh.nCount * 4; ++i) hash = (hash ^ (unsigned)((const LONG *)r)[i]) * 16777619u;
    printf("%ld,%ld,%ld,%ld n=%lu %08x", out.d.rdh.rcBound.left, out.d.rdh.rcBound.top, out.d.rdh.rcBound.right,
           out.d.rdh.rcBound.bottom, out.d.rdh.nCount, hash);
    if (out.d.rdh.nCount <= 9)
        for (DWORD i = 0; i < out.d.rdh.nCount; ++i) printf(" %ld,%ld,%ld,%ld", r[i].left, r[i].top, r[i].right, r[i].bottom);
    putchar('\n');
    DeleteObject(h);
}

int main(void)
{
    static const RECT one[] = {{2, 3, 9, 8}}, ring[] = {{0, 0, 12, 3}, {0, 3, 4, 7}, {9, 3, 12, 7}, {0, 7, 12, 11}};
    static const RECT steps[] = {{0, 0, 3, 2}, {3, 2, 6, 4}, {6, 4, 9, 6}, {1, 6, 5, 9}, {7, 6, 11, 9}};
    static const RECT thin[] = {{0, 0, 1, 20}, {5, 20, 25, 21}};
    static const struct { const RECT *r; DWORD n; } shapes[] = {{one, 1}, {ring, 4}, {steps, 5}, {thin, 2}};
    int number = 0;
    for (int i = 0; i < 24; ++i, ++number) {
        XFORM m = {1, 0, 0, 1, (roll(65) - 32) / 16.f, (roll(65) - 32) / 16.f};
        ask(number, "move", &m, shapes[i % 4].r, shapes[i % 4].n);
    }
    for (int i = 0; i < 24; ++i, ++number) {
        XFORM m = {(roll(400) - 200) / 100.f, 0, 0, (roll(400) - 200) / 100.f, roll(100) / 7.f, roll(100) / 7.f};
        ask(number, "scale", &m, shapes[i % 4].r, shapes[i % 4].n);
    }
    for (int i = 0; i < 24; ++i, ++number) {
        XFORM m = {0, (roll(400) - 200) / 100.f, (roll(400) - 200) / 100.f, 0, roll(100) / 7.f, roll(100) / 7.f};
        ask(number, "swap", &m, shapes[i % 4].r, shapes[i % 4].n);
    }
    for (int i = 0; i < 48; ++i, ++number) {
        XFORM m = {(roll(400) - 200) / 100.f, (roll(400) - 200) / 100.f, (roll(400) - 200) / 100.f,
                   (roll(400) - 200) / 100.f, roll(100) / 7.f, roll(100) / 7.f};
        ask(number, "turn", &m, shapes[i % 4].r, shapes[i % 4].n);
    }
    /* 尺寸大些的，像真的窗口形状 */
    static const RECT frame[] = {{0, 0, 300, 20}, {0, 20, 20, 180}, {280, 20, 300, 180}, {0, 180, 300, 200}};
    for (int i = 0; i < 12; ++i, ++number) {
        XFORM m = {(roll(400) - 200) / 100.f, (roll(400) - 200) / 100.f, (roll(400) - 200) / 100.f,
                   (roll(400) - 200) / 100.f, roll(1000) / 7.f, roll(1000) / 7.f};
        ask(number, "large", &m, frame, 4);
    }
    return 0;
}
