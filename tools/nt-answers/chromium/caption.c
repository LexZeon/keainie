/* SPDX-License-Identifier: MIT
 * 标题栏上的按钮：程序自己画标题栏，WM_NCHITTEST 答 HTCLOSE、HTMINBUTTON、HTMAXBUTTON，按下、松开交给 DefWindowProc，
 * 等它发 WM_SYSCOMMAND（文档「WM_NCLBUTTONDOWN」「WM_SYSCOMMAND」没说什么时候发、按着时怎样）。底座还没做这一类，这里先放题和答案。
 * VS Code（Electron）点叉不走这条：它自己的按钮收按下、松开，自己关。
 * 系统照的是它自己那颗按钮该在的地方（WM_GETTITLEBARINFOEX 说的），不是命中答的，所以点在那里（没说明的都是）和点在窗口中间（_middle）都问。
 * 问的是：按钮在哪（离窗口右边、上边多远）、发哪个命令、lParam 是什么、按着的时候 DefWindowProc 回不回来、谁抓着鼠标、挪开再松开、挪开又回来、中途命中变了、
 * 窗口没有 WS_SYSMENU、没有最小化最大化按钮、关闭那一项是灰的、CS_NOCLOSE、没有标题栏、整个是客户区、最大化着、消息是孩子转来的、
 * 没真按着就直接调。
 * 每行一个答案：CB/<题>\t<收到的，次序>；[ ] 是 DefWindowProc 收到按下时进去、回来，down、up 是这时真按下、真松开。
 * 一次一部分：rect、close、min、max、help、kid、more。
 * 库：-luser32 -lgdi32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define ANS(name, ...) do { printf("CB/%s\t", name); printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)
static HWND win, kid; static DWORD ui; static int hit, hit_later, whole, pass; static RECT spot; static LPARAM pressed, released;
static RECT usual[6]; static int middle, told;
static char line[4096]; static CRITICAL_SECTION lock;
static void add(const char *f, ...) { va_list v; char b[128]; va_start(v, f); vsprintf(b, f, v); va_end(v); EnterCriticalSection(&lock); if (strlen(line) < 3900) { if (*line) strcat(line, " "); strcat(line, b); } LeaveCriticalSection(&lock); }
static const char *where(LPARAM lp) { return lp == pressed ? "down" : lp == released ? "up" : lp == 0 ? "0" : "other"; }
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    switch (m) {
    case WM_NCHITTEST: {
        POINT p = { (short)LOWORD(lp), (short)HIWORD(lp) };
        int h = w == kid || PtInRect(&spot, p) ? hit : HTCAPTION;
        if (h != told) { told = h; add("%sh%d", w == kid ? "k" : "", h); } /* 答的和上回不一样才记 */
        return h; }
    case WM_NCCALCSIZE: if (whole) return 0; break; /* 建的时候 wParam 是 FALSE，也要答 */
    case WM_NCLBUTTONDOWN: case WM_NCLBUTTONDBLCLK: {
        add("%x:%d:%s", m, (int)wp, where(lp)); add("[");
        LRESULT r = DefWindowProcW(w == kid ? win : w, m, wp, lp); add("]=%lld", (long long)r); return r; }
    case WM_NCLBUTTONUP: { add("%x:%d:%s", m, (int)wp, where(lp)); return DefWindowProcW(w == kid ? win : w, m, wp, lp); }
    case WM_LBUTTONUP: case WM_LBUTTONDOWN: add("%x", m); break;
    case WM_CAPTURECHANGED: add("215"); break;
    case WM_CANCELMODE: add("1f"); break;
    case WM_SYSCOMMAND: add("sys:%x:%s", (int)wp, where(lp)); if (!pass) return 0; break;
    case WM_CLOSE: add("close"); return 0;
    case WM_SIZE: add("size:%d", (int)wp); break;
    }
    return DefWindowProcW(w, m, wp, lp);
}
static void mouse(int x, int y, DWORD f)
{
    INPUT in; memset(&in, 0, sizeof in); in.type = INPUT_MOUSE;
    in.mi.dx = (x * 65536 + 32768) / GetSystemMetrics(SM_CXSCREEN); in.mi.dy = (y * 65536 + 32768) / GetSystemMetrics(SM_CYSCREEN);
    in.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | f; SendInput(1, &in, sizeof in);
}
/* click 按下松开；away 按着挪开再松开；back 挪开又回来；turn 按着时命中变了；twice 双击 */
static DWORD WINAPI hand(void *how)
{
    const char *what = how; int x = (spot.left + spot.right) / 2, y = (spot.top + spot.bottom) / 2;
    int ox = spot.left - 60, oy = spot.bottom + 40;
    pressed = MAKELPARAM(x, y); released = MAKELPARAM(x + 3, y + 2);
    mouse(x, y, 0); Sleep(150); add("down"); mouse(x, y, MOUSEEVENTF_LEFTDOWN); Sleep(200);
    GUITHREADINFO g = { sizeof g }; GetGUIThreadInfo(ui, &g);
    add("(capture=%s flags=%lx)", !g.hwndCapture ? "none" : g.hwndCapture == win ? "win" : g.hwndCapture == kid ? "kid" : "else", g.flags);
    if (!strcmp(what, "away") || !strcmp(what, "back")) { mouse(ox, oy, 0); Sleep(150); }
    if (!strcmp(what, "turn")) hit = hit_later;
    if (strcmp(what, "away")) { mouse(x + 3, y + 2, 0); Sleep(100); }
    add("up"); mouse(strcmp(what, "away") ? x + 3 : ox, strcmp(what, "away") ? y + 2 : oy, MOUSEEVENTF_LEFTUP); Sleep(200);
    if (!strcmp(what, "twice")) { add("down"); mouse(x + 3, y + 2, MOUSEEVENTF_LEFTDOWN); Sleep(150); add("up"); mouse(x + 3, y + 2, MOUSEEVENTF_LEFTUP); Sleep(200); }
    PostThreadMessageW(ui, WM_APP, 0, 0); return 0;
}
static void pump(void) { MSG m; while (GetMessageW(&m, NULL, 0, 0) > 0) { if (!m.hwnd && m.message == WM_APP) break; TranslateMessage(&m); DispatchMessageW(&m); } }
static void settle(void) { MSG m; DWORD t = GetTickCount(); while (GetTickCount() - t < 80) { while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(5); } }
/* 几颗按钮在哪：离窗口右边、上边多远（左 上 右 下），状态 */
static void titles(RECT *to, char *text)
{
    static const int which[4] = { 5, 2, 3, 4 }; TITLEBARINFOEX t; RECT w; int i; memset(&t, 0, sizeof t); t.cbSize = sizeof t;
    GetWindowRect(win, &w); SendMessageW(win, WM_GETTITLEBARINFOEX, 0, (LPARAM)&t);
    for (i = 0; i < 4; i++) { RECT q = t.rgrect[which[i]]; if (to) to[i] = q, OffsetRect(&to[i], -w.right, -w.top);
        if (text) text += sprintf(text, "%s%ld,%ld,%ld,%ld:%lx", i ? " " : "", IsRectEmpty(&q) ? q.left : q.left - w.right, IsRectEmpty(&q) ? q.top : q.top - w.top, IsRectEmpty(&q) ? q.right : q.right - w.right, IsRectEmpty(&q) ? q.bottom : q.bottom - w.top, t.rgstate[which[i]]); }
}
static void make(const WCHAR *class, DWORD style, int show)
{
    win = CreateWindowExW(WS_EX_TOPMOST, class, L"caption", style, 100, 100, 500, 300, NULL, NULL, GetModuleHandleW(NULL), NULL);
    ShowWindow(win, show); SetForegroundWindow(win); settle();
    }
/* 把手放在哪：h 那颗按钮平常的地方，或者窗口中间 */
static void put(int h)
{
    RECT r; int i = h == HTMINBUTTON ? 1 : h == HTMAXBUTTON ? 2 : h == HTHELP ? 3 : 0; GetWindowRect(win, &r);
    if (middle) SetRect(&spot, r.left + 220, r.top + 120, r.left + 280, r.top + 170);
    else { spot = usual[i]; OffsetRect(&spot, r.right, r.top); if (IsZoomed(win)) OffsetRect(&spot, 0, 4); }
}
static void place(const char *name, const WCHAR *class, DWORD style, DWORD ex, int show, int gray)
{
    char text[400]; int was = whole; make(class, style, show); if (ex) SetWindowLongW(win, GWL_EXSTYLE, ex), SetWindowPos(win, 0, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
    if (gray) EnableMenuItem(GetSystemMenu(win, FALSE), SC_CLOSE, MF_BYCOMMAND | MF_GRAYED);
    titles(NULL, text); ANS(name, "%s", text); whole = was; DestroyWindow(win); settle(); whole = 0;
}
static void finish(const char *name) { settle(); ANS(name, "%s", line); if (kid) DestroyWindow(kid); kid = NULL; DestroyWindow(win); settle(); whole = pass = middle = 0; }
static void run(const char *name, const char *what, int h)
{
    hit = h; put(h); settle(); told = -99; *line = 0; Sleep(GetDoubleClickTime() + 50);
    HANDLE t = CreateThread(NULL, 0, hand, (void *)what, 0, NULL); pump(); WaitForSingleObject(t, 5000); CloseHandle(t); finish(name);
}
/* 没按着就直接调：0.3 秒后松一下（没有按下过的松开） */
static DWORD WINAPI let_go(void *p) { (void)p; Sleep(300); add("up"); mouse((spot.left + spot.right) / 2, (spot.top + spot.bottom) / 2, MOUSEEVENTF_LEFTUP); return 0; }
static void direct(const char *name, UINT m, int h)
{
    hit = h; put(h); mouse((spot.left + spot.right) / 2, (spot.top + spot.bottom) / 2, 0); settle(); *line = 0; pressed = MAKELPARAM((spot.left + spot.right) / 2, (spot.top + spot.bottom) / 2); released = 1;
    HANDLE t = CreateThread(NULL, 0, let_go, NULL, 0, NULL); LRESULT r = DefWindowProcW(win, m, h, pressed); add("=%lld", (long long)r);
    WaitForSingleObject(t, 5000); CloseHandle(t); finish(name);
}
static void cover(void)
{
    RECT r; GetClientRect(win, &r);
    kid = CreateWindowExW(0, L"cb", L"", WS_CHILD | WS_VISIBLE, 0, 0, r.right, r.bottom, win, NULL, GetModuleHandleW(NULL), NULL); whole = 1;
}
int main(int argc, char **argv)
{
    static const struct { const char *name; int hit; } B[] = { { "close", HTCLOSE }, { "min", HTMINBUTTON }, { "max", HTMAXBUTTON }, { "help", HTHELP } };
    const DWORD full = WS_OVERLAPPEDWINDOW, bare = full & ~WS_SYSMENU; char n[64]; const char *part = argc > 1 ? argv[1] : "rect"; int i;
    WNDCLASSW c = { 0 }; InitializeCriticalSection(&lock); SetProcessDPIAware(); ui = GetCurrentThreadId();
    c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"cb"; c.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW); RegisterClassW(&c);
    c.lpszClassName = L"cb_noclose"; c.style = CS_NOCLOSE; RegisterClassW(&c);
    c.lpszClassName = L"cb_double"; c.style = CS_DBLCLKS; RegisterClassW(&c);
    make(L"cb", full, SW_SHOW); titles(usual, NULL); DestroyWindow(win); settle();
    if (IsRectEmpty(&usual[3])) usual[3] = usual[1]; /* 没有问号按钮：就点在最小化那里 */
    if (!strcmp(part, "rect")) {
        place("rect_full", L"cb", full, 0, SW_SHOW, 0); place("rect_bare", L"cb", bare, 0, SW_SHOW, 0); place("rect_gray", L"cb", full, 0, SW_SHOW, 1);
        place("rect_noclose", L"cb_noclose", full, 0, SW_SHOW, 0); place("rect_popup", L"cb", WS_POPUP, 0, SW_SHOW, 0); place("rect_popup_caption", L"cb", WS_POPUP | WS_CAPTION, 0, SW_SHOW, 0);
        place("rect_nobox", L"cb", full & ~(WS_MINIMIZEBOX | WS_MAXIMIZEBOX), 0, SW_SHOW, 0); place("rect_nomax", L"cb", full & ~WS_MAXIMIZEBOX, 0, SW_SHOW, 0);
        place("rect_help", L"cb", full & ~(WS_MINIMIZEBOX | WS_MAXIMIZEBOX), WS_EX_CONTEXTHELP, SW_SHOW, 0); place("rect_tool", L"cb", full, WS_EX_TOOLWINDOW, SW_SHOW, 0);
        place("rect_fixed", L"cb", WS_CAPTION | WS_SYSMENU, 0, SW_SHOW, 0); place("rect_zoomed", L"cb", full, 0, SW_MAXIMIZE, 0); whole = 1; place("rect_whole", L"cb", full, 0, SW_SHOW, 0);
    }
    for (i = 0; i < 4; i++) if (!strcmp(part, B[i].name)) {
        sprintf(n, "%s_middle", B[i].name); middle = 1; make(L"cb", full, SW_SHOW); run(n, "click", B[i].hit);
        sprintf(n, "%s_middle_bare", B[i].name); middle = 1; make(L"cb", bare, SW_SHOW); run(n, "click", B[i].hit);
        sprintf(n, "%s_click", B[i].name); make(L"cb", full, SW_SHOW); run(n, "click", B[i].hit);
        sprintf(n, "%s_bare", B[i].name); make(L"cb", bare, SW_SHOW); run(n, "click", B[i].hit);
        sprintf(n, "%s_away", B[i].name); make(L"cb", full, SW_SHOW); run(n, "away", B[i].hit);
        sprintf(n, "%s_back", B[i].name); make(L"cb", full, SW_SHOW); run(n, "back", B[i].hit);
        sprintf(n, "%s_whole", B[i].name); whole = 1; make(L"cb", full, SW_SHOW); run(n, "click", B[i].hit);
        sprintf(n, "%s_whole_bare", B[i].name); whole = 1; make(L"cb", bare, SW_SHOW); run(n, "click", B[i].hit);
        sprintf(n, "%s_whole_away", B[i].name); whole = 1; make(L"cb", bare, SW_SHOW); run(n, "away", B[i].hit);
        sprintf(n, "%s_popup", B[i].name); make(L"cb", WS_POPUP, SW_SHOW); run(n, "click", B[i].hit);
        sprintf(n, "%s_direct", B[i].name); make(L"cb", full, SW_SHOW); direct(n, WM_NCLBUTTONDOWN, B[i].hit);
        sprintf(n, "%s_direct_bare", B[i].name); make(L"cb", bare, SW_SHOW); direct(n, WM_NCLBUTTONDOWN, B[i].hit);
        sprintf(n, "%s_twice", B[i].name); make(L"cb_double", full, SW_SHOW); run(n, "twice", B[i].hit);
    }
    if (!strcmp(part, "kid")) for (i = 0; i < 3; i++) { /* 整个是客户区，上面盖着孩子：孩子收到，转给父窗口的 DefWindowProc */
        sprintf(n, "kid_%s", B[i].name); whole = 1; make(L"cb", full, SW_SHOW); cover(); run(n, "click", B[i].hit);
        sprintf(n, "kid_%s_bare", B[i].name); whole = 1; make(L"cb", bare, SW_SHOW); cover(); run(n, "click", B[i].hit);
        sprintf(n, "kid_%s_away", B[i].name); whole = 1; make(L"cb", bare, SW_SHOW); cover(); run(n, "away", B[i].hit);
        sprintf(n, "kid_%s_middle", B[i].name); whole = middle = 1; make(L"cb", bare, SW_SHOW); cover(); run(n, "click", B[i].hit);
    }
    if (!strcmp(part, "more")) {
        make(L"cb", full, SW_SHOW); hit_later = HTCLIENT; run("close_turn_client", "turn", HTCLOSE);
        make(L"cb", full, SW_SHOW); hit_later = HTMAXBUTTON; run("close_turn_max", "turn", HTCLOSE);
        make(L"cb", full, SW_SHOW); EnableMenuItem(GetSystemMenu(win, FALSE), SC_CLOSE, MF_BYCOMMAND | MF_GRAYED); run("close_gray", "click", HTCLOSE);
        make(L"cb_noclose", full, SW_SHOW); run("close_noclose", "click", HTCLOSE);
        make(L"cb", full & ~(WS_MINIMIZEBOX | WS_MAXIMIZEBOX), SW_SHOW); run("min_nobox", "click", HTMINBUTTON);
        make(L"cb", full & ~WS_MAXIMIZEBOX, SW_SHOW); run("max_nomax", "click", HTMAXBUTTON);
        make(L"cb", full, SW_MAXIMIZE); run("max_zoomed", "click", HTMAXBUTTON);
        make(L"cb", full, SW_SHOW); pass = 1; run("close_pass", "click", HTCLOSE);
        make(L"cb", full, SW_SHOW); pass = 1; run("max_pass", "click", HTMAXBUTTON);
        make(L"cb", full, SW_SHOW); pass = 1; run("min_pass", "click", HTMINBUTTON);
    }
    return 0;
}
