// SPDX-License-Identifier: MIT
// 微软「IsHungAppWindow」「SendMessageTimeoutW」「DisableProcessWindowsGhosting」「DestroyWindow」。
// 第二条线程十秒不取消息，第一条还取。比较直接发送、系统通知和父窗口销毁，等醒了再数实际收到的消息。
// --interactive 留给手点两扇窗口。--off 在建窗前关掉本进程的替身。--far 另起同一份程序。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND slow, child, live;
static HANDLE ready;
static LONG gone, cancels, clicks;
static int interactive, far_test;
static const WCHAR name[] = L"KeainieHangsProbe";
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_APP) return 42;
    if (h == slow && m == WM_CLOSE) printf("slow close\n");
    if (h == live && m == WM_LBUTTONDOWN) {
        printf("click %ld\n", ++clicks);
        SetWindowTextW(h, clicks % 2 ? L"Click received" : L"Click again");
    }
    if (h == child && (m == WM_DESTROY || m == WM_NCDESTROY))
        InterlockedOr(&gone, m == WM_DESTROY ? 1 : 2);
    if (h == slow && m == WM_CANCELMODE) InterlockedIncrement(&cancels);
    return DefWindowProcW(h,m,w,l);
}
static void pump(DWORD ms)
{
    MSG msg;
    DWORD start = GetTickCount();
    do {
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
        MsgWaitForMultipleObjects(0, NULL, FALSE, 10, QS_ALLINPUT);
    } while (GetTickCount()-start < ms);
}
static DWORD WINAPI pause_window(void *p)
{
    HWND parent = p;
    slow = CreateWindowW(name,L"Paused",WS_OVERLAPPEDWINDOW,40,90,310,210,NULL,NULL,NULL,NULL);
    if (parent) child = CreateWindowW(name,L"",WS_CHILD,0,0,10,10,parent,NULL,NULL,NULL);
    ShowWindow(slow,SW_SHOWNOACTIVATE);
    pump(80);
    if (ready) SetEvent(ready);
    else PostMessageW(parent,WM_APP+1,(WPARAM)slow,(LPARAM)child);
    Sleep(interactive ? 24000 : 14000);
    pump(500);
    printf("awake child=%d destroy=%ld cancel=%ld\n",IsWindow(child),gone,cancels);
    if (IsWindow(slow)) DestroyWindow(slow);
    return 0;
}
int main(int argc, char **argv)
{
    WNDCLASSW wc = {0};
    DWORD_PTR answer = 0;
    DWORD start, elapsed;
    int off = 0, destroy_only = 0;
    HANDLE worker;
    setvbuf(stdout,NULL,_IONBF,0);
    wc.lpfnWndProc = proc;
    wc.lpszClassName = name;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW+1);
    wc.hCursor = LoadCursor(NULL,IDC_ARROW);
    if (!RegisterClassW(&wc)) return 1;
    for (int i=1;i<argc;i++) {
        if (!strcmp(argv[i],"--off")) off=1;
        if (!strcmp(argv[i],"--destroy")) destroy_only=1;
        if (!strcmp(argv[i],"--interactive")) interactive=1;
        if (!strcmp(argv[i],"--far")) far_test=1;
        if (!strcmp(argv[i],"--child") && i+1<argc)
            return (int)pause_window((void *)(UINT_PTR)strtoul(argv[i+1],NULL,16));
    }
    if (off) {
        SetLastError(0xbeef);
        DisableProcessWindowsGhosting();
        printf("off error=%lx\n",GetLastError());
    }
    live = CreateWindowW(name,L"Click or drag",WS_OVERLAPPEDWINDOW|WS_VISIBLE,400,90,310,210,NULL,NULL,NULL,NULL);
    if (!live) return 2;
    start = GetTickCount();
    if (far_test) {
        WCHAR exe[MAX_PATH], cmd[MAX_PATH+64];
        STARTUPINFOW si = {0};
        PROCESS_INFORMATION pi = {0};
        MSG m;
        si.cb=sizeof(si);
        if (!GetModuleFileNameW(NULL,exe,MAX_PATH)) return 3;
        swprintf(cmd,MAX_PATH+64,L"\"%ls\" --child %lx",exe,(DWORD)(UINT_PTR)live);
        if (!CreateProcessW(exe,cmd,NULL,NULL,FALSE,0,NULL,NULL,&si,&pi)) return 4;
        CloseHandle(pi.hThread);
        worker=pi.hProcess;
        while (GetTickCount()-start < 5000 && !slow) {
            if (PeekMessageW(&m,NULL,0,0,PM_REMOVE)) {
                if (m.message == WM_APP+1) { slow=(HWND)m.wParam; child=(HWND)m.lParam; }
                else DispatchMessageW(&m);
            } else Sleep(5);
        }
    } else {
        ready=CreateEventW(NULL,TRUE,FALSE,NULL);
        worker=CreateThread(NULL,0,pause_window,interactive ? NULL : live,0,NULL);
        if (!worker || !ready) return 5;
        while (WaitForSingleObject(ready,0) && GetTickCount()-start < 5000) pump(10);
        if (WaitForSingleObject(ready,0)) return 6;
        CloseHandle(ready);
    }
    if (!slow || (!interactive && !child)) return 7;
    pump(10100);
    printf("hung slow=%d live=%d\n",IsHungAppWindow(slow),IsHungAppWindow(live));
    start=GetTickCount();
    SetLastError(0xbeef);
    LRESULT ok=SendMessageTimeoutW(slow,WM_APP,0,0,SMTO_ABORTIFHUNG,500,&answer);
    DWORD error=GetLastError();
    printf("abort=%d out=%lu error=%lx ms=%lu\n",!!ok,(DWORD)answer,error,GetTickCount()-start);
    if (!interactive && !destroy_only) {
        start=GetTickCount();
        EnableWindow(slow,FALSE);
        elapsed=GetTickCount()-start;
        printf("enable ms=%lu disabled=%d\n",elapsed,!IsWindowEnabled(slow));
    }
    if (!interactive) {
        start=GetTickCount();
        ok=DestroyWindow(live);
        elapsed=GetTickCount()-start;
        printf("destroy=%d ms=%lu child=%d\n",!!ok,elapsed,IsWindow(child));
    }
    start=GetTickCount();
    while (WaitForSingleObject(worker,0) && GetTickCount()-start < 18000) pump(20);
    if (WaitForSingleObject(worker,0)) return 8;
    CloseHandle(worker);
    printf("END\n");
    return 0;
}
