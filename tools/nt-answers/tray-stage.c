// SPDX-License-Identifier: MIT
// ADR 0325。文档「Shell_NotifyIconW」「NOTIFYICONDATAW」：同一窗口、同一个号，第二个用 GUID。
// 左点第一个放出第二个，双击第二个换版本，右点第二个弹菜单，右点第一个不删图标直接走。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <shellapi.h>
#include <stdio.h>

static NOTIFYICONDATAW a, b;
static void change(DWORD op) {
    if (!Shell_NotifyIconW(op, &b)) ExitProcess(5);
}

static LRESULT CALLBACK receive(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_QUERYENDSESSION || msg == WM_ENDSESSION || msg == WM_CLOSE) puts("unexpected quit");
    if (msg == WM_TIMER) ExitProcess(6);
    if (msg != WM_APP + 1 && msg != WM_APP + 2) return DefWindowProcW(h, msg, wp, lp);
    printf("%c %04x %04x %04x %04x\n", msg == WM_APP + 1 ? 'a' : 'b', LOWORD(wp), HIWORD(wp), LOWORD(lp), HIWORD(lp));
    if (msg == WM_APP + 1) {
        if (lp == WM_RBUTTONUP) ExitProcess(0);
        if (lp == WM_LBUTTONUP) {
            b.uFlags = NIF_GUID | NIF_TIP | NIF_STATE | NIF_SHOWTIP | NIF_INFO;
            b.dwState = 0;
            lstrcpyW(b.szTip, L"shown");
            lstrcpyW(b.szInfo, L"test");
            change(NIM_MODIFY);
            b.uFlags = NIF_GUID;
            b.uVersion = NOTIFYICON_VERSION;
            change(NIM_SETVERSION);
            puts("shown");
        }
    } else if (lp == WM_LBUTTONDBLCLK) {
        b.uVersion = NOTIFYICON_VERSION_4;
        change(NIM_SETVERSION);
        puts("v4");
    } else if (LOWORD(lp) == WM_CONTEXTMENU) {
        // 文档「TrackPopupMenu」：主人先到前台，回来补 WM_NULL。
        POINT p;
        HMENU menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, 1, L"Choose");
        GetCursorPos(&p);
        printf("popup %ld %ld front=%d\n", p.x, p.y, !!SetForegroundWindow(h));
        int choice = TrackPopupMenu(menu, TPM_RETURNCMD, p.x, p.y, 0, h, NULL);
        PostMessageW(h, WM_NULL, 0, 0);
        DestroyMenu(menu);
        change(NIM_DELETE);
        printf("closed %d\n", choice);
    }
    return 0;
}

int main(int argc, char **argv) {
    WNDCLASSW wc = {0};
    MSG m;
    setbuf(stdout, NULL);
    wc.lpfnWndProc = receive;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"TrayStage";
    if (!RegisterClassW(&wc)) return 2;
    a.cbSize = sizeof(a);
    a.hWnd = CreateWindowW(wc.lpszClassName, L"", 0, 0, 0, 10, 10, NULL, NULL, wc.hInstance, NULL);
    if (!a.hWnd || !SetTimer(a.hWnd, 1, 60000, NULL)) return 3;
    if (argc > 1 && !lstrcmpA(argv[1], "empty")) {
        puts("empty");
        Sleep(2000);
        return 0;
    }
    a.uID = 0x1234002a;
    a.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    a.uCallbackMessage = WM_APP + 1;
    a.hIcon = LoadIconW(NULL, MAKEINTRESOURCEW(32512));
    lstrcpyW(a.szTip, L"first");
    if (!Shell_NotifyIconW(NIM_ADD, &a)) return 4;
    b = a;
    b.uCallbackMessage++;
    b.guidItem.Data1 = 123;
    b.uFlags |= NIF_GUID | NIF_STATE;
    b.dwState = b.dwStateMask = NIS_HIDDEN;
    lstrcpyW(b.szTip, L"second");
    change(NIM_ADD);
    puts("ready");
    while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m);
    return 7;
}
