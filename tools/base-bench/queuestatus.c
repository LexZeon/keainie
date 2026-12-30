// SPDX-License-Identifier: MIT
// 微软 GetQueueStatus、MsgWaitForMultipleObjectsEx 和 Window/input_order。
// 只往自己线程投递，先查掉新标记，再量查状态和零超时等待。最后逐条核对次序。
// 每行是积压条数、查所有种类、只查输入、等已有投递、投递加取走的每次纳秒。
#include <windows.h>
#include <stdio.h>

static double ns(LARGE_INTEGER from, LARGE_INTEGER to, LONGLONG frequency, unsigned n)
{
    return (to.QuadPart - from.QuadPart) * 1e9 / frequency / n;
}

static int batch(unsigned count, LONGLONG frequency)
{
    DWORD tid = GetCurrentThreadId();
    MSG m;
    LARGE_INTEGER start, all, input, end, posted, taken;
    const unsigned n = count >= 1024 ? 1000 : 10000;
    for (unsigned i = 0; i < count; ++i)
        if (!PostThreadMessageW(tid, WM_APP, i, 0)) return 1;
    DWORD state = count ? QS_POSTMESSAGE : 0;
    if (HIWORD(GetQueueStatus(QS_ALLINPUT)) != state) return 2;
    QueryPerformanceCounter(&start);
    for (unsigned i = 0; i < n; ++i)
        if (GetQueueStatus(QS_ALLINPUT) != state << 16) return 3;
    QueryPerformanceCounter(&all);
    for (unsigned i = 0; i < n; ++i)
        if (GetQueueStatus(QS_INPUT)) return 4;
    QueryPerformanceCounter(&input);
    for (unsigned i = 0; i < n; ++i)
        if (MsgWaitForMultipleObjectsEx(0, NULL, 0, QS_POSTMESSAGE, MWMO_INPUTAVAILABLE)
            != (count ? WAIT_OBJECT_0 : WAIT_TIMEOUT)) return 5;
    QueryPerformanceCounter(&end);
    for (unsigned i = 0; i < count; ++i)
        if (!PeekMessageW(&m, NULL, WM_APP, WM_APP, PM_REMOVE) || m.hwnd || m.message != WM_APP
            || m.wParam != i) return 6;
    if (GetQueueStatus(QS_ALLINPUT)) return 7;
    QueryPerformanceCounter(&posted);
    for (unsigned i = 0; i < n; ++i)
        if (!PostThreadMessageW(tid, WM_APP, i, 0) || !PeekMessageW(&m, NULL, WM_APP, WM_APP, PM_REMOVE)
            || m.hwnd || m.message != WM_APP || m.wParam != i) return 8;
    QueryPerformanceCounter(&taken);
    printf("%u %.1f %.1f %.1f %.1f\n", count, ns(start, all, frequency, n), ns(all, input, frequency, n),
           ns(input, end, frequency, n), ns(posted, taken, frequency, n));
    return 0;
}

int main(void)
{
    LARGE_INTEGER frequency;
    const unsigned sizes[] = {0, 1, 64, 1024, 4096};
    MSG m;
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    if (!QueryPerformanceFrequency(&frequency)) return 9;
    for (int round = 0; round < 4; ++round)
        for (unsigned i = 0; i < sizeof sizes / sizeof *sizes; ++i) {
            int result = batch(sizes[i], frequency.QuadPart);
            if (result) return result;
        }
    return 0;
}
