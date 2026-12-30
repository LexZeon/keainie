// SPDX-License-Identifier: MIT
/* 微软 WM_CANCELMODE、WM_CAPTURECHANGED、ReleaseCapture、WM_NCDESTROY、GUITHREADINFO。
 * 照 keydrag、Events/loop_move 给本线程窗口投方向键。拖动期间，窗口过程或同步事件钩子
 * 交出捕获，再看谁抓着鼠标、谁拿到按键。无参数记录次序和落点，check 只核有依据的约束。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum stage { PLAIN, PREVIOUS, FIRST, LIMIT, START, ENTER, CAPTURE, POSTED, STEP, SECOND, RELEASE, EXIT_LOOP };
enum action { KEEP, CANCEL, DROP, GIVE, AGAIN, DESTROY };
static HWND target, peer;
static int running, at, what, acted, failed, timeout, old_notice, steps, late, dead;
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
    if (what == DESTROY) {
        if (!DestroyWindow(target)) failed = 1;
        dead = 1;
    } else if (what == CANCEL) {
        SendMessageW(target, WM_CANCELMODE, 0, 0);
    } else if (what == DROP) {
        if (!ReleaseCapture()) failed = 1;
    } else {
        SetCapture(peer);
        if (what == AGAIN) SetCapture(target);
    }
}

static void CALLBACK hear(HWINEVENTHOOK hook, DWORD event, HWND w, LONG obj, LONG child, DWORD tid, DWORD time)
{
    (void)hook; (void)time;
    if (!running || tid != GetCurrentThreadId() || w != target || obj != OBJID_WINDOW || child) return;
    if (dead) ++late;
    switch (event) {
    case EVENT_SYSTEM_MOVESIZESTART: note('M'); change(START); break;
    case EVENT_SYSTEM_CAPTURESTART: note('C'); change(CAPTURE); break;
    case EVENT_SYSTEM_CAPTUREEND: note('c'); change(RELEASE); break;
    case EVENT_SYSTEM_MOVESIZEEND: note('m'); break;
    }
}

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (running && w == peer && m == WM_APP) {
        note('A');
        change(POSTED);
        return 0;
    }
    if (running && w == peer && m == WM_TIMER) {
        timeout = 1;
        PostMessageW(peer, WM_KEYDOWN, VK_ESCAPE, 0);
        return 0;
    }
    if (running && w == peer && m == WM_CAPTURECHANGED && (HWND)b == target) {
        ++old_notice;
        note('P');
        change(PREVIOUS);
    }
    if (running && w == target) {
        switch (m) {
        case WM_CAPTURECHANGED:
            note('h');
            if (GetCapture() == target) change(FIRST);
            break;
        case WM_GETMINMAXINFO: note('L'); change(LIMIT); break;
        case WM_ENTERSIZEMOVE: note('E'); change(ENTER); break;
        case WM_MOVING: case WM_SIZING:
            ++steps;
            note('S');
            change(steps == 1 ? STEP : SECOND);
            break;
        case WM_EXITSIZEMOVE: note('X'); change(EXIT_LOOP); break;
        case WM_NCDESTROY: note('D'); break;
        }
        if (dead) return 0;
    }
    return DefWindowProcW(w, m, a, b);
}

static HWND make(void)
{
    HWND w = CreateWindowW(L"DragCancel", L"", WS_OVERLAPPEDWINDOW, 80, 80, 320, 200,
                           NULL, NULL, GetModuleHandleW(NULL), NULL);
    if (!w) ExitProcess(2);
    return w;
}

static void key(UINT vk)
{
    if (!PostMessageW(peer, WM_KEYDOWN, vk, 0)) ExitProcess(3);
}

static int ask(int check, int sizing, int stage, int action)
{
    static const char *stages[] = {"plain","previous","first","limit","start","enter","capture","posted","step","second","release","exit"};
    static const char *actions[] = {"keep","cancel","drop","give","again","destroy"};
    GUITHREADINFO info = { .cbSize = sizeof info };
    RECT before, after;
    MSG m;
    target = make();
    at = stage;
    what = action;
    used = acted = failed = timeout = steps = late = dead = old_notice = 0;
    trace[0] = 0;
    if (at == PREVIOUS) SetCapture(peer);
    if (!GetWindowRect(target, &before) || !SetTimer(peer, 1, 1500, NULL)) ExitProcess(4);
    if (at == POSTED && !PostMessageW(peer, WM_APP, 0, 0)) ExitProcess(8);
    key(VK_RIGHT);
    key(VK_RIGHT);
    key(VK_RETURN);
    running = 1;
    SendMessageW(target, WM_SYSCOMMAND, sizing ? SC_SIZE : SC_MOVE, 0);
    running = 0;
    KillTimer(peer, 1);
    int cap = !GetCapture() ? 0 : GetCapture() == target ? 1 : GetCapture() == peer ? 2 : 3;
    if (!GetGUIThreadInfo(GetCurrentThreadId(), &info)) ExitProcess(5);
    int busy = !!(info.flags & GUI_INMOVESIZE) || !!info.hwndMoveSize;
    int left = 0;
    while (PeekMessageW(&m, peer, WM_KEYDOWN, WM_KEYDOWN, PM_REMOVE)) ++left;
    while (PeekMessageW(&m, peer, WM_APP, WM_APP, PM_REMOVE)) {}
    LONG dx = GetWindowRect(target, &after) ? after.right - before.right : -1;
    if (timeout || busy || late || failed) failed = 1;
    if (stage == PREVIOUS && !old_notice) failed = 1;
    if (action == KEEP && (steps != 2 || left || dx != (sizing ? 11 : 22))) failed = 1;
    if (action != KEEP && !acted) failed = 1;
    /* 捕获已经交出，旧循环不能再拿下一键。精确落点、退出消息和事件顺序另问。 */
    if (action != KEEP && stage < RELEASE) {
        int taken = stage == STEP ? 1 : stage == SECOND ? 2 : 0;
        if (steps != taken || left != 3 - taken) failed = 1;
    }
    if (cap != (action == AGAIN ? 1 : action == GIVE ? 2 : 0)) failed = 1;
    if (!check)
        printf("Drag/%s_%s_%s\t%s cap=%d steps=%d keys=%d dx=%ld late=%d busy=%d failed=%d\n",
               sizing ? "size" : "move", stages[stage], actions[action], trace, cap, steps, left, dx, late, busy, failed);
    ReleaseCapture();
    if (IsWindow(target)) DestroyWindow(target);
    target = NULL;
    return failed;
}

int main(int argc, char **argv)
{
    WNDCLASSW c = { .lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"DragCancel" };
    int check = argc == 2 && !strcmp(argv[1], "check");
    if (!RegisterClassW(&c)) return 1;
    peer = make();
    HWINEVENTHOOK hook = SetWinEventHook(EVENT_SYSTEM_CAPTURESTART, EVENT_SYSTEM_MOVESIZEEND,
        c.hInstance, hear, GetCurrentProcessId(), GetCurrentThreadId(), WINEVENT_INCONTEXT);
    if (!hook) return 6;
    for (int sizing = 0; sizing <= 1; ++sizing) {
        int bad = 0, n = 0;
        for (int stage = PLAIN; stage <= EXIT_LOOP; ++stage) {
            if (sizing && stage == FIRST) continue;
            for (int action = stage <= PREVIOUS ? KEEP : CANCEL; action <= DESTROY; ++action) {
                if (stage == PLAIN && action != KEEP) continue;
                /* 微软 WM_CAPTURECHANGED 提醒在通知里不要重新抓鼠标。 */
                if ((stage == PREVIOUS || stage == FIRST) && (action == GIVE || action == AGAIN)) continue;
                bad += ask(check, sizing, stage, action);
                ++n;
            }
        }
        if (check) printf("Drag/%s\tcases=%d failed=%d\n", sizing ? "size" : "move", n, bad);
    }
    if (!UnhookWinEvent(hook)) return 7;
    DestroyWindow(peer);
    return 0;
}
