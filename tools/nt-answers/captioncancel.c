// SPDX-License-Identifier: MIT
/* 微软 WM_CANCELMODE、WM_CAPTURECHANGED、SetCapture、ReleaseCapture、WM_NCDESTROY。
 * 按 CB/close_direct 等题把按下交给默认过程。照 captionmore 的 child_* 投松开，不移动光标。
 * 用全客户区的隐藏窗口，挪到让按钮正对当前光标。命令只记，不执行。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum stage { PLAIN, OLD_END, START, MESSAGE, END };
enum action { KEEP, CANCEL, RELEASE, GIVE, RETURNED, RESTART, RECLAIM, DISABLE, DESTROY };
static HWND target, peer;
static int running, at, what, acted, failed, dead, late, sent, changed, wrong, starts;
static UINT expected;
static LPARAM down;
static char trace[96];
static unsigned used;

static void note(char tag)
{
    if (used + 1 >= sizeof trace) { failed = 1; return; }
    trace[used++] = tag;
    trace[used] = 0;
}

static void change(int where)
{
    if (at != where || acted || what == KEEP) return;
    acted = 1;
    note('*');
    switch (what) {
    case CANCEL: case RESTART:
        SendMessageW(target, WM_CANCELMODE, 0, 0);
        break;
    case RELEASE: case RECLAIM:
        if (!ReleaseCapture()) failed = 1;
        break;
    case GIVE: case RETURNED:
        SetCapture(peer);
        break;
    case DISABLE: EnableWindow(target, FALSE); break;
    case DESTROY:
        if (!DestroyWindow(target)) failed = 1;
        dead = 1;
        break;
    }
    if (what == RESTART || what == RECLAIM || what == RETURNED) SetCapture(target);
}

static void CALLBACK hear(HWINEVENTHOOK hook, DWORD e, HWND w, LONG obj, LONG child, DWORD tid, DWORD time)
{
    (void)hook; (void)time;
    if (!running || tid != GetCurrentThreadId() || obj != OBJID_WINDOW || child) return;
    if (w == peer && e == EVENT_SYSTEM_CAPTUREEND) { note('p'); change(OLD_END); }
    if (w != target) return;
    if (dead) ++late;
    if (e == EVENT_SYSTEM_CAPTURESTART) { ++starts; note('C'); change(START); }
    if (e == EVENT_SYSTEM_CAPTUREEND) { note('c'); change(END); }
}

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_NCCALCSIZE) return 0;
    if (running && w == peer && m == WM_USER) {
        note('M');
        change(MESSAGE);
        return 0;
    }
    if (running && w == target) {
        if (m == WM_NCDESTROY) note('D');
        if (m == WM_CANCELMODE) note('X');
        if (m == WM_CAPTURECHANGED) { note('h'); ++changed; }
        if (m == WM_SYSCOMMAND) {
            note('S');
            ++sent;
            if (a != expected || b != down || !changed) ++wrong;
            return 0;
        }
    }
    return DefWindowProcW(w, m, a, b);
}

static HWND make(void)
{
    HWND w = CreateWindowW(L"CaptionCancel", L"", WS_OVERLAPPEDWINDOW, 80, 80, 500, 300,
                           NULL, NULL, GetModuleHandleW(NULL), NULL);
    if (!w) ExitProcess(2);
    return w;
}

static void post(UINT m, WPARAM a)
{
    if (!PostMessageW(peer, m, a, 0)) ExitProcess(3);
}

static int ask(int check, int hit, int stage, int action, UINT up)
{
    static const char *stages[] = {"plain","old","start","message","end"};
    static const char *actions[] = {"keep","cancel","release","give","return","restart","reclaim","disable","destroy"};
    TITLEBARINFOEX info = { .cbSize = sizeof info };
    POINT p;
    RECT r;
    MSG m;
    target = make();
    at = stage;
    what = action;
    used = acted = failed = dead = late = sent = changed = wrong = starts = 0;
    trace[0] = 0;
    expected = hit == HTCLOSE ? SC_CLOSE : hit == HTMINBUTTON ? SC_MINIMIZE : SC_MAXIMIZE;
    int index = hit == HTCLOSE ? 5 : hit == HTMINBUTTON ? 2 : 3;
    if (!GetCursorPos(&p) || !GetWindowRect(target, &r)) ExitProcess(4);
    SendMessageW(target, WM_GETTITLEBARINFOEX, 0, (LPARAM)&info);
    RECT b = info.rgrect[index];
    if (IsRectEmpty(&b) || !SetWindowPos(target, NULL, r.left + p.x - (b.left + b.right)/2,
        r.top + p.y - (b.top + b.bottom)/2, 0, 0, SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE)) ExitProcess(5);
    down = MAKELPARAM(p.x, p.y);
    if (at == OLD_END) SetCapture(peer);
    if (at == MESSAGE) post(WM_USER, 0);
    post(up, 0);
    running = 1;
    SendMessageW(target, WM_NCLBUTTONDOWN, hit, down);
    running = 0;
    int cap = !GetCapture() ? 0 : GetCapture() == target ? 1 : GetCapture() == peer ? 2 : 3;
    int left = 0;
    while (PeekMessageW(&m, peer, up, up, PM_REMOVE)) ++left;
    while (PeekMessageW(&m, peer, WM_USER, WM_USER, PM_REMOVE)) {}
    /* 只核对取消前后的归属。正常松开时照 CB 的顺序和命令号，结束钩子内改动的命令待答。 */
    int interrupted = stage != END && action != KEEP;
    int again = action == RETURNED || action == RESTART || action == RECLAIM;
    /* 上一扇窗口的结束事件里已经取消时，只能有重抓那一轮的开始。 */
    if (stage == OLD_END && starts != again) failed = 1;
    if (late || wrong || (action != KEEP && !acted) || cap != (again ? 1 : action == GIVE ? 2 : 0)
        || left != interrupted || (stage != END && sent != !interrupted)) failed = 1;
    if (!check) {
        printf("Caption/%d_%x_%s_%s\t%s cap=%d left=%d sent=%d wrong=%d late=%d failed=%d\n",
               hit, up, stages[stage], actions[action], trace, cap, left, sent, wrong, late, failed);
        fflush(stdout);
    }
    ReleaseCapture();
    if (IsWindow(target)) DestroyWindow(target);
    target = NULL;
    return failed;
}

int main(int argc, char **argv)
{
    WNDCLASSW c = { .lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"CaptionCancel" };
    int check = argc == 2 && !strcmp(argv[1], "check");
    if (!RegisterClassW(&c)) return 1;
    peer = make();
    HWINEVENTHOOK hook = SetWinEventHook(EVENT_SYSTEM_CAPTURESTART, EVENT_SYSTEM_CAPTUREEND,
        c.hInstance, hear, GetCurrentProcessId(), GetCurrentThreadId(), WINEVENT_INCONTEXT);
    if (!hook) return 6;
    const int hits[] = {HTCLOSE, HTMINBUTTON, HTMAXBUTTON};
    for (int i = 0; i < 3; ++i) {
        int bad = 0, n = 0;
        for (int j = 0; j < 2; ++j) {
            UINT up = j ? WM_NCLBUTTONUP : WM_LBUTTONUP;
            for (int stage = PLAIN; stage <= END; ++stage) {
                for (int action = stage == PLAIN ? KEEP : CANCEL; action <= DESTROY; ++action) {
                    if (stage == PLAIN && action != KEEP) continue;
                    if (stage == END && action != GIVE && action != DESTROY) continue;
                    bad += ask(check, hits[i], stage, action, up);
                    ++n;
                }
            }
        }
        if (check) printf("Caption/%d\tcases=%d failed=%d\n", hits[i], n, bad);
    }
    if (!UnhookWinEvent(hook)) return 7;
    DestroyWindow(peer);
    return 0;
}
