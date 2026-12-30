// SPDX-License-Identifier: MIT
/* 微软 GUITHREADINFO、GetGUIThreadInfo。照 keydrag.c 和 events.c 给本线程投按键。
 * check 在 WM_MOVING、WM_SIZING、WM_MENUSELECT 中查主人和标志。另一条线程
 * 同时查主人和自己。无参数还记录进出循环、收回弹层时的原值，留给真机答。
 * pair 在移动和弹出菜单中各请一个子进程再问一次。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static HANDLE ask, done;
static DWORD owner;
static HWND target;
static HMENU bar;
static int check, pair, seen, timed_out, nested, destroy;
static const char *name;
struct state { DWORD flags; int menu, move; };
static struct state remote, idle;

static int which(HWND w) { return !w ? 0 : w == target ? 1 : 2; }

static struct state read_mode(DWORD id)
{
    GUITHREADINFO g = { .cbSize = sizeof g };
    if (!GetGUIThreadInfo(id, &g)) ExitProcess(10);
    return (struct state){g.flags, which(g.hwndMenuOwner), which(g.hwndMoveSize)};
}

static void wait_for(HANDLE h)
{
    if (WaitForSingleObject(h, 5000) != WAIT_OBJECT_0) ExitProcess(11);
}

static DWORD WINAPI observer(void *unused)
{
    MSG m;
    (void)unused;
    /* 微软 GetGUIThreadInfo 要求被问的线程已有消息队列。 */
    PeekMessageW(&m, NULL, WM_USER, WM_USER, PM_NOREMOVE);
    for (;;) {
        wait_for(ask);
        if (!target) return 0;
        remote = read_mode(owner);
        idle = read_mode(GetCurrentThreadId());
        if (!SetEvent(done)) ExitProcess(12);
    }
}

static void print_state(struct state s)
{
    printf(" %lx/%d/%d", s.flags, s.menu, s.move);
}

/* 和 guithread.c 一样，只启动本题自己。子进程按线程号查，退出码带回三个读数。 */
static DWORD packed(struct state s)
{
    return s.flags | ((DWORD)s.menu << 8) | ((DWORD)s.move << 16);
}

static void from_child(struct state here)
{
    WCHAR path[MAX_PATH], args[128];
    STARTUPINFOW si = { .cb = sizeof si };
    PROCESS_INFORMATION pi;
    DWORD code, len = GetModuleFileNameW(NULL, path, MAX_PATH);
    if (!len || len >= MAX_PATH ||
        swprintf(args, 128, L"guimode child %lu %llu", owner, (unsigned long long)(UINT_PTR)target) < 0 ||
        !CreateProcessW(path, args, NULL, NULL, FALSE, CREATE_NO_WINDOW, NULL, NULL, &si, &pi))
        ExitProcess(17);
    wait_for(pi.hProcess);
    if (!GetExitCodeProcess(pi.hProcess, &code) || code != packed(here)) ExitProcess(18);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
}

static void sample(const char *step)
{
    struct state here = read_mode(owner);
    if (!SetEvent(ask)) ExitProcess(13);
    wait_for(done);
    if (pair && ((!strcmp(name, "commit") && !strcmp(step, "move")) ||
                 (!strcmp(name, "popup") && !strcmp(step, "item")))) from_child(here);
    printf("GuiMode/%s_%s", name, step);
    print_state(here);
    print_state(remote);
    print_state(idle);
    if (!check && GetForegroundWindow() == target) print_state(read_mode(0));
    puts("");
    fflush(stdout);
}

static void key(UINT vk);

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (w == target && name) {
        if (!check) {
            switch (m) {
            case WM_ENTERMENULOOP: sample("enterMenu"); break;
            case WM_INITMENUPOPUP: sample("initPopup"); break;
            case WM_UNINITMENUPOPUP: sample("uninitPopup"); break;
            case WM_EXITMENULOOP: sample("exitMenu"); break;
            case WM_ENTERSIZEMOVE: sample("enterMove"); break;
            case WM_EXITSIZEMOVE: sample("exitMove"); break;
            case WM_CAPTURECHANGED: sample("changed"); break;
            }
        }
        if (m == WM_MENUSELECT && b) {
            int kind = (HMENU)b == bar ? 1 : 2;
            if (!(seen & kind)) sample(kind == 1 ? "bar" : "item");
            seen |= kind;
            if (destroy) {
                destroy = 0;
                DestroyWindow(w);
                sample("destroyed");
                return 0;
            }
        }
        if (m == WM_MOVING || m == WM_SIZING) {
            int kind = m == WM_MOVING ? 1 : 2;
            if (!(seen & kind)) sample(kind == 1 ? "move" : "size");
            seen |= kind;
            if (nested) {
                nested = 0;
                key(VK_RIGHT);
                key(VK_RIGHT);
                key(VK_RETURN);
                SendMessageW(w, WM_SYSCOMMAND, SC_SIZE, 0);
                sample("back");
                key(VK_RETURN);
            }
        }
        if (m == WM_TIMER) {
            timed_out = 1;
            EndMenu();
            PostMessageW(w, WM_KEYDOWN, VK_ESCAPE, 0);
            return 0;
        }
    }
    return DefWindowProcW(w, m, a, b);
}

static void key(UINT vk)
{
    if (!PostMessageW(target, WM_KEYDOWN, vk, 0)) ExitProcess(14);
}

static void start(const char *label)
{
    name = label;
    seen = 0;
    if (!SetTimer(target, 1, pair ? 6000 : 1500, NULL)) ExitProcess(15);
}

static void finish(void)
{
    MSG m;
    if (IsWindow(target)) KillTimer(target, 1);
    if (timed_out) ExitProcess(16);
    sample("after");
    name = NULL;
    if (IsWindow(target))
        while (PeekMessageW(&m, target, WM_KEYDOWN, WM_KEYDOWN, PM_REMOVE)) {}
}

/* 微软 WM_NCHITTEST：让窗口自己认标题栏，避开边框和按钮，不依赖某个 DPI。 */
static LPARAM caption(void)
{
    RECT r;
    if (GetWindowRect(target, &r)) {
        for (LONG y = r.top; y < r.bottom; ++y) {
            LPARAM at = MAKELPARAM((r.left + r.right) / 2, y);
            if (SendMessageW(target, WM_NCHITTEST, 0, at) == HTCAPTION) return at;
        }
    }
    ExitProcess(6);
}

int main(int argc, char **argv)
{
    if (argc == 4 && !strcmp(argv[1], "child")) {
        target = (HWND)(UINT_PTR)strtoull(argv[3], NULL, 10);
        return (int)packed(read_mode(strtoul(argv[2], NULL, 10)));
    }
    WNDCLASSW c = { .lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL),
                    .lpszClassName = L"KeainieGuiMode" };
    pair = argc == 2 && !strcmp(argv[1], "pair");
    check = pair || (argc == 2 && !strcmp(argv[1], "check"));
    owner = GetCurrentThreadId();
    ask = CreateEventW(NULL, FALSE, FALSE, NULL);
    done = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (!ask || !done || !RegisterClassW(&c)) return 1;
    bar = CreateMenu();
    HMENU sub = CreatePopupMenu(), popup = CreatePopupMenu();
    if (!bar || !sub || !popup || !AppendMenuW(sub, MF_STRING, 7, L"one") ||
        !AppendMenuW(bar, MF_POPUP, (UINT_PTR)sub, L"&File") ||
        !AppendMenuW(popup, MF_STRING, 8, L"two")) return 2;
    target = CreateWindowW(c.lpszClassName, L"Mode", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                           100, 100, 400, 300, NULL, bar, c.hInstance, NULL);
    if (!target) return 3;
    HANDLE thread = CreateThread(NULL, 0, observer, NULL, 0, NULL);
    if (!thread) return 4;
    name = "plain";
    sample("idle");
    SetCapture(target);
    if (GetCapture() != target) return 5;
    sample("capture");
    ReleaseCapture();
    for (int i = 0; i < 4; ++i) {
        static const char *labels[] = { "commit", "cancel", "grow", "restore" };
        start(labels[i]);
        key(VK_RIGHT);
        if (i >= 2) key(VK_RIGHT);
        key(i & 1 ? VK_ESCAPE : VK_RETURN);
        SendMessageW(target, WM_SYSCOMMAND, i >= 2 ? SC_SIZE : SC_MOVE, 0);
        finish();
    }
    for (int i = 0; i < 2; ++i) {
        start(i ? "quiet" : "popup");
        key(VK_DOWN);
        key(VK_ESCAPE);
        TrackPopupMenu(popup, i ? TPM_NONOTIFY : 0, 200, 200, 0, target, NULL);
        finish();
    }
    start("cascade");
    key(VK_DOWN);
    key(VK_ESCAPE);
    key(VK_ESCAPE);
    SendMessageW(target, WM_SYSCOMMAND, SC_KEYMENU, 0);
    finish();
    start("caption");
    LPARAM at = caption();
    key(VK_DOWN);
    key(VK_ESCAPE);
    SendMessageW(target, WM_CONTEXTMENU, (WPARAM)target, at);
    finish();
    if (!check) {
        start("nested");
        nested = 1;
        key(VK_RIGHT);
        SendMessageW(target, WM_SYSCOMMAND, SC_MOVE, 0);
        finish();
        start("gone");
        destroy = 1;
        key(VK_DOWN);
        key(VK_ESCAPE);
        TrackPopupMenu(popup, 0, 200, 200, 0, target, NULL);
        finish();
    }
    DestroyMenu(popup);
    if (IsWindow(target)) DestroyWindow(target);
    target = NULL;
    if (!SetEvent(ask)) return 7;
    wait_for(thread);
    CloseHandle(thread);
    CloseHandle(ask);
    CloseHandle(done);
    return 0;
}
