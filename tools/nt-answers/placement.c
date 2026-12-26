// SPDX-License-Identifier: MIT
/* GetWindowPlacement、SetWindowPlacement 怎么看、怎么写 length，和藏着的弹出窗口照它改大小。
 * 文档「WINDOWPLACEMENT」说调用以前要把 length 填成 sizeof(WINDOWPLACEMENT)，不然会失败；可有的程序不填就拿来用
 * （从 GetWindowPlacement 拿到、改了位置、原样交给 SetWindowPlacement）。以前窗口卷里问 length 的那一行（w_fullscreen.h 的
 * placement_length）先把它清成 0 才打印，看不出系统写没写，这里另问一遍。
 *
 * 编：x86_64-w64-mingw32-gcc -O1 -o placement.exe placement.c -luser32 */
#include <stdio.h>
#include <string.h>
#include <windows.h>

static LONG sizes, changes;

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_SIZE) sizes++;
    if (m == WM_WINDOWPOSCHANGED) changes++;
    return DefWindowProcW(w, m, a, b);
}

static void rect(const char *name, HWND w)
{
    RECT r, c;
    GetWindowRect(w, &r); GetClientRect(w, &c);
    printf("%s\twindow=%ld,%ld,%ldx%ld client=%ldx%ld visible=%d size=%ld pos=%ld\n", name, r.left, r.top, r.right - r.left,
           r.bottom - r.top, c.right, c.bottom, IsWindowVisible(w) != 0, sizes, changes);
    sizes = changes = 0;
}

/* 拿到的 length：先填 `before` */
static void get(const char *name, HWND w, UINT before)
{
    WINDOWPLACEMENT p;
    BOOL ok;
    memset(&p, 0x5a, sizeof(p));
    p.length = before;
    SetLastError(0);
    ok = GetWindowPlacement(w, &p);
    printf("get_%s\tok=%d err=%lu length=%#x flags=%#x show=%#x normal=%ld,%ld,%ld,%ld\n", name, ok, GetLastError(), p.length, p.flags,
           p.showCmd, p.rcNormalPosition.left, p.rcNormalPosition.top, p.rcNormalPosition.right, p.rcNormalPosition.bottom);
}

/* 改成 `cx`×`cy`，length 填 `length`，showCmd 填 `show` */
static void set(const char *name, HWND w, UINT length, UINT show, int cx, int cy)
{
    WINDOWPLACEMENT p = {sizeof(p)};
    BOOL ok;
    char line[64];
    GetWindowPlacement(w, &p);
    p.length = length;
    p.showCmd = show;
    p.rcNormalPosition.right = p.rcNormalPosition.left + cx;
    p.rcNormalPosition.bottom = p.rcNormalPosition.top + cy;
    sizes = changes = 0;
    SetLastError(0);
    ok = SetWindowPlacement(w, &p);
    printf("set_%s\tok=%d err=%lu\n", name, ok, GetLastError());
    snprintf(line, sizeof(line), "set_%s_after", name);
    rect(line, w);
}

int main(void)
{
    WNDCLASSW c = {0};
    WINDOWPLACEMENT p;
    HWND w, popup;
    BOOL ok;

    c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(0); c.lpszClassName = L"kq_placement";
    RegisterClassW(&c);
    w = CreateWindowExW(0, c.lpszClassName, L"", WS_OVERLAPPEDWINDOW, 40, 50, 300, 200, 0, 0, c.hInstance, 0);
    get("0", w, 0);
    get("44", w, sizeof(p));
    get("43", w, sizeof(p) - 1);
    get("45", w, sizeof(p) + 1);
    get("4", w, 4);
    get("big", w, 0x7fffffff);
    get("no_window", (HWND)0x7654, 0);

    set("44", w, sizeof(p), SW_HIDE, 310, 210);
    set("0", w, 0, SW_HIDE, 320, 220);
    set("43", w, sizeof(p) - 1, SW_HIDE, 330, 230);
    set("45", w, sizeof(p) + 1, SW_HIDE, 340, 240);
    set("big", w, 0x7fffffff, SW_HIDE, 350, 250);

    /* 弹出的窗口，大小都给 CW_USEDEFAULT：没有大小，照拿到的改 */
    popup = CreateWindowExW(WS_EX_TOOLWINDOW, c.lpszClassName, L"", WS_POPUP | WS_CLIPSIBLINGS | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT,
                            CW_USEDEFAULT, CW_USEDEFAULT, 0, 0, c.hInstance, 0);
    rect("popup", popup);
    SetWindowPos(popup, 0, 109, 158, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    rect("popup_moved", popup);
    memset(&p, 0, sizeof(p));
    GetWindowPlacement(popup, &p);
    p.rcNormalPosition.right = p.rcNormalPosition.left + 180;
    p.rcNormalPosition.bottom = p.rcNormalPosition.top + 90;
    p.showCmd = SW_HIDE;
    SetLastError(0);
    ok = SetWindowPlacement(popup, &p);
    printf("popup_from_got\tok=%d err=%lu\n", ok, GetLastError());
    rect("popup_from_got_after", popup);
    ShowWindow(popup, SW_SHOWNOACTIVATE);
    rect("popup_shown", popup);
    memset(&p, 0, sizeof(p));
    GetWindowPlacement(popup, &p);
    p.rcNormalPosition.right = p.rcNormalPosition.left + 200;
    p.showCmd = SW_SHOWNOACTIVATE;
    SetLastError(0);
    ok = SetWindowPlacement(popup, &p);
    printf("popup_shown_from_got\tok=%d err=%lu\n", ok, GetLastError());
    rect("popup_shown_from_got_after", popup);
    return 0;
}
