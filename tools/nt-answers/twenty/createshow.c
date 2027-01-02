/* SPDX-License-Identifier: MIT
 * 建窗口时说了要显示，途中（WM_NCCREATE、WM_CREATE、WM_SIZE）又自己动了样式、位置、显示，最后亮不亮、激活不激活；
 * 没亮着的窗口要焦点、要激活又怎样。WinUI 3 的窗口就是建的途中把「显示」摘掉，等程序叫 Activate 才亮。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { AT_NCCREATE = 1, AT_CREATE, AT_SIZE };
enum { NONE, STYLE_OFF, STYLE_OFF_FRAME, STYLE_SAME, POS_HIDE, SHOW_HIDE, POS_ACTIVATE, SHOW_SHOW, POS_SHOW, STYLE_ON, SHOW_MIN, STYLE_OFF_ON };
static int at, what, creating, quiet;
static HWND top, kid;

static const char *who(HWND w) { return !w ? "-" : w == top ? "top" : w == kid ? "kid" : "other"; }
static void act(HWND w)
{
    LONG s = GetWindowLongA(w, GWL_STYLE);
    printf("  [%s", s & WS_VISIBLE ? "visible" : "hidden");
    quiet = 1;
    switch (what) {
    case STYLE_OFF: case STYLE_OFF_FRAME: case STYLE_OFF_ON: SetWindowLongA(w, GWL_STYLE, s & ~WS_VISIBLE);
        if (what == STYLE_OFF_FRAME) SetWindowPos(w, 0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        if (what == STYLE_OFF_ON) SetWindowLongA(w, GWL_STYLE, s | WS_VISIBLE);
        break;
    case STYLE_SAME: SetWindowLongA(w, GWL_STYLE, s); break;
    case STYLE_ON: SetWindowLongA(w, GWL_STYLE, s | WS_VISIBLE); break;
    case POS_HIDE: SetWindowPos(w, 0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW); break;
    case POS_ACTIVATE: SetWindowPos(w, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); break;
    case POS_SHOW: SetWindowPos(w, 0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW); break;
    case SHOW_HIDE: ShowWindow(w, SW_HIDE); break;
    case SHOW_SHOW: ShowWindow(w, SW_SHOW); break;
    case SHOW_MIN: ShowWindow(w, SW_SHOWMINNOACTIVE); break;
    }
    quiet = 0;
    printf(" -> %s active %s]\n", GetWindowLongA(w, GWL_STYLE) & WS_VISIBLE ? "visible" : "hidden", who(GetActiveWindow()));
}
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM l)
{
    const char *n = NULL; LRESULT r; int when = m == WM_NCCREATE ? AT_NCCREATE : m == WM_CREATE ? AT_CREATE : m == WM_SIZE ? AT_SIZE : 0;
    if (m == WM_NCCREATE) { if (((CREATESTRUCTA *)l)->hwndParent && top) kid = w; else top = w; }
    switch (m) {
    case WM_NCCREATE: n = "nccreate"; break; case WM_CREATE: n = "create"; break; case WM_SHOWWINDOW: n = "showwindow"; break;
    case WM_ACTIVATE: n = "activate"; a = LOWORD(a); break; case WM_ACTIVATEAPP: n = "activateapp"; break; case WM_NCACTIVATE: n = "ncactivate"; break;
    case WM_SETFOCUS: n = "setfocus"; a = 0; break; case WM_KILLFOCUS: n = "killfocus"; a = 0; break; case WM_SIZE: n = "size"; break;
    case WM_WINDOWPOSCHANGING: n = "poschanging"; a = ((WINDOWPOS *)l)->flags & 0x7ff; break; case WM_WINDOWPOSCHANGED: n = "poschanged"; a = ((WINDOWPOS *)l)->flags & 0x7ff; break;
    case WM_QUERYNEWPALETTE: n = NULL; break; case WM_CHILDACTIVATE: n = "childactivate"; break; }
    if (n && !quiet) printf("  %s %s %x%s\n", who(w), n, (unsigned)a, when && !(GetWindowLongA(w, GWL_STYLE) & WS_VISIBLE) ? " hidden" : "");
    if (creating && when == at && w == (creating == 2 ? kid : top)) { at = -1; if (m == WM_NCCREATE) { r = DefWindowProcA(w, m, a, l); act(w); return r; } act(w); }
    if (m == WM_ACTIVATE || m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED) return m == WM_WINDOWPOSCHANGED ? DefWindowProcA(w, m, 0, l) : 0;
    return DefWindowProcA(w, m, a, l);
}
static void state(const char *s)
{
    printf("  = %s visible %d active %s focus %s front %s\n", s, top && IsWindowVisible(top) ? 1 : 0, who(GetActiveWindow()), who(GetFocus()), who(GetForegroundWindow()));
}
static void done(void) { quiet = 1; if (top) DestroyWindow(top); top = kid = 0; quiet = 0; }
static void create(const char *name, DWORD style, int when, int does)
{
    HWND w; at = when; what = does; creating = 1; top = kid = 0;
    printf("-- %s\n", name);
    w = CreateWindowExA(0, "createshow", "t", style, 60, 60, 300, 200, 0, 0, 0, 0); creating = 0;
    top = w; state("created"); ShowWindow(w, SW_SHOW); state("shown"); SetActiveWindow(w); state("activated"); done();
}
static void parent(DWORD style)
{
    quiet = 1; top = CreateWindowExA(0, "createshow", "t", style, 60, 60, 300, 200, 0, 0, 0, 0); kid = CreateWindowExA(0, "createshow", "k", WS_CHILD, 0, 0, 50, 50, top, 0, 0, 0); quiet = 0;
}
int main(int argc, char **argv)
{
    WNDCLASSA c = {0}; HWND back, r; const char *k = argc > 1 ? argv[1] : "create"; static const char *const names[] = { "nccreate", "create", "size" }; static const char *const does[] = { "nothing", "style off", "style off, frame", "style same", "pos hide", "hide", "pos activate", "show", "pos show", "style on", "minimize", "style off and on" };
    int i, j; char t[80];
    c.lpfnWndProc = proc; c.lpszClassName = "createshow"; RegisterClassA(&c);
    /* 头一扇窗口照启动参数的来，先用掉；再留一扇亮着的，别的窗口从它手里接激活 */
    quiet = 1; back = CreateWindowExA(0, "createshow", "b", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 200, 200, 0, 0, 0, 0); ShowWindow(back, SW_SHOW); SetForegroundWindow(back); top = 0; quiet = 0;
    if (!strcmp(k, "create")) for (i = 1; i <= 3; i++) for (j = i == 1 ? 0 : 1; j < 12; j++) { if (j == SHOW_MIN && i == 1) continue; sprintf(t, "%s: %s", names[i - 1], does[j]); create(t, WS_OVERLAPPEDWINDOW | WS_VISIBLE, i, j); SetActiveWindow(back); }
    if (!strcmp(k, "hidden")) for (i = 2; i <= 2; i++) for (j = 6; j < 10; j++) { sprintf(t, "not visible, %s: %s", names[i - 1], does[j]); create(t, WS_OVERLAPPEDWINDOW, i, j); SetActiveWindow(back); }
    if (!strcmp(k, "focus")) for (i = 0; i < 7; i++) {
        static const char *const way[] = { "SetFocus kid", "SetFocus top", "SetActiveWindow", "SetForegroundWindow", "SetWindowPos top", "SetWindowPos notopmost", "BringWindowToTop" };
        quiet = 1; SetActiveWindow(back); quiet = 0;
        parent(WS_OVERLAPPEDWINDOW); printf("-- hidden window, %s\n", way[i]); SetLastError(777);
        if (i == 0) { r = SetFocus(kid); printf("  says %s\n", r ? who(r) : "-"); }
        if (i == 1) { r = SetFocus(top); printf("  says %s\n", r ? who(r) : "-"); }
        if (i == 2) { r = SetActiveWindow(top); printf("  says %s\n", r ? who(r) : "-"); }
        if (i == 3) printf("  says %d\n", SetForegroundWindow(top));
        if (i == 4) printf("  says %d\n", SetWindowPos(top, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE));
        if (i == 5) printf("  says %d\n", SetWindowPos(top, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE));
        if (i == 6) printf("  says %d\n", BringWindowToTop(top));
        state("asked"); ShowWindow(top, SW_SHOW); state("shown"); SetActiveWindow(top); state("activated"); done();
    }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
