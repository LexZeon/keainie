/* SPDX-License-Identifier: MIT
 * 真机 events.c 的 notify_* 只问收没收到。再问低字代报时回调给的句柄，
 * 消息出队前销毁窗口，以及按桌面进程号订阅。微软 NotifyWinEvent、
 * WinEventProc、SetWinEventHook、GetWindowThreadProcessId。链接 user32。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>

static HWINEVENTHOOK own, desk, all;
static int counts[3];
static HWND original, received;
static DWORD sender;
static LONG tag;

static void CALLBACK record(HWINEVENTHOOK hook, DWORD event, HWND hwnd, LONG object,
                            LONG child, DWORD thread, DWORD time)
{
    (void)time;
    if (event != EVENT_OBJECT_VALUECHANGE || object != OBJID_CLIENT || child != tag) return;
    counts[hook == own ? 0 : hook == desk ? 1 : 2]++;
    received = hwnd;
    sender = thread;
}

static void pump(void)
{
    MSG msg;
    for (int i = 0; i < 5; ++i) {
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
        Sleep(10);
    }
}

static HWND low(HWND hwnd)
{
    return (HWND)(ULONG_PTR)LOWORD((ULONG_PTR)hwnd);
}

static void ask(const char *name, HWND arg, DWORD tid, BOOL destroy)
{
    counts[0] = counts[1] = counts[2] = 0;
    received = NULL;
    sender = 0;
    ++tag;
    SetLastError(777);
    NotifyWinEvent(EVENT_OBJECT_VALUECHANGE, arg, OBJID_CLIENT, tag);
    DWORD error = GetLastError();
    if (destroy && !DestroyWindow(original)) ExitProcess(4);
    pump();
    printf("Owner/%s\t error=%lu own=%d desk=%d all=%d thread=%s hwnd=%s\n",
           name, error, counts[0], counts[1], counts[2],
           !sender ? "-" : sender == tid ? "owner" : "other",
           !received ? "-" : received == original ? "full" : received == low(original) ? "low" : "other");
}

static HWINEVENTHOOK listen_for_owner(DWORD process)
{
    return SetWinEventHook(EVENT_OBJECT_VALUECHANGE, EVENT_OBJECT_VALUECHANGE, NULL,
                           record, process, 0, WINEVENT_OUTOFCONTEXT);
}

int main(void)
{
    HWND desktop = GetDesktopWindow();
    DWORD pid = 0, tid = GetWindowThreadProcessId(desktop, &pid);
    DWORD here = GetCurrentThreadId();
    original = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 40, 40, NULL, NULL, NULL, NULL);
    if (!original || !pid || !tid) return 1;
    tag = 0x62a000;
    own = listen_for_owner(GetCurrentProcessId());
    desk = listen_for_owner(pid);
    all = listen_for_owner(0);
    if (!own || !desk || !all) return 2;
    ask("full", original, here, FALSE);
    ask("low", low(original), here, FALSE);
    ask("high", (HWND)((ULONG_PTR)original ^ 0x40000000u), here, FALSE);
    ask("close", low(original), here, TRUE);
    ask("gone", low(original), here, FALSE);
    original = desktop;
    ask("desktop", desktop, tid, FALSE);
    ask("desktop_low", low(desktop), tid, FALSE);
    if (!UnhookWinEvent(all) || !UnhookWinEvent(desk) || !UnhookWinEvent(own)) return 3;
    return 0;
}
