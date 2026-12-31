/* mouseptr.c：EnableMouseInPointer 以后鼠标变成指针消息（WM_POINTER*）。参数：
 * pass 都交给 DefWindowProc；eat 指针消息自己收下；off 没开；thread 只给这一条线程开（user32 的 2561 号）；
 * child 点子窗口；capture 按下时抓住、拖到外面；nc 点标题栏；info 每一步把 GetPointerInfo 填的打出来；
 * peek 队列标志、按范围取、合并；calls 各接口的错误号；never 先说了不要；late 中途才开；two、asleep 两个窗口之间。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
static HWND top, kid; static int eat, info, grab, quiet; static UINT32 last_id = 1; static const char *mode;
static BOOL (WINAPI *p_enable)(BOOL), (WINAPI *p_on)(void), (WINAPI *p_thread)(void), (WINAPI *p_info)(UINT32, POINTER_INFO *), (WINAPI *p_type)(UINT32, POINTER_INPUT_TYPE *);
static BOOL (WINAPI *p_hist)(UINT32, UINT32 *, POINTER_INFO *), (WINAPI *p_frame)(UINT32, UINT32 *, POINTER_INFO *), (WINAPI *p_fhist)(UINT32, UINT32 *, UINT32 *, POINTER_INFO *), (WINAPI *p_cursor)(UINT32, UINT32 *), (WINAPI *p_skip)(UINT32);
static BOOL (WINAPI *p_pen)(UINT32, POINTER_PEN_INFO *), (WINAPI *p_touch)(UINT32, POINTER_TOUCH_INFO *), (WINAPI *p_reg)(HWND, POINTER_INPUT_TYPE), (WINAPI *p_unreg)(HWND, POINTER_INPUT_TYPE), (WINAPI *p_src)(INPUT_MESSAGE_SOURCE *);
static const struct { UINT m; const char *n; } known[] = {
    {0x20,"SETCURSOR"},{0x21,"MOUSEACTIVATE"},{0x84,"NCHITTEST"},{0xa0,"NCMOUSEMOVE"},{0xa1,"NCLBUTTONDOWN"},{0xa2,"NCLBUTTONUP"},{0xa3,"NCLBUTTONDBLCLK"},{0xa4,"NCRBUTTONDOWN"},{0xa5,"NCRBUTTONUP"},{0x7b,"CONTEXTMENU"},
    {0x112,"SYSCOMMAND"},{0x200,"MOUSEMOVE"},{0x201,"LBUTTONDOWN"},{0x202,"LBUTTONUP"},{0x203,"LBUTTONDBLCLK"},{0x204,"RBUTTONDOWN"},{0x205,"RBUTTONUP"},{0x206,"RBUTTONDBLCLK"},{0x207,"MBUTTONDOWN"},{0x208,"MBUTTONUP"},
    {0x20a,"MOUSEWHEEL"},{0x20b,"XBUTTONDOWN"},{0x20c,"XBUTTONUP"},{0x20e,"MOUSEHWHEEL"},{0x210,"PARENTNOTIFY"},{0x215,"CAPTURECHANGED"},{0x2a1,"MOUSEHOVER"},{0x2a2,"NCMOUSELEAVE"},{0x2a3,"MOUSELEAVE"},
    {0x241,"NCPOINTERUPDATE"},{0x242,"NCPOINTERDOWN"},{0x243,"NCPOINTERUP"},{0x245,"POINTERUPDATE"},{0x246,"POINTERDOWN"},{0x247,"POINTERUP"},{0x249,"POINTERENTER"},{0x24a,"POINTERLEAVE"},{0x24b,"POINTERACTIVATE"},{0x24c,"POINTERCAPTURECHANGED"},
    {0x24d,"TOUCHHITTESTING"},{0x24e,"POINTERWHEEL"},{0x24f,"POINTERHWHEEL"},{0x251,"POINTERROUTEDTO"},{0x252,"POINTERROUTEDAWAY"},{0x253,"POINTERROUTEDRELEASED"} };
static const char *who(HWND h) { return !h ? "none" : h == top ? "top" : h == kid ? "kid" : "other"; }
static void tell(UINT32 id)
{
    POINTER_INFO i; POINTER_INPUT_TYPE t = 99; POINT o = {0,0}; UINT32 n = 0; DWORD e; ClientToScreen(top, &o); memset(&i, 0x55, sizeof i); SetLastError(0xdead);
    if (!p_info(id, &i)) { e = GetLastError(); printf("      no info, %lu\n", e); return; }
    p_type(id, &t); SetLastError(0xdead); p_hist(id, &n, 0); e = GetLastError();
    printf("      type %d/%d id %u flags %x device %d target %s at %ld,%ld raw %ld,%ld himetric same %d keys %lx change %d data %d history %u/%u\n", (int)i.pointerType, (int)t, i.pointerId, (unsigned)i.pointerFlags, !!i.sourceDevice, who(i.hwndTarget),
        i.ptPixelLocation.x - o.x, i.ptPixelLocation.y - o.y, i.ptPixelLocationRaw.x - o.x, i.ptPixelLocationRaw.y - o.y, !memcmp(&i.ptHimetricLocation, &i.ptHimetricLocationRaw, 8), i.dwKeyStates, (int)i.ButtonChangeType, (int)i.InputData, (unsigned)i.historyCount, n);
    printf("      time is the message's %d, counter %d, frame %d, himetric %ld,%ld for %ld,%ld\n", i.dwTime == (DWORD)GetMessageTime(), !!i.PerformanceCount, !!i.frameId, i.ptHimetricLocation.x, i.ptHimetricLocation.y, i.ptPixelLocation.x, i.ptPixelLocation.y); (void)e;
}
static int within;
#define E(what, x) do { SetLastError(0xdead); BOOL r_ = (x); DWORD e_ = GetLastError(); printf("%s: %d %lx\n", what, r_, r_ ? 0 : e_); } while (0)
static void calls(UINT32 id)
{
    POINTER_INFO i[3]; UINT32 n = 3, k = 7; POINTER_INPUT_TYPE t = 9; POINTER_PEN_INFO pen; POINTER_TOUCH_INFO touch; memset(i, 0, sizeof i);
    E("info", p_info(id, i)); printf("  %x\n", (unsigned)i[0].pointerFlags); E("info null", p_info(id, 0)); E("type", p_type(id, &t)); printf("  %d\n", (int)t); E("type null", p_type(id, 0)); E("cursor", p_cursor(id, &k)); printf("  %u\n", k); E("cursor null", p_cursor(id, 0));
    E("history", p_hist(id, &n, i)); printf("  %u\n", n); n = 0; E("history none", p_hist(id, &n, 0)); printf("  %u\n", n); n = 1; E("history one", p_hist(id, &n, i)); printf("  %u\n", n); n = 3; E("history no place", p_hist(id, &n, 0)); printf("  %u\n", n); E("history no count", p_hist(id, 0, i));
    n = 3; E("frame", p_frame(id, &n, i)); printf("  %u %x\n", n, (unsigned)i[0].pointerFlags); n = 0; E("frame none", p_frame(id, &n, 0)); printf("  %u\n", n); k = 2; n = 1; E("frame history", p_fhist(id, &k, &n, i)); printf("  %u %u\n", k, n); k = n = 0; E("frame history none", p_fhist(id, &k, &n, 0)); printf("  %u %u\n", k, n);
    E("pen", p_pen(id, &pen)); E("touch", p_touch(id, &touch)); E("info 0", p_info(0, i)); E("info 2", p_info(2, i)); E("skip", p_skip(id)); E("skip again", p_skip(id)); E("skip 77", p_skip(77));
    E("target mouse", p_reg(top, PT_MOUSE)); E("target touch", p_reg(top, PT_TOUCH)); E("untarget", p_unreg(top, PT_TOUCH));
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    int k; POINT o = {0,0}; LRESULT r; INPUT_MESSAGE_SOURCE s = {0};
    for (k = 0; k < (int)(sizeof known / sizeof *known); k++) if (known[k].m == m) break;
    if (k == (int)(sizeof known / sizeof *known) || quiet) return DefWindowProcW(h, m, w, l);
    ClientToScreen(h, &o);
    if (m >= 0x241 && m <= 0x24f && m != 0x24c) { last_id = LOWORD(w); printf("  %s %s id %u hi %x at %d,%d", who(h), known[k].n, LOWORD(w), HIWORD(w), (short)LOWORD(l) - (int)o.x, (short)HIWORD(l) - (int)o.y); }
    else if (m == 0x24c) printf("  %s %s id %u hi %x to %s", who(h), known[k].n, LOWORD(w), HIWORD(w), who((HWND)l));
    else if (m == 0x215) printf("  %s %s to %s", who(h), known[k].n, who((HWND)l));
    else if (m == 0x20) printf("  %s %s for %s hit %d by %x", who(h), known[k].n, who((HWND)w), (short)LOWORD(l), HIWORD(l));
    else if (m == 0x21) printf("  %s %s for %s hit %d by %x", who(h), known[k].n, who((HWND)w), (short)LOWORD(l), HIWORD(l));
    else if (m == 0x7b) printf("  %s %s for %s", who(h), known[k].n, who((HWND)w));
    else if (m == 0x84 || (m >= 0xa0 && m <= 0xa5) || m == 0x20a || m == 0x20e) printf("  %s %s %llx at %d,%d", who(h), known[k].n, (unsigned long long)w, (short)LOWORD(l) - (int)o.x, (short)HIWORD(l) - (int)o.y);
    else printf("  %s %s %llx at %d,%d", who(h), known[k].n, (unsigned long long)w, (short)LOWORD(l), (short)HIWORD(l));
    if (p_src && p_src(&s)) printf(" from %d/%d", (int)s.deviceType, (int)s.originId);
    printf(" extra %lx sent %d\n", (unsigned long)GetMessageExtraInfo(), !!InSendMessage());
    if (info && m >= 0x241 && m <= 0x24f && m != 0x24c) tell(LOWORD(w));
    if (within && m >= 0x241 && m <= 0x24f && m != 0x24c) { calls(LOWORD(w)); within = 0; }
    if (m == 0x246 && grab) { printf("  capture was %s\n", who(SetCapture(h))); }
    if (m == 0x247 && grab) { printf("  release %d\n", ReleaseCapture()); }
    if (eat && m >= 0x241 && m <= 0x24f) return 0;
    if (m == 0x112 || m == 0x7b) return 0;
    if (m == 0xa1 || m == 0xa4) return 0;
    r = DefWindowProcW(h, m, w, l); if (m != 0x84 && r) printf("  %s %s answered %lld\n", who(h), known[k].n, (long long)r); return r;
}
static void pump(int ms) { MSG m; DWORD end = GetTickCount() + ms; for (;;) { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); } if ((int)(end - GetTickCount()) <= 0) break; Sleep(2); } }
static void mouse(DWORD f, int x, int y, DWORD data)
{
    INPUT i = {0}; int W = GetSystemMetrics(SM_CXSCREEN), H = GetSystemMetrics(SM_CYSCREEN); POINT p = {x, y}; ClientToScreen(top, &p); i.type = INPUT_MOUSE; i.mi.dwFlags = f; i.mi.mouseData = data;
    if (f & MOUSEEVENTF_MOVE) { i.mi.dwFlags |= MOUSEEVENTF_ABSOLUTE; i.mi.dx = (p.x * 65536 + W - 1) / W; i.mi.dy = (p.y * 65536 + H - 1) / H; } SendInput(1, &i, sizeof i);
}
#define STEP(name, ...) do { printf("- %s\n", name); mouse(__VA_ARGS__); pump(80); } while (0)
static void windows(void)
{
    WNDCLASSW c = {0}; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(0); c.lpszClassName = L"mouseptr"; c.hCursor = LoadCursorW(0, (LPCWSTR)IDC_ARROW); c.style = CS_DBLCLKS; RegisterClassW(&c); quiet = 1; SetCursorPos(900, 700);
    top = CreateWindowExW(WS_EX_TOPMOST, L"mouseptr", L"t", WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, 100, 100, 400, 300, 0, 0, c.hInstance, 0); if (!strcmp(mode, "two") || !strcmp(mode, "asleep")) kid = CreateWindowExW(WS_EX_TOPMOST, L"mouseptr", L"k", WS_POPUP | WS_VISIBLE, 520, 120, 200, 200, 0, 0, c.hInstance, 0);
    if (!strcmp(mode, "child")) kid = CreateWindowExW(0, L"mouseptr", L"k", WS_CHILD | WS_VISIBLE, 50, 50, 100, 80, top, 0, c.hInstance, 0);
    ShowWindow(top, SW_SHOWNORMAL); SetForegroundWindow(top); pump(300); quiet = 0;
}
static void enable(void) { SetLastError(0xdead); BOOL r = p_enable(TRUE); DWORD e = GetLastError(); printf("enable %d %lu, is on %d\n", r, r ? 0 : e, p_on()); }
static void queue(const char *n)
{
    DWORD a; MSG m; int k; static const struct { const char *n; UINT a, b, f; } by[] = { {"mouse range",0x200,0x20e,0}, {"nc range",0xa0,0xad,0}, {"move only",0x200,0x200,0}, {"buttons",0x201,0x209,0}, {"pointer range",0x241,0x24f,0}, {"update only",0x245,0x245,0}, {"by QS_MOUSE",0,0,QS_MOUSE<<16}, {"by QS_POINTER",0,0,0x1000<<16}, {"by QS_KEY",0,0,QS_KEY<<16}, {"any",0,0,0} };
    quiet = 1; a = GetQueueStatus(0x1cff); printf("%s: status %x/%x input %d", n, HIWORD(a), LOWORD(a), !!GetInputState());
    for (k = 0; k < 10; k++) { m.message = 0; if (PeekMessageW(&m, 0, by[k].a, by[k].b, PM_NOREMOVE | by[k].f)) printf(", %s %x", by[k].n, m.message); } a = GetQueueStatus(0x1cff); printf(", then %x/%x\n", HIWORD(a), LOWORD(a)); quiet = 0;
}
int main(int c, char **v)
{
    HMODULE u = GetModuleHandleA("user32"); setvbuf(stdout, 0, _IONBF, 0); mode = c > 1 ? v[1] : "pass";
#define G(p, n) p = (void *)GetProcAddress(u, n)
    G(p_enable, "EnableMouseInPointer"); G(p_on, "IsMouseInPointerEnabled"); G(p_thread, (char *)2561); G(p_info, "GetPointerInfo"); G(p_type, "GetPointerType"); G(p_hist, "GetPointerInfoHistory"); G(p_frame, "GetPointerFrameInfo"); G(p_fhist, "GetPointerFrameInfoHistory");
    G(p_cursor, "GetPointerCursorId"); G(p_skip, "SkipPointerFrameMessages"); G(p_pen, "GetPointerPenInfo"); G(p_touch, "GetPointerTouchInfo"); G(p_reg, "RegisterPointerInputTarget"); G(p_unreg, "UnregisterPointerInputTarget"); G(p_src, "GetCurrentInputMessageSource");
    eat = !strcmp(mode, "eat") || !strcmp(mode, "info"); info = !strcmp(mode, "info") || !strcmp(mode, "thread"); grab = !strcmp(mode, "capture");
    if (!strcmp(mode, "calls")) {
        POINTER_INFO i; POINTER_INPUT_TYPE t = 9;
        printf("is on %d\n", p_on()); E("info 1", p_info(1, &i)); E("type 1", p_type(1, &t)); printf("  %d\n", (int)t); E("type 77", p_type(77, &t)); E("type 0", p_type(0, &t)); E("on 5", p_enable(5)); E("on", p_enable(TRUE)); E("on again", p_enable(TRUE)); E("off after", p_enable(FALSE)); E("on 5", p_enable(5)); printf("is on %d\n", p_on());
        E("info 1", p_info(1, &i)); eat = 1; windows(); within = 1; mouse(MOUSEEVENTF_MOVE, 20, 20, 0); pump(80); mouse(MOUSEEVENTF_MOVE, 24, 24, 0); pump(80); E("later, info", p_info(1, &i)); printf("  %x\n", (unsigned)i.pointerFlags); return 0;
    }
    if (!strcmp(mode, "never")) { E("off", p_enable(FALSE)); E("on", p_enable(TRUE)); E("off again", p_enable(FALSE)); printf("is on %d, thread %d\n", p_on(), p_thread()); return 0; }
    if (strcmp(mode, "off") && strcmp(mode, "late") && strcmp(mode, "thread")) enable();
    if (!strcmp(mode, "thread")) { BOOL r = p_thread(); printf("thread %d, is on %d\n", r, p_on()); }
    windows();
    if (!strcmp(mode, "late")) { STEP("move before", MOUSEEVENTF_MOVE, 30, 30, 0); enable(); STEP("move after", MOUSEEVENTF_MOVE, 35, 35, 0); }
    if (!strcmp(mode, "peek")) {
        eat = 1; mouse(MOUSEEVENTF_MOVE, 20, 20, 0); Sleep(50); queue("moved"); mouse(MOUSEEVENTF_MOVE, 22, 22, 0); mouse(MOUSEEVENTF_MOVE, 24, 25, 0); Sleep(50); queue("moved more"); info = 1; pump(80); info = 0;
        mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0); Sleep(50); queue("pressed"); mouse(MOUSEEVENTF_MOVE, 40, 40, 0); mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0); mouse(MOUSEEVENTF_WHEEL, 0, 0, 120); Sleep(50); queue("dragged, let go, wheel"); info = 1; pump(80); printf("async %d key %d\n", GetAsyncKeyState(VK_LBUTTON) < 0, GetKeyState(VK_LBUTTON) < 0); return 0;
    }
    if (!strcmp(mode, "nc") || !strcmp(mode, "two") || !strcmp(mode, "asleep")) goto on;
    STEP("enter", MOUSEEVENTF_MOVE, 20, 20, 0); STEP("move", MOUSEEVENTF_MOVE, 30, 32, 0); STEP("left down", MOUSEEVENTF_LEFTDOWN, 0, 0, 0); STEP("drag", MOUSEEVENTF_MOVE, 36, 32, 0); STEP("right down too", MOUSEEVENTF_RIGHTDOWN, 0, 0, 0); STEP("left up", MOUSEEVENTF_LEFTUP, 0, 0, 0); STEP("right up", MOUSEEVENTF_RIGHTUP, 0, 0, 0);
    STEP("click 1 down", MOUSEEVENTF_LEFTDOWN, 0, 0, 0); STEP("click 1 up", MOUSEEVENTF_LEFTUP, 0, 0, 0); STEP("click 2 down", MOUSEEVENTF_LEFTDOWN, 0, 0, 0); STEP("click 2 up", MOUSEEVENTF_LEFTUP, 0, 0, 0);
    STEP("middle down", MOUSEEVENTF_MIDDLEDOWN, 0, 0, 0); STEP("middle up", MOUSEEVENTF_MIDDLEUP, 0, 0, 0); STEP("x2 down", MOUSEEVENTF_XDOWN, 0, 0, XBUTTON2); STEP("x2 up", MOUSEEVENTF_XUP, 0, 0, XBUTTON2); STEP("wheel", MOUSEEVENTF_WHEEL, 0, 0, 120); STEP("wheel across", MOUSEEVENTF_HWHEEL, 0, 0, (DWORD)-240);
    if (kid) { STEP("onto the child", MOUSEEVENTF_MOVE, 70, 70, 0); STEP("down", MOUSEEVENTF_LEFTDOWN, 0, 0, 0); STEP("up", MOUSEEVENTF_LEFTUP, 0, 0, 0); STEP("wheel", MOUSEEVENTF_WHEEL, 0, 0, 120); STEP("off the child", MOUSEEVENTF_MOVE, 20, 20, 0); }
on: if (!strcmp(mode, "two") || !strcmp(mode, "asleep")) {
        STEP("onto the first", MOUSEEVENTF_MOVE, 20, 20, 0); if (!strcmp(mode, "asleep")) { quiet = 1; SetForegroundWindow(top); pump(50); quiet = 0; } STEP("onto the second", MOUSEEVENTF_MOVE, 440, 30, 0); STEP("down", MOUSEEVENTF_LEFTDOWN, 0, 0, 0); STEP("drag back", MOUSEEVENTF_MOVE, 20, 20, 0); STEP("up", MOUSEEVENTF_LEFTUP, 0, 0, 0); STEP("move", MOUSEEVENTF_MOVE, 22, 22, 0);
        printf("- the first goes away\n"); ShowWindow(top, SW_HIDE); pump(120); return 0; }
    if (!strcmp(mode, "nc")) { STEP("onto the title", MOUSEEVENTF_MOVE, 100, -10, 0); STEP("right down", MOUSEEVENTF_RIGHTDOWN, 0, 0, 0); STEP("right up", MOUSEEVENTF_RIGHTUP, 0, 0, 0); STEP("onto the edge", MOUSEEVENTF_MOVE, 389, 100, 0); STEP("edge down", MOUSEEVENTF_LEFTDOWN, 0, 0, 0); STEP("edge up", MOUSEEVENTF_LEFTUP, 0, 0, 0); }
    if (!strcmp(mode, "capture")) { STEP("down", MOUSEEVENTF_LEFTDOWN, 0, 0, 0); STEP("drag out", MOUSEEVENTF_MOVE, 600, 400, 0); STEP("up outside", MOUSEEVENTF_LEFTUP, 0, 0, 0); STEP("move outside", MOUSEEVENTF_MOVE, 610, 400, 0); STEP("back", MOUSEEVENTF_MOVE, 20, 20, 0); }
    STEP("leave", MOUSEEVENTF_MOVE, 620, 420, 0); return 0;
}
