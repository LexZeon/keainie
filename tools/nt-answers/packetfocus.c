/* SPDX-License-Identifier: MIT
 * 据 PK/peeked、Window/accel_typeahead 和微软 TranslateMessage、PeekMessageW。
 * 只看按下，翻译，焦点从父窗换到子窗。按父窗取时各来几条，顺序如何？
 * 只在隔离桌面运行，全程不要碰键鼠。链接 -luser32。 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>

int main(void)
{
    WNDCLASSW wc = {0};
    MSG m;
    INPUT in[2] = {0};
    int result = 1;
    wc.lpfnWndProc = DefWindowProcW;
    wc.lpszClassName = L"PacketFocus";
    if (!RegisterClassW(&wc)) return 1;
    HWND p = CreateWindowW(wc.lpszClassName, L"", WS_POPUP | WS_VISIBLE,
                           50, 50, 100, 100, NULL, NULL, NULL, NULL);
    if (!p) return 1;
    HWND c = CreateWindowW(wc.lpszClassName, L"", WS_CHILD | WS_VISIBLE,
                           0, 0, 20, 20, p, NULL, NULL, NULL);
    if (!c) goto done;
    SetForegroundWindow(p);
    SetFocus(p);
    for (int i = 0; i < 20; ++i) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    }
    if (GetForegroundWindow() != p || GetFocus() != p) goto done;
    in[0].type = INPUT_KEYBOARD;
    in[0].ki.wScan = 0x4e2d;
    in[0].ki.dwFlags = KEYEVENTF_UNICODE;
    in[1] = in[0];
    in[1].ki.dwFlags |= KEYEVENTF_KEYUP;
    if (SendInput(2, in, sizeof(INPUT)) != 2) goto done;
    int i;
    for (i = 0; i < 80 && !PeekMessageW(&m, p, WM_KEYFIRST, WM_KEYLAST, PM_NOREMOVE); ++i) Sleep(5);
    if (i == 80 || m.hwnd != p || m.message != WM_KEYDOWN || m.wParam != VK_PACKET) goto done;
    if (!TranslateMessage(&m)) goto done;
    SetFocus(c);
    if (GetFocus() != c) goto done;
    printf("PacketFocus/parent\t");
    for (int n = 0, idle = 0; n < 8 && idle < 40;) {
        if (!PeekMessageW(&m, p, WM_KEYFIRST, WM_KEYLAST, PM_REMOVE)) {
            ++idle;
            Sleep(5);
            continue;
        }
        printf("%s%c:%x,%x", n ? " " : "", m.hwnd == p ? 'P' : m.hwnd == c ? 'C' : '?',
               m.message, (UINT)m.wParam);
        ++n;
        idle = 0;
    }
    puts("");
    result = 0;
done:
    DestroyWindow(p);
    return result;
}
