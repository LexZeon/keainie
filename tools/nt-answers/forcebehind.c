// SPDX-License-Identifier: MIT
// 据微软 ShowWindow（SW_FORCEMINIMIZE）、SetActiveWindow、SetForegroundWindow：前台在别的程序时强制最小化，当场收不收失去激活、焦点的消息，
// 取消息时呢。窗口在自己线程里还算不算活动的各问一遍。父进程的窗口被收起，子进程占着前台。库：-luser32
#include <windows.h>
#include <stdio.h>
#include <string.h>

static char note[2000];
static int on;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (on && (m == WM_ACTIVATE || m == WM_KILLFOCUS || m == WM_NCACTIVATE || m == WM_ACTIVATEAPP || m == WM_SIZE))
        sprintf(note + strlen(note), " %x[%x]", m, (int)w);
    return DefWindowProcW(h, m, w, l);
}

static void pump(DWORD ms)
{
    DWORD from = GetTickCount();
    MSG m;
    do {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(10);
    } while (GetTickCount() - from < ms);
}

static void say(HWND h)
{
    printf("%s vis=%d icon=%d active=%d focus=%d", note, IsWindowVisible(h), IsIconic(h), GetActiveWindow() == h, GetFocus() == h);
    note[0] = 0;
}

int main(int argc, char **argv)
{
    int child = argc > 1;
    (void)argv;
    WNDCLASSW c = { .lpfnWndProc = proc, .lpszClassName = child ? L"KeainieFront" : L"KeainieBehind" };
    RegisterClassW(&c);
    HWND h = CreateWindowExW(0, c.lpszClassName, L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 300, 200, NULL, NULL, NULL, NULL);
    if (child) {
        SetForegroundWindow(h);
        pump(5000);
        return 0;
    }
    char line[600], path[300];
    GetModuleFileNameA(NULL, path, sizeof(path));
    snprintf(line, sizeof(line), "\"%s\" front", path);
    STARTUPINFOA si = { sizeof(si) };
    PROCESS_INFORMATION pi;
    pump(100);
    AllowSetForegroundWindow(ASFW_ANY);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 1;
    for (int i = 0; i < 40 && !FindWindowW(L"KeainieFront", NULL); i++) pump(100);
    pump(500);
    for (int active = 0; active < 2; active++) {
        WCHAR front[32] = L"";
        if (active) {
            ShowWindow(h, SW_SHOWNOACTIVATE);
            SetActiveWindow(h);
            pump(100);
        }
        GetClassNameW(GetForegroundWindow(), front, 32);
        printf("FB/%s front=%ls was=%d", active ? "active" : "idle", front, GetActiveWindow() == h);
        on = 1;
        ShowWindow(h, SW_FORCEMINIMIZE);
        printf(" now=");
        say(h);
        pump(100);
        printf(" then=");
        say(h);
        puts("");
        on = 0;
    }
    TerminateProcess(pi.hProcess, 0);
    return 0;
}
