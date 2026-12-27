// SPDX-License-Identifier: MIT
// 文档「Shell_NotifyIconW」「Shell_NotifyIconGetRect」「Taskbar Creation Notification」：
// 隐藏顶层窗口收消息。可选参数为观察秒数，期间可点图标或等任务栏自己重建。
// 第二个参数是点击时用的版本（0 不设版本，3 或 4），不带参数时仍问原来那几题。
// x86_64-w64-mingw32-gcc -O1 -static tray.c -o tray.exe -lshell32
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <shellapi.h>
#include <stdio.h>

static UINT created;
static NOTIFYICONDATAW icon;
static void notify(const char *name, DWORD op) {
    SetLastError(0xdddd);
    BOOL ok = Shell_NotifyIconW(op, &icon);
    DWORD error = GetLastError();
    printf("Tray/%s\t%d %08lx\n", name, !!ok, error);
}
static void rect(const char *name) {
    NOTIFYICONIDENTIFIER id = {sizeof(id), icon.hWnd, icon.uID, {0}};
    RECT r = {0};
    HRESULT hr = Shell_NotifyIconGetRect(&id, &r);
    printf("Tray/%s\t%08lx %d\n", name, hr, r.right > r.left && r.bottom > r.top);
}
static LRESULT CALLBACK receive(HWND w, UINT msg, WPARAM wp, LPARAM lp) {
    if (created && msg == created) {
        printf("Tray/重建\t%d %llu %lld\n", !!FindWindowW(L"Shell_TrayWnd", NULL),
               (unsigned long long)wp, (long long)lp);
        rect("重建后");
        notify("补登", NIM_ADD);
        if (icon.uVersion) notify("补版本", NIM_SETVERSION);
    }
    if (msg == WM_APP + 1)
        printf("Tray/通知\t%04x %04x %04x %04x\n", LOWORD(wp), HIWORD(wp), LOWORD(lp), HIWORD(lp));
    return DefWindowProcW(w, msg, wp, lp);
}
int main(int argc, char **argv) {
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = receive;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"TrayQuestion";
    RegisterClassW(&wc);
    created = RegisterWindowMessageW(L"TaskbarCreated");
    printf("Tray/窗口\t%d %d %d\n", !!FindWindowW(L"Shell_TrayWnd", NULL),
           created >= 0xc000, created == RegisterWindowMessageW(L"TaskbarCreated"));
    icon.cbSize = sizeof(icon);
    icon.hWnd = CreateWindowW(wc.lpszClassName,L"",0,0,0,10,10,NULL,NULL,wc.hInstance,NULL);
    if (icon.hWnd) {
        icon.uID = 42;
        icon.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        icon.hIcon = LoadIconW(NULL, MAKEINTRESOURCEW(32512));
        icon.uCallbackMessage = WM_APP + 1;
        lstrcpyW(icon.szTip, L"TrayQuestion");
        notify("先改", NIM_MODIFY);
        notify("加", NIM_ADD);
        notify("再加", NIM_ADD);
        icon.uVersion = argc > 2 ? strtoul(argv[2], NULL, 10) : NOTIFYICON_VERSION_4;
        if (icon.uVersion) notify("版本", NIM_SETVERSION);
        notify("改", NIM_MODIFY);
        rect("位置");
        unsigned long seconds = argc > 1 ? strtoul(argv[1], NULL, 10) : 0;
        for (ULONGLONG start = GetTickCount64(); GetTickCount64() - start < seconds * 1000ULL;) {
            MSG m;
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
            MsgWaitForMultipleObjects(0, NULL, FALSE, 50, QS_ALLINPUT);
        }
        notify("删", NIM_DELETE);
        notify("再删", NIM_DELETE);
        rect("删后");
        DestroyWindow(icon.hWnd);
    }
    puts("END");
}
