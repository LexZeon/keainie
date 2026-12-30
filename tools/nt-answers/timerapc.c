// SPDX-License-Identifier: MIT
// 文档「SetWaitableTimer」「TimerAPCProc」「CancelWaitableTimer」：到点后先不进可警醒等待，重设或取消，再进。
#include <windows.h>
#include <stdio.h>

static DWORD me, count, same;
static ULONGLONG stamp;
static void CALLBACK tick(void *arg, DWORD lo, DWORD hi) {
    same = arg == &count && GetCurrentThreadId() == me;
    stamp = ((ULONGLONG)hi << 32) | lo;
    ++count;
}
static ULONGLONG clock_now(void) {
    FILETIME now;
    GetSystemTimeAsFileTime(&now);
    return ((ULONGLONG)now.dwHighDateTime << 32) | now.dwLowDateTime;
}
int main(void) {
    HANDLE t = CreateWaitableTimerW(NULL, FALSE, NULL);
    me = GetCurrentThreadId();
    for (int i = 0; i < 6; ++i) {
        LARGE_INTEGER due;
        due.QuadPart = -100000;
        count = same = 0;
        stamp = 0;
        ULONGLONG begin = clock_now();
        // 第 5 题给过去的绝对时间。第 3 题看错过两拍后给的是不是第一拍。
        if (i == 5) due.QuadPart = (LONGLONG)begin - 10000000;
        BOOL set = SetWaitableTimer(t, &due, i == 3 ? 50 : 0, tick, &count, FALSE);
        DWORD ready = i == 4 ? 999 : WaitForSingleObject(t, 1000);
        ULONGLONG first = clock_now();
        if (i == 1) CancelWaitableTimer(t);
        if (i == 2) {
            due.QuadPart = -100000000;
            SetWaitableTimer(t, &due, 0, NULL, NULL, FALSE);
        }
        if (i == 3) Sleep(120);
        DWORD wait = SleepEx(200, TRUE);
        CancelWaitableTimer(t);
        printf("TimerApc/%d\t%d %lu %lu %lu %lu %d %d %d\n", i, !!set, ready, wait, count, same,
               stamp >= begin && stamp <= clock_now(), stamp && stamp <= first + 200000,
               i == 5 && stamp == (ULONGLONG)due.QuadPart);
    }
    CloseHandle(t);
    puts("END");
    return 0;
}
