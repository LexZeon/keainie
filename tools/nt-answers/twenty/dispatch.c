// SPDX-License-Identifier: MIT
/* 按编号要的三个 user32 函数：2582「安排派发通知」、2561「这条线程的鼠标当指针给」、2546「认得触控板」。
 * WinUI 3 的消息系统每建一个窗口就叫 2582，答 0 它就当场结束。
 * 名字从 Wine 的 user32.spec 来（LGPL，只取名字）。答案只记做了什么、收到什么，不记地址。 */
#define WINVER 0x0a00
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

static INT (WINAPI *schedule)(HWND);
static BOOL (WINAPI *mouse_thread)(void);
static BOOL (WINAPI *touchpad)(BOOL);
static BOOL (WINAPI *mouse_on)(void);
static int logging;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (logging) printf("  proc %04x %Ix %Ix in send %lx\n", m, m == WM_TIMER ? 0 : w, l, InSendMessageEx(NULL));
    return DefWindowProcW(h, m, w, l);
}

static HWND make(DWORD style, HWND parent)
{
    return CreateWindowExW(0, L"dispatch", L"x", style, 40, 40, 200, 100, parent, NULL, GetModuleHandleW(NULL), NULL);
}

static void drain(void)
{
    MSG m;
    DWORD until = GetTickCount() + 120;
    while (GetTickCount() < until)
    {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        MsgWaitForMultipleObjects(0, NULL, FALSE, 20, QS_ALLINPUT);
    }
}

static void pump(const char *what, int ms)
{
    MSG m;
    int n = 0;
    DWORD until = GetTickCount() + ms, status = GetQueueStatus(QS_ALLINPUT | QS_ALLPOSTMESSAGE);
    printf("%s: status %lx\n", what, status);
    logging = 1;
    while (GetTickCount() < until && n < 40)
    {
        if (!PeekMessageW(&m, NULL, 0, 0, PM_REMOVE))
        {
            MsgWaitForMultipleObjectsEx(0, NULL, 20, QS_ALLINPUT | QS_ALLPOSTMESSAGE, MWMO_INPUTAVAILABLE);
            continue;
        }
        printf("  got %04x %Ix %Ix window %d\n", m.message, m.message == WM_TIMER ? 0 : m.wParam, m.lParam, m.hwnd != NULL);
        if (m.message == WM_TIMER) KillTimer(m.hwnd, m.wParam);
        DispatchMessageW(&m);
        n++;
    }
    logging = 0;
    printf("  end %s\n", n >= 40 ? "too many" : "");
}

static HWND others;
static DWORD WINAPI owner(void *ready)
{
    MSG m;
    others = make(WS_OVERLAPPEDWINDOW, NULL);
    SetEvent(ready);
    while (GetMessageW(&m, NULL, 0, 0)) { if (m.message == WM_APP + 9) break; DispatchMessageW(&m); }
    DestroyWindow(others);
    return 0;
}

static void call(const char *what, HWND h)
{
    int r;
    SetLastError(77);
    r = schedule(h);
    printf("schedule %s %d %lu\n", what, r, GetLastError());
}

int main(void)
{
    WNDCLASSW c = { 0 };
    HMODULE u = LoadLibraryW(L"user32.dll");
    HWND a, b, dead;
    HANDLE ready = CreateEventW(NULL, FALSE, FALSE, NULL), t;
    int i;
    BOOL r;
    setvbuf(stdout, NULL, _IONBF, 0);
    schedule = (void *)GetProcAddress(u, (char *)2582);
    mouse_thread = (void *)GetProcAddress(u, (char *)2561);
    touchpad = (void *)GetProcAddress(u, (char *)2546);
    mouse_on = (void *)GetProcAddress(u, "IsMouseInPointerEnabled");
    printf("have %d %d %d %d\n", !!schedule, !!mouse_thread, !!touchpad, !!mouse_on);
    if (!schedule || !mouse_thread || !touchpad || !mouse_on) return 1;
    c.lpfnWndProc = proc;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"dispatch";
    RegisterClassW(&c);
    a = make(WS_OVERLAPPEDWINDOW, NULL);
    b = make(WS_POPUP, HWND_MESSAGE);
    dead = make(WS_POPUP, NULL);
    DestroyWindow(dead);
    drain();
    call("nothing", NULL);
    call("a dead window", dead);
    call("the desktop", GetDesktopWindow());
    call("HWND_MESSAGE", HWND_MESSAGE);
    pump("after the refused", 100);
    call("a window", a);
    pump("after one", 200);
    call("a window again", a);
    call("a window twice", a);
    pump("after two", 200);
    call("a message window", b);
    pump("after a message window", 200);

    PostMessageW(a, WM_APP + 1, 1, 0);
    call("with one posted before", a);
    PostMessageW(a, WM_APP + 2, 2, 0);
    pump("between two posted", 200);

    SetTimer(a, 1, 10, NULL);
    Sleep(40);
    call("with a timer due", a);
    PostMessageW(a, WM_APP + 3, 3, 0);
    pump("timer due and posted", 200);

    ShowWindow(a, SW_SHOWNOACTIVATE);
    drain();
    InvalidateRect(a, NULL, FALSE);
    call("with a paint due", a);
    pump("paint due", 200);

    t = CreateThread(NULL, 0, owner, ready, 0, NULL);
    WaitForSingleObject(ready, 5000);
    call("another thread's window", others);
    PostMessageW(others, WM_APP + 9, 0, 0);
    WaitForSingleObject(t, 5000);
    pump("after another's", 100);

    call("then destroyed", a);
    DestroyWindow(a);
    pump("window gone", 100);

    printf("mouse on %d\n", mouse_on());
    for (i = 0; i < 2; i++)
    {
        SetLastError(77);
        r = mouse_thread();
        printf("mouse for the thread %d %lu, on %d\n", r, GetLastError(), mouse_on());
    }
    for (i = 0; i < 4; i++)
    {
        SetLastError(77);
        r = touchpad(i % 3);
        printf("touchpad %d %d %lu\n", i % 3, r, GetLastError());
    }
    SetLastError(77);
    r = EnableMouseInPointer(TRUE);
    printf("for the process %d %lu, on %d\n", r, GetLastError(), mouse_on());
    SetLastError(77);
    r = EnableMouseInPointer(FALSE);
    printf("off again %d %lu, on %d\n", r, GetLastError(), mouse_on());
    return 0;
}
