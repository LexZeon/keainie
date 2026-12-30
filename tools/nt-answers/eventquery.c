/* SPDX-License-Identifier: MIT
 * 微软 IsWinEventHookInstalled、SetWinEventHook、NotifyWinEvent 和真机 Events/errors、Window/we_kinds。
 * 查完才报。问重叠范围、回调里卸、线程退出、桌面上另一进程只在有人听时才报的控件事件。
 * 无参数只做同进程。另传 pair 才起子进程，需隔离桌面（旁的订阅也可能让查询答真）。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static const DWORD kinds[] = {
    EVENT_SYSTEM_MENUSTART, EVENT_SYSTEM_MENUEND, EVENT_SYSTEM_CAPTURESTART,
    EVENT_SYSTEM_CAPTUREEND, EVENT_SYSTEM_DIALOGEND, EVENT_OBJECT_REORDER,
    EVENT_OBJECT_SELECTION, EVENT_OBJECT_STATECHANGE, EVENT_OBJECT_PARENTCHANGE
};
static unsigned received, wrong;
static BOOL before, removed, after;
static HANDLE ready, finish;

static void show(const char *step)
{
    static const DWORD events[] = {
        EVENT_OBJECT_STATECHANGE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE,
        EVENT_OBJECT_VALUECHANGE, EVENT_OBJECT_PARENTCHANGE, 0x7777
    };
    printf("Query/%s\t", step);
    for (unsigned i = 0; i < ARRAYSIZE(events); ++i)
    {
        SetLastError(777);
        BOOL yes = IsWinEventHookInstalled(events[i]);
        DWORD error = GetLastError();
        printf(" %lx=%d,%lu", events[i], !!yes, error);
    }
    puts("");
}

static void CALLBACK hear(HWINEVENTHOOK h, DWORD e, HWND w, LONG obj, LONG child, DWORD tid, DWORD time)
{
    (void)h; (void)w; (void)tid; (void)time;
    if (obj != OBJID_CLIENT || child < 501 || child >= 501 + (LONG)ARRAYSIZE(kinds)) return;
    if (received >= ARRAYSIZE(kinds) || child != 501 + (LONG)received || e != kinds[received]) ++wrong;
    ++received;
}

static void CALLBACK withdraw(HWINEVENTHOOK h, DWORD e, HWND w, LONG obj, LONG child, DWORD tid, DWORD time)
{
    (void)w; (void)obj; (void)child; (void)tid; (void)time;
    before = IsWinEventHookInstalled(e);
    removed = UnhookWinEvent(h);
    after = IsWinEventHookInstalled(e);
}

static DWORD WINAPI worker(void *arg)
{
    (void)arg;
    if (!SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, NULL, hear,
                         GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT)) return 1;
    if (!SetEvent(ready) || WaitForSingleObject(finish, 5000) != WAIT_OBJECT_0) return 2;
    return 0; /* 不显式卸。 */
}

static int local(HWND w)
{
    DWORD pid = GetCurrentProcessId(), result;
    show("empty");
    HWINEVENTHOOK a = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_VALUECHANGE,
                                     NULL, hear, pid, 0, WINEVENT_OUTOFCONTEXT);
    HWINEVENTHOOK b = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE,
                                     NULL, hear, pid, 0, WINEVENT_OUTOFCONTEXT);
    if (!a || !b) return 2;
    show("both");
    if (!UnhookWinEvent(a)) return 3;
    show("one");
    if (!UnhookWinEvent(b)) return 4;
    show("gone");
    a = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, GetModuleHandleW(NULL),
                        withdraw, pid, GetCurrentThreadId(), WINEVENT_INCONTEXT);
    if (!a) return 5;
    if (IsWinEventHookInstalled(EVENT_OBJECT_NAMECHANGE))
        NotifyWinEvent(EVENT_OBJECT_NAMECHANGE, w, OBJID_CLIENT, 41);
    printf("Query/inside\t before=%d un=%d after=%d\n", !!before, !!removed, !!after);
    ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    finish = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (!ready || !finish) return 6;
    HANDLE t = CreateThread(NULL, 0, worker, NULL, 0, NULL);
    if (!t || WaitForSingleObject(ready, 5000) != WAIT_OBJECT_0) return 7;
    show("worker");
    if (!SetEvent(finish) || WaitForSingleObject(t, 5000) != WAIT_OBJECT_0 ||
        !GetExitCodeThread(t, &result) || result) return 8;
    CloseHandle(t);
    CloseHandle(ready);
    CloseHandle(finish);
    show("exit");
    return 0;
}

static int sender(HWND w)
{
    unsigned sent = 0;
    for (unsigned i = 0; i < ARRAYSIZE(kinds); ++i)
        if (IsWinEventHookInstalled(kinds[i]))
        {
            NotifyWinEvent(kinds[i], w, OBJID_CLIENT, 501 + i);
            ++sent;
        }
    return sent == ARRAYSIZE(kinds) ? 0 : 9;
}

static int pair(void)
{
    WCHAR self[MAX_PATH], cmd[MAX_PATH + 20];
    PROCESS_INFORMATION pi;
    STARTUPINFOW si = {0};
    DWORD result = 1, len = GetModuleFileNameW(NULL, self, MAX_PATH);
    if (!len || len >= MAX_PATH) return 10;
    wsprintfW(cmd, L"\"%s\" sender", self);
    si.cb = sizeof(si);
    HWINEVENTHOOK hooks[ARRAYSIZE(kinds)];
    for (unsigned i = 0; i < ARRAYSIZE(kinds); ++i)
    {
        hooks[i] = SetWinEventHook(kinds[i], kinds[i], NULL, hear, 0, 0,
                                   WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        if (!hooks[i]) return 11;
    }
    if (!CreateProcessW(self, cmd, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return 12;
    CloseHandle(pi.hThread);
    if (WaitForSingleObject(pi.hProcess, 10000) != WAIT_OBJECT_0 ||
        !GetExitCodeProcess(pi.hProcess, &result)) return 13;
    CloseHandle(pi.hProcess);
    for (unsigned i = 0; i < 250 && received < ARRAYSIZE(kinds); ++i)
    {
        MSG m;
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(10);
    }
    for (unsigned i = 0; i < ARRAYSIZE(kinds); ++i)
        if (!UnhookWinEvent(hooks[i])) return 14;
    printf("Query/pair\t child=%lu received=%u wrong=%u\n", result, received, wrong);
    return result || received != ARRAYSIZE(kinds) || wrong;
}

int main(int argc, char **argv)
{
    if (argc == 2 && !strcmp(argv[1], "pair")) return pair();
    HWND w = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 1, 1, NULL, NULL, NULL, NULL);
    if (!w) return 1;
    int result = argc == 2 && !strcmp(argv[1], "sender") ? sender(w) : local(w);
    DestroyWindow(w);
    return result;
}
