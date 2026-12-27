/* SPDX-License-Identifier: MIT
 * 文档「Shell_NotifyIconW」「NOTIFYICONDATAW」。无参数看系统自己送哪些通知。
 * stage 用台子完成点击、超时和撤下。两轮都不碰真键鼠。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <shellapi.h>
#include <stdio.h>

static NOTIFYICONDATAW icon;
static void pump(DWORD ms) {
    DWORD start = GetTickCount();
    MSG m;
    while (GetTickCount() - start < ms) {
        if (!PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { Sleep(10); continue; }
        if (m.message == WM_APP + 1) {
            printf("Bubble/event\t%04x %04x\n", LOWORD(m.lParam), HIWORD(m.lParam));
            if (LOWORD(m.lParam) == NIN_BALLOONUSERCLICK || LOWORD(m.lParam) == NIN_BALLOONTIMEOUT) break;
        } else DispatchMessageW(&m);
    }
}
static void change(const WCHAR *text, UINT flags) {
    icon.uFlags = NIF_INFO | flags;
    icon.dwInfoFlags = (flags ? NIIF_USER : NIIF_WARNING) | NIIF_NOSOUND;
    icon.hBalloonIcon = flags ? LoadIconW(NULL, MAKEINTRESOURCEW(32516)) : NULL;
    lstrcpyW(icon.szInfoTitle, L"Title");
    lstrcpyW(icon.szInfo, text);
    printf("Bubble/modify\t%d\n", Shell_NotifyIconW(NIM_MODIFY, &icon));
}
int main(int argc, char **argv) {
    (void)argv;
    setbuf(stdout, NULL);
    icon.cbSize = sizeof icon;
    icon.hWnd = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 30, 30, NULL, NULL, NULL, NULL);
    icon.uID = 0x1234002a;
    icon.uFlags = NIF_MESSAGE | NIF_ICON;
    icon.uCallbackMessage = WM_APP + 1;
    icon.hIcon = LoadIconW(NULL, MAKEINTRESOURCEW(32512));
    if (!Shell_NotifyIconW(NIM_ADD, &icon)) return 1;
    icon.uVersion = NOTIFYICON_VERSION_4;
    if (!Shell_NotifyIconW(NIM_SETVERSION, &icon)) return 2;
    change(L"one", 0);
    puts("ready");
    pump(3500);
    change(L"two", NIF_REALTIME);
    puts("second");
    pump(3500);
    change(L"three", 0);
    change(L"", 0);
    puts("cleared");
    pump(argc > 1 ? 600 : 1500);
    Shell_NotifyIconW(NIM_DELETE, &icon);
    puts("END");
    return 0;
}
