// SPDX-License-Identifier: MIT
// 微软「WM_DESTROY」「WM_NCDESTROY」「PeekMessageW」和 Window/destroy_tree。
// 孩子和孙子同线程。孩子处理 WM_DESTROY 时取一次消息，记录孙子是否还在、两层各收了什么。
// idle 正常取信，before 在取信前停，inside 到 WM_DESTROY 里才停。即使父线程等孩子也会定时放行。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#include <string.h>

static const WCHAR name[] = L"KeainieHangTree";
static HWND child, grand;
static HANDLE ready, returned;
static enum { IDLE, BEFORE, INSIDE } mode;
static char trace[64];
static unsigned used;
static int alive = -1;
static DWORD resumed = WAIT_FAILED;

static void note(char what)
{
    if (used + 1 < sizeof(trace)) trace[used++] = what;
}

static LRESULT CALLBACK proc(HWND h, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_DESTROY && h == child) {
        MSG m;
        note('D');
        if (mode == INSIDE) resumed = WaitForSingleObject(returned, 8000);
        PeekMessageW(&m, NULL, WM_APP, WM_APP, PM_NOREMOVE);
        alive = !!IsWindow(child) * 10 + !!IsWindow(grand);
        note('R');
    }
    if (msg == WM_NCDESTROY && h == child) note('N');
    if (msg == WM_DESTROY && h == grand) note('d');
    if (msg == WM_NCDESTROY && h == grand) note('n');
    return DefWindowProcW(h, msg, wp, lp);
}

static DWORD WINAPI branch(void *parent)
{
    MSG m;
    DWORD start;
    child = CreateWindowW(name, L"", WS_CHILD, 0, 0, 8, 8, parent, NULL, NULL, NULL);
    if (child) grand = CreateWindowW(name, L"", WS_CHILD, 0, 0, 4, 4, child, NULL, NULL, NULL);
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    SetEvent(ready);
    if (!grand) return 1;
    if (mode == BEFORE) resumed = WaitForSingleObject(returned, 14000);
    start = GetTickCount();
    while (IsWindow(child) && GetTickCount() - start < 16000) {
        if (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        else MsgWaitForMultipleObjects(0, NULL, FALSE, 10, QS_ALLINPUT);
    }
    printf("branch trace=%s peek=%d end=%d%d resumed=%ld\n", trace, alive,
           !!IsWindow(child), !!IsWindow(grand), (LONG)resumed);
    return 0;
}

static int wait_pumping(HANDLE event)
{
    DWORD start = GetTickCount();
    MSG m;
    while (GetTickCount() - start < 20000) {
        if (WaitForSingleObject(event, 0) == WAIT_OBJECT_0) return 1;
        if (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        else MsgWaitForMultipleObjects(1, &event, FALSE, 10, QS_ALLINPUT);
    }
    return 0;
}

int main(int argc, char **argv)
{
    WNDCLASSW wc = {0};
    HWND parent;
    HANDLE worker;
    DWORD start;
    BOOL ok;
    if (argc != 2) return 1;
    if (!strcmp(argv[1], "before")) mode = BEFORE;
    else if (!strcmp(argv[1], "inside")) mode = INSIDE;
    else if (strcmp(argv[1], "idle")) return 1;
    wc.lpfnWndProc = proc;
    wc.lpszClassName = name;
    if (!RegisterClassW(&wc)) return 2;
    parent = CreateWindowW(name, L"", WS_OVERLAPPEDWINDOW, 0, 0, 10, 10, NULL, NULL, NULL, NULL);
    ready = CreateEventW(NULL, TRUE, FALSE, NULL);
    returned = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!parent || !ready || !returned) return 3;
    worker = CreateThread(NULL, 0, branch, parent, 0, NULL);
    if (!worker || !wait_pumping(ready) || !grand) return 4;
    if (mode == BEFORE) Sleep(6000);
    start = GetTickCount();
    ok = DestroyWindow(parent);
    DWORD elapsed = GetTickCount() - start;
    SetEvent(returned);
    if (!wait_pumping(worker)) return 5;
    printf("parent %s destroy=%d ms=%lu\n", argv[1], !!ok, elapsed);
    CloseHandle(worker);
    CloseHandle(returned);
    CloseHandle(ready);
    return 0;
}
