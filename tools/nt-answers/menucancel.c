/* SPDX-License-Identifier: MIT
 * 微软 WM_CANCELMODE、WM_MENUCHAR、WM_MENUSELECT、SetWinEventHook、TrackPopupMenuEx。
 * 接真机 Events/loop_menu 和 Window/ended_again_cancel。只问本线程，在菜单回调中当场取消，
 * 记录退出后又来的通知、命令和桌面换序。另问取消后下一轮还能不能用同一命令号。
 * check 只核取消后不再选项、展开或执行，以及没取消的仍能执行。确切事件和返回值另问。库：-luser32 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum action { KEEP, CAPTURE, START, ORDER, SELECT_ITEM, LETTER, DRAW, DROP, UNHOOK };
static int check, action, running, acted, exits, late, commands, idle, failed;
static HWND owner;
static char events[64];
static unsigned used;

static void act(int when)
{
    if (!running || acted || action != when) return;
    acted = 1;
    if (when == DROP) DestroyWindow(owner);
    else SendMessageW(owner, WM_CANCELMODE, 0, 0);
}

static void CALLBACK hear(HWINEVENTHOOK hook, DWORD event, HWND w, LONG obj, LONG child, DWORD tid, DWORD time)
{
    (void)time;
    if (!running || tid != GetCurrentThreadId() || child) return;
    char mark;
    if (w == GetDesktopWindow() && obj == OBJID_CLIENT && event == EVENT_OBJECT_REORDER) mark = 'R';
    else if (w == owner && obj == OBJID_WINDOW && event == EVENT_SYSTEM_CAPTURESTART) mark = 'C';
    else if (w == owner && obj == OBJID_WINDOW && event == EVENT_SYSTEM_MENUSTART) mark = 'M';
    else if (w == owner && obj == OBJID_WINDOW && event == EVENT_SYSTEM_CAPTUREEND) mark = 'c';
    else if (w == owner && obj == OBJID_WINDOW && event == EVENT_SYSTEM_MENUEND) mark = 'm';
    else return;
    if (used + 1 >= sizeof events) { failed = 1; return; }
    events[used++] = mark;
    events[used] = 0;
    if (mark == 'C') act(CAPTURE);
    if (mark == 'M') act(START);
    if (mark == 'R') {
        if (action == UNHOOK && !acted) {
            acted = 1;
            if (!UnhookWinEvent(hook)) failed = 1;
        }
        act(ORDER);
        act(DROP);
    }
}

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_MEASUREITEM && ((MEASUREITEMSTRUCT *)lp)->CtlType == ODT_MENU) {
        MEASUREITEMSTRUCT *i = (void *)lp;
        i->itemWidth = 60;
        i->itemHeight = 20;
        return TRUE;
    }
    if (!running) return DefWindowProcW(w, msg, wp, lp);
    if (msg == WM_EXITMENULOOP) ++exits;
    if (exits && (msg == WM_INITMENUPOPUP || msg == WM_ENTERMENULOOP || msg == WM_INITMENU ||
                  msg == WM_MENUCHAR || (msg == WM_MENUSELECT && lp))) ++late;
    if (msg == WM_MENUSELECT && lp) act(SELECT_ITEM);
    if (msg == WM_MENUCHAR) {
        act(LETTER);
        return MAKELRESULT(0, MNC_EXECUTE);
    }
    if (msg == WM_DRAWITEM && ((DRAWITEMSTRUCT *)lp)->CtlType == ODT_MENU) {
        if (((DRAWITEMSTRUCT *)lp)->itemState & ODS_SELECTED) act(DRAW);
        return TRUE;
    }
    if (msg == WM_COMMAND) { ++commands; return 0; }
    if (msg == WM_ENTERIDLE && wp == MSGF_MENU) {
        if (idle++) EndMenu();
        else if (!PostMessageW(w, WM_KEYDOWN, action == LETTER || action == DRAW ? 'X' : 'A', 1)) failed = 1;
        return 0;
    }
    if (msg == WM_TIMER && wp == 1) { failed = 1; EndMenu(); return 0; }
    return DefWindowProcW(w, msg, wp, lp);
}

enum route { BAR, BAR_SUB, POP, RET };
static int ask(int path, int what, const char *suffix)
{
    static const char *paths[] = {"bar", "bar_sub", "pop", "ret"};
    static const char *actions[] = {"keep", "capture", "start", "order", "select", "letter", "draw", "drop", "unhook"};
    HMENU menu = path <= BAR_SUB ? CreateMenu() : CreatePopupMenu();
    HMENU sub = path == BAR_SUB ? CreatePopupMenu() : NULL;
    if (!menu) return 1;
    if (path == BAR_SUB) {
        if (!sub || !AppendMenuW(sub, MF_STRING, 41, L"&A") ||
            !AppendMenuW(menu, MF_POPUP, (UINT_PTR)sub, L"&A")) return 1;
    } else if (!AppendMenuW(menu, what == DRAW ? MF_OWNERDRAW : MF_STRING, 41, L"&A")) return 1;
    if (path <= BAR_SUB && !SetMenu(owner, menu)) return 1;
    HWINEVENTHOOK hook = SetWinEventHook(EVENT_MIN, EVENT_MAX, GetModuleHandleW(NULL), hear,
                                         GetCurrentProcessId(), GetCurrentThreadId(), WINEVENT_INCONTEXT);
    if (!hook || !SetTimer(owner, 1, 1500, NULL)) return 1;
    action = what;
    acted = exits = late = commands = idle = failed = used = 0;
    events[0] = 0;
    running = 1;
    UINT ret = 0;
    if (path <= BAR_SUB) SendMessageW(owner, WM_SYSCOMMAND, SC_KEYMENU, what == LETTER || what == DRAW ? 'x' : 'a');
    else ret = TrackPopupMenuEx(menu, path == RET ? TPM_RETURNCMD : 0, 80, 90, owner, NULL);
    if (IsWindow(owner)) KillTimer(owner, 1);
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    running = 0;
    if (!(acted && what == UNHOOK) && !UnhookWinEvent(hook)) failed = 1;
    GUITHREADINFO info = {.cbSize = sizeof info};
    if (!GetGUIThreadInfo(GetCurrentThreadId(), &info)) failed = 1;
    if (check) {
        /* WM_CANCELMODE、TrackPopupMenuEx 和 WM_COMMAND：取消的命令既不能投递也不能交回。 */
        int execute = what == KEEP || what == UNHOOK;
        if (acted != (what != KEEP) || late || (info.flags & GUI_INMENUMODE) ||
            commands != (execute && path != RET) || (path == RET && ret != (execute ? 41u : 0u))) failed = 1;
    } else {
        printf("Cancel/%s_%s%s\tact=%d events=%s exits=%d late=%d cmd=%d ret=%u busy=%d failed=%d\n",
               paths[path], actions[what], suffix, acted, events, exits, late, commands, ret,
               !!(info.flags & GUI_INMENUMODE), failed);
    }
    fflush(stdout);
    if (path <= BAR_SUB && !SetMenu(owner, NULL)) failed = 1;
    if (!DestroyMenu(menu)) failed = 1;
    return failed;
}

int main(int argc, char **argv)
{
    check = argc == 2 && !strcmp(argv[1], "check");
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"MenuCancel"};
    if (!RegisterClassW(&c)) return 1;
    owner = CreateWindowExW(0, c.lpszClassName, L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                            30, 30, 400, 250, NULL, NULL, c.hInstance, NULL);
    if (!owner) return 1;
    UpdateWindow(owner);
    if (ask(BAR, DRAW, "_first")) return 1; /* 对照前一次取消有没有留下高亮。 */
    for (int path = BAR; path <= RET; ++path) {
        for (int what = CAPTURE; what <= UNHOOK; ++what) {
            if (what == DROP || (path <= BAR_SUB && (what == CAPTURE || what == ORDER || what == UNHOOK))
                || (path == BAR_SUB && what == DRAW)) continue;
            if (ask(path, what, "")) return 1;
        }
        if (ask(path, KEEP, "")) return 1;
    }
    if (ask(RET, DROP, "")) return 1;
    if (IsWindow(owner)) DestroyWindow(owner);
    if (check) puts("Cancel/commands\tOK");
    return 0;
}
