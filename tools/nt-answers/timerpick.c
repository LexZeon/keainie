// SPDX-License-Identifier: MIT
// 微软《PeekMessageW》《KillTimer》《TIMERPROC》。只取一次再放宽筛选，
// 记录两次各拿到哪个号、实际派发几次。单给 QS_TIMER 的高字另问真机。
#include <windows.h>
#include <stdio.h>

static HWND child;
static int calls[3];

static void CALLBACK tick(HWND w, UINT msg, UINT_PTR id, DWORD time)
{
    (void)time;
    if (w == child && msg == WM_TIMER && (id == 1 || id == 2)) ++calls[id];
    else ++calls[0];
}

static int take(HWND filter, UINT flags)
{
    MSG m;
    if (!PeekMessageW(&m, filter, WM_TIMER, WM_TIMER, flags)) return 0;
    if (m.hwnd != child || m.message != WM_TIMER) return -1;
    if (m.wParam == 9 && !m.lParam) return 9;
    if (m.lParam != (LPARAM)tick || (m.wParam != 1 && m.wParam != 2)) return -1;
    if (flags & PM_REMOVE) DispatchMessageW(&m);
    return (int)m.wParam;
}

static int run(HWND filter, const char *name, UINT kinds, int count, int post, UINT remove)
{
    calls[0] = calls[1] = calls[2] = 0;
    for (int i = 1; i <= count; ++i)
        if (!SetTimer(child, i, 120, tick)) return 0;
    Sleep(180);
    if (post && !PostMessageW(child, WM_TIMER, 9, 0)) return 0;
    DWORD start = GetTickCount();
    int first = take(filter, kinds | remove);
    int next = take(NULL, PM_REMOVE);
    for (int i = 1; i <= count; ++i)
        if (!KillTimer(child, i)) return 0;
    int left = take(NULL, PM_REMOVE);
    int more = take(NULL, PM_REMOVE);
    printf("TimerPick/%s\tfirst=%d next=%d left=%d more=%d calls=%d,%d bad=%d quick=%d\n",
           name, first, next, left, more, calls[1], calls[2], calls[0], GetTickCount() - start < 120);
    return !more;
}

int main(void)
{
    HINSTANCE inst = GetModuleHandleW(NULL);
    HWND parent = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 20, 20, NULL, NULL, inst, NULL);
    child = CreateWindowW(L"STATIC", L"", WS_CHILD, 0, 0, 10, 10, parent, NULL, inst, NULL);
    if (!parent || !child || !IsChild(parent, child)) return 1;
    const UINT timer = QS_TIMER << 16;
    int ok = run(child, "all", 0, 2, 0, PM_REMOVE)
          && run(child, "group", PM_QS_POSTMESSAGE, 2, 0, PM_REMOVE)
          && run(child, "one", timer, 1, 0, PM_REMOVE)
          && run(child, "two", timer, 2, 0, PM_REMOVE)
          && run(parent, "parent", timer, 2, 0, PM_REMOVE)
          && run(parent, "posted", timer, 1, 1, PM_REMOVE)
          && run(child, "look", timer, 1, 0, PM_NOREMOVE);
    DestroyWindow(parent);
    return !ok;
}
