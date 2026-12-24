/* SPDX-License-Identifier: MIT
 * 样式里的 WS_SYSMENU 建好以后又改了，GetSystemMenu 答什么（文档「GetSystemMenu」没说）。自己画标题栏的程序会去掉这一位，
 * 再拿窗口菜单里「关闭」那一项灰没灰当作能不能关（Electron 的窗口就是），答不出来就关不掉。
 * 每行一个答案：SY/<题>\t<答案>；first 是第一回要到的那个菜单，none 是 0。
 * 库：-luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define ANS(name, ...) do { printf("SY/%s\t", name); printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)
static const DWORD full = WS_OVERLAPPEDWINDOW, bare = WS_OVERLAPPEDWINDOW & ~WS_SYSMENU;
static HWND make(const WCHAR *class, DWORD style) { return CreateWindowExW(0, class, L"sysmenu", style, 50, 50, 400, 300, NULL, NULL, GetModuleHandleW(NULL), NULL); }
static void style(HWND w, DWORD to, BOOL frame) { SetWindowLongW(w, GWL_STYLE, to | (GetWindowLongW(w, GWL_STYLE) & WS_VISIBLE)); if (frame) SetWindowPos(w, NULL, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
/* 菜单是哪个、几项、「关闭」的状态 */
static const char *what(HMENU m, HMENU first)
{
    static char b[4][160]; static int n; char *o = b[n = (n + 1) & 3]; MENUITEMINFOW i; memset(&i, 0, sizeof i); i.cbSize = sizeof i; i.fMask = MIIM_STATE;
    if (!m) return "none";
    BOOL ok = GetMenuItemInfoW(m, SC_CLOSE, FALSE, &i);
    sprintf(o, "%s n=%d close=%d:%x", !first ? "some" : m == first ? "first" : "other", GetMenuItemCount(m), ok, i.fState); return o;
}
static const char *ask(HWND w, BOOL revert, HMENU first) { static char b[4][200]; static int n; char *o = b[n = (n + 1) & 3]; SetLastError(77); HMENU m = GetSystemMenu(w, revert); DWORD e = GetLastError(); sprintf(o, "%s e=%lu", what(m, first), e); return o; }
int main(void)
{
    WNDCLASSW c = { 0 }; HWND w; HMENU first; int i;
    c.lpfnWndProc = DefWindowProcW; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"sy"; RegisterClassW(&c);
    c.lpszClassName = L"sy_noclose"; c.style = CS_NOCLOSE; RegisterClassW(&c);
    w = make(L"sy", bare); ANS("born_bare", "%s", ask(w, FALSE, 0)); ANS("born_bare_revert", "%s", ask(w, TRUE, 0)); ANS("born_bare_after", "%s", ask(w, FALSE, 0));
    style(w, full, TRUE); ANS("bare_then_added", "%s", ask(w, FALSE, 0)); DestroyWindow(w);
    for (i = 0; i < 2; i++) { /* 去掉以前要过没有 */
        char n[64]; const char *k = i ? "unasked" : "asked";
        w = make(L"sy", full); first = i ? 0 : GetSystemMenu(w, FALSE); if (first) ANS("has", "%s", what(first, first));
        style(w, bare, FALSE); sprintf(n, "%s_removed_style_only", k); ANS(n, "%s", ask(w, FALSE, first));
        style(w, bare, TRUE); sprintf(n, "%s_removed", k); ANS(n, "%s", ask(w, FALSE, first));
        ShowWindow(w, SW_SHOW); sprintf(n, "%s_removed_shown", k); ANS(n, "%s", ask(w, FALSE, first));
        sprintf(n, "%s_removed_alive", k); ANS(n, "%d", first ? IsMenu(first) : -1);
        sprintf(n, "%s_removed_revert", k); ANS(n, "%s", ask(w, TRUE, first)); sprintf(n, "%s_removed_revert_alive", k); ANS(n, "%d", first ? IsMenu(first) : -1);
        sprintf(n, "%s_removed_after_revert", k); ANS(n, "%s", ask(w, FALSE, first));
        style(w, full, TRUE); sprintf(n, "%s_back", k); ANS(n, "%s", ask(w, FALSE, first)); DestroyWindow(w);
        sprintf(n, "%s_destroyed_alive", k); ANS(n, "%d", first ? IsMenu(first) : -1);
    }
    /* 去掉以后改「关闭」那一项，回来还记不记得 */
    w = make(L"sy", full); first = GetSystemMenu(w, FALSE); style(w, bare, TRUE);
    ANS("gray_while_bare", "%d", (int)EnableMenuItem(first, SC_CLOSE, MF_BYCOMMAND | MF_GRAYED)); ANS("gray_while_bare_ask", "%s", ask(w, FALSE, first));
    style(w, full, TRUE); ANS("gray_then_back", "%s", ask(w, FALSE, first)); DestroyWindow(w);
    /* 没有标题栏、没有最大最小、只去掉别的位 */
    w = make(L"sy", full); first = GetSystemMenu(w, FALSE); style(w, WS_POPUP, TRUE); ANS("to_popup", "%s", ask(w, FALSE, first)); DestroyWindow(w);
    w = make(L"sy", WS_POPUP | WS_SYSMENU); first = GetSystemMenu(w, FALSE); ANS("popup_has", "%s", what(first, first)); style(w, WS_POPUP, TRUE); ANS("popup_removed", "%s", ask(w, FALSE, first)); DestroyWindow(w);
    w = make(L"sy_noclose", full); first = GetSystemMenu(w, FALSE); ANS("noclose_has", "%s", what(first, first)); style(w, bare, TRUE); ANS("noclose_removed", "%s", ask(w, FALSE, first)); DestroyWindow(w);
    /* 样式里没有这一位，命令照样管用吗 */
    w = make(L"sy", full); GetSystemMenu(w, FALSE); style(w, bare, TRUE); SendMessageW(w, WM_SYSCOMMAND, SC_CLOSE, 0); ANS("removed_sc_close", "%d", IsWindow(w)); if (IsWindow(w)) DestroyWindow(w);
    w = make(L"sy", bare); SendMessageW(w, WM_SYSCOMMAND, SC_CLOSE, 0); ANS("born_bare_sc_close", "%d", IsWindow(w)); if (IsWindow(w)) DestroyWindow(w);
    return 0;
}
