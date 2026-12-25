/* SPDX-License-Identifier: MIT
 * 有键盘焦点的子窗口藏了、没了，焦点归谁、收哪些消息（文档「SetFocus」「DestroyWindow」「ShowWindow」没说）。
 * 每行 Focus/<题>\t<答案>；消息写成 窗口:消息(wParam 是窗口的写它)。库：-luser32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND top, mid, kid;
static char logs[4000];
static int used;
static const char *who(HWND w) { return !w ? "0" : w == top ? "t" : w == mid ? "m" : w == kid ? "k" : "?"; }

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_SETFOCUS || m == WM_KILLFOCUS) used += sprintf(logs + used, " %s:%04x(%s)", who(w), m, who((HWND)a));
    if (m == WM_SHOWWINDOW || m == WM_DESTROY || m == WM_NCDESTROY || m == WM_ENABLE) used += sprintf(logs + used, " %s:%04x", who(w), m);
    if (m == WM_WINDOWPOSCHANGED) used += sprintf(logs + used, " %s:%04x", who(w), m);
    return DefWindowProcW(w, m, a, b);
}
static HWND make(HWND parent, DWORD style, int x, int y, int cx, int cy)
{
    return CreateWindowExW(0, L"KeainieFocusGone", L"f", style, x, y, cx, cy, parent, NULL, GetModuleHandleW(NULL), NULL);
}
static void begin(const char *name)
{
    if (mid) DestroyWindow(mid);
    mid = make(top, WS_CHILD | WS_VISIBLE, 0, 0, 100, 100);
    kid = make(mid, WS_CHILD | WS_VISIBLE, 5, 5, 30, 30);
    SetFocus(kid);
    printf("Focus/%s\tat=%s", name, who(GetFocus()));
    used = 0, logs[0] = 0;
}
static void end(void) { printf(" msgs:%s focus=%s active=%s\n", used ? logs : " -", who(GetFocus()), who(GetActiveWindow())); fflush(stdout); }

int main(void)
{
    WNDCLASSW wc;
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieFocusGone";
    RegisterClassW(&wc);
    top = make(NULL, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 300, 200);
    SetForegroundWindow(top);
    begin("hide"); ShowWindow(kid, SW_HIDE); end();
    begin("hide_pos"); SetWindowPos(kid, NULL, 0, 0, 0, 0, SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); end();
    begin("hide_parent"); ShowWindow(mid, SW_HIDE); end();
    begin("destroy"); DestroyWindow(kid); kid = NULL; end();
    begin("destroy_parent"); DestroyWindow(mid); kid = mid = NULL; end();
    begin("destroy_hidden"); ShowWindow(kid, SW_HIDE); SetFocus(kid); used = 0, logs[0] = 0; DestroyWindow(kid); kid = NULL; end();
    begin("disable_parent"); EnableWindow(mid, FALSE); end();
    begin("disabled_parent_destroy"); EnableWindow(mid, FALSE); SetFocus(kid); used = 0, logs[0] = 0; DestroyWindow(kid); kid = NULL; end();
    begin("orphan"); SetParent(kid, NULL); end();
    DestroyWindow(kid);
    kid = NULL;
    begin("top_hide"); ShowWindow(top, SW_HIDE); end();
    ShowWindow(top, SW_SHOW);
    begin("top_destroy"); DestroyWindow(top); end();
    return 0;
}
