/* SPDX-License-Identifier: MIT
 * 建窗口时父窗口给的是 GetDesktopWindow()（文档「CreateWindowExW」只说了消息窗口的 HWND_MESSAGE）：弹窗、普通窗口、子窗口各成什么样，
 * 谁是父窗口、主人，CREATESTRUCT 里写的是谁，位置从哪算，收不收桌面那些要转给父窗口的消息；再把主人改成桌面，把别的窗口的孩子挪过去。
 * Chromium 关窗口时先建一个这样的弹窗，把还要用的孩子挪过去，建不出来它就自己停掉。
 * 每行一个答案：DP/<题>\t<答案>。
 * 库：-luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define ANS(name, ...) do { printf("DP/%s\t", name); printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)
static HWND desk, given; static char line[600];
static const char *who(HWND w, HWND self) { return !w ? "0" : w == desk ? "desktop" : w == self ? "self" : w == HWND_MESSAGE ? "message" : "other"; }
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_NCCREATE) { CREATESTRUCTW *c = (void *)lp; given = c->hwndParent; sprintf(line, "cs=%s style=%lx ex=%lx", who(given, w), (DWORD)c->style, c->dwExStyle); }
    return DefWindowProcW(w, m, wp, lp);
}
static void say(const char *name, HWND w, DWORD e)
{
    RECT r = { 0 }; if (!w) { ANS(name, "none e=%lu", e); return; } GetWindowRect(w, &r);
    ANS(name, "%s | parent=%s owner=%s anc=%s,%s,%s style=%lx child=%d rect=%ld,%ld,%ld,%ld vis=%d", line, who(GetParent(w), w), who(GetWindow(w, GW_OWNER), w), who(GetAncestor(w, GA_PARENT), w), who(GetAncestor(w, GA_ROOT), w),
        who(GetAncestor(w, GA_ROOTOWNER), w), (DWORD)GetWindowLongW(w, GWL_STYLE), IsChild(desk, w), r.left, r.top, r.right, r.bottom, IsWindowVisible(w));
}
static HWND make(const char *name, DWORD style, DWORD ex, HWND parent)
{
    *line = 0; SetLastError(77); HWND w = CreateWindowExW(ex, L"dp", L"x", style, 30, 40, 200, 100, parent, NULL, GetModuleHandleW(NULL), NULL); say(name, w, GetLastError()); return w;
}
int main(void)
{
    WNDCLASSW c = { 0 }; HWND w, top, kid; desk = GetDesktopWindow();
    c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"dp"; RegisterClassW(&c);
    DestroyWindow(make("popup", WS_POPUP, 0, desk)); DestroyWindow(make("popup_tool", WS_POPUP, WS_EX_TOOLWINDOW, desk)); DestroyWindow(make("popup_visible", WS_POPUP | WS_VISIBLE, 0, desk));
    DestroyWindow(make("overlapped", WS_OVERLAPPEDWINDOW, 0, desk)); DestroyWindow(make("zero", 0, 0, desk)); DestroyWindow(make("popup_none", WS_POPUP, 0, NULL));
    w = make("child", WS_CHILD, 0, desk); if (w) DestroyWindow(w);
    w = make("child_visible", WS_CHILD | WS_VISIBLE, 0, desk); if (w) DestroyWindow(w);
    w = make("child_popup", WS_CHILD | WS_POPUP, 0, desk); if (w) DestroyWindow(w);
    w = make("child_none", WS_CHILD, 0, NULL); if (w) DestroyWindow(w);
    w = make("low_only", WS_POPUP, 0, (HWND)(ULONG_PTR)(DWORD)(ULONG_PTR)desk); if (w) DestroyWindow(w);
    w = make("low_word", WS_POPUP, 0, (HWND)(ULONG_PTR)LOWORD((ULONG_PTR)desk)); if (w) DestroyWindow(w);
    /* 先是别人的孩子，挪到这样的弹窗里，再挪到桌面，原来的窗口没了它还在 */
    top = CreateWindowExW(0, L"dp", L"top", WS_OVERLAPPEDWINDOW, 100, 100, 300, 200, NULL, NULL, c.hInstance, NULL); kid = CreateWindowExW(0, L"dp", L"kid", WS_CHILD, 5, 6, 50, 40, top, NULL, c.hInstance, NULL);
    w = CreateWindowExW(WS_EX_TOOLWINDOW, L"dp", L"", WS_POPUP, 0, 0, 0, 0, desk, NULL, c.hInstance, NULL);
    SetLastError(77); HWND was = SetParent(kid, w); ANS("move_kid", "was=%s e=%lu now=%d", was == top ? "top" : who(was, kid), GetLastError(), GetParent(kid) == w);
    DestroyWindow(top); ANS("kid_alive", "%d", IsWindow(kid)); DestroyWindow(w); ANS("kid_after", "%d", IsWindow(kid));
    /* 主人改成桌面 */
    top = CreateWindowExW(0, L"dp", L"top", WS_OVERLAPPEDWINDOW, 100, 100, 300, 200, NULL, NULL, c.hInstance, NULL); w = CreateWindowExW(0, L"dp", L"", WS_POPUP, 0, 0, 10, 10, top, NULL, c.hInstance, NULL);
    SetLastError(77); LONG_PTR old = SetWindowLongPtrW(w, GWLP_HWNDPARENT, (LONG_PTR)desk); ANS("owner_to_desktop", "old=%s e=%lu owner=%s parent=%s", (HWND)old == top ? "top" : who((HWND)old, w), GetLastError(), who(GetWindow(w, GW_OWNER), w), who(GetParent(w), w));
    DestroyWindow(top); ANS("owner_to_desktop_alive", "%d", IsWindow(w));
    return 0;
}
