/* SPDX-License-Identifier: MIT
 * 据微软 SetWindowLongW、SetWindowPos、WM_NCCALCSIZE 和真机 Restyle/nocaption_pump。
 * 去标题栏，留粗边框。取消息前后客户区变不变？和系统菜单、弹窗样式有没有关系？
 * 每组最后都明确要求重算边框。只在隔离的桌面跑。库：-luser32 */
#include <windows.h>
#include <stdio.h>

static unsigned changing, calc, changed, sized;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_WINDOWPOSCHANGING) changing++;
    if (m == WM_NCCALCSIZE) calc++;
    if (m == WM_WINDOWPOSCHANGED) changed++;
    if (m == WM_SIZE) sized++;
    return DefWindowProcW(h, m, w, l);
}

static void pump(void)
{
    MSG msg;
    for (int i = 0; i < 4; i++) {
        Sleep(10);
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
    }
}

/* 窗口左上角到客户区左上角的距离、客户区大小，再记上次读数以来的消息数。 */
static int sample(HWND h, const char *when)
{
    RECT w, c;
    POINT p = {0, 0};
    if (!GetWindowRect(h, &w) || !GetClientRect(h, &c) || !ClientToScreen(h, &p)) return 0;
    printf(" %s=%ld,%ld+%ldx%ld/%u,%u,%u,%u", when, p.x - w.left, p.y - w.top,
           c.right, c.bottom, changing, calc, changed, sized);
    changing = calc = changed = sized = 0;
    return 1;
}

static int one(const char *name, DWORD from, DWORD to, int move)
{
    UINT flags = SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER;
    HWND h = CreateWindowExW(0, L"Reframe", L"", from, 100, 80, 420, 330,
                             NULL, NULL, GetModuleHandleW(NULL), NULL);
    if (!h) return 0;
    ShowWindow(h, SW_SHOWNA);
    pump();
    changing = calc = changed = sized = 0;
    printf("Reframe/%s_%s\t", name, move ? "shift" : "pump");
    int ok = sample(h, "start") && SetWindowLongW(h, GWL_STYLE, (LONG)(to | WS_VISIBLE))
        && sample(h, "styled") && (!move || SetWindowPos(h, NULL, 160, 110, 0, 0, flags));
    pump();
    ok = ok && sample(h, "later")
        && SetWindowPos(h, NULL, 0, 0, 0, 0, flags | SWP_NOMOVE | SWP_FRAMECHANGED)
        && sample(h, "frame");
    putchar('\n');
    DestroyWindow(h);
    return ok;
}

int main(void)
{
    WNDCLASSW c = {0};
    c.lpfnWndProc = proc;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"Reframe";
    if (!RegisterClassW(&c)) return 1;
    const DWORD plain = WS_OVERLAPPEDWINDOW & ~WS_SYSMENU;
    const DWORD thick = plain & ~WS_CAPTION;
    for (int move = 0; move <= 1; move++) {
        if (!one("plain", plain, thick, move)
            || !one("menu", WS_OVERLAPPEDWINDOW, thick | WS_SYSMENU, move)
            || !one("drop_menu", WS_OVERLAPPEDWINDOW, thick, move)
            || !one("border", plain, thick | WS_BORDER, move)
            || !one("dialog", plain, thick | WS_DLGFRAME, move)
            || !one("popup_thick", plain, WS_POPUP | WS_THICKFRAME, move)
            || !one("popup", plain, WS_POPUP, move)
            || !one("add_thick", WS_CAPTION, WS_THICKFRAME, move)
            || !one("thick_none", WS_POPUP | WS_THICKFRAME, WS_POPUP, move)
            || !one("thick_border", WS_POPUP | WS_THICKFRAME, WS_POPUP | WS_BORDER, move)
            || !one("caption_none", WS_CAPTION, WS_POPUP, move)
            || !one("caption_border", WS_CAPTION, WS_BORDER, move)
            || !one("dialog_none", WS_POPUP | WS_DLGFRAME, WS_POPUP, move)
            || !one("none_thick", WS_POPUP, WS_POPUP | WS_THICKFRAME, move)
            || !one("none_caption", WS_POPUP, WS_POPUP | WS_CAPTION, move)) return 1;
    }
    return 0;
}
