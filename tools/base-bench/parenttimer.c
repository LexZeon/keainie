/* SPDX-License-Identifier: MIT
 * 据微软 PeekMessageW、IsChild、SetTimer 和 Window/timer_noremove。
 * 无关窗口积着到点计时器，指定父窗只看计时器、只看键盘、只看给子窗的投递。
 * 每行是计时器数和三次查询各自的纳秒数。链接 -luser32。 */
#include <windows.h>
#include <stdio.h>

static double ns(LARGE_INTEGER start, LARGE_INTEGER end, LONGLONG hz, unsigned n)
{
    return (end.QuadPart - start.QuadPart) * 1e9 / hz / n;
}

static int batch(HWND parent, HWND child, HWND other, unsigned count, LONGLONG hz)
{
    MSG msg;
    LARGE_INTEGER a, b, c, d;
    unsigned n = count >= 1024 ? 80 : count >= 64 ? 1000 : 10000;
    for (unsigned id = 1; id <= count; ++id)
        if (!SetTimer(other, id, 10, NULL)) return 2;
    if (count) {
        Sleep(40);
        if (!(HIWORD(GetQueueStatus(QS_TIMER)) & QS_TIMER)) return 3;
    }
    QueryPerformanceCounter(&a);
    for (unsigned i = 0; i < n; ++i)
        if (PeekMessageW(&msg, parent, WM_TIMER, WM_TIMER, PM_NOREMOVE)) return 4;
    QueryPerformanceCounter(&b);
    for (unsigned i = 0; i < n; ++i)
        if (PeekMessageW(&msg, parent, WM_KEYFIRST, WM_KEYLAST, PM_NOREMOVE)) return 5;
    QueryPerformanceCounter(&c);
    if (!PostMessageW(child, WM_APP, count, 0)) return 6;
    QueryPerformanceCounter(&d);
    for (unsigned i = 0; i < n; ++i)
        if (!PeekMessageW(&msg, parent, WM_APP, WM_APP, PM_NOREMOVE)
            || msg.hwnd != child || msg.message != WM_APP || msg.wParam != count) return 7;
    LARGE_INTEGER end;
    QueryPerformanceCounter(&end);
    if (!PeekMessageW(&msg, parent, WM_APP, WM_APP, PM_REMOVE) || msg.hwnd != child) return 8;
    for (unsigned id = 1; id <= count; ++id)
        if (!KillTimer(other, id)) return 9;
    if (HIWORD(GetQueueStatus(QS_TIMER)) & QS_TIMER) return 10;
    printf("%u %.2f %.2f %.2f\n", count, ns(a, b, hz, n), ns(b, c, hz, n), ns(d, end, hz, n));
    return 0;
}

int main(void)
{
    const unsigned counts[] = {0, 1, 64, 1024};
    LARGE_INTEGER frequency;
    HWND parent = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 10, 10, NULL, NULL, NULL, NULL);
    HWND child = CreateWindowW(L"STATIC", L"", WS_CHILD, 0, 0, 10, 10, parent, NULL, NULL, NULL);
    HWND other = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 10, 10, NULL, NULL, NULL, NULL);
    if (!parent || !child || !other || !QueryPerformanceFrequency(&frequency)) return 1;
    for (int round = 0; round < 7; ++round)
        for (unsigned i = 0; i < sizeof counts / sizeof *counts; ++i) {
            int err = batch(parent, child, other, counts[i], frequency.QuadPart);
            if (err) return err;
        }
    DestroyWindow(other);
    DestroyWindow(parent);
    return 0;
}
