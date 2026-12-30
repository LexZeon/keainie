/* SPDX-License-Identifier: MIT
 * 微软《TranslateAcceleratorW》《GetSystemMenu》《WM_INITMENUPOPUP》《WM_SYSCOMMAND》，
 * 接 Window/accel_ctrl_f、accel_grayed、accel_pagedown、sysmenu_overlapped。
 * 只构造 MSG，命令在窗口过程截住。check 看消息种类，不带参数另问同号和重入。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum route { PLAIN, BAR, CHILD, SYSTEM, CLOSE_ITEM, UNLOADED, BOTH, REVERT };
enum mode { NORMAL, GRAY, OFF, ON };
static HMENU bar, sub, sys;
static int active, change, init, popup, system_bit, sent, special, bad;
static UINT id, low, high;
static LONG arg;

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (active) {
        if (msg == WM_INITMENU) ++init;
        if (msg == WM_INITMENUPOPUP) {
            ++popup;
            system_bit += !!HIWORD(lp);
            if (change == OFF || change == ON) {
                UINT state = change == OFF ? MF_GRAYED : MF_ENABLED;
                if (EnableMenuItem((HMENU)wp, id, state) == -1) ++bad;
            } else if (change == -1) {
                GetSystemMenu(w, TRUE);
                change = 0;
            }
        }
        if (msg == WM_COMMAND || msg == WM_SYSCOMMAND) {
            sent += msg == WM_COMMAND;
            special += msg == WM_SYSCOMMAND;
            low = LOWORD(wp);
            high = HIWORD(wp);
            arg = (LONG)lp;
            return 0;
        }
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static const char *names[] = {"plain", "bar", "child", "system", "close", "lazy", "both", "revert"};

static int ask(HWND w, HACCEL table, int route, int mode, int step, int key, int check)
{
    int gray = mode == GRAY || mode == ON;
    int system_item = route == SYSTEM || route == CLOSE_ITEM || route == UNLOADED;
    HMENU target = route == CHILD ? sub : route == BAR ? bar : sys;
    if (target && route != PLAIN && EnableMenuItem(target, id, gray ? MF_GRAYED : MF_ENABLED) == -1)
        return 1;
    init = popup = system_bit = sent = special = bad = low = high = arg = 0;
    change = route == REVERT ? -1 : mode;
    MSG m = {.hwnd = w, .message = key ? WM_CHAR : WM_KEYDOWN, .wParam = key ? 'q' : VK_F6, .lParam = 1};
    active = 1;
    int ret = !!(key ? TranslateAcceleratorA(w, table, &m) : TranslateAcceleratorW(w, table, &m));
    active = 0;
    int iconic = !!IsIconic(w);
    int enabled = mode == NORMAL || mode == ON;
    int want = route == PLAIN || (enabled && (system_item || !iconic));
    int fail = bad || iconic != (step == 1) || !ret || sent != (want && !system_item) ||
               special != (want && system_item) || (want && (low != id || high != 1));
    if (route >= BOTH) fail = bad;
    if (!check || fail)
        printf("AccelMenu/%s_%d_%d_%d\tmin=%d ret=%d init=%d popup=%d sysbit=%d cmd=%d sys=%d wp=%x,%u lp=%ld failed=%d\n",
               names[route], mode, step, key, iconic, ret, init, popup, system_bit, sent, special, low, high, arg, fail);
    return fail;
}

static int run(int route, int mode, int check)
{
    HWND w = CreateWindowExW(0, L"AccelMenu", L"", WS_OVERLAPPEDWINDOW, 80, 80, 320, 180,
                             NULL, NULL, GetModuleHandleW(NULL), NULL);
    if (!w) return 1;
    id = route == CLOSE_ITEM || route == UNLOADED ? SC_CLOSE : 0x4310;
    bar = CreateMenu();
    sub = CreatePopupMenu();
    if (!bar || !sub || !AppendMenuW(bar, MF_STRING, route == BAR || route == BOTH ? id : 11, L"One") ||
        !AppendMenuW(sub, MF_STRING, route == CHILD ? id : 12, L"Two") ||
        !AppendMenuW(bar, MF_POPUP, (UINT_PTR)sub, L"More") || !SetMenu(w, bar)) return 1;
    sys = NULL;
    if (route == SYSTEM || route == CLOSE_ITEM || route >= BOTH) {
        sys = GetSystemMenu(w, FALSE);
        if (!sys || (route != CLOSE_ITEM && !AppendMenuW(sys, MF_STRING, id, L"Action"))) return 1;
    }
    ACCEL keys[] = {{FVIRTKEY, VK_F6, (WORD)id}, {0, 'q', (WORD)id}};
    HACCEL table = CreateAcceleratorTableW(keys, 2);
    if (!table) return 1;
    int errors = 0, count = 0;
    for (int step = 0; step < (route == REVERT ? 1 : 3); ++step) {
        if (step) ShowWindow(w, step == 1 ? SW_MINIMIZE : SW_RESTORE);
        for (int key = 0; key < (route == REVERT ? 1 : 2); ++key) {
            errors += ask(w, table, route, mode, step, key, check);
            ++count;
        }
    }
    if (!DestroyAcceleratorTable(table) || !DestroyWindow(w)) return 1;
    if (check) printf("AccelMenu/%s_%d\tcases=%d failed=%d\n", names[route], mode, count, errors);
    return errors;
}

int main(int argc, char **argv)
{
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"AccelMenu"};
    if (!RegisterClassW(&c)) return 1;
    int check = argc > 1 && !strcmp(argv[1], "check"), errors = 0;
    for (int route = PLAIN; route <= (check ? UNLOADED : REVERT); ++route) {
        int modes = route == BAR ? 2 : route == CHILD || route == SYSTEM || route == CLOSE_ITEM ? 4 : 1;
        for (int mode = 0; mode < modes; ++mode) errors += run(route, mode, check);
    }
    return check && errors;
}
