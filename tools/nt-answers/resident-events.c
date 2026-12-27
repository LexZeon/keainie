/* SPDX-License-Identifier: MIT
 * 文档「SetWinEventHook」「WinEventProc」「NotifyWinEvent」。自己再开自己。
 * 用有名字的事件等父进程装好钩子。除了窗口自己报的，另报一串带孩子号的，测顺序和过滤。
 * 不要键鼠，不等跨进程窗口消息，回调里不再查可能已销毁的窗口。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>

static const DWORD kinds[] = {
    EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, EVENT_OBJECT_NAMECHANGE,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, EVENT_OBJECT_HIDE, EVENT_OBJECT_DESTROY
};
static HWINEVENTHOOK all, one, wrong;
static DWORD thread, owner;
static char order[256];
static unsigned used, bad, own, actual;
static HWND target, windows[16];
static unsigned masks[16], seen;

static void CALLBACK hear(HWINEVENTHOOK hook, DWORD event, HWND w, LONG object, LONG child, DWORD tid, DWORD time) {
    (void)time;
    if (GetCurrentThreadId() != owner) ++bad;
    if (tid == owner && child == 77) { ++own; return; }
    if (tid != thread || object != OBJID_WINDOW) return;
    if (hook == wrong) ++bad;
    if (child >= 1 && child <= (LONG)ARRAYSIZE(kinds)) {
        if (event != kinds[child-1] || used + 2 >= sizeof order) { ++bad; return; }
        order[used++] = (hook == one ? 'A' : 'a') + child - 1;
        target = w;
    } else if (child == 0 && hook == one) {
        // 系统在同一条线程里还会建输入法的窗口，一扇扇分开记，最后只印子进程自己报过事的那一扇
        unsigned k = 0;
        while (k < seen && windows[k] != w) k++;
        if (k == ARRAYSIZE(windows)) return;
        if (k == seen) windows[seen++] = w;
        for (unsigned i = 0; i < ARRAYSIZE(kinds); i++)
            if (kinds[i] == event) masks[k] |= 1u << i;
        if (event == EVENT_OBJECT_DESTROY && w == target) actual = masks[k];
    }
}
static HWND window(void) {
    return CreateWindowW(L"STATIC", L"", WS_POPUP, 50, 60, 80, 80, NULL, NULL, NULL, NULL);
}
static int generate(const WCHAR *name) {
    HANDLE go = OpenEventW(SYNCHRONIZE, FALSE, name);
    if (!go || WaitForSingleObject(go, 5000) != WAIT_OBJECT_0) return 2;
    CloseHandle(go);
    HWND w = window();
    if (!w) return 3;
    ShowWindow(w, SW_SHOW);
    SetWindowTextW(w, L"another");
    SetWindowPos(w, NULL, 70, 80, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
    ShowWindow(w, SW_MINIMIZE);
    ShowWindow(w, SW_RESTORE);
    ShowWindow(w, SW_HIDE);
    for (unsigned i = 0; i < ARRAYSIZE(kinds); i++)
        NotifyWinEvent(kinds[i], w, OBJID_WINDOW, i + 1);
    DestroyWindow(w);
    return 0;
}
int main(int argc, char **argv) {
    WCHAR self[MAX_PATH], cmd[MAX_PATH + 80], name[64];
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi;
    MSG m;
    setbuf(stdout, NULL);
    if (argc > 1) {
        MultiByteToWideChar(CP_ACP, 0, argv[1], -1, name, 64);
        return generate(name);
    }
    owner = GetCurrentThreadId();
    HWND w = window();
    wsprintfW(name, L"ResidentEvents%lu", GetCurrentProcessId());
    HANDLE go = CreateEventW(NULL, TRUE, FALSE, name);
    si.cb = sizeof si;
    if (GetModuleFileNameW(NULL, self, MAX_PATH) >= MAX_PATH) return 4;
    wsprintfW(cmd, L"\"%s\" %s", self, name);
    if (!w || !go || !CreateProcessW(NULL, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 5;
    thread = pi.dwThreadId;
    all = SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, hear, 0, 0, WINEVENT_SKIPOWNPROCESS);
    one = SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, hear, pi.dwProcessId, 0, WINEVENT_SKIPOWNTHREAD);
    wrong = SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, hear, GetCurrentProcessId(), 0, WINEVENT_SKIPOWNTHREAD);
    printf("Listen/hooks\t%d %d %d\n", !!all, !!one, !!wrong);
    NotifyWinEvent(EVENT_OBJECT_NAMECHANGE, w, OBJID_WINDOW, 77);
    SetEvent(go);
    DWORD start = GetTickCount();
    while (GetTickCount() - start < 5000) {
        if (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        else if (used >= 2 * ARRAYSIZE(kinds) && (actual & (1 << 10))) break;
        else Sleep(5);
    }
    printf("Listen/order\t%s own=%u bad=%u\n", order, own, bad);
    printf("Listen/window\t%03x\n", actual);
    UnhookWinEvent(wrong);
    UnhookWinEvent(one);
    UnhookWinEvent(all);
    DWORD exit = STILL_ACTIVE;
    if (WaitForSingleObject(pi.hProcess, 5000) == WAIT_OBJECT_0) GetExitCodeProcess(pi.hProcess, &exit);
    printf("Listen/child\t%lu\nEND\n", exit);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    CloseHandle(go);
    DestroyWindow(w);
    return 0;
}
