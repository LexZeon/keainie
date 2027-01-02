/* 取消息时程序给的 MSG 什么时候写：问点在哪、问光标、激活、钩子里看它是旧的还是新的，改了它以后交出来的是什么（文档「GetMessage」「PeekMessage」「MouseProc」「GetMsgProc」） */
#include <windows.h>
#include <stdio.h>
#include <string.h>
static MSG buf; static HWND wnd; static int watch, scribble; static char seen[2048];
static const char *nm(UINT m)
{
    static char b[4][16]; static int k; k = (k + 1) & 3;
    switch (m) {
    case 0xeeee: return "untouched"; case 0xabcd: return "mine"; case WM_MOUSEMOVE: return "move"; case WM_LBUTTONDOWN: return "down"; case WM_LBUTTONUP: return "up";
    case WM_LBUTTONDBLCLK: return "double"; case WM_MOUSEWHEEL: return "wheel"; case WM_KEYDOWN: return "keydown"; case WM_KEYUP: return "keyup"; case WM_NCLBUTTONDOWN: return "ncdown";
    case WM_NCMOUSEMOVE: return "ncmove"; case WM_NCHITTEST: return "hittest"; case WM_SETCURSOR: return "setcursor"; case WM_MOUSEACTIVATE: return "mouseactivate"; case WM_NCLBUTTONUP: return "ncup";
    }
    sprintf(b[k], "%04x", m); return b[k];
}
static void note(const char *who)
{
    char t[96]; sprintf(t, " %s:%s", who, nm(buf.message));
    if (!strstr(seen, t) && strlen(seen) < 1900) strcat(seen, t);
    if (scribble) { buf.hwnd = 0; buf.message = 0xabcd; buf.wParam = 7; buf.lParam = 8; buf.time = 9; buf.pt.x = 10; }
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (watch && (m == WM_NCHITTEST || m == WM_SETCURSOR || m == WM_MOUSEACTIVATE)) note(nm(m));
    if (m == WM_USER + 5) printf("in send %x\n", (unsigned)GetMessageExtraInfo());
    if (m == WM_NCHITTEST && watch == 2) return HTCAPTION;
    return DefWindowProcA(h, m, w, l);
}
static int tell;
static LRESULT CALLBACK on_mouse(int c, WPARAM w, LPARAM l)
{
    const MOUSEHOOKSTRUCT *x = (const MOUSEHOOKSTRUCT *)l; /* 后面跟着 MOUSEHOOKSTRUCTEX 的 mouseData */
    if (tell && w != WM_MOUSEMOVE) printf("  hook %d %04x hwnd %d hit %u data %08lx extra %x\n", c, (unsigned)w, x->hwnd == wnd, x->wHitTestCode, *(const DWORD *)(x + 1), (unsigned)x->dwExtraInfo);
    if (watch && c >= 0) note("mousehook");
    return CallNextHookEx(0, c, w, l);
}
static LRESULT CALLBACK on_key(int c, WPARAM w, LPARAM l) { if (watch && c >= 0) note("keyhook"); return CallNextHookEx(0, c, w, l); }
static LRESULT CALLBACK on_get(int c, WPARAM w, LPARAM l)
{
    MSG *m = (MSG *)l;
    if (watch && c >= 0 && m->hwnd == wnd) { char t[96]; sprintf(t, " gethook:%s:%s", m == &buf ? "same" : "other", nm(m->message)); if (!strstr(seen, t)) strcat(seen, t); note("buffer-in-gethook"); }
    return CallNextHookEx(0, c, w, l);
}
static void mark(void) { memset(&buf, 0xee, sizeof buf); buf.message = 0xeeee; }
static void drain(void) { MSG m; int w = watch; watch = 0; for (int i = 0; i < 12; i++) { while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); Sleep(10); } watch = w; }
static void CALLBACK late(HWND h, UINT m, UINT_PTR i, DWORD t) { }
/* how：0 取走，1 先看不取再取走，2 GetMessage */
static void take(const char *what, UINT want, int how)
{
    int got = 0, kept = 1; UINT first = want, last = want; seen[0] = 0;
    /* 非客户区的按一段范围取：取来以前还不知道会换成哪个号 */
    if (watch == 2 && want != WM_KEYDOWN && want != WM_KEYUP) { first = WM_NCMOUSEMOVE; last = WM_MOUSELAST; }
    for (int i = 0; i < 300 && !got; i++) {
        BOOL r; mark();
        if (how == 2) { r = GetMessageA(&buf, wnd, first, last); }
        else r = PeekMessageA(&buf, wnd, first, last, how == 1 ? PM_NOREMOVE : PM_REMOVE);
        if (r) got = 1; else { if (buf.message != 0xeeee && buf.message != 0xabcd) kept = 0; Sleep(2); }
    }
    printf("%s %d:%s -> %s hwnd %d w %x l %d pt %d time %d none-kept %d\n", what, how, seen, got ? nm(buf.message) : "nothing", buf.hwnd == wnd, (unsigned)buf.wParam, buf.lParam != 8 && buf.lParam != 0, buf.pt.x != 10, buf.time != 9, kept);
    if (how == 1) { mark(); seen[0] = 0; PeekMessageA(&buf, wnd, first, last, PM_REMOVE); printf("  then%s -> %s\n", seen, nm(buf.message)); }
}
static void round_of(int how)
{
    int x = 150 + how * 7, y = 150;
    drain(); SetCursorPos(x, y); drain(); mouse_event(MOUSEEVENTF_MOVE, 3, 2, 0, 0); take("move", watch == 2 ? WM_NCMOUSEMOVE : WM_MOUSEMOVE, how);
    drain(); mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0); take("down", watch == 2 ? WM_NCLBUTTONDOWN : WM_LBUTTONDOWN, how);
    mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0); take("up", watch == 2 ? WM_NCLBUTTONUP : WM_LBUTTONUP, how);
    drain(); mouse_event(MOUSEEVENTF_WHEEL, 0, 0, 120, 0); take("wheel", WM_MOUSEWHEEL, how);
    drain(); keybd_event('Q', 0, 0, 0); take("keydown", WM_KEYDOWN, how); keybd_event('Q', 0, KEYEVENTF_KEYUP, 0); take("keyup", WM_KEYUP, how);
    Sleep(GetDoubleClickTime() + 30);
}
int main(int argc, char **argv)
{
    WNDCLASSA c = { 0 }; const char *s = argc > 1 ? argv[1] : "plain"; HHOOK h[3] = { 0 };
    c.lpfnWndProc = proc; c.lpszClassName = "msgbuf"; c.hCursor = LoadCursorA(0, (char *)IDC_ARROW); RegisterClassA(&c);
    wnd = CreateWindowExA(WS_EX_TOPMOST, "msgbuf", "b", WS_POPUP | WS_VISIBLE, 100, 100, 200, 200, 0, 0, 0, 0); SetForegroundWindow(wnd); SetTimer(wnd, 1, 50, late); drain();
    SetCursorPos(150, 150); mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0); mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0); drain(); Sleep(GetDoubleClickTime() + 30);
    if (!strcmp(s, "data")) {
        static const struct { DWORD flags, data; const char *name; } act[] = { { MOUSEEVENTF_LEFTDOWN, 0, "down" }, { MOUSEEVENTF_LEFTUP, 0, "up" }, { MOUSEEVENTF_WHEEL, 120, "wheel" }, { MOUSEEVENTF_WHEEL, (DWORD)-240, "wheel back" },
            { MOUSEEVENTF_HWHEEL, 120, "wheel across" }, { MOUSEEVENTF_XDOWN, XBUTTON2, "x2 down" }, { MOUSEEVENTF_XUP, XBUTTON2, "x2 up" }, { MOUSEEVENTF_RIGHTDOWN, 0, "right down" }, { MOUSEEVENTF_RIGHTUP, 0, "right up" } };
        SetWindowsHookExA(WH_MOUSE, on_mouse, 0, GetCurrentThreadId());
        for (int i = 0; i < 9; i++) {
            MSG m; printf("%s\n", act[i].name); mouse_event(act[i].flags, 0, 0, act[i].data, 0x1234 + i); Sleep(60); tell = 1;
            PeekMessageA(&m, wnd, WM_LBUTTONDOWN, WM_MOUSELAST, PM_NOREMOVE); PeekMessageA(&m, wnd, WM_LBUTTONDOWN, WM_MOUSELAST, PM_REMOVE); tell = 0;
            printf("  got %04x w %08x extra %x\n", m.message, (unsigned)m.wParam, (unsigned)GetMessageExtraInfo()); drain();
        }
        {
            MSG m; BOOL g;
#define EX (unsigned)GetMessageExtraInfo()
            keybd_event('Q', 0, 0, 0x2222); Sleep(60); g = PeekMessageA(&m, wnd, WM_KEYDOWN, WM_KEYDOWN, PM_NOREMOVE); printf("key peek %d extra %x\n", g, EX);
            g = PeekMessageA(&m, wnd, WM_KEYDOWN, WM_KEYDOWN, PM_REMOVE); printf("key %d extra %x\n", g, EX); TranslateMessage(&m);
            g = PeekMessageA(&m, wnd, WM_CHAR, WM_CHAR, PM_REMOVE); printf("char %d extra %x\n", g, EX);
            keybd_event('Q', 0, KEYEVENTF_KEYUP, 0x3333); Sleep(60); g = PeekMessageA(&m, wnd, WM_KEYUP, WM_KEYUP, PM_REMOVE); printf("key up %d extra %x\n", g, EX);
            g = PeekMessageA(&m, wnd, WM_USER, WM_USER, PM_REMOVE); printf("none %d extra %x\n", g, EX);
            SendMessageA(wnd, WM_USER + 5, 0, 0); printf("after send %x\n", EX);
            PostMessageA(wnd, WM_USER, 0, 0); g = PeekMessageA(&m, wnd, WM_USER, WM_USER, PM_NOREMOVE); printf("posted peek %d extra %x\n", g, EX); g = PeekMessageA(&m, wnd, WM_USER, WM_USER, PM_REMOVE); printf("posted %d extra %x\n", g, EX);
            printf("set %x then %x\n", (unsigned)SetMessageExtraInfo(0x77), EX); g = PeekMessageA(&m, wnd, WM_USER, WM_USER, PM_REMOVE); printf("none %d extra %x\n", g, EX);
            PostMessageA(wnd, WM_USER, 0, 0); g = PeekMessageA(&m, wnd, WM_USER, WM_USER, PM_REMOVE); printf("posted %d extra %x\n", g, EX);
            SetMessageExtraInfo(0x77); Sleep(120); g = PeekMessageA(&m, wnd, WM_TIMER, WM_TIMER, PM_REMOVE); printf("timer %d extra %x\n", g, EX);
            mouse_event(MOUSEEVENTF_MOVE, 5, 0, 0, 0x4444); mouse_event(MOUSEEVENTF_MOVE, 5, 0, 0, 0x5555); Sleep(60); g = PeekMessageA(&m, wnd, WM_MOUSEMOVE, WM_MOUSEMOVE, PM_REMOVE); printf("two moves %d extra %x\n", g, EX);
        }
        fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
    }
    watch = !strcmp(s, "caption") ? 2 : 1;
    if (watch == 2) KillTimer(wnd, 1);
    if (!strcmp(s, "hooks")) { h[0] = SetWindowsHookExA(WH_MOUSE, on_mouse, 0, GetCurrentThreadId()); h[1] = SetWindowsHookExA(WH_KEYBOARD, on_key, 0, GetCurrentThreadId()); h[2] = SetWindowsHookExA(WH_GETMESSAGE, on_get, 0, GetCurrentThreadId()); }
    for (scribble = 0; scribble < 2; scribble++) { printf("scribble %d\n", scribble); for (int how = 0; how < 3; how++) round_of(how); }
    if (!strcmp(s, "plain")) {
        HWND other = CreateWindowExA(WS_EX_TOPMOST, "static", "o", WS_POPUP | WS_VISIBLE, 400, 100, 50, 50, 0, 0, 0, 0);
        for (scribble = 0; scribble < 2; scribble++) { SetForegroundWindow(other); drain(); SetCursorPos(150, 150); drain(); printf("inactive %d\n", GetForegroundWindow() == other); mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0); take("down", WM_LBUTTONDOWN, 0); mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0); take("up", WM_LBUTTONUP, 0); Sleep(GetDoubleClickTime() + 30); }
    }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
