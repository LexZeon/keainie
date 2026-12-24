/* SPDX-License-Identifier: MIT
 * 控制台程序拿 WaitForInputIdle 问自己：还没碰过窗口、取过消息、建了窗口、窗口毁了、闲过以后（文档「WaitForInputIdle」）。
 * 带参数 child 的是被问的那个：建个窗口再等消息。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
static void ask(const char *name, HANDLE p, DWORD ms)
{
    DWORD a;
    SetLastError(4321);
    a = WaitForInputIdle(p, ms);
    printf("答 SI/%s %lx e=%lu\n", name, (unsigned long)a, (unsigned long)GetLastError());
    fflush(stdout);
}
int main(int c, char **v)
{
    MSG m;
    HWND w;
    HANDLE me;
    if (c > 1 && !strcmp(v[1], "child")) {
        HANDLE e = OpenEventA(EVENT_MODIFY_STATE, FALSE, "ks_selfidle");
        w = CreateWindowExA(0, "STATIC", "x", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, NULL, NULL);
        SetEvent(e);
        while (GetMessageA(&m, NULL, 0, 0) > 0) DispatchMessageA(&m);
        return 0;
    }
    DuplicateHandle(GetCurrentProcess(), GetCurrentProcess(), GetCurrentProcess(), &me, 0, FALSE, DUPLICATE_SAME_ACCESS);
    ask("fresh", GetCurrentProcess(), 0);
    ask("fresh_real", me, 0);
    ask("fresh_wait", GetCurrentProcess(), 200);
    PeekMessageA(&m, NULL, 0, 0, PM_REMOVE);
    ask("peeked", GetCurrentProcess(), 0);
    ask("peeked_real", me, 0);
    w = CreateWindowExA(0, "STATIC", "x", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, NULL, NULL);
    ask("window", GetCurrentProcess(), 0);
    ask("window_real", me, 0);
    ask("window_wait", GetCurrentProcess(), 200);
    ShowWindow(w, SW_SHOWNA);
    ask("shown", GetCurrentProcess(), 0);
    while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
    MsgWaitForMultipleObjects(0, NULL, FALSE, 100, QS_ALLINPUT);
    ask("idled", GetCurrentProcess(), 0);
    DestroyWindow(w);
    ask("gone", GetCurrentProcess(), 0);
    {
        HANDLE e = CreateEventA(NULL, FALSE, FALSE, "ks_selfidle");
        STARTUPINFOA si = {sizeof si};
        PROCESS_INFORMATION pi;
        char line[400];
        snprintf(line, sizeof line, "\"%s\" child", v[0]);
        if (CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
            WaitForSingleObject(e, 5000);
            Sleep(300);
            ask("other_window", pi.hProcess, 500);
            TerminateProcess(pi.hProcess, 0);
        }
    }
    return 0;
}
