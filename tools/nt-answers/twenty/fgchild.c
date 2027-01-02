/* SPDX-License-Identifier: MIT
 * "SetForegroundWindow", "SetActiveWindow", "SwitchToThisWindow" and "BringWindowToTop" given a window that lives inside another one. */
#include <stdio.h>
#include <windows.h>
typedef void (WINAPI *to_this)(HWND, BOOL);
static HWND top, kid, second, owned, slipped; static char text[2000];
static const char *name_of(HWND w) { return !w ? "-" : w == top ? "top" : w == kid ? "kid" : w == second ? "second" : w == owned ? "owned" : w == slipped ? "slipped" : "other"; }
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp) { char line[60]; line[0] = 0; if (m == WM_ACTIVATE) sprintf(line, " %s:active%d", name_of(w), LOWORD(wp)); else if (m == WM_SETFOCUS) sprintf(line, " %s:focus", name_of(w)); else if (m == WM_KILLFOCUS) sprintf(line, " %s:blur", name_of(w)); strcat(text, line); return DefWindowProcW(w, m, wp, lp); }
static void pump(int ms) { DWORD end = GetTickCount() + ms; MSG m; while ((int)(end - GetTickCount()) > 0) { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); MsgWaitForMultipleObjects(0, 0, 0, 10, QS_ALLINPUT); } }
static void say(const char *what, int r) { DWORD e = GetLastError(); pump(200); printf("%s: %d error %lu, front %s active %s focus %s, got%s\n", what, r, e, name_of(GetForegroundWindow()), name_of(GetActiveWindow()), name_of(GetFocus()), text[0] ? text : " -"); text[0] = 0; }
static void away(HWND w) { SetForegroundWindow(w); SetFocus(w); pump(100); text[0] = 0; SetLastError(77); }
int main(void)
{
    WNDCLASSW c = { 0, proc, 0, 0, GetModuleHandleW(0), 0, 0, (HBRUSH)6, 0, L"front of a child" }; to_this sw = (to_this)GetProcAddress(GetModuleHandleA("user32"), "SwitchToThisWindow"); RegisterClassW(&c);
    second = CreateWindowExW(0, c.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 600, 100, 200, 200, 0, 0, c.hInstance, 0);
    top = CreateWindowExW(0, c.lpszClassName, L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 400, 300, 0, 0, c.hInstance, 0);
    kid = CreateWindowExW(0, c.lpszClassName, L"", WS_CHILD | WS_VISIBLE, 10, 10, 100, 100, top, 0, c.hInstance, 0);
    slipped = CreateWindowExW(0, c.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 10, 10, 100, 100, 0, 0, c.hInstance, 0); SetParent(slipped, top); pump(100);
    away(second); say("front, kid, from second", SetForegroundWindow(kid));
    away(top); say("front, kid, from top", SetForegroundWindow(kid));
    away(top); SetFocus(kid); pump(50); text[0] = 0; SetLastError(77); say("front, top, focus in kid", SetForegroundWindow(top));
    away(second); say("front, popup put inside, from second", SetForegroundWindow(slipped));
    away(top); say("front, popup put inside, from top", SetForegroundWindow(slipped));
    away(second); say("front, top, from second", SetForegroundWindow(top));
    away(second); say("active, kid, from second", SetActiveWindow(kid) != 0);
    away(second); say("top, kid, from second", BringWindowToTop(kid));
    away(second); sw(kid, TRUE); say("switch to kid, from second", 0);
    away(second); say("focus, kid, from second", SetFocus(kid) != 0);
    away(second); ShowWindow(top, SW_HIDE); away(second); say("front, kid of a hidden one", SetForegroundWindow(kid)); ShowWindow(top, SW_SHOW);
    { HWND w = CreateWindowExW(0, c.lpszClassName, L"", WS_CHILD, 0, 0, 10, 10, top, 0, c.hInstance, 0); away(second); say("front, hidden kid", SetForegroundWindow(w)); }
    { HWND w = CreateWindowExW(0, c.lpszClassName, L"", 0, 0, 0, 10, 10, HWND_MESSAGE, 0, c.hInstance, 0); away(second); say("front, message window", SetForegroundWindow(w)); }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
