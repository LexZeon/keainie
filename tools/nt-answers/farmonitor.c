// SPDX-License-Identifier: MIT
/* 库：-lgdi32 -luser32
 * 视口原点给到很大时，EnumDisplayMonitors(DC, 矩形) 还回不回调、给哪一块，GetClipBox 答什么。画图那边原点只留低 28 位（farpos.c 的 clip_*），
 * 枚举显示器是不是也这样。窗口在主屏里，矩形反向挪同样多。 */
#include <windows.h>
#include <stdio.h>
static int calls; static RECT first, box; static int kind;
static BOOL CALLBACK piece(HMONITOR m, HDC dc, RECT *r, LPARAM p)
{
    (void)m; (void)p;
    if (!calls++) { first = *r; SetRect(&box, 0, 0, 0, 0); kind = GetClipBox(dc, &box); }
    return TRUE;
}
#define XY(r) (r).left, (r).top, (r).right, (r).bottom
int main(void)
{
    static const int far_[] = {0, 100, -100, 32768, 0x3ffffff, 0x7ffff80, 0x7ffffff, 0x8000000, 0x8000080, -0x8000000, 0xfffff80, 0x10000000, 0x40000000, 0x7fffff80, 0x7fffffff, (int)0x80000000};
    HWND w = CreateWindowExA(WS_EX_TOOLWINDOW, "Static", "", WS_POPUP | WS_VISIBLE, 200, 150, 80, 80, NULL, NULL, NULL, NULL);
    for (unsigned i = 0; i < sizeof far_ / sizeof *far_; i++) {
        int s = far_[i], ok, k; RECT limit = {9, 7, 75, 73}, whole; HDC d = GetDC(w);
        IntersectClipRect(d, 6, 7, 75, 76);
        SetViewportOrgEx(d, s, s, NULL);
        SetRect(&whole, 9, 9, 9, 9); k = GetClipBox(d, &whole);
        printf("Farmonitor/clip_%d\t%d %ld,%ld,%ld,%ld\n", s, k, XY(whole));
        calls = 0; SetRect(&first, 0, 0, 0, 0); SetRect(&box, 0, 0, 0, 0); kind = 0;
        limit.left = (int)((unsigned)limit.left - s); limit.right = (int)((unsigned)limit.right - s);
        limit.top = (int)((unsigned)limit.top - s); limit.bottom = (int)((unsigned)limit.bottom - s);
        ok = EnumDisplayMonitors(d, &limit, piece, 0);
        printf("Farmonitor/moved_%d\t%d calls %d rect %ld,%ld,%ld,%ld box %d %ld,%ld,%ld,%ld\n", s, ok, calls, XY(first), kind, XY(box));
        calls = 0; SetRect(&first, 0, 0, 0, 0); SetRect(&box, 0, 0, 0, 0); kind = 0;
        ok = EnumDisplayMonitors(d, NULL, piece, 0);
        printf("Farmonitor/all_%d\t%d calls %d rect %ld,%ld,%ld,%ld box %d %ld,%ld,%ld,%ld\n", s, ok, calls, XY(first), kind, XY(box));
        ReleaseDC(w, d);
    }
    /* 缩放、世界变换、从右往左的：裁剪、给的矩形、回调收到的各是哪种坐标 */
    static const char *way[] = {"twice", "window", "world", "turn", "rtl"};
    for (int i = 0; i < 5; i++) {
        int ok, k; RECT limit = {10, 12, 40, 50}, whole = {9, 9, 9, 9}; HDC d = GetDC(w); XFORM x = {2, 0, 0, 2, 10, 4}, y = {0, 1, -1, 0, 80, 0};
        if (i == 0) { SetMapMode(d, MM_ANISOTROPIC); SetWindowExtEx(d, 1, 1, NULL); SetViewportExtEx(d, 2, 2, NULL); }
        if (i == 1) SetWindowOrgEx(d, 5, 3, NULL);
        if (i > 1) SetGraphicsMode(d, GM_ADVANCED);
        if (i == 2) SetWorldTransform(d, &x);
        if (i == 3) SetWorldTransform(d, &y);
        if (i == 4) SetLayout(d, LAYOUT_RTL);
        IntersectClipRect(d, 3, 4, 35, 36); k = GetClipBox(d, &whole);
        printf("Farmonitor/clip_%s\t%d %ld,%ld,%ld,%ld\n", way[i], k, XY(whole));
        for (int all = 0; all < 2; all++) {
            calls = 0; SetRect(&first, 0, 0, 0, 0); SetRect(&box, 0, 0, 0, 0); kind = 0;
            ok = EnumDisplayMonitors(d, all ? NULL : &limit, piece, 0);
            printf("Farmonitor/%s_%s\t%d calls %d rect %ld,%ld,%ld,%ld box %d %ld,%ld,%ld,%ld\n", all ? "all" : "some", way[i], ok, calls, XY(first), kind, XY(box));
        }
        ReleaseDC(w, d);
    }
    DestroyWindow(w);
    return 0;
}
