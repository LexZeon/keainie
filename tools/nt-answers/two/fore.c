/* SPDX-License-Identifier: MIT
 * 前台窗口在两个进程之间换（文档「SetForegroundWindow」「AllowSetForegroundWindow」「LockSetForegroundWindow」「GetForegroundWindow」
 * 「GetGUIThreadInfo」「WM_ACTIVATEAPP」）：谁换得到、两边各收到什么、窗口没了进程没了以后给谁。
 * 一幕一对新进程：P 先开窗口到前台，再开子进程 C。一行一步：做的答什么、错误码，做完以后两边各自看到的前台、活动窗口、焦点，
 * 再是两边各收到的消息。窗口叫 p1、p2、c1、c2，别的程序的叫 o；线程叫 P、C。
 *   fore            小题天天跑的几幕（first hide leave killed back3 use4 key3 gone1 gone4 lock1）
 *   fore <幕>       只这一幕
 * 谁许把前台拿走是整台机器记着的：有人调过 AllowSetForegroundWindow、按过键以后不一样。答案是在新机器上这样一串串接着问的：first 到 owned、
 * right1 到 grand、back1 到 back8、use1 到 use6、use7、key1 到 key7、key8 key9、late1 到 late4、
 * gone1 到 gone4、lock1、lock2 到 lock4、lock5 到 lock13、lock14、lock15、lock16 lock17、lock18、mod1 到 mod7、time1；没分开的，前面几幕没人调过、没按过键。
 * 不许到前台、只在自己线程里激活过的窗口后来到了前台，真机有时来两条一样的 WM_NCACTIVATE(1)、有时一条（同一步问七回是 1、2、2、1、2、1、1），
 * 只记一条；答案文件里六处两条的也照这样改成了一条 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { NEW, SHOW, FRONT, KILL, ALLOW, LOCK, ACTIVE, FOCUS, TOP, POS, LOOK, DEAF, LEAVE, ATTACH, ASYNC, SWITCH, GUI, CAPTURE, HUNG, SEND, PLACE, CLOSE, NOTHING, POPUP, ENABLE, WHERE, LONE, KEY, SETCURSOR, THREAD, END, HELP, UNHELP, TYPE, TIMEOUT, HOLD, STATE, HOTKEY, CHORD };
typedef struct {
    volatile LONG quiet[3];
    int op; UINT64 a[5]; INT64 r; DWORD e;
    char log[3][1500], text[300];
    DWORD pid[3], tid[3];
    struct { HWND h; char n[4]; } names[16]; volatile LONG count;
} SHARED;
static SHARED *s; static HANDLE go, done; static int me; static HINSTANCE inst;

static const char *nameof(HWND h)
{
    if (!h) return "0";
    for (int i = 0; i < s->count; i++) if (s->names[i].h == h) return s->names[i].n;
    return "o";
}
static HWND at(const char *n) { if (!n[0] || n[0] == '0') return NULL; for (int i = 0; i < s->count; i++) if (!strcmp(s->names[i].n, n)) return s->names[i].h; return (HWND)(ULONG_PTR)0x7ffe; }
static const char *thread(LPARAM t) { return !t ? "0" : (DWORD)t == s->tid[0] ? "P" : (DWORD)t == s->tid[1] ? "C" : (DWORD)t == s->tid[2] ? "D" : "o"; }
static void note(const char *f, ...) { char *to = s->log[me]; size_t n = strlen(to); va_list v; va_start(v, f); vsnprintf(to + n, sizeof(s->log[0]) - n, f, v); va_end(v); }

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    const char *n = nameof(h); const char *how = InSendMessageEx(NULL) & ISMEX_SEND ? "*" : "";
    switch (m) {
    case WM_ACTIVATEAPP: note(" %s:app%d(%s)%s", n, (int)w, thread(l), how); break;
    case WM_ACTIVATE: note(" %s:act%x(%s)%s", n, (int)w, nameof((HWND)l), how); break;
    case WM_NCACTIVATE: { /* 紧挨着重复的 nc1 只记一条，见开头 */
        char one[40]; snprintf(one, sizeof(one), " %s:nc%d%s", n, (int)w, how); size_t all = strlen(s->log[me]), last = strlen(one);
        if (w != 1 || all < last || strcmp(s->log[me] + all - last, one)) note("%s", one);
        break;
    }
    case WM_SETFOCUS: note(" %s:focus(%s)", n, nameof((HWND)w)); break;
    case WM_KILLFOCUS: note(" %s:blur(%s)", n, nameof((HWND)w)); break;
    case WM_CANCELMODE: note(" %s:cancel", n); break;
    case WM_CAPTURECHANGED: note(" %s:lost(%s)", n, nameof((HWND)l)); break;
    case WM_DESTROY: note(" %s:destroy", n); break;
    case WM_SHOWWINDOW: note(" %s:show%d,%d", n, (int)w, (int)l); break;
    case WM_APP + 1: return 7;
    /* 热键来了：wParam 是 1 的只记，2 当场把自己换到前台，3 当场显示自己 */
    case WM_HOTKEY: note(" %s:hot%d", n, (int)w); if (w == 2) note("=%d", SetForegroundWindow(h)); if (w == 3) note("=%d", ShowWindow(h, SW_SHOW)); return 0;
    /* 字母键：取到它的时候看到 Shift、Ctrl 按着的带上 +S、+C */
    case WM_KEYDOWN: if (w >= 'A' && w <= 'Z') note(" %s:key%c%s%s", n, (int)w, GetKeyState(VK_SHIFT) < 0 ? "+S" : "", GetKeyState(VK_CONTROL) < 0 ? "+C" : ""); break;
    }
    return DefWindowProcW(h, m, w, l);
}

static void add(const char *n, HWND h) { int i = s->count; s->names[i].h = h; strcpy(s->names[i].n, n); s->count = i + 1; }
/* 名字放在 a[] 里：不到 8 个字节 */
static UINT64 N(const char *n) { UINT64 v = 0; memcpy(&v, n, strlen(n)); return v; }
static HWND W(UINT64 v) { char n[9] = { 0 }; memcpy(n, &v, 8); return at(n); }

/* 按下、抬起 Shift 或者鼠标中键 */
static void press(int mouse, int down)
{
    INPUT k; memset(&k, 0, sizeof(k)); k.type = mouse ? INPUT_MOUSE : INPUT_KEYBOARD;
    if (mouse) k.mi.dwFlags = down ? MOUSEEVENTF_MIDDLEDOWN : MOUSEEVENTF_MIDDLEUP; else { k.ki.wVk = VK_SHIFT; k.ki.dwFlags = down ? 0 : KEYEVENTF_KEYUP; }
    SendInput(1, &k, sizeof(k));
}
static DWORD WINAPI later(void *p) { Sleep(300); SetForegroundWindow((HWND)p); return 0; }
static DWORD WINAPI fresh(void *p);
static HANDLE process, helper; static const char *scene; static int step;
static BOOL start(const char *what, const char *more, HANDLE *kept);
static INT64 act(void)
{
    UINT64 *a = s->a; HWND h = W(a[0]); RECT r;
    switch (s->op) {
    case NEW: { char n[9] = { 0 }; memcpy(n, &a[0], 8); WCHAR title[9]; for (int i = 0; i < 9; i++) title[i] = n[i];
        /* a[1] 样式，a[2] 主人或父窗口，a[3] 扩展样式。先记下名字再让它露面 */
        h = CreateWindowExW((DWORD)a[3], L"ForeWindow", title, (DWORD)a[1] & ~WS_VISIBLE, 50 + 40 * s->count, 60 + 30 * s->count, 200, 150, W(a[2]), NULL, inst, NULL);
        if (!h) return 0;
        DWORD e = GetLastError(); add(n, h); SetLastError(e);
        if (a[1] & WS_VISIBLE) ShowWindow(h, SW_SHOW);
        return 1; }
    case SHOW: return ShowWindow(h, (int)a[1]);
    case ASYNC: return ShowWindowAsync(h, (int)a[1]);
    case FRONT: return SetForegroundWindow(h);
    case KILL: return DestroyWindow(h);
    case ALLOW: return AllowSetForegroundWindow((DWORD)a[0]);
    case LOCK: return LockSetForegroundWindow((UINT)a[0]);
    case ACTIVE: strcpy(s->text, nameof(SetActiveWindow(h))); return -1;
    case FOCUS: strcpy(s->text, nameof(SetFocus(h))); return -1;
    case CAPTURE: strcpy(s->text, nameof(SetCapture(h))); return -1;
    case TOP: return BringWindowToTop(h);
    case POS: return SetWindowPos(h, W(a[1]), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | (UINT)a[2]);
    case SWITCH: SwitchToThisWindow(h, (BOOL)a[1]); return 1;
    case ATTACH: return AttachThreadInput(s->tid[(int)a[0]], s->tid[(int)a[1]], (BOOL)a[2]);
    case LOOK: snprintf(s->text, sizeof(s->text), "fg=%s act=%s foc=%s cap=%s", nameof(GetForegroundWindow()), nameof(GetActiveWindow()), nameof(GetFocus()), nameof(GetCapture())); return 1;
    case GUI: { GUITHREADINFO g; memset(&g, 0, sizeof(g)); g.cbSize = sizeof(g); BOOL b = GetGUIThreadInfo((DWORD)a[0] ? s->tid[(int)a[0] - 1] : 0, &g); DWORD e = GetLastError();
        snprintf(s->text, sizeof(s->text), "act=%s foc=%s cap=%s caret=%s move=%s menu=%s flags=%lx", nameof(g.hwndActive), nameof(g.hwndFocus), nameof(g.hwndCapture), nameof(g.hwndCaret), nameof(g.hwndMoveSize), nameof(g.hwndMenuOwner), g.flags & ~1ul); SetLastError(e); return b; }
    case DEAF: s->quiet[me] = (LONG)a[0]; return 1;
    case HUNG: return IsHungAppWindow(h);
    case SEND: { DWORD_PTR got = 0; LRESULT n = SendMessageTimeoutW(h, WM_APP + 1, 0, 0, (UINT)a[1], (UINT)a[2], &got); return n ? (INT64)got : -2; }
    case PLACE: { WINDOWPLACEMENT p = { sizeof(p) }; GetWindowPlacement(h, &p); p.showCmd = (UINT)a[1]; return SetWindowPlacement(h, &p); }
    case CLOSE: { DWORD t; HANDLE k = CreateThread(NULL, 0, later, (void *)h, 0, &t); CloseHandle(k); return 1; }
    case POPUP: strcpy(s->text, nameof(GetLastActivePopup(h))); return -1;
    case ENABLE: return EnableWindow(h, (BOOL)a[1]);
    case WHERE: GetWindowRect(h, &r); return r.left;
    /* 新开一条线程，它开一扇叫 a[0] 的窗口，过一会儿退出 */
    case THREAD: { DWORD t; int before = s->count; HANDLE k = CreateThread(NULL, 0, fresh, (void *)a[0], 0, &t); for (int i = 0; i < 100 && s->count == before; i++) Sleep(20); CloseHandle(k); return s->count - before; }
    case SETCURSOR: GetWindowRect(h, &r); return SetCursorPos(r.left + 100, r.top + 80);
    /* 按一下 Shift；a[0] 是 1 的动一下鼠标，不按 */
    case KEY: { INPUT k[2]; memset(k, 0, sizeof(k)); if (a[0]) { k[0].type = INPUT_MOUSE; k[0].mi.dx = k[0].mi.dy = 3; k[0].mi.dwFlags = MOUSEEVENTF_MOVE; return SendInput(1, k, sizeof(*k)); }
        k[0].type = k[1].type = INPUT_KEYBOARD; k[0].ki.wVk = k[1].ki.wVk = VK_SHIFT; k[1].ki.dwFlags = KEYEVENTF_KEYUP; return SendInput(2, k, sizeof(*k)); }
    /* 再开一个进程，它开一扇叫 a[0] 的窗口、过一会儿退出 */
    case LONE: { char path[300], line[600]; STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; GetModuleFileNameA(NULL, path, sizeof(path));
        /* a[1]：1 是按着 Shift 开它，它的窗口出来以前抬起来；2 是它的窗口出来以前再按一下；3、4 是同样的，鼠标中键 */
        snprintf(line, sizeof(line), "\"%s\" lone %lu %llu %d", path, s->pid[0], a[0], a[1] ? 700 : 0); int before = s->count;
        if (a[1]) press((int)a[1] > 2, 1);
        if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 0;
        if (a[1]) { Sleep(300); press((int)a[1] > 2, 0); if (!(a[1] & 1)) { press((int)a[1] > 2, 1); press((int)a[1] > 2, 0); } }
        for (int i = 0; i < 200 && s->count == before; i++) Sleep(20);
        CloseHandle(pi.hProcess); CloseHandle(pi.hThread); SetLastError(777); return s->count - before; }
    /* 只有 P 做的：把 C 强行结束、等到它没了；a[0] 不是 0 的马上再开一个帮手，只建一扇不显示的窗口（1）、消息窗口（2）。HELP 是单独开，
       UNHELP 是叫帮手自己走 */
    case END: { BOOL b = TerminateProcess(process, 9); WaitForSingleObject(process, 5000); if (!a[0]) return b; }
    case HELP: { char kind[9]; snprintf(kind, sizeof(kind), "%d", (int)a[0]); s->tid[2] = 0; start("help", kind, &helper); for (int i = 0; i < 400 && !s->tid[2]; i++) Sleep(10); return s->tid[2] != 0; }
    case UNHELP: PostThreadMessageW(s->tid[2], WM_QUIT, 0, 0); return WaitForSingleObject(helper, 5000) == WAIT_OBJECT_0;
    /* 按一下字母键 */
    case TYPE: { INPUT k[2]; memset(k, 0, sizeof(k)); k[0].type = k[1].type = INPUT_KEYBOARD; k[0].ki.wVk = k[1].ki.wVk = (WORD)a[0]; k[1].ki.dwFlags = KEYEVENTF_KEYUP; return SendInput(2, k, sizeof(*k)); }
    /* 按下（a[1] 是 0）、抬起键 a[0]；这条线程看它按着没有：GetKeyState、GetAsyncKeyState，大写锁定的连亮没亮 */
    case HOLD: { INPUT k; memset(&k, 0, sizeof(k)); k.type = INPUT_KEYBOARD; k.ki.wVk = (WORD)a[0]; k.ki.dwFlags = a[1] ? KEYEVENTF_KEYUP : 0; return SendInput(1, &k, sizeof(k)); }
    case STATE: snprintf(s->text, sizeof(s->text), "key=%d async=%d%s", GetKeyState((int)a[0]) < 0, GetAsyncKeyState((int)a[0]) < 0, a[0] != VK_CAPITAL ? "" : GetKeyState(VK_CAPITAL) & 1 ? " on" : " off"); return 1;
    /* 登记 Ctrl+Shift+F8（a[1] 是 1 的加 Alt）给窗口 a[0]，号是 a[2]；按一下它（a[0] 是 1 的加 Alt） */
    case HOTKEY: return RegisterHotKey(h, (int)a[2], MOD_CONTROL | MOD_SHIFT | (a[1] ? MOD_ALT : 0), VK_F8);
    case CHORD: { WORD keys[4] = { VK_CONTROL, VK_SHIFT, VK_MENU, VK_F8 }; INPUT k[8]; int n = 0; memset(k, 0, sizeof(k));
        for (int i = 0; i < 4; i++) if (i != 2 || a[0]) { k[n].type = INPUT_KEYBOARD; k[n++].ki.wVk = keys[i]; }
        for (int i = 3; i >= 0; i--) if (i != 2 || a[0]) { k[n].type = INPUT_KEYBOARD; k[n].ki.dwFlags = KEYEVENTF_KEYUP; k[n++].ki.wVk = keys[i]; }
        return SendInput(n, k, sizeof(*k)) == (UINT)n; }
    /* 前台锁的时间（SPI_SETFOREGROUNDLOCKTIMEOUT）：a[1] 是 1 的设成 a[0]；都答设以后读回来的 */
    case TIMEOUT: { DWORD now = 0; BOOL b = a[1] ? SystemParametersInfoW(SPI_SETFOREGROUNDLOCKTIMEOUT, 0, (void *)(ULONG_PTR)a[0], 0) : TRUE; DWORD e = GetLastError();
        SystemParametersInfoW(SPI_GETFOREGROUNDLOCKTIMEOUT, 0, &now, 0); snprintf(s->text, sizeof(s->text), "now=%lu", now); SetLastError(e); return b; }
    }
    return 0;
}

static void pump(DWORD ms)
{
    DWORD until = GetTickCount() + ms; MSG m;
    for (;;) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        int left = (int)(until - GetTickCount()); if (left <= 0) return;
        MsgWaitForMultipleObjects(0, NULL, FALSE, left, QS_ALLINPUT);
    }
}
static DWORD WINAPI fresh(void *p)
{
    char n[9] = { 0 }; memcpy(n, &p, 8); HWND h = CreateWindowExW(0, L"ForeWindow", L"fresh", WS_OVERLAPPEDWINDOW, 300, 300, 200, 150, NULL, NULL, inst, NULL);
    ShowWindow(h, SW_SHOW); pump(100); add(n, h); pump(1200); return 0;
}
/* 再开一份自己当 `what`：`more` 是它的参数 */
static BOOL start(const char *what, const char *more, HANDLE *kept)
{
    char path[300], line[600]; STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi; GetModuleFileNameA(NULL, path, sizeof(path));
    snprintf(line, sizeof(line), "\"%s\" %s %lu %s", path, what, s->pid[0], more);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return FALSE;
    CloseHandle(pi.hThread); *kept = pi.hProcess; return TRUE;
}
static int run(void) { s->text[0] = 0; SetLastError(777); s->r = act(); s->e = GetLastError(); return 0; }

static int child(void)
{
    MSG m;
    for (;;) {
        DWORD w = s->quiet[1] ? WaitForSingleObject(go, INFINITE) : MsgWaitForMultipleObjects(1, &go, FALSE, INFINITE, QS_ALLINPUT);
        if (w == WAIT_OBJECT_0) {
            if (s->op == LEAVE) { if (s->a[0]) TerminateProcess(GetCurrentProcess(), 5); SetEvent(done); return 0; }
            run(); SetEvent(done);
        }
        if (!s->quiet[1]) while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    }
}

static void ask(int who, int op, UINT64 a, UINT64 b, UINT64 c, UINT64 d)
{
    s->op = op; s->a[0] = a; s->a[1] = b; s->a[2] = c; s->a[3] = d;
    if (!who) { run(); return; }
    HANDLE both[2] = { done, process }; MSG m; SetEvent(go);
    for (;;) {
        DWORD w = s->quiet[0] ? WaitForMultipleObjects(2, both, FALSE, 20000) : MsgWaitForMultipleObjects(2, both, FALSE, 20000, QS_ALLINPUT);
        if (w == WAIT_OBJECT_0 || w == WAIT_OBJECT_0 + 1) return;
        if (w == WAIT_TIMEOUT) { printf("FG/%s.%d 没答\n", scene, step); fflush(stdout); TerminateProcess(process, 9); return; }
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    }
}
static int over(void) { return WaitForSingleObject(process, 0) == WAIT_OBJECT_0; }
/* 做一步，等两边都安静了，打一行 */
static void tell(int who, const char *what, int op, UINT64 a, UINT64 b, UINT64 c, UINT64 d)
{
    static char out[5000]; char r[400]; s->log[0][0] = s->log[1][0] = 0; step++;
    ask(who, op, a, b, c, d);
    if (s->r == -1) snprintf(r, sizeof(r), "%s", s->text); else snprintf(r, sizeof(r), "%lld%s%s", (long long)s->r, s->text[0] ? " " : "", s->text);
    int n = snprintf(out, sizeof(out), "%s e=%lu", r, s->e);
    if (s->quiet[0]) Sleep(250); else pump(250);
    for (int i = 0; i < 2; i++) { if (i && over()) { n += snprintf(out + n, sizeof(out) - n, " | gone"); break; } ask(i, LOOK, 0, 0, 0, 0); n += snprintf(out + n, sizeof(out) - n, " | %s %s", i ? "C" : "P", s->text); }
    printf("FG/%s.%d %s %s | p%s | c%s\n", scene, step, what, out, s->log[0], s->log[1]); fflush(stdout);
}
#define P(what, op, a, b, c, d) tell(0, what, op, a, b, c, d)
/* P 做一步，只取 `ms` 毫秒的消息，打收到的、自己的活动窗口：不问前台是谁 */
static void still(const char *what, DWORD ms, int op, UINT64 a, UINT64 b)
{
    s->log[0][0] = s->log[1][0] = 0; step++; ask(0, op, a, b, 0, 0); INT64 r = s->r; pump(ms);
    printf("FG/%s.%d %s %lld act=%s | p%s\n", scene, step, what, (long long)r, nameof(GetActiveWindow()), s->log[0]); fflush(stdout);
}
#define C(what, op, a, b, c, d) tell(1, what, op, a, b, c, d)
#define TOPW (WS_OVERLAPPEDWINDOW | WS_VISIBLE)

/* 子进程头一个窗口、第二个窗口 */
static void s_first(void)
{
    C("nothing", NOTHING, 0, 0, 0, 0);
    C("gui0", GUI, 0, 0, 0, 0);
    C("guiP", GUI, 1, 0, 0, 0);
    C("new c1", NEW, N("c1"), TOPW, 0, 0);
    P("gui0", GUI, 0, 0, 0, 0);
    P("guiC", GUI, 2, 0, 0, 0);
    P("guiP", GUI, 1, 0, 0, 0);
    C("new c2", NEW, N("c2"), TOPW, 0, 0);
    P("front p1", FRONT, N("p1"), 0, 0, 0);
    C("kill c2", KILL, N("c2"), 0, 0, 0);
    C("kill c1", KILL, N("c1"), 0, 0, 0);
    C("new c3", NEW, N("c3"), TOPW, 0, 0);
}
/* 前台的进程把别人的窗口换到前台，再换回来 */
static void s_give(void)
{
    C("new c1", NEW, N("c1"), WS_OVERLAPPEDWINDOW, 0, 0);
    C("na c1", SHOW, N("c1"), SW_SHOWNA, 0, 0);
    P("front c1", FRONT, N("c1"), 0, 0, 0);
    P("front c1 again", FRONT, N("c1"), 0, 0, 0);
    P("front p1", FRONT, N("p1"), 0, 0, 0);
    C("front p1", FRONT, N("p1"), 0, 0, 0);
    C("front c1", FRONT, N("c1"), 0, 0, 0);
    P("front c1", FRONT, N("c1"), 0, 0, 0);
    C("front p2", FRONT, N("p2"), 0, 0, 0);
    P("front c1", FRONT, N("c1"), 0, 0, 0);
    C("front 0", FRONT, N("0"), 0, 0, 0);
    C("front bad", FRONT, N("??"), 0, 0, 0);
}
/* 许不许 */
static void s_allow(void)
{
    C("allow from behind", ALLOW, s->pid[0], 0, 0, 0);
    C("new c1", NEW, N("c1"), WS_OVERLAPPEDWINDOW, 0, 0);
    C("na c1", SHOW, N("c1"), SW_SHOWNA, 0, 0);
    P("allow C", ALLOW, s->pid[1], 0, 0, 0);
    C("front c1", FRONT, N("c1"), 0, 0, 0);
    P("front p1", FRONT, N("p1"), 0, 0, 0);
    C("allow P", ALLOW, s->pid[0], 0, 0, 0);
    P("front p1 allowed", FRONT, N("p1"), 0, 0, 0);
    C("front c1", FRONT, N("c1"), 0, 0, 0);
    P("allow any", ALLOW, ASFW_ANY, 0, 0, 0);
    C("front c1 any", FRONT, N("c1"), 0, 0, 0);
    C("allow bad", ALLOW, 0x7ffffffc, 0, 0, 0);
    C("allow self", ALLOW, s->pid[1], 0, 0, 0);
    C("allow 0", ALLOW, 0, 0, 0, 0);
    C("lock", LOCK, LSFW_LOCK, 0, 0, 0);
    P("front p1 locked", FRONT, N("p1"), 0, 0, 0);
    P("unlock from behind", LOCK, LSFW_UNLOCK, 0, 0, 0);
    C("unlock", LOCK, LSFW_UNLOCK, 0, 0, 0);
    C("lock bad", LOCK, 7, 0, 0, 0);
}
/* 藏起来、最小化、销毁、退出：前台给谁 */
static void s_hide(void)
{
    C("new c1", NEW, N("c1"), TOPW, 0, 0);
    C("hide c1", SHOW, N("c1"), SW_HIDE, 0, 0);
    C("show c1", SHOW, N("c1"), SW_SHOW, 0, 0);
    C("min c1", SHOW, N("c1"), SW_MINIMIZE, 0, 0);
    C("restore c1", SHOW, N("c1"), SW_RESTORE, 0, 0);
    P("front c1", FRONT, N("c1"), 0, 0, 0);
    C("kill c1", KILL, N("c1"), 0, 0, 0);
}
static void s_leave(void) { C("new c1", NEW, N("c1"), TOPW, 0, 0); C("leave", LEAVE, 0, 0, 0, 0); P("nothing", NOTHING, 0, 0, 0, 0); }
static void s_killed(void) { C("new c1", NEW, N("c1"), TOPW, 0, 0); C("killed", LEAVE, 1, 0, 0, 0); P("nothing", NOTHING, 0, 0, 0, 0); P("front c1", FRONT, N("c1"), 0, 0, 0); }
/* 给别人的窗口摆位置、露面：换不换前台 */
static void s_theirs(void)
{
    C("new c1", NEW, N("c1"), WS_OVERLAPPEDWINDOW, 0, 0);
    P("show c1", SHOW, N("c1"), SW_SHOW, 0, 0);
    P("front p1", FRONT, N("p1"), 0, 0, 0);
    C("front p1", FRONT, N("p1"), 0, 0, 0);
    P("top c1", TOP, N("c1"), 0, 0, 0);
    C("front p1", FRONT, N("p1"), 0, 0, 0);
    P("pos c1", POS, N("c1"), N("0"), 0, 0);
    C("front p1", FRONT, N("p1"), 0, 0, 0);
    P("min c1", SHOW, N("c1"), SW_MINIMIZE, 0, 0);
    P("restore c1", SHOW, N("c1"), SW_RESTORE, 0, 0);
    C("front p1", FRONT, N("p1"), 0, 0, 0);
    P("hide c1", SHOW, N("c1"), SW_HIDE, 0, 0);
    P("async c1", ASYNC, N("c1"), SW_SHOW, 0, 0);
    C("front p1", FRONT, N("p1"), 0, 0, 0);
    P("switch c1", SWITCH, N("c1"), TRUE, 0, 0);
    C("front p1", FRONT, N("p1"), 0, 0, 0);
    P("active c1", ACTIVE, N("c1"), 0, 0, 0);
    P("focus c1", FOCUS, N("c1"), 0, 0, 0);
    P("place c1", PLACE, N("c1"), SW_SHOWNORMAL, 0, 0);
}
/* 后台的进程自己摆、自己激活 */
static void s_behind(void)
{
    C("new c1", NEW, N("c1"), TOPW, 0, 0);
    C("front p1", FRONT, N("p1"), 0, 0, 0);
    C("top c1", TOP, N("c1"), 0, 0, 0);
    C("active c1", ACTIVE, N("c1"), 0, 0, 0);
    C("focus c1", FOCUS, N("c1"), 0, 0, 0);
    C("new c2", NEW, N("c2"), TOPW, 0, 0);
    C("front c2", FRONT, N("c2"), 0, 0, 0);
    P("front c2", FRONT, N("c2"), 0, 0, 0);
    C("front p1", FRONT, N("p1"), 0, 0, 0);
    C("kill c2", KILL, N("c2"), 0, 0, 0);
    P("kill p2", KILL, N("p2"), 0, 0, 0);
    P("kill p1", KILL, N("p1"), 0, 0, 0);
}
/* 那边不取消息 */
static void s_deaf(void)
{
    C("new c1", NEW, N("c1"), WS_OVERLAPPEDWINDOW, 0, 0);
    C("na c1", SHOW, N("c1"), SW_SHOWNA, 0, 0);
    C("deaf", DEAF, 1, 0, 0, 0);
    P("front c1", FRONT, N("c1"), 0, 0, 0);
    P("gui0", GUI, 0, 0, 0, 0);
    P("hung", HUNG, N("c1"), 0, 0, 0);
    P("front p1", FRONT, N("p1"), 0, 0, 0);
    C("hears", DEAF, 0, 0, 0, 0);
    P("front c1", FRONT, N("c1"), 0, 0, 0);
    C("deaf", DEAF, 1, 0, 0, 0);
    C("front p1", FRONT, N("p1"), 0, 0, 0);
    C("hears", DEAF, 0, 0, 0, 0);
}
/* 抓着鼠标、焦点在子窗口里的时候前台被拿走，再回来 */
static void s_kept(void)
{
    P("new k1", NEW, N("k1"), WS_CHILD | WS_VISIBLE, N("p1"), 0);
    P("focus k1", FOCUS, N("k1"), 0, 0, 0);
    P("capture k1", CAPTURE, N("k1"), 0, 0, 0);
    C("gui0", GUI, 0, 0, 0, 0);
    C("new c1", NEW, N("c1"), TOPW, 0, 0);
    C("front k1", FRONT, N("k1"), 0, 0, 0);
    C("capture k1", CAPTURE, N("k1"), 0, 0, 0);
}
/* 两个进程的输入连在一起 */
static void s_attach(void)
{
    C("new c1", NEW, N("c1"), WS_OVERLAPPEDWINDOW, 0, 0);
    C("na c1", SHOW, N("c1"), SW_SHOWNA, 0, 0);
    C("attach", ATTACH, 1, 0, 1, 0);
    C("focus p1", FOCUS, N("p1"), 0, 0, 0);
    C("focus c1", FOCUS, N("c1"), 0, 0, 0);
    C("active p1", ACTIVE, N("p1"), 0, 0, 0);
    C("detach", ATTACH, 1, 0, 0, 0);
    C("detach again", ATTACH, 1, 0, 0, 0);
}
/* 主人在别的进程里：上一个活动的弹窗（文档「GetLastActivePopup」） */
static void s_popup(void)
{
    P("new w1", NEW, N("w1"), WS_POPUP | WS_CAPTION | WS_VISIBLE, N("p1"), 0);
    C("popup p1", POPUP, N("p1"), 0, 0, 0);
    C("popup w1", POPUP, N("w1"), 0, 0, 0);
    P("front p1", FRONT, N("p1"), 0, 0, 0);
    C("popup p1", POPUP, N("p1"), 0, 0, 0);
    C("popup bad", POPUP, N("??"), 0, 0, 0);
    C("new c1 of p1", NEW, N("c1"), WS_POPUP | WS_CAPTION | WS_VISIBLE, N("p1"), 0);
    C("popup p1", POPUP, N("p1"), 0, 0, 0);
    P("popup p1", POPUP, N("p1"), 0, 0, 0);
    P("popup c1", POPUP, N("c1"), 0, 0, 0);
    C("kill c1", KILL, N("c1"), 0, 0, 0);
    P("popup p1", POPUP, N("p1"), 0, 0, 0);
}
/* 弹窗的主人在别的进程里：对话框这么开。主人禁用着 */
static void s_owned(void)
{
    P("disable p1", ENABLE, N("p1"), 0, 0, 0);
    C("new c1 of p1", NEW, N("c1"), WS_POPUP | WS_CAPTION | WS_VISIBLE, N("p1"), 0);
    P("front p1", FRONT, N("p1"), 0, 0, 0);
    P("enable p1", ENABLE, N("p1"), 1, 0, 0);
    C("kill c1", KILL, N("c1"), 0, 0, 0);
    C("new c2 of p1", NEW, N("c2"), WS_POPUP | WS_CAPTION | WS_VISIBLE, N("p1"), 0);
    P("min p1", SHOW, N("p1"), SW_MINIMIZE, 0, 0);
    P("restore p1", SHOW, N("p1"), SW_RESTORE, 0, 0);
    P("kill p1", KILL, N("p1"), 0, 0, 0);
}

/* 谁有到前台来的那一回：自己来过的、让出去的、许过别人的 */
static void s_right1(void) { C("new c1", NEW, N("c1"), TOPW, 0, 0); P("front p1", FRONT, N("p1"), 0, 0, 0); C("front c1", FRONT, N("c1"), 0, 0, 0); P("front p1", FRONT, N("p1"), 0, 0, 0); C("front c1", FRONT, N("c1"), 0, 0, 0); P("front p1", FRONT, N("p1"), 0, 0, 0); }
static void s_right2(void)
{
    C("new c1", NEW, N("c1"), WS_OVERLAPPEDWINDOW, 0, 0); C("na c1", SHOW, N("c1"), SW_SHOWNA, 0, 0); C("new c2", NEW, N("c2"), WS_OVERLAPPEDWINDOW, 0, 0);
    C("front c1", FRONT, N("c1"), 0, 0, 0); P("front p1", FRONT, N("p1"), 0, 0, 0); P("front p1", FRONT, N("p1"), 0, 0, 0); P("front p2", FRONT, N("p2"), 0, 0, 0);
    P("front c2", FRONT, N("c2"), 0, 0, 0); P("show c2", SHOW, N("c2"), SW_SHOW, 0, 0); P("top c2", TOP, N("c2"), 0, 0, 0); P("front c2", FRONT, N("c2"), 0, 0, 0); P("switch p1", SWITCH, N("p1"), TRUE, 0, 0);
}
static void s_right3(void) { P("allow C", ALLOW, s->pid[1], 0, 0, 0); C("new c1", NEW, N("c1"), TOPW, 0, 0); P("front p1", FRONT, N("p1"), 0, 0, 0); C("front c1", FRONT, N("c1"), 0, 0, 0); }
static void s_right4(void) { C("allow P", ALLOW, s->pid[0], 0, 0, 0); C("new c1", NEW, N("c1"), TOPW, 0, 0); P("front p1", FRONT, N("p1"), 0, 0, 0); C("allow P", ALLOW, s->pid[0], 0, 0, 0); P("front p1", FRONT, N("p1"), 0, 0, 0); }
static void s_right5(void)
{
    C("new c1", NEW, N("c1"), WS_OVERLAPPEDWINDOW, 0, 0); C("na c1", SHOW, N("c1"), SW_SHOWNA, 0, 0);
    for (int i = 0; i < 2; i++) { P("front c1", FRONT, N("c1"), 0, 0, 0); P("front p1", FRONT, N("p1"), 0, 0, 0); }
    C("front c1", FRONT, N("c1"), 0, 0, 0); P("front p1", FRONT, N("p1"), 0, 0, 0); C("front c1", FRONT, N("c1"), 0, 0, 0); C("front p1", FRONT, N("p1"), 0, 0, 0); C("front c1", FRONT, N("c1"), 0, 0, 0); C("front c1", FRONT, N("c1"), 0, 0, 0);
}
/* 前台换到一半（那边不取消息）又要换 */
static void s_right6(void)
{
    C("new c1", NEW, N("c1"), WS_OVERLAPPEDWINDOW, 0, 0); C("na c1", SHOW, N("c1"), SW_SHOWNA, 0, 0); C("deaf", DEAF, 1, 0, 0, 0);
    P("front c1", FRONT, N("c1"), 0, 0, 0); P("front p2", FRONT, N("p2"), 0, 0, 0); C("hears", DEAF, 0, 0, 0, 0); P("front p2", FRONT, N("p2"), 0, 0, 0); P("front p1", FRONT, N("p1"), 0, 0, 0);
}
/* 让出去以后自己还拿不拿得回来 */
#define HIDDEN_C1 C("new c1", NEW, N("c1"), WS_OVERLAPPEDWINDOW, 0, 0); C("na c1", SHOW, N("c1"), SW_SHOWNA, 0, 0)
#define PF(w) P("front " w, FRONT, N(w), 0, 0, 0)
#define CF(w) C("front " w, FRONT, N(w), 0, 0, 0)
static void s_back1(void) { HIDDEN_C1; PF("c1"); PF("p1"); }
static void s_back2(void) { HIDDEN_C1; PF("c1"); PF("c1"); PF("p1"); }
static void s_back3(void) { HIDDEN_C1; PF("c1"); P("nothing", NOTHING, 0, 0, 0, 0); pump(1000); PF("p1"); }
static void s_back4(void) { HIDDEN_C1; CF("c1"); PF("p1"); PF("c1"); PF("p1"); CF("c1"); }
static void s_back5(void) { HIDDEN_C1; PF("c1"); CF("c1"); PF("p1"); CF("c1"); }
static void s_back6(void) { HIDDEN_C1; P("show c1", SHOW, N("c1"), SW_SHOW, 0, 0); P("top c1", TOP, N("c1"), 0, 0, 0); PF("p1"); P("top c1", TOP, N("c1"), 0, 0, 0); PF("p1"); CF("c1"); }
static void s_back7(void) { HIDDEN_C1; PF("c1"); P("hide p1", SHOW, N("p1"), SW_HIDE, 0, 0); P("show p1", SHOW, N("p1"), SW_SHOW, 0, 0); PF("p1"); C("hide c1", SHOW, N("c1"), SW_HIDE, 0, 0); }
static void s_back8(void) { P("lone d1", LONE, N("d1"), 0, 0, 0); PF("p1"); PF("d1"); PF("p1"); CF("p1"); }
/* 许过以后的（文档「AllowSetForegroundWindow」：到下次有输入、下次有人调它为止）：用过一回还算不算；锁上又放开；替别的进程显示、
   提到上面以后，自己拿不拿得回来；别的线程、别的进程叫它自己显示 */
static void s_use1(void) { HIDDEN_C1; C("allow P", ALLOW, s->pid[0], 0, 0, 0); PF("c1"); PF("p1"); PF("c1"); PF("p1"); CF("c1"); }
static void s_use2(void) { HIDDEN_C1; P("allow C", ALLOW, s->pid[1], 0, 0, 0); P("top c1", TOP, N("c1"), 0, 0, 0); PF("p1"); CF("p1"); CF("c1"); }
static void s_use3(void) { C("new c1", NEW, N("c1"), WS_OVERLAPPEDWINDOW, 0, 0); P("allow C", ALLOW, s->pid[1], 0, 0, 0); P("show c1", SHOW, N("c1"), SW_SHOW, 0, 0); PF("p1"); CF("p1"); P("allow C", ALLOW, s->pid[1], 0, 0, 0); CF("c1"); CF("p1"); CF("c1"); }
static void s_use4(void) { HIDDEN_C1; P("allow C", ALLOW, s->pid[1], 0, 0, 0); P("lock", LOCK, 1, 0, 0, 0); CF("c1"); P("unlock", LOCK, 2, 0, 0, 0); PF("c1"); PF("p1"); CF("p1"); CF("c1"); }
static void s_use5(void) { C("new c1", NEW, N("c1"), WS_OVERLAPPEDWINDOW, 0, 0); P("allow P", ALLOW, s->pid[0], 0, 0, 0); P("async c1", ASYNC, N("c1"), SW_SHOW, 0, 0); CF("c1"); }
static void s_use6(void) { C("new c1", NEW, N("c1"), TOPW, 0, 0); CF("p1"); P("hide c1", SHOW, N("c1"), SW_HIDE, 0, 0); P("async c1", ASYNC, N("c1"), SW_SHOW, 0, 0); P("allow P", ALLOW, s->pid[0], 0, 0, 0); CF("c1"); PF("c1"); PF("p1"); PF("c1"); PF("p1"); }
static void s_use7(void) { HIDDEN_C1; P("allow C", ALLOW, s->pid[1], 0, 0, 0); PF("c1"); PF("p1"); P("switch p1", SWITCH, N("p1"), TRUE, 0, 0); P("switch c1", SWITCH, N("c1"), FALSE, 0, 0); P("min c1", SHOW, N("c1"), SW_MINIMIZE, 0, 0); P("switch c1", SWITCH, N("c1"), TRUE, 0, 0); }
/* 有过输入以后（文档「SetForegroundWindow」的 Remarks）。单独一台机器上照次序跑：前面不能有人调过 AllowSetForegroundWindow */
static void s_key1(void) { HIDDEN_C1; CF("c1"); CF("p1"); CF("c1"); PF("p1"); P("key", KEY, 0, 0, 0, 0); CF("c1"); PF("c1"); PF("p1"); CF("p1"); }
static void s_key2(void) { HIDDEN_C1; PF("c1"); P("key", KEY, 0, 0, 0, 0); PF("p1"); CF("p1"); CF("c1"); }
static void s_key3(void) { HIDDEN_C1; P("key", KEY, 0, 0, 0, 0); CF("c1"); CF("p1"); CF("c1"); P("allow C", ALLOW, s->pid[1], 0, 0, 0); P("key", KEY, 0, 0, 0, 0); CF("c1"); }
static void s_key4(void) { P("key", KEY, 0, 0, 0, 0); C("new c1", NEW, N("c1"), TOPW, 0, 0); CF("c1"); CF("p1"); }
static void s_key5(void) { HIDDEN_C1; P("move", KEY, 1, 0, 0, 0); CF("c1"); CF("p1"); CF("c1"); }
static void s_key6(void) { HIDDEN_C1; C("key", KEY, 0, 0, 0, 0); PF("c1"); PF("p1"); CF("c1"); CF("p1"); CF("c1"); }
static void s_key7(void) { C("key", KEY, 0, 0, 0, 0); C("new c1", NEW, N("c1"), TOPW, 0, 0); CF("p1"); C("hide c1", SHOW, N("c1"), SW_HIDE, 0, 0); C("show c1", SHOW, N("c1"), SW_SHOW, 0, 0); CF("c1"); }
static void s_key8(void) { P("lone d1 up", LONE, N("d1"), 1, 0, 0); pump(1500); P("lone d2 key", LONE, N("d2"), 2, 0, 0); }
static void s_key9(void) { P("over", SETCURSOR, N("p1"), 0, 0, 0); P("lone d1 up", LONE, N("d1"), 3, 0, 0); pump(1500); P("lone d2 click", LONE, N("d2"), 4, 0, 0); }
/* 到过前台的进程在后台再开窗口、开一条新线程开窗口。late1、late2 前面没有过输入，late3、late4 有人调过 AllowSetForegroundWindow */
static void s_late1(void) { HIDDEN_C1; CF("c1"); P("new p3", NEW, N("p3"), TOPW, 0, 0); P("front p3", FRONT, N("p3"), 0, 0, 0); }
static void s_late2(void) { HIDDEN_C1; CF("c1"); P("thread p3", THREAD, N("p3"), 0, 0, 0); }
static void s_late3(void) { HIDDEN_C1; P("allow C", ALLOW, s->pid[1], 0, 0, 0); CF("c1"); P("new p3", NEW, N("p3"), TOPW, 0, 0); P("front p3", FRONT, N("p3"), 0, 0, 0); }
static void s_late4(void) { HIDDEN_C1; P("allow C", ALLOW, s->pid[1], 0, 0, 0); CF("c1"); P("thread p3", THREAD, N("p3"), 0, 0, 0); }
/* 后台的进程开的进程；前台的进程开的进程 */
static void s_grand(void)
{
    P("lone d1", LONE, N("d1"), 0, 0, 0); P("front p1", FRONT, N("p1"), 0, 0, 0); P("nothing", NOTHING, 0, 0, 0, 0); P("wait", CLOSE, N("p2"), 0, 0, 0); pump(1500); P("nothing", NOTHING, 0, 0, 0, 0);
    C("new c1", NEW, N("c1"), TOPW, 0, 0); P("lone d2", LONE, N("d2"), 0, 0, 0); pump(1500); P("nothing", NOTHING, 0, 0, 0, 0);
    C("lone d3", LONE, N("d3"), 0, 0, 0); pump(1500); P("nothing", NOTHING, 0, 0, 0, 0);
}

/* 前台的进程被别人强行结束（文档「TerminateProcess」）：谁也没问前台是谁，下一扇窗口自己就激活；马上又开一个只有不显示的窗口、消息窗口的
   进程，它走了以后；没问过就按键 */
static void s_gone1(void) { C("new c1", NEW, N("c1"), TOPW, 0, 0); still("end, help 1", 1500, END, 1, 0); P("type A", TYPE, 'A', 0, 0, 0); P("unhelp", UNHELP, 0, 0, 0, 0); P("type B", TYPE, 'B', 0, 0, 0); }
static void s_gone2(void) { C("new c1", NEW, N("c1"), TOPW, 0, 0); still("end, help 2", 1500, END, 2, 0); P("type A", TYPE, 'A', 0, 0, 0); P("unhelp", UNHELP, 0, 0, 0, 0); P("type B", TYPE, 'B', 0, 0, 0); }
static void s_gone3(void) { C("new c1", NEW, N("c1"), TOPW, 0, 0); still("end", 1500, END, 0, 0); P("nothing", NOTHING, 0, 0, 0, 0); }
static void s_gone4(void) { C("new c1", NEW, N("c1"), TOPW, 0, 0); ask(0, END, 0, 0, 0, 0); ask(0, TYPE, 'A', 0, 0, 0); still("end, type A B", 500, TYPE, 'B', 0); P("nothing", NOTHING, 0, 0, 0, 0); }
/* 锁着的进程没了，锁放开（文档「LockSetForegroundWindow」）；锁着的时候自己换自己的、换给别人、替别人显示、别人头一回开窗口 */
static void again(void) { s->count = 2; start("child", "", &process); WaitForSingleObject(done, 20000); pump(200); }
static void s_lock1(void) { HIDDEN_C1; CF("c1"); C("lock", LOCK, 1, 0, 0, 0); still("end", 300, END, 0, 0); again(); HIDDEN_C1; CF("c1"); C("allow P", ALLOW, s->pid[0], 0, 0, 0); PF("p1"); P("allow C", ALLOW, s->pid[1], 0, 0, 0); }
static void s_lock2(void) { HIDDEN_C1; P("lock", LOCK, 1, 0, 0, 0); PF("p2"); PF("c1"); PF("p1"); P("unlock", LOCK, 2, 0, 0, 0); PF("c1"); }
static void s_lock3(void) { P("lock", LOCK, 1, 0, 0, 0); C("new c1", NEW, N("c1"), TOPW, 0, 0); C("hide c1", SHOW, N("c1"), SW_HIDE, 0, 0); C("show c1", SHOW, N("c1"), SW_SHOW, 0, 0); C("active c1", ACTIVE, N("c1"), 0, 0, 0); P("unlock", LOCK, 2, 0, 0, 0); }
static void s_lock4(void)
{
    C("new c1", NEW, N("c1"), WS_OVERLAPPEDWINDOW, 0, 0); P("lock", LOCK, 1, 0, 0, 0); P("show c1", SHOW, N("c1"), SW_SHOW, 0, 0); P("top c1", TOP, N("c1"), 0, 0, 0); P("pos c1", POS, N("c1"), N("0"), 0, 0);
    P("switch c1", SWITCH, N("c1"), TRUE, 0, 0); P("async c1", ASYNC, N("c1"), SW_SHOW, 0, 0); P("unlock", LOCK, 2, 0, 0, 0); P("top c1", TOP, N("c1"), 0, 0, 0);
}
/* 锁着前台的进程自己没有别的窗口了：毁掉、最小化、藏起自己的前台窗口，再开、再还原、再显示；那时别的进程开窗口、关窗口、要前台；它走了、
   被强行结束；是跟着线程没的；还没再开就放开锁 */
#define T(k) P("type " k, TYPE, k[0], 0, 0, 0)
#define LOCK_ALONE(how) HIDDEN_C1; P("lock", LOCK, 1, 0, 0, 0); how("p2"); how("p1")
#define KILLS(w) P("kill " w, KILL, N(w), 0, 0, 0)
static void s_lock5(void) { LOCK_ALONE(KILLS); P("new p3", NEW, N("p3"), TOPW, 0, 0); T("A"); PF("p3"); T("B"); P("unlock", LOCK, 2, 0, 0, 0); PF("p3"); T("D"); }
static void s_lock6(void) { HIDDEN_C1; P("lock", LOCK, 1, 0, 0, 0); P("hide p2", SHOW, N("p2"), SW_HIDE, 0, 0); P("min p1", SHOW, N("p1"), SW_MINIMIZE, 0, 0); T("A"); P("restore p1", SHOW, N("p1"), SW_RESTORE, 0, 0); T("B"); PF("p1"); T("D"); }
static void s_lock7(void) { HIDDEN_C1; P("lock", LOCK, 1, 0, 0, 0); P("hide p2", SHOW, N("p2"), SW_HIDE, 0, 0); P("hide p1", SHOW, N("p1"), SW_HIDE, 0, 0); P("show p1", SHOW, N("p1"), SW_SHOW, 0, 0); T("B"); C("lock", LOCK, 1, 0, 0, 0); C("unlock", LOCK, 2, 0, 0, 0); PF("p1"); T("D"); }
static void s_lock8(void) { LOCK_ALONE(KILLS); CF("c1"); C("new c2", NEW, N("c2"), TOPW, 0, 0); T("A"); C("lock", LOCK, 1, 0, 0, 0); C("kill c1", KILL, N("c1"), 0, 0, 0); C("kill c2", KILL, N("c2"), 0, 0, 0); P("new p3", NEW, N("p3"), TOPW, 0, 0); T("B"); P("unlock", LOCK, 2, 0, 0, 0); }
static void s_lock9(void) { HIDDEN_C1; CF("c1"); C("lock", LOCK, 1, 0, 0, 0); C("kill c1", KILL, N("c1"), 0, 0, 0); PF("p1"); T("A"); C("leave", LEAVE, 0, 0, 0, 0); T("B"); PF("p2"); }
static void s_lock10(void) { HIDDEN_C1; CF("c1"); C("lock", LOCK, 1, 0, 0, 0); C("kill c1", KILL, N("c1"), 0, 0, 0); C("killed", LEAVE, 1, 0, 0, 0); T("B"); PF("p2"); }
static void s_lock11(void)
{
    HIDDEN_C1; P("thread p3", THREAD, N("p3"), 0, 0, 0); ask(0, KILL, N("p2"), 0, 0, 0); ask(0, KILL, N("p1"), 0, 0, 0); P("lock", LOCK, 1, 0, 0, 0); pump(1500);
    P("nothing", NOTHING, 0, 0, 0, 0); T("A"); P("new p4", NEW, N("p4"), TOPW, 0, 0); T("B"); P("unlock", LOCK, 2, 0, 0, 0);
}
static void s_lock12(void) { LOCK_ALONE(KILLS); P("unlock", LOCK, 2, 0, 0, 0); T("A"); CF("c1"); T("B"); P("new p3", NEW, N("p3"), TOPW, 0, 0); }
static void s_lock13(void) { LOCK_ALONE(KILLS); C("kill c1", KILL, N("c1"), 0, 0, 0); C("new c2", NEW, N("c2"), TOPW, 0, 0); T("A"); P("new p3", NEW, N("p3"), TOPW, 0, 0); T("B"); }
/* 前台没了、锁着不给别人，轮到的那条线程以前当过前台：谁都没有前台，锁的进程走了也不给它（lock9、lock10 也是）。lock14 是 C 交回来的；
   lock15 前台中间去过第三个进程；lock16 轮到的那扇没激活过，它的线程当过；lock17 锁的进程再开的照样在前台；lock18 C 只有一扇，前台是 P 给的、又是 P 拿走的 */
static void s_lock14(void)
{
    HIDDEN_C1; CF("c1"); C("front p1", FRONT, N("p1"), 0, 0, 0); P("lock", LOCK, 1, 0, 0, 0); KILLS("p2"); KILLS("p1"); T("A");
    C("kill c1", KILL, N("c1"), 0, 0, 0); C("new c2", NEW, N("c2"), TOPW, 0, 0); P("new p3", NEW, N("p3"), TOPW, 0, 0); T("B");
}
static void s_lock15(void)
{
    HIDDEN_C1; CF("c1"); C("front p1", FRONT, N("p1"), 0, 0, 0); P("lone d1", LONE, N("d1"), 0, 0, 0); PF("p1"); pump(2000); P("nothing", NOTHING, 0, 0, 0, 0);
    P("lock", LOCK, 1, 0, 0, 0); KILLS("p2"); KILLS("p1"); T("A");
}
static void s_lock16(void)
{
    HIDDEN_C1; CF("c1"); KILLS("p2"); KILLS("p1"); P("new p3", NEW, N("p3"), WS_OVERLAPPEDWINDOW, 0, 0); P("na p3", SHOW, N("p3"), SW_SHOWNA, 0, 0);
    C("lock", LOCK, 1, 0, 0, 0); C("kill c1", KILL, N("c1"), 0, 0, 0); T("A"); C("leave", LEAVE, 0, 0, 0, 0); T("B");
}
static void s_lock18(void) { HIDDEN_C1; PF("c1"); PF("p1"); P("lock", LOCK, 1, 0, 0, 0); KILLS("p2"); KILLS("p1"); T("A"); }
static void s_lock17(void) { HIDDEN_C1; CF("c1"); C("lock", LOCK, 1, 0, 0, 0); C("kill c1", KILL, N("c1"), 0, 0, 0); C("new c2", NEW, N("c2"), TOPW, 0, 0); T("A"); }

/* 按着 Shift、Ctrl 的时候换前台，在那边松开，再换回来（文档「GetKeyState」「GetAsyncKeyState」）：mod1 自己按、自己松；mod2 那边松，那边关掉窗口
   回来；mod3 自己松，那边关掉窗口回来；mod4 是同一个进程的两条线程；mod5 那边不取消息；mod6 从来没到过前台的；mod7 大写锁定 */
#define DOWN(k) P("down", HOLD, k, 0, 0, 0)
#define UP(k) P("up", HOLD, k, 1, 0, 0)
#define PS(k) P("state", STATE, k, 0, 0, 0)
#define CS(k) C("state", STATE, k, 0, 0, 0)
#define KILL_C1 C("kill c1", KILL, N("c1"), 0, 0, 0)
static void s_mod1(void) { HIDDEN_C1; DOWN(VK_SHIFT); PF("c1"); T("A"); PS(VK_SHIFT); CS(VK_SHIFT); UP(VK_SHIFT); PS(VK_SHIFT); CS(VK_SHIFT); T("A"); PF("p1"); T("A"); PS(VK_SHIFT); }
static void s_mod2(void) { HIDDEN_C1; DOWN(VK_CONTROL); PF("c1"); CS(VK_CONTROL); C("type A", TYPE, 'A', 0, 0, 0); C("up", HOLD, VK_CONTROL, 1, 0, 0); PS(VK_CONTROL); CS(VK_CONTROL); PF("p1"); T("A"); KILL_C1; T("A"); PS(VK_CONTROL); }
static void s_mod3(void) { HIDDEN_C1; DOWN(VK_CONTROL); PF("c1"); T("A"); UP(VK_CONTROL); KILL_C1; T("A"); PS(VK_CONTROL); DOWN(VK_CONTROL); T("A"); UP(VK_CONTROL); T("A"); }
static void s_mod4(void) { DOWN(VK_CONTROL); P("thread p3", THREAD, N("p3"), 0, 0, 0); T("A"); UP(VK_CONTROL); PS(VK_CONTROL); pump(1500); P("nothing", NOTHING, 0, 0, 0, 0); T("A"); PS(VK_CONTROL); }
static void s_mod5(void)
{
    HIDDEN_C1; PF("c1"); C("deaf", DEAF, 1, 0, 0, 0); DOWN(VK_SHIFT); T("A"); CS(VK_SHIFT); PF("p1"); PS(VK_SHIFT); UP(VK_SHIFT); T("A"); PS(VK_SHIFT); CS(VK_SHIFT); C("hears", DEAF, 0, 0, 0, 0); CS(VK_SHIFT); PF("c1"); T("A");
}
static void s_mod6(void) { HIDDEN_C1; CS(VK_SHIFT); DOWN(VK_SHIFT); CS(VK_SHIFT); T("A"); CS(VK_SHIFT); UP(VK_SHIFT); CS(VK_SHIFT); DOWN(VK_CONTROL); PF("c1"); CS(VK_CONTROL); PF("p1"); UP(VK_CONTROL); CS(VK_CONTROL); PS(VK_CONTROL); }
static void s_mod7(void) { HIDDEN_C1; PS(VK_CAPITAL); P("caps", TYPE, VK_CAPITAL, 0, 0, 0); PS(VK_CAPITAL); CS(VK_CAPITAL); PF("c1"); CS(VK_CAPITAL); P("caps", TYPE, VK_CAPITAL, 0, 0, 0); CS(VK_CAPITAL); PS(VK_CAPITAL); PF("p1"); PS(VK_CAPITAL); T("A"); PS(VK_CAPITAL); }
/* 前台锁的时间（文档「SystemParametersInfoW」的 SPI_SETFOREGROUNDLOCKTIMEOUT）：谁设得了，设成 0 以后 */
static void s_time1(void)
{
    HIDDEN_C1; P("key", KEY, 0, 0, 0, 0); CF("c1"); C("set 0", TIMEOUT, 0, 1, 0, 0); CF("c1"); P("set 0", TIMEOUT, 0, 1, 0, 0); CF("c1"); CF("p1"); P("key", KEY, 0, 0, 0, 0); CF("c1"); C("get", TIMEOUT, 0, 0, 0, 0);
    PF("p1"); P("lock", LOCK, 1, 0, 0, 0); CF("c1"); P("unlock", LOCK, 2, 0, 0, 0); P("set 200000", TIMEOUT, 200000, 1, 0, 0); CF("c1");
}

/* 后台的进程登记的热键（文档「RegisterHotKey」「SetForegroundWindow」）按了以后，它到不到得了前台：hot1 先看普通按键给不给，再按热键；
   hot2、hot3 在收到的当场换、当场显示；hot4 热键以后又按了别的键；hot5 隔三秒；hot6 前台那个自己又换了一回；hot7 前台锁着；hot8 带 Alt；
   hot9 用过一回再要；hot10 投给线程、不给窗口的 */
#define KEYP P("key", KEY, 0, 0, 0, 0)
#define REG(kind) HIDDEN_C1; C("register", HOTKEY, N("c1"), 0, kind, 0); KEYP
#define CHORDS(alt) P("chord", CHORD, alt, 0, 0, 0)
static void s_hot1(void) { REG(1); CF("c1"); PF("p1"); KEYP; CHORDS(0); CF("c1"); }
static void s_hot2(void) { REG(2); CHORDS(0); }
static void s_hot3(void) { REG(3); C("hide c1", SHOW, N("c1"), SW_HIDE, 0, 0); CHORDS(0); }
static void s_hot4(void) { REG(1); CHORDS(0); KEYP; CF("c1"); }
static void s_hot5(void) { REG(1); CHORDS(0); pump(3000); CF("c1"); }
static void s_hot6(void) { REG(1); CHORDS(0); PF("p2"); CF("c1"); }
static void s_hot7(void) { REG(1); P("lock", LOCK, 1, 0, 0, 0); CHORDS(0); CF("c1"); }
static void s_hot8(void) { HIDDEN_C1; C("register", HOTKEY, N("c1"), 1, 1, 0); KEYP; CHORDS(1); CF("c1"); }
static void s_hot9(void) { REG(1); CHORDS(0); CF("c1"); PF("p1"); CF("c1"); CHORDS(0); PF("p2"); PF("p1"); CF("c1"); }
static void s_hot10(void) { HIDDEN_C1; C("register", HOTKEY, N("0"), 0, 1, 0); KEYP; CHORDS(0); CF("c1"); }

static const struct { const char *name; void (*run)(void); } scenes[] = {
    { "first", s_first }, { "give", s_give }, { "allow", s_allow }, { "hide", s_hide }, { "leave", s_leave }, { "killed", s_killed }, { "theirs", s_theirs },
    { "behind", s_behind }, { "deaf", s_deaf }, { "kept", s_kept }, { "attach", s_attach }, { "popup", s_popup }, { "owned", s_owned },
    { "right1", s_right1 }, { "right2", s_right2 }, { "right3", s_right3 }, { "right4", s_right4 }, { "right5", s_right5 }, { "right6", s_right6 }, { "grand", s_grand },
    { "back1", s_back1 }, { "back2", s_back2 }, { "back3", s_back3 }, { "back4", s_back4 }, { "back5", s_back5 }, { "back6", s_back6 }, { "back7", s_back7 }, { "back8", s_back8 },
    { "use1", s_use1 }, { "use2", s_use2 }, { "use3", s_use3 }, { "use4", s_use4 }, { "use5", s_use5 }, { "use6", s_use6 }, { "use7", s_use7 }, { "late1", s_late1 }, { "late2", s_late2 }, { "late3", s_late3 }, { "late4", s_late4 }, { "key1", s_key1 }, { "key2", s_key2 }, { "key3", s_key3 },
    { "key4", s_key4 }, { "key5", s_key5 }, { "key6", s_key6 }, { "key7", s_key7 }, { "key8", s_key8 }, { "key9", s_key9 }, { "gone1", s_gone1 }, { "gone2", s_gone2 }, { "gone3", s_gone3 }, { "gone4", s_gone4 },
    { "lock1", s_lock1 }, { "lock2", s_lock2 }, { "lock3", s_lock3 }, { "lock4", s_lock4 }, { "lock5", s_lock5 }, { "lock6", s_lock6 }, { "lock7", s_lock7 }, { "lock8", s_lock8 },
    { "lock9", s_lock9 }, { "lock10", s_lock10 }, { "lock11", s_lock11 }, { "lock12", s_lock12 }, { "lock13", s_lock13 }, { "lock14", s_lock14 }, { "lock15", s_lock15 }, { "lock16", s_lock16 }, { "lock17", s_lock17 }, { "lock18", s_lock18 },
    { "mod1", s_mod1 }, { "mod2", s_mod2 }, { "mod3", s_mod3 }, { "mod4", s_mod4 },
    { "mod5", s_mod5 }, { "mod6", s_mod6 }, { "mod7", s_mod7 }, { "time1", s_time1 },
    { "hot1", s_hot1 }, { "hot2", s_hot2 }, { "hot3", s_hot3 }, { "hot4", s_hot4 }, { "hot5", s_hot5 }, { "hot6", s_hot6 }, { "hot7", s_hot7 }, { "hot8", s_hot8 },
    { "hot9", s_hot9 }, { "hot10", s_hot10 } };

int main(int argc, char **argv)
{
    char path[300], line[600], names[3][80]; GetModuleFileNameA(NULL, path, sizeof(path)); inst = GetModuleHandleW(NULL);
    STARTUPINFOA si = { sizeof(si) }; PROCESS_INFORMATION pi;
    if (argc < 3) {
        for (unsigned i = 0; i < sizeof(scenes) / sizeof(*scenes); i++) {
            /* 一幕六七秒：给了名字只跑那一幕，没给的（small.sh）只跑这几幕 */
            if (argc == 2 ? strcmp(argv[1], scenes[i].name) : !strstr(" first hide leave killed back3 use4 key3 gone1 gone4 lock1 ", (snprintf(line, sizeof(line), " %s ", scenes[i].name), line))) continue;
            snprintf(line, sizeof(line), "\"%s\" scene %s", path, scenes[i].name);
            if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 1;
            if (WaitForSingleObject(pi.hProcess, 60000)) { TerminateProcess(pi.hProcess, 9); printf("FG/%s 超时\n", scenes[i].name); fflush(stdout); }
            CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
        }
        return 0;
    }
    int lone = !strcmp(argv[1], "lone"), help = !strcmp(argv[1], "help"); me = lone || help ? 2 : !strcmp(argv[1], "child"); const char *key = me ? argv[2] : (snprintf(names[0], 80, "%lu", GetCurrentProcessId()), names[0]);
    char base[40]; snprintf(base, sizeof(base), "%s", key);
    snprintf(names[0], 80, "Local\\fore-%s", base); snprintf(names[1], 80, "Local\\fore-go-%s", base); snprintf(names[2], 80, "Local\\fore-done-%s", base);
    HANDLE map = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, sizeof(SHARED), names[0]); s = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 0);
    go = CreateEventA(NULL, FALSE, FALSE, names[1]); done = CreateEventA(NULL, FALSE, FALSE, names[2]);
    if (!s || !go || !done) { printf("FG/setup e=%lu\n", GetLastError()); return 1; }
    WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.hInstance = inst; c.lpszClassName = L"ForeWindow"; RegisterClassW(&c);
    s->pid[me] = GetCurrentProcessId(); if (!help) s->tid[me] = GetCurrentThreadId();
    if (lone) { char n[9] = { 0 }; UINT64 v = strtoull(argv[3], NULL, 10); memcpy(n, &v, 8); if (argc > 4) Sleep(atoi(argv[4])); HWND h = CreateWindowExW(0, L"ForeWindow", L"lone", WS_OVERLAPPEDWINDOW, 300, 300, 200, 150, NULL, NULL, inst, NULL); ShowWindow(h, SW_SHOW); pump(100); add(n, h); pump(1200); return 0; }
    /* 帮手：一扇窗口都不给人看，等人叫它走 */
    if (help) { MSG m; CreateWindowExW(0, L"ForeWindow", L"help", WS_OVERLAPPEDWINDOW, 0, 0, 10, 10, atoi(argv[3]) == 2 ? HWND_MESSAGE : NULL, NULL, inst, NULL); PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE); s->pid[2] = GetCurrentProcessId(); s->tid[2] = GetCurrentThreadId(); while (GetMessageW(&m, NULL, 0, 0) > 0) DispatchMessageW(&m); return 0; }
    if (me) { SetEvent(done); return child(); }
    scene = argv[2];
    s->op = NEW; s->a[0] = N("p2"); s->a[1] = TOPW; run(); s->a[0] = N("p1"); run();
    BOOL got = SetForegroundWindow(at("p1")); pump(300);
    snprintf(line, sizeof(line), "\"%s\" child %s", path, base);
    if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 1;
    process = pi.hProcess;
    if (WaitForSingleObject(done, 20000)) { printf("FG/%s 没开起来\n", scene); return 1; }
    pump(200); ask(0, LOOK, 0, 0, 0, 0); printf("FG/%s.0 ready %d %s\n", scene, got, s->text); fflush(stdout);
    for (unsigned i = 0; i < sizeof(scenes) / sizeof(*scenes); i++) if (!strcmp(scene, scenes[i].name)) scenes[i].run();
    if (!over()) { s->op = LEAVE; s->a[0] = 0; SetEvent(go); if (WaitForSingleObject(process, 3000)) TerminateProcess(process, 9); }
    return 0;
}
