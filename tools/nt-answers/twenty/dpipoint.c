/* SPDX-License-Identifier: LGPL-2.1-or-later */
/* user32 只有编号的 2557：WinUI 3 拿一个点、两种缩放感知来叫。只看它收什么、答什么。
 * 出处：微软文档 DPI_AWARENESS_CONTEXT、LogicalToPhysicalPointForPerMonitorDPI。 */
#include <stdio.h>
#include <windows.h>

typedef BOOL (WINAPI *change)(POINT *, LONG_PTR, LONG_PTR);

int main(void)
{
    static const LONG_PTR ways[] = { -1, -2, -3, -4, -5, -6, 0, 0x10, 0x11, 0x12, 0x22, 0x6010, 0x40006010, 0x13, 0x7f, 0x80006010 };
    static const POINT points[] = { {1320, 58}, {-5, -7}, {100000, 100000}, {-32768, 32767} };
    change f = (change)(void *)GetProcAddress(GetModuleHandleA("user32.dll"), MAKEINTRESOURCEA(2557));
    unsigned i, k, n;

    printf("there %d, this thread %Ix\n", f != NULL, (LONG_PTR)GetThreadDpiAwarenessContext());
    if (!f) return 1;
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    printf("this thread now %Ix\n", (LONG_PTR)GetThreadDpiAwarenessContext());
    for (i = 0; i < ARRAYSIZE(ways); i++)
        for (k = 0; k < ARRAYSIZE(ways); k++)
        {
            POINT p = {1320, 58};
            BOOL r;
            SetLastError(77);
            r = f(&p, ways[i], ways[k]);
            printf("%Ix to %Ix: %d %lu, %ld,%ld\n", ways[i], ways[k], r, GetLastError(), p.x, p.y);
        }
    for (n = 0; n < ARRAYSIZE(points); n++)
    {
        POINT p = points[n];
        BOOL r = f(&p, -4, 0x22);
        printf("%ld,%ld: %d, %ld,%ld", points[n].x, points[n].y, r, p.x, p.y);
        p = points[n];
        r = f(&p, -1, -4);
        printf(", from unaware %d, %ld,%ld\n", r, p.x, p.y);
    }
    SetLastError(77);
    printf("no point %d", f(NULL, -4, 0x22));
    printf(" %lu\n", GetLastError());
    return 0;
}
