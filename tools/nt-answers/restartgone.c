/* SPDX-License-Identifier: MIT */
/*
 * 真 Windows 的重启管理器叫一个程序走，半路不顺的时候怎么样（ADR 0320 第 4 条照着它定）：
 * - 答应了 WM_QUERYENDSESSION 就去忙的，忙 4 秒、9 秒，听不听得到 WM_ENDSESSION；
 * - 叫停的在它忙着的时候没了，听不听得到「不结束了」（WM_ENDSESSION，wParam 是 0）；同一个程序还有一条说不走的线程呢；
 * - 在 WM_ENDSESSION 里存盘 20 秒的，叫停的走了、又来一个强制的，等不等它存完。
 * 每个样子一个程序，它的第 1 条窗口线程答应，第 2 条（有的话）说不走。一行：样子、第几条线程或谁、什么、几、第几秒。
 *
 * 编：x86_64-w64-mingw32-gcc -O1 -Wall -Wextra -static restartgone.c -lrstrtmgr
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <restartmanager.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static const struct look {
    const char *name;
    int busy, refuses, save; /* 忙几秒、有没有说不走的线程、存几秒 */
    BOOL force;
    int kill;                /* 几毫秒以后结束叫停的，0 是不结束；隔 1 秒 again 再来一个强制的 */
    BOOL again;
} looks[] = {
    { "busy4", 4, 0, 0, FALSE, 0, FALSE },
    { "busy9", 9, 0, 0, FALSE, 0, FALSE },
    { "busy9_refused", 9, 1, 0, FALSE, 0, FALSE },
    { "busy4_gone", 4, 0, 0, FALSE, 1000, FALSE },
    { "busy4_refused_gone", 4, 1, 0, FALSE, 1000, FALSE },
    { "busy9_gone", 9, 0, 0, FALSE, 1000, FALSE },
    { "save20_force", 0, 0, 20, TRUE, 0, FALSE },
    { "save20_gone_force", 0, 0, 20, FALSE, 5000, TRUE },
};
#define LOOKS (int)(sizeof looks / sizeof *looks)

static const struct look *mine;
static DWORD start;
static HANDLE up;

static void say(int thread, const char *what, long value)
{
    printf("%s T%d %s %ld (%lu s)\n", mine->name, thread, what, value, (GetTickCount() - start + 500) / 1000);
    fflush(stdout);
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    int thread = (int)GetWindowLongPtrA(h, GWLP_USERDATA), i;
    switch (m) {
    case WM_QUERYENDSESSION:
        say(thread, "query", (long)l);
        if (thread == 1 && mine->busy) PostMessageA(h, WM_APP, 0, 0);
        return thread != 2;
    case WM_ENDSESSION:
        say(thread, "end", (long)w);
        for (i = 1; w && i <= mine->save; i++) {
            Sleep(1000);
            if (i % 5 == 0) say(thread, "saved", i);
        }
        return 0;
    case WM_CLOSE:
        say(thread, "close", 0);
        return 0;
    case WM_APP:
        Sleep(mine->busy * 1000);
        say(thread, "busy_over", mine->busy);
        return 0;
    }
    return DefWindowProcA(h, m, w, l);
}

static DWORD WINAPI windowed(void *thread)
{
    MSG m;
    HWND h = CreateWindowA("restartgone", "restartgone", WS_OVERLAPPEDWINDOW, 0, 0, 200, 100, NULL, NULL, NULL, NULL);
    SetWindowLongPtrA(h, GWLP_USERDATA, (LONG_PTR)thread);
    ShowWindow(h, SW_SHOW);
    SetEvent(up);
    while (GetMessageA(&m, NULL, 0, 0) > 0) DispatchMessageA(&m);
    return 0;
}

static int child(void)
{
    WNDCLASSA class = { .lpfnWndProc = proc, .hInstance = GetModuleHandleA(NULL), .lpszClassName = "restartgone" };
    INT_PTR thread;
    RegisterClassA(&class);
    up = CreateEventA(NULL, FALSE, FALSE, NULL);
    for (thread = mine->refuses ? 2 : 1; thread; thread--) {
        CreateThread(NULL, 0, windowed, (void *)thread, 0, NULL);
        WaitForSingleObject(up, INFINITE);
    }
    Sleep(mine->save ? 40000 : 17000);
    say(0, "still_here", 0);
    return 0;
}

static DWORD stop(DWORD pid, BOOL force)
{
    WCHAR key[CCH_RM_SESSION_KEY + 1] = { 0 };
    RM_UNIQUE_PROCESS one = { .dwProcessId = pid };
    FILETIME a, b, c;
    DWORD session, error;
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    GetProcessTimes(process, &one.ProcessStartTime, &a, &b, &c);
    if (!(error = RmStartSession(&session, 0, key))) error = RmRegisterResources(session, 0, NULL, 1, &one, 0, NULL);
    return error ? error : RmShutdown(session, force ? RmForceShutdown : 0, NULL);
}

static HANDLE run(const char *what, int number, DWORD given, BOOL force, DWORD *pid)
{
    char self[MAX_PATH], line[2 * MAX_PATH];
    STARTUPINFOA si = { .cb = sizeof si };
    PROCESS_INFORMATION pi;
    GetModuleFileNameA(NULL, self, MAX_PATH);
    snprintf(line, sizeof line, "\"%s\" %s %d %lu %d", self, what, number, given, force);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) exit(3);
    if (pid) *pid = pi.dwProcessId;
    return pi.hProcess;
}

/* 等它完，答它的退出码：叫停的是 RmShutdown 答的，被我们结束的是 77 */
static DWORD ended(HANDLE process)
{
    DWORD code = 0;
    WaitForSingleObject(process, 60000);
    GetExitCodeProcess(process, &code);
    return code;
}

static DWORD WINAPI one(void *number)
{
    int i = (int)(INT_PTR)number;
    const struct look *look = &looks[i];
    DWORD pid, code, began;
    HANDLE program = run("child", i, 0, FALSE, &pid), stopper;
    Sleep(2000);
    began = GetTickCount();
    stopper = run("stop", i, pid, look->force, NULL);
    if (look->kill) {
        Sleep(look->kill);
        TerminateProcess(stopper, 77);
    }
    code = ended(stopper);
    printf("%s stopper %lu after %lu s\n", look->name, code, (GetTickCount() - began + 500) / 1000);
    if (look->again) {
        Sleep(1000);
        began = GetTickCount();
        code = ended(run("stop", i, pid, TRUE, NULL));
        printf("%s second_stopper %lu after %lu s\n", look->name, code, (GetTickCount() - began + 500) / 1000);
    }
    printf("%s program %lu\n", look->name, ended(program));
    fflush(stdout);
    return 0;
}

int main(int argc, char **argv)
{
    HANDLE all[LOOKS];
    int i;
    start = GetTickCount();
    if (argc == 5) {
        mine = &looks[atoi(argv[2])];
        return strcmp(argv[1], "stop") ? child() : (int)stop(strtoul(argv[3], NULL, 10), atoi(argv[4]));
    }
    for (i = 0; i < LOOKS; i++) {
        all[i] = CreateThread(NULL, 0, one, (void *)(INT_PTR)i, 0, NULL);
        Sleep(300);
    }
    WaitForMultipleObjects(LOOKS, all, TRUE, INFINITE);
    return 0;
}
