/* SPDX-License-Identifier: MIT
 * 建窗口时父窗口给的是 GetDesktopWindow()（文档「CreateWindowExW」只说了消息窗口的 HWND_MESSAGE）：弹窗、普通窗口、子窗口各成什么样，
 * 谁是父窗口、主人，CREATESTRUCT 里写的是谁，位置从哪算，收不收桌面那些要转给父窗口的消息；再把主人改成桌面，把别的窗口的孩子挪过去。
 * Chromium 关窗口时先建一个这样的弹窗，把还要用的孩子挪过去，建不出来它就自己停掉。
 * 后面 style_* 是 WS_CHILD、WS_POPUP 都没给的窗口（文档「Window Styles」：WS_OVERLAPPED 就是 0，有标题栏和边框），记下的样式、边框多厚；
 * family_* 是桌面的孩子、孙子问桌面。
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
/* CREATESTRUCT 里的、WM_NCCREATE 时窗口上的、建好以后的样式，客户区离窗口左上角、右下角多远 */
static DWORD at_create[4], told[2];
static LRESULT CALLBACK style_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_NCCREATE) { CREATESTRUCTW *c = (void *)lp; at_create[0] = c->style; at_create[1] = c->dwExStyle; at_create[2] = GetWindowLongW(w, GWL_STYLE); at_create[3] = GetWindowLongW(w, GWL_EXSTYLE); }
    if (m == WM_STYLECHANGING && (int)wp == GWL_STYLE) told[0] = ((STYLESTRUCT *)lp)->styleNew;
    if (m == WM_STYLECHANGED && (int)wp == GWL_STYLE) told[1] = ((STYLESTRUCT *)lp)->styleNew;
    return DefWindowProcW(w, m, wp, lp);
}
/* 建好的窗口改成几种样式：读回来的（窗口过程在 WM_STYLECHANGING、WM_STYLECHANGED 里看到的） */
static void restyle(const char *name, DWORD style, HWND parent)
{
    static const DWORD to[] = { 0, WS_POPUP, WS_CHILD, WS_CHILD | WS_POPUP, WS_BORDER }; char all[300] = "", full[40]; sprintf(full, "restyle_%s", name);
    for (int i = 0; i < 5; i++) { HWND w = CreateWindowExW(0, L"dps", L"x", style, 30, 40, 200, 100, parent, NULL, GetModuleHandleW(NULL), NULL); told[0] = told[1] = 0xdead; SetWindowLongW(w, GWL_STYLE, to[i]);
        sprintf(all + strlen(all), " %lx:%lx(%lx,%lx)", to[i], (DWORD)GetWindowLongW(w, GWL_STYLE), told[0], told[1]); DestroyWindow(w); }
    ANS(full, "%s", all + 1);
}
static HWND style_of(const char *name, DWORD style, DWORD ex, HWND parent)
{
    char full[40]; sprintf(full, "style_%s", name); HWND w = CreateWindowExW(ex, L"dps", L"x", style, 30, 40, 200, 100, parent, NULL, GetModuleHandleW(NULL), NULL); RECT r = { 0 }, c = { 0 }; POINT p = { 0, 0 };
    if (!w) { ANS(full, "none"); return w; } GetWindowRect(w, &r); GetClientRect(w, &c); ClientToScreen(w, &p);
    ANS(full, "cs=%lx,%lx nc=%lx,%lx now=%lx,%lx edges=%ld,%ld,%ld,%ld", at_create[0], at_create[1], at_create[2], at_create[3], (DWORD)GetWindowLongW(w, GWL_STYLE), (DWORD)GetWindowLongW(w, GWL_EXSTYLE),
        p.x - r.left, p.y - r.top, r.right - p.x - c.right, r.bottom - p.y - c.bottom); return w;
}
static void family(const char *name, HWND w, HWND parent)
{
    char full[40]; sprintf(full, "family_%s", name);
    ANS(full, "child=%d,%d parent=%s anc=%s,%s,%s", IsChild(desk, w), IsChild(parent, w), who(GetParent(w), w), who(GetAncestor(w, GA_PARENT), w), who(GetAncestor(w, GA_ROOT), w), who(GetAncestor(w, GA_ROOTOWNER), w));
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
    c.lpfnWndProc = style_proc; c.lpszClassName = L"dps"; RegisterClassW(&c);
    static const struct { const char *name; DWORD style, ex; } styles[] = {
        { "0", 0, 0 }, { "border", WS_BORDER, 0 }, { "dlgframe", WS_DLGFRAME, 0 }, { "thick", WS_THICKFRAME, 0 }, { "sysmenu", WS_SYSMENU, 0 }, { "minimizebox", WS_MINIMIZEBOX, 0 }, { "disabled", WS_DISABLED, 0 },
        { "vscroll", WS_VSCROLL, 0 }, { "low", 0x3f, 0 }, { "tool", 0, WS_EX_TOOLWINDOW }, { "layered", 0, WS_EX_LAYERED }, { "clientedge", 0, WS_EX_CLIENTEDGE }, { "topmost_noactivate", 0, WS_EX_TOPMOST | WS_EX_NOACTIVATE },
        { "popup", WS_POPUP, 0 }, { "popup_border", WS_POPUP | WS_BORDER, 0 } };
    for (int i = 0; i < 15; i++) DestroyWindow(style_of(styles[i].name, styles[i].style, styles[i].ex, NULL));
    DestroyWindow(style_of("visible", WS_VISIBLE, 0, NULL)); DestroyWindow(style_of("message", 0, 0, HWND_MESSAGE)); DestroyWindow(style_of("message_popup", WS_POPUP, 0, HWND_MESSAGE));
    top = style_of("owner", 0, 0, NULL); w = style_of("owned", 0, 0, top); DestroyWindow(w);
    SetLastError(77); LONG before = SetWindowLongW(top, GWL_STYLE, 0); ANS("style_set_0", "was=%lx now=%lx", before, (DWORD)GetWindowLongW(top, GWL_STYLE)); DestroyWindow(top);
    /* 桌面的孩子、孙子 */
    top = CreateWindowExW(0, L"dp", L"", WS_CHILD, 0, 0, 90, 90, desk, NULL, c.hInstance, NULL); kid = CreateWindowExW(0, L"dp", L"", WS_CHILD, 0, 0, 50, 50, top, NULL, c.hInstance, NULL);
    family("desk_child", top, desk); family("desk_grandchild", kid, top);
    w = CreateWindowExW(0, L"dp", L"", WS_POPUP, 0, 0, 50, 50, kid, NULL, c.hInstance, NULL); family("owned_by_grandchild", w, kid); ANS("family_owner", "%d", GetWindow(w, GW_OWNER) == top); DestroyWindow(w); DestroyWindow(top);
    top = CreateWindowExW(0, L"dp", L"", WS_OVERLAPPEDWINDOW, 0, 0, 90, 90, NULL, NULL, c.hInstance, NULL); kid = CreateWindowExW(0, L"dp", L"", WS_CHILD, 0, 0, 50, 50, top, NULL, c.hInstance, NULL);
    family("top", top, desk); family("kid", kid, top); ANS("family_desk_itself", "%d %d", IsChild(desk, desk), IsChild(top, desk));
    w = CreateWindowExW(0, L"dp", L"", WS_POPUP, 0, 0, 50, 50, kid, NULL, c.hInstance, NULL); ANS("family_owned_by_kid", "top=%d kid=%d parent=%d root=%d", GetWindow(w, GW_OWNER) == top, GetWindow(w, GW_OWNER) == kid, GetParent(w) == top, GetAncestor(w, GA_ROOTOWNER) == top); DestroyWindow(w);
    restyle("top", 0, NULL); restyle("popup", WS_POPUP, NULL); restyle("child", WS_CHILD, top); restyle("desk_child", WS_CHILD, desk); restyle("message", 0, HWND_MESSAGE);
    SetWindowLongW(top, GWL_STYLE, WS_CHILD); family("top_made_child", top, desk); family("kid_of_made_child", kid, top); DestroyWindow(top);
    return 0;
}
