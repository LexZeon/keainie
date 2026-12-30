// SPDX-License-Identifier: MIT
// 据微软 PeekMessageW、GetQueueStatus、MsgWaitForMultipleObjectsEx 和真机 Window/timer_reset。
// 本线程挂一批尚未到点的计时器，量查空、查状态、零超时等、投取一条和重设第一号。单位纳秒。
#include <windows.h>
#include <stdio.h>

static double ns(LARGE_INTEGER from, LARGE_INTEGER to, LONGLONG frequency, unsigned n)
{
    return (to.QuadPart - from.QuadPart) * 1e9 / frequency / n;
}

static int batch(unsigned count, LONGLONG frequency)
{
    UINT_PTR ids[1024];
    DWORD tid = GetCurrentThreadId();
    MSG msg;
    LARGE_INTEGER start, peek, state, wait, post, reset;
    unsigned n = count >= 256 ? 2000 : 10000;
    if (count > sizeof ids / sizeof *ids) return 1;
    for (unsigned i = 0; i < count; ++i) {
        ids[i] = SetTimer(NULL, 0, 60000, NULL);
        if (!ids[i]) return 2;
    }
    QueryPerformanceCounter(&start);
    for (unsigned i = 0; i < n; ++i)
        if (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) return 3;
    QueryPerformanceCounter(&peek);
    for (unsigned i = 0; i < n; ++i)
        if (GetQueueStatus(QS_TIMER)) return 4;
    QueryPerformanceCounter(&state);
    for (unsigned i = 0; i < n; ++i)
        if (MsgWaitForMultipleObjectsEx(0, NULL, 0, QS_TIMER, MWMO_INPUTAVAILABLE) != WAIT_TIMEOUT) return 5;
    QueryPerformanceCounter(&wait);
    for (unsigned i = 0; i < n; ++i)
        if (!PostThreadMessageW(tid, WM_APP, i, 0) || !PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)
            || msg.hwnd || msg.message != WM_APP || msg.wParam != i) return 6;
    QueryPerformanceCounter(&post);
    if (count)
        for (unsigned i = 0; i < n; ++i)
            if (SetTimer(NULL, ids[0], 60000, NULL) != ids[0]) return 7;
    QueryPerformanceCounter(&reset);
    for (unsigned i = 0; i < count; ++i)
        if (!KillTimer(NULL, ids[i])) return 8;
    printf("%u %.1f %.1f %.1f %.1f %.1f\n", count, ns(start, peek, frequency, n),
           ns(peek, state, frequency, n), ns(state, wait, frequency, n), ns(wait, post, frequency, n),
           count ? ns(post, reset, frequency, n) : 0.0);
    return 0;
}

int main(void)
{
    LARGE_INTEGER frequency;
    const unsigned sizes[] = {0, 1, 8, 64, 256, 1024};
    MSG msg;
    PeekMessageW(&msg, NULL, 0, 0, PM_NOREMOVE);
    if (!QueryPerformanceFrequency(&frequency)) return 9;
    for (int round = 0; round < 4; ++round)
        for (unsigned i = 0; i < sizeof sizes / sizeof *sizes; ++i) {
            int result = batch(sizes[i], frequency.QuadPart);
            if (result) return result;
        }
    return 0;
}
