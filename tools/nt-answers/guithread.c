// SPDX-License-Identifier: MIT
/* 微软 IsGUIThread、PostThreadMessageW、GetGUIThreadInfo、AttachThreadInput、
 * GetQueueStatus。主线程只在工作线程停在事件上时查它。每组换一条新线程。
 * check 只问消息队列。无参数还问先调别的接口和退出后，两种位数分别收卷。 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { QUIET, QUERY, CONVERT, GUARDED, PEEK, SELF, QUIT, TIMER, WINDOW,
       STATUS, INFO, SEND, KEYS, DC, METRIC, OTHER };
static const char *names[] = { "quiet", "query", "convert", "guarded", "peek",
    "self", "quit", "timer", "window", "status", "info", "send", "keys", "dc",
    "metric", "other" };
enum { FIRST = WM_APP + 5, SECOND, BACK };
static DWORD parent;
static int check;
struct probe {
    int op, first, after, again, ready, got, extra;
    DWORD error;
    HANDLE done, go;
};

static void signal_event(HANDLE e)
{
    if (!SetEvent(e)) ExitProcess(3);
}
static void wait_for(HANDLE e)
{
    if (WaitForSingleObject(e, 5000) != WAIT_OBJECT_0) ExitProcess(4);
}
static BOOL info(DWORD id)
{
    GUITHREADINFO g = {0};
    g.cbSize = sizeof g;
    return GetGUIThreadInfo(id, &g);
}

static DWORD WINAPI worker(void *arg)
{
    struct probe *p = arg;
    DWORD id = GetCurrentThreadId();
    MSG m;
    UINT_PTR timer;
    HWND w;
    HDC dc;
    BYTE keys[256];
    p->first = -1;
    SetLastError(0xbeef);
    switch (p->op) {
    case QUIET: break;
    case QUERY: p->first = IsGUIThread(FALSE); break;
    case CONVERT: p->first = IsGUIThread(TRUE); break;
    case GUARDED:
        p->first = IsGUIThread(FALSE);
        if (!p->first && !IsGUIThread(TRUE)) ExitProcess(5);
        break;
    case PEEK: PeekMessageW(&m, NULL, WM_USER, WM_USER, PM_NOREMOVE); break;
    case SELF: if (!PostThreadMessageW(id, WM_NULL, 0, 0)) ExitProcess(6); break;
    case QUIT: PostQuitMessage(3); break;
    case TIMER:
        timer = SetTimer(NULL, 0, 60000, NULL);
        if (!timer || !KillTimer(NULL, timer)) ExitProcess(7);
        break;
    case WINDOW:
        w = CreateWindowW(L"STATIC", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
        if (!w || !DestroyWindow(w)) ExitProcess(8);
        break;
    case STATUS: GetQueueStatus(QS_ALLINPUT); break;
    case INFO: p->first = info(id); break;
    case SEND: p->first = PostThreadMessageW(parent, BACK, 0, 0); break;
    case KEYS: p->first = GetKeyboardState(keys); break;
    case DC:
        dc = CreateCompatibleDC(NULL);
        p->first = dc != NULL;
        if (dc) DeleteDC(dc);
        break;
    case METRIC: GetSystemMetrics(SM_CXSCREEN); break;
    case OTHER: p->first = IsGUIThread(2); break;
    }
    p->error = GetLastError();
    p->after = p->op == QUIET ? -1 : IsGUIThread(FALSE);
    signal_event(p->done);
    wait_for(p->go);

    /* 已投递时再要求转换，不能丢掉两条信，也不能读走新到标记。 */
    p->again = IsGUIThread(TRUE);
    p->ready = !!(GetQueueStatus(QS_POSTMESSAGE) & QS_POSTMESSAGE);
    while (PeekMessageW(&m, (HWND)-1, FIRST, SECOND, PM_REMOVE)) {
        if (m.message == WM_QUIT) break;
        if (p->got >= 2 || m.message != FIRST + (UINT)p->got ||
            m.hwnd || m.wParam != m.message || m.lParam != 42) p->extra++;
        p->got++;
        if (p->got > 2) break;
    }
    return 0;
}

static void run(int op)
{
    struct probe p = {0};
    DWORD id, err, code;
    int seen, linked, posted, gone, back;
    MSG m;
    p.op = op;
    p.done = CreateEventW(NULL, FALSE, FALSE, NULL);
    p.go = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (!p.done || !p.go) ExitProcess(9);
    HANDLE thread = CreateThread(NULL, 0, worker, &p, 0, &id);
    if (!thread) ExitProcess(10);
    wait_for(p.done);
    seen = !!info(id);
    posted = !!PostThreadMessageW(id, FIRST, FIRST, 42);
    err = posted ? 0 : GetLastError();
    posted += !!PostThreadMessageA(id, SECOND, SECOND, 42);
    linked = !!AttachThreadInput(parent, id, TRUE);
    if (linked && !AttachThreadInput(parent, id, FALSE)) ExitProcess(11);
    back = !!PeekMessageW(&m, (HWND)-1, BACK, BACK, PM_REMOVE);
    signal_event(p.go);
    wait_for(thread);
    if (!GetExitCodeThread(thread, &code) || code) ExitProcess(12);
    gone = !info(id) && !PostThreadMessageW(id, FIRST, 0, 0);
    printf("GuiThread/%s first=%d after=%d info=%d post=%d link=%d again=%d got=%d extra=%d",
           names[op], p.first, p.after, seen, posted, linked, p.again, p.got, p.extra);
    if (!check) printf(" last=%lx err=%lu new=%d gone=%d back=%d", p.error, err, p.ready, gone, back);
    puts("");
    CloseHandle(thread);
    CloseHandle(p.go);
    CloseHandle(p.done);
}

/* 单独传 pair，在能跨进程的桌面验。两边都不建窗口，子进程用继承的两个事件交班。 */
static int child(HANDLE ready, HANDLE go, int convert)
{
    MSG m;
    if (convert) {
        if (IsGUIThread(TRUE) != TRUE) return 20;
    } else {
        PeekMessageW(&m, NULL, WM_USER, WM_USER, PM_NOREMOVE);
    }
    signal_event(ready);
    wait_for(go);
    if (!PeekMessageW(&m, (HWND)-1, FIRST, FIRST, PM_REMOVE) ||
        m.message != FIRST || m.hwnd || m.wParam != FIRST || m.lParam != 42) return 21;
    return 0;
}

static int pair(int convert)
{
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE ready = CreateEventW(&sa, FALSE, FALSE, NULL);
    HANDLE go = CreateEventW(&sa, FALSE, FALSE, NULL);
    WCHAR path[MAX_PATH], args[128];
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi;
    DWORD code, len = GetModuleFileNameW(NULL, path, MAX_PATH);
    si.cb = sizeof si;
    if (!ready || !go || !len || len >= MAX_PATH) ExitProcess(22);
    if (swprintf(args, 128, L"guithread child %llu %llu %d",
                 (unsigned long long)(UINT_PTR)ready, (unsigned long long)(UINT_PTR)go, convert) < 0)
        ExitProcess(23);
    if (!CreateProcessW(path, args, NULL, NULL, TRUE, CREATE_NO_WINDOW, NULL, NULL, &si, &pi))
        ExitProcess(24);
    wait_for(ready);
    int seen = !!info(pi.dwThreadId);
    int posted = !!PostThreadMessageW(pi.dwThreadId, FIRST, FIRST, 42);
    DWORD error = posted ? 0 : GetLastError();
    signal_event(go);
    wait_for(pi.hProcess);
    if (!GetExitCodeProcess(pi.hProcess, &code)) ExitProcess(25);
    printf("GuiThread/pair_%s info=%d post=%d err=%lu exit=%lu\n",
           convert ? "convert" : "peek", seen, posted, error, code);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    CloseHandle(go);
    CloseHandle(ready);
    return !seen || !posted || code;
}

int main(int argc, char **argv)
{
    MSG m;
    if (argc == 5 && !strcmp(argv[1], "child"))
        return child((HANDLE)(UINT_PTR)strtoull(argv[2], NULL, 10),
                     (HANDLE)(UINT_PTR)strtoull(argv[3], NULL, 10), atoi(argv[4]));
    if (argc == 2 && !strcmp(argv[1], "pair")) {
        int result = pair(0);
        return result | pair(1);
    }
    check = argc > 1 && !strcmp(argv[1], "check");
    parent = GetCurrentThreadId();
    PeekMessageW(&m, NULL, WM_USER, WM_USER, PM_NOREMOVE);
    for (int i = 0; i <= (check ? WINDOW : OTHER); i++) run(i);
    return 0;
}
