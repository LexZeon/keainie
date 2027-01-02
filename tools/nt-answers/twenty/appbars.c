// SPDX-License-Identifier: MIT
// 任务栏的接口 SHAppBarMessage：任务栏在哪、自己停靠一条、让出工作区、通知谁。
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <shellapi.h>
#include <stdio.h>
#include <string.h>

static HWND bar[3]; static int got[3][8]; static int setting; static int edge_of_task;
static RECT screen, work0;
#define CALLBACK_ID (WM_USER + 77)
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    for (int i = 0; i < 3; i++) if (h == bar[i] && m == CALLBACK_ID) { got[i][w & 7]++; }
    if (m == WM_SETTINGCHANGE && w == SPI_SETWORKAREA && h == bar[0]) setting++;
    return DefWindowProcW(h, m, w, l);
}
static void pump(int ms) { DWORD t = GetTickCount(); MSG m; do { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(10); } while (GetTickCount() - t < (DWORD)ms); }
static void heard(const char *what) { pump(400); printf("  heard after %s:", what); for (int i = 0; i < 3; i++) printf(" %d%d%d%d", got[i][0] > 0, got[i][1] > 0, got[i][2] > 0, got[i][3] > 0); printf(" setting %d\n", setting > 0); memset(got, 0, sizeof(got)); setting = 0; }
static APPBARDATA zero(HWND h) { APPBARDATA d; memset(&d, 0, sizeof(d)); d.cbSize = sizeof(d); d.hWnd = h; return d; }
// 右边、下边靠着原来工作区的印成和它的差（R、B），别的印本来的数：屏幕、任务栏不一样大也能比
static void side(LONG v, LONG end, char name) { if (v > end / 2) printf(v == end ? " %c" : " %c%+ld", name, v - end); else printf(" %ld", v); }
static void rect(const char *what, RECT r) { printf("  %s", what); side(r.left - work0.left, work0.right - work0.left, 'R'); side(r.top - work0.top, work0.bottom - work0.top, 'B'); side(r.right - work0.left, work0.right - work0.left, 'R'); side(r.bottom - work0.top, work0.bottom - work0.top, 'B'); printf("\n"); }
static void work(const char *what) { RECT r; SystemParametersInfoW(SPI_GETWORKAREA, 0, &r, 0); MONITORINFO mi = { sizeof(mi) }; GetMonitorInfoW(MonitorFromWindow(0, MONITOR_DEFAULTTOPRIMARY), &mi); rect(what, r); printf("  monitor says the same %d\n", EqualRect(&r, &mi.rcWork)); }

static void task(void)
{
    HWND t = FindWindowW(L"Shell_TrayWnd", 0); printf("there is a taskbar %d\n", t != 0);
    APPBARDATA d = zero(0); d.hWnd = (HWND)0x1234; d.uCallbackMessage = 7; d.uEdge = 9; d.lParam = 11; UINT_PTR r = SHAppBarMessage(ABM_GETTASKBARPOS, &d);
    printf("where %d edge is one %d window is it %d kept %d callback %u lParam %d\n", (int)r, d.uEdge < 4, d.hWnd == t, d.hWnd == (HWND)0x1234, d.uCallbackMessage, (int)d.lParam); edge_of_task = d.uEdge;
    RECT o = screen; if (d.uEdge == ABE_LEFT) o.right = work0.left; if (d.uEdge == ABE_TOP) o.bottom = work0.top; if (d.uEdge == ABE_RIGHT) o.left = work0.right; if (d.uEdge == ABE_BOTTOM) o.top = work0.bottom;
    printf("  is what the work area leaves at that edge %d\n", EqualRect(&d.rc, &o));
    RECT wr = { 0 }; if (t) GetWindowRect(t, &wr); printf("  same as the window %d\n", EqualRect(&wr, &d.rc));
    static const DWORD sizes[] = { 0, 4, 1000 }; for (int i = 0; i < 3; i++) { d = zero(0); d.cbSize = sizes[i]; d.uEdge = 9; r = SHAppBarMessage(ABM_GETTASKBARPOS, &d); printf("size %lu: %d edge told %d size now %lu\n", sizes[i], (int)r, d.uEdge == (UINT)edge_of_task, d.cbSize); }
    d = zero(0); d.cbSize = sizeof(d) - 4; d.uEdge = 9; r = SHAppBarMessage(ABM_GETTASKBARPOS, &d); printf("four short: %d edge told %d\n", (int)r, d.uEdge == (UINT)edge_of_task);
    d = zero(0); printf("state %d\n", (int)SHAppBarMessage(ABM_GETSTATE, &d));
    for (UINT e = 0; e < 6; e++) { d = zero(0); d.uEdge = e; r = SHAppBarMessage(ABM_GETAUTOHIDEBAR, &d); printf("hides at %u: %d", e, r != 0); d = zero(0); d.uEdge = e; d.rc = screen; r = SHAppBarMessage(11, &d); printf(" with a screen %d\n", r != 0); }
    d = zero(0); printf("activate nobody %d", (int)SHAppBarMessage(ABM_ACTIVATE, &d)); d = zero(bar[0]); printf(" somebody %d", (int)SHAppBarMessage(ABM_ACTIVATE, &d)); d = zero(0); printf(" moved %d", (int)SHAppBarMessage(ABM_WINDOWPOSCHANGED, &d));
    d = zero(0); printf(" unknown %d", (int)SHAppBarMessage(77, &d)); d = zero(0); printf(" new for nobody %d", (int)SHAppBarMessage(ABM_NEW, &d)); d = zero((HWND)0x1234); printf(" for a made up one %d\n", (int)SHAppBarMessage(ABM_NEW, &d));
    d = zero(0); d.lParam = ABS_ALWAYSONTOP; printf("set the state as it is %d", (int)SHAppBarMessage(10, &d)); d = zero(0); printf(" now %d\n", (int)SHAppBarMessage(ABM_GETSTATE, &d));
    d = zero(0); d.hWnd = (HWND)0x1234; printf("remove a made up one %d\n", (int)SHAppBarMessage(ABM_REMOVE, &d));
}
static UINT_PTR ask(DWORD m, HWND h, UINT e, RECT r, RECT *out) { APPBARDATA d = zero(h); d.uEdge = e; d.rc = r; UINT_PTR v = SHAppBarMessage(m, &d); if (out) *out = d.rc; printf(" %d edge %u\n", (int)v, d.uEdge); return v; }
static void dock(void)
{
    RECT r, o; APPBARDATA d;
    printf("new"); d = zero(bar[0]); d.uCallbackMessage = CALLBACK_ID; printf(" %d", (int)SHAppBarMessage(ABM_NEW, &d)); printf(" again %d\n", (int)SHAppBarMessage(ABM_NEW, &d)); heard("new"); work("work after new");
    static const char *const names[] = { "left", "top", "right", "bottom", "past the last" };
    for (UINT e = 0; e < 5; e++) { r = screen; if (e == 0) r.right = 50; if (e == 1) r.bottom = 50; if (e == 2) r.left = r.right - 50; if (e >= 3) r.top = work0.bottom - 2; printf("query %s", names[e]); ask(ABM_QUERYPOS, bar[0], e, r, &o); rect("->", o); }
    r = screen; printf("query the whole screen at the top"); ask(ABM_QUERYPOS, bar[0], ABE_TOP, r, &o); rect("->", o);
    SetRect(&r, 100, 200, 300, 260); printf("query in the middle at the top"); ask(ABM_QUERYPOS, bar[0], ABE_TOP, r, &o); rect("->", o);
    SetRect(&r, -100, -50, 20, work0.bottom - 268); printf("query outside at the left"); ask(ABM_QUERYPOS, bar[0], ABE_LEFT, r, &o); rect("->", o);
    heard("queries"); work("work after queries");
    r = screen; r.bottom = 40; printf("set the top"); ask(ABM_SETPOS, bar[0], ABE_TOP, r, &o); rect("->", o); heard("set"); work("work after set");
    GetWindowRect(bar[0], &r); printf("the window itself moved %d\n", r.right - r.left > 300);
    printf("the same again"); r = screen; r.bottom = 40; ask(ABM_SETPOS, bar[0], ABE_TOP, r, &o); rect("->", o); heard("the same"); work("work after the same");
    d = zero(bar[1]); d.uCallbackMessage = CALLBACK_ID; printf("a second one %d\n", (int)SHAppBarMessage(ABM_NEW, &d)); heard("the second");
    r = screen; r.bottom = 30; printf("query the top too"); ask(ABM_QUERYPOS, bar[1], ABE_TOP, r, &o); rect("->", o); printf("  height %ld\n", o.bottom - o.top);
    printf("set it there as asked"); ask(ABM_SETPOS, bar[1], ABE_TOP, r, &o); rect("->", o); heard("set the second"); work("work after two");
    r = screen; r.right = 60; printf("move the second to the left"); ask(ABM_SETPOS, bar[1], ABE_LEFT, r, &o); rect("->", o); heard("moved the second"); work("work after left");
    r = screen; r.bottom = 20; printf("the first gets thinner"); ask(ABM_SETPOS, bar[0], ABE_TOP, r, &o); rect("->", o); heard("thinner"); work("work after thinner");
    r = screen; r.bottom = 20; printf("one that never came"); ask(ABM_SETPOS, bar[2], ABE_TOP, r, &o); rect("->", o); heard("a stranger"); work("work after a stranger");
    d = zero(bar[0]); printf("remove the first %d", (int)SHAppBarMessage(ABM_REMOVE, &d)); d = zero(bar[0]); printf(" again %d\n", (int)SHAppBarMessage(ABM_REMOVE, &d)); heard("removed"); work("work after removed");
    DestroyWindow(bar[1]); pump(1500); work("work after the second was destroyed"); heard("destroyed"); d = zero(bar[1]); printf("take it away %d\n", (int)SHAppBarMessage(ABM_REMOVE, &d)); pump(300); work("work without it");
    d = zero(bar[2]); d.uEdge = ABE_LEFT; d.lParam = 1; printf("hide at the left without coming %d", (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d)); d = zero(bar[2]); d.uCallbackMessage = CALLBACK_ID; (int)SHAppBarMessage(ABM_NEW, &d); d = zero(bar[2]); d.uEdge = ABE_LEFT; d.lParam = 1; printf(" after coming %d", (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d));
    d = zero(0); d.uEdge = ABE_LEFT; printf(" who %d", (HWND)SHAppBarMessage(ABM_GETAUTOHIDEBAR, &d) == bar[2]); d = zero(bar[0]); d.uEdge = ABE_LEFT; d.lParam = 1; printf(" another %d", (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d)); d = zero(bar[2]); d.uEdge = ABE_LEFT; printf(" stop %d", (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d)); d = zero(0); d.uEdge = ABE_LEFT; printf(" who now %d\n", (int)SHAppBarMessage(ABM_GETAUTOHIDEBAR, &d) != 0);
    d = zero(bar[2]); (int)SHAppBarMessage(ABM_REMOVE, &d); work("work at the end");
}
static UINT_PTR come(int i) { APPBARDATA d = zero(bar[i]); d.uCallbackMessage = CALLBACK_ID; return (int)SHAppBarMessage(ABM_NEW, &d); }
static void leave(int i) { APPBARDATA d = zero(bar[i]); (int)SHAppBarMessage(ABM_REMOVE, &d); }
static void order(void)
{
    // 谁让谁：左边的先来，上边的后来；再倒过来
    RECT r, o; come(0); r = screen; r.right = 60; printf("the left first"); ask(ABM_SETPOS, bar[0], ABE_LEFT, r, &o); rect("->", o);
    come(1); r = screen; r.bottom = 30; printf("then the top"); ask(ABM_SETPOS, bar[1], ABE_TOP, r, &o); rect("->", o); printf("the left asks again"); r = screen; r.right = 60; ask(ABM_QUERYPOS, bar[0], ABE_LEFT, r, &o); rect("->", o); work("work");
    come(2); r = screen; r.left = r.right - 70; printf("then the right"); ask(ABM_SETPOS, bar[2], ABE_RIGHT, r, &o); rect("->", o); printf("the top asks again"); r = screen; r.bottom = 30; ask(ABM_QUERYPOS, bar[1], ABE_TOP, r, &o); rect("->", o); work("work with three"); heard("three");
    leave(2); leave(1); leave(0); work("work when all left"); heard("all left");
    come(0); r = screen; r.right = 60; printf("left"); ask(ABM_SETPOS, bar[0], ABE_LEFT, r, &o); come(1); r = screen; r.right = 90; printf("left too"); ask(ABM_QUERYPOS, bar[1], ABE_LEFT, r, &o); rect("->", o); r = o; r.right = r.left + 90; printf("set"); ask(ABM_SETPOS, bar[1], ABE_LEFT, r, &o); rect("->", o); work("two at the left");
    printf("the first asks again"); r = screen; r.right = 60; ask(ABM_QUERYPOS, bar[0], ABE_LEFT, r, &o); rect("->", o); printf("the first gets wider"); r.right = 80; ask(ABM_SETPOS, bar[0], ABE_LEFT, r, &o); rect("->", o); work("wider"); heard("wider");
    leave(1); work("the outer one stays"); leave(0); come(0); r = screen; r.top = work0.bottom - 42; printf("the bottom above the taskbar"); ask(ABM_SETPOS, bar[0], ABE_BOTTOM, r, &o); rect("->", o); work("work"); SetRect(&r, 300, 100, 500, 200); printf("in the middle of nowhere"); ask(ABM_SETPOS, bar[0], ABE_TOP, r, &o); rect("->", o); work("work"); leave(0); work("work at last");
}
static void hide(void)
{
    APPBARDATA d; UINT_PTR v; static const char *const names[] = { "nobody asks", "the same one asks", "another asks" };
    for (int round = 0; round < 2; round++)
    {
        printf(round ? "came first\n" : "never came\n"); if (round) { come(0); come(1); }
        d = zero(bar[0]); d.uEdge = ABE_LEFT; d.lParam = TRUE; printf("  take the left %d\n", (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d));
        for (int i = 0; i < 3; i++) { d = zero(i == 0 ? 0 : bar[i - 1]); d.uEdge = ABE_LEFT; v = SHAppBarMessage(ABM_GETAUTOHIDEBAR, &d); printf("  %s: %s", names[i], !v ? "none" : (DWORD)v == (DWORD)(DWORD_PTR)bar[0] ? "it" : "something else"); d = zero(i == 0 ? 0 : bar[i - 1]); d.uEdge = ABE_LEFT; d.rc = screen; v = SHAppBarMessage(11, &d); printf(", on this screen %s\n", !v ? "none" : (DWORD)v == (DWORD)(DWORD_PTR)bar[0] ? "it" : "something else"); }
        d = zero(bar[0]); d.uEdge = ABE_LEFT; d.lParam = TRUE; printf("  take it again %d", (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d)); d = zero(bar[1]); d.uEdge = ABE_LEFT; d.lParam = TRUE; printf(" another takes it %d", (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d)); d = zero(bar[1]); d.uEdge = ABE_TOP; d.lParam = TRUE; printf(" the top %d", (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d));
        d = zero(bar[1]); d.uEdge = ABE_LEFT; printf(" another gives it back %d", (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d)); d = zero(bar[0]); d.uEdge = ABE_LEFT; printf(" it gives back %d", (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d)); d = zero(bar[0]); d.uEdge = ABE_LEFT; printf(" again %d", (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d)); d = zero(bar[1]); d.uEdge = ABE_LEFT; d.lParam = TRUE; printf(" now another %d\n", (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d));
        d = zero(bar[1]); d.uEdge = ABE_LEFT; (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d); d = zero(bar[1]); d.uEdge = ABE_TOP; (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d);
        d = zero(bar[0]); d.uEdge = ABE_BOTTOM; d.lParam = TRUE; printf("  where the taskbar is %d", (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d)); d = zero(bar[0]); d.uEdge = ABE_BOTTOM; (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d); d = zero(bar[0]); d.uEdge = 7; d.lParam = TRUE; printf(" no such edge %d", (int)SHAppBarMessage(ABM_SETAUTOHIDEBAR, &d));
        d = zero(bar[0]); d.uEdge = ABE_RIGHT; d.lParam = TRUE; d.rc = screen; printf(" on a screen %d", (int)SHAppBarMessage(12, &d)); d = zero(0); d.uEdge = ABE_RIGHT; printf(" seen without %d", (int)SHAppBarMessage(ABM_GETAUTOHIDEBAR, &d) != 0); d = zero(0); d.uEdge = ABE_RIGHT; d.rc = screen; printf(" with %d\n", (int)SHAppBarMessage(11, &d) != 0); d = zero(bar[0]); d.uEdge = ABE_RIGHT; d.rc = screen; (int)SHAppBarMessage(12, &d);
        if (round) { leave(0); leave(1); }
    }
    work("work"); heard("all this");
}
int main(int argc, char **argv)
{
    setvbuf(stdout, 0, _IONBF, 0); SetProcessDPIAware(); SetRect(&screen, 0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)); SystemParametersInfoW(SPI_GETWORKAREA, 0, &work0, 0);
    WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(0); c.lpszClassName = L"AppBarAsk"; RegisterClassW(&c);
    for (int i = 0; i < 3; i++) bar[i] = CreateWindowExW(WS_EX_TOOLWINDOW, L"AppBarAsk", L"", WS_POPUP | WS_VISIBLE, 200 + i * 40, 200, 30, 30, 0, 0, c.hInstance, 0);
    pump(200); memset(got, 0, sizeof(got)); setting = 0;
    const char *w = argc > 1 ? argv[1] : "task"; if (!strcmp(w, "task")) task(); else if (!strcmp(w, "dock")) dock(); else if (!strcmp(w, "order")) order(); else hide();
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
