// SPDX-License-Identifier: MIT
// 文档「SendMessageTimeoutW」「SendNotifyMessageW」「PostMessageW」：隐藏顶层、子窗口、只收消息的窗口。
// 只广播本题注册的消息，避免让桌面程序重新加载设置。同步广播每扇窗限时。
#include <windows.h>
#include <stdio.h>
static HWND top, child, only;
static UINT test;
static unsigned hits[3][3];
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp) {
    if (m == test && wp < 3 && (DWORD)lp == GetCurrentProcessId()) {
        ++hits[wp][w == top ? 0 : w == child ? 1 : 2];
        return 7;
    }
    return DefWindowProcW(w, m, wp, lp);
}
int main(void) {
    test = RegisterWindowMessageW(L"Keainie.NtAnswers.Broadcast.1");
    WNDCLASSW c = {0};
    c.hInstance = GetModuleHandleW(NULL);
    c.lpfnWndProc = proc;
    c.lpszClassName = L"KeainieBroadcast";
    if (!test || !RegisterClassW(&c)) return 1;
    top = CreateWindowW(c.lpszClassName, L"", WS_OVERLAPPEDWINDOW, 0,0,100,100,NULL,NULL,c.hInstance,NULL);
    child = CreateWindowW(c.lpszClassName, L"", WS_CHILD, 0,0,10,10,top,NULL,c.hInstance,NULL);
    only = CreateWindowW(c.lpszClassName, L"", 0, 0,0,0,0,HWND_MESSAGE,NULL,c.hInstance,NULL);
    if (!top || !child || !only) return 1;
    DWORD_PTR reply = 99;
    DWORD pid = GetCurrentProcessId();
    LRESULT a = SendMessageTimeoutW(HWND_BROADCAST, test, 0, pid, SMTO_ABORTIFHUNG, 100, &reply);
    BOOL b = SendNotifyMessageW(HWND_BROADCAST, test, 1, pid);
    BOOL d = PostMessageW(HWND_BROADCAST, test, 2, pid);
    printf("Broadcast/result\t%d %lu %d %d\n", !!a, (DWORD)reply, !!b, !!d);
    MSG m;
    for (int n = 0; n < 20; ++n) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    }
    for (int i = 0; i < 3; ++i)
        printf("Broadcast/hits%d\t%u %u %u\n", i, hits[i][0], hits[i][1], hits[i][2]);
    DestroyWindow(only);
    DestroyWindow(top);
    puts("END");
    return 0;
}
