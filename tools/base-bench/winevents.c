// SPDX-License-Identifier: MIT
/* 依据 SetWinEventHook、NotifyWinEvent 和真 Windows Events/when、threads。
 * 仅听自己线程的隐藏窗口。先一次报完，再取消息。每批检查投递优先、逐件编号和总数。
 * 每行是件数、报完用的纳秒、送完用的纳秒。第一轮热身。 */
#include <windows.h>
#include <stdio.h>

static HWND window;
static LONG received;
static int wrong;

static void CALLBACK record(HWINEVENTHOOK hook, DWORD event, HWND hwnd, LONG object, LONG child,
                            DWORD thread, DWORD time)
{
    (void)hook;
    (void)time;
    ++received;
    if (event != EVENT_OBJECT_NAMECHANGE || hwnd != window || object != OBJID_CLIENT ||
        child != received || thread != GetCurrentThreadId()) wrong = 1;
}

static int batch(int count, LONGLONG frequency)
{
    LARGE_INTEGER start, posted, end;
    MSG msg;

    received = 0;
    if (!PostMessageW(window, WM_APP, count, 0)) return 1;
    QueryPerformanceCounter(&start);
    for (int i = 1; i <= count; ++i)
        NotifyWinEvent(EVENT_OBJECT_NAMECHANGE, window, OBJID_CLIENT, i);
    QueryPerformanceCounter(&posted);
    if (!PeekMessageW(&msg, window, WM_APP, WM_APP, PM_REMOVE) ||
        msg.wParam != (WPARAM)count || received) return 2;
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
    QueryPerformanceCounter(&end);
    if (wrong || received != count) {
        fprintf(stderr, "count=%d received=%ld wrong=%d\n", count, received, wrong);
        return 3;
    }
    printf("%d %.0f %.0f\n", count, (posted.QuadPart - start.QuadPart) * 1e9 / frequency,
           (end.QuadPart - posted.QuadPart) * 1e9 / frequency);
    return 0;
}

int main(void)
{
    LARGE_INTEGER frequency;
    HWINEVENTHOOK hook;
    const int sizes[] = {1, 32, 512, 2048, 8192};
    int result = 0;

    window = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 32, 32, NULL, NULL, NULL, NULL);
    if (!window || !QueryPerformanceFrequency(&frequency)) return 4;
    hook = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, NULL, record,
                           GetCurrentProcessId(), GetCurrentThreadId(), WINEVENT_OUTOFCONTEXT);
    if (!hook) return 5;
    for (int round = 0; round < 4 && !result; ++round)
        for (unsigned i = 0; i < sizeof sizes / sizeof *sizes && !result; ++i)
            result = batch(sizes[i], frequency.QuadPart);
    if (!UnhookWinEvent(hook) || !DestroyWindow(window)) return 6;
    return result;
}
