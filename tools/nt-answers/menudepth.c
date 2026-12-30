/* SPDX-License-Identifier: MIT
 * 微软《TranslateAcceleratorW》《GetMenuItemInfoW》《GetMenuDefaultItem》《DestroyMenu》和
 * Window/accel_grayed、menu_info_inner、menu_window_destroyed。按键只构造 MSG，不动键鼠。
 * check 检查底座已经接受的菜单，真 Windows 不带参数另问建得多深、初始化到哪一层。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { LIMIT = 64, ACTION = 431 };
static HMENU menus[LIMIT + 1];
static int depth, running, change, init, popups, order, sent, wrong;

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (running) {
        if (msg == WM_INITMENU) {
            ++init;
            if ((HMENU)wp != menus[0]) ++order;
        } else if (msg == WM_INITMENUPOPUP) {
            ++popups;
            if (popups > depth || menus[popups] != (HMENU)wp || LOWORD(lp) != (popups & 1) || HIWORD(lp))
                ++order;
            if (change && (HMENU)wp == menus[depth] &&
                EnableMenuItem(menus[depth], ACTION, change > 0 ? MF_GRAYED : MF_ENABLED) == -1) ++wrong;
        } else if (msg == WM_COMMAND) {
            ++sent;
            if (LOWORD(wp) != ACTION || HIWORD(wp) != 1 || lp) ++wrong;
            return 0;
        }
    }
    return DefWindowProcW(w, msg, wp, lp);
}

/* 隔层在前面加一项，检验通知里的位置。每层的默认项都指向下一层。 */
static int make_tree(int n)
{
    menus[0] = CreateMenu();
    if (!menus[0]) return 0;
    for (int k = 1; k <= n; ++k) {
        HMENU parent = menus[k - 1], child = CreatePopupMenu();
        if (!child) return 0;
        menus[k] = child;
        if (((k & 1) && !AppendMenuW(parent, MF_STRING, 100 + k, L"Other")) ||
            !AppendMenuW(parent, MF_POPUP, (UINT_PTR)child, L"Next")) {
            DestroyMenu(child);
            return 0;
        }
        if (!SetMenuDefaultItem(parent, k & 1, TRUE)) return 0;
    }
    return AppendMenuW(menus[n], MF_STRING, ACTION, L"Action") &&
           AppendMenuW(menus[n], MF_STRING, ACTION + 1, L"Second") &&
           SetMenuDefaultItem(menus[n], ACTION, FALSE);
}

static int translate(HWND w, HACCEL table, int mode, int check)
{
    HMENU leaf = menus[depth];
    int gray = mode == 1 || mode == 3;
    if (EnableMenuItem(leaf, ACTION, gray ? MF_GRAYED : MF_ENABLED) == -1) return 1;
    init = popups = order = sent = wrong = 0;
    change = mode == 2 ? 1 : mode == 3 ? -1 : 0;
    MSG m = {.hwnd = w, .message = WM_KEYDOWN, .wParam = VK_F6, .lParam = 1};
    running = 1;
    int ret = !!TranslateAcceleratorW(w, table, &m);
    running = 0;
    int bad = !ret || wrong || sent != (mode == 0 || mode == 3);
    if (!check || bad)
        printf("MenuDepth/key_%d_%d\tret=%d init=%d popup=%d order=%d sent=%d wrong=%d failed=%d\n",
               depth, mode, ret, init, popups, order, sent, wrong, bad);
    return bad;
}

static int inspect(int check)
{
    HMENU root = menus[0], leaf = menus[depth];
    MENUITEMINFOW a = {.cbSize = sizeof a, .fMask = MIIM_DATA, .dwItemData = 87};
    MENUITEMINFOW b = {.cbSize = sizeof b, .fMask = MIIM_DATA};
    int data = SetMenuItemInfoW(root, ACTION, FALSE, &a) && GetMenuItemInfoW(leaf, ACTION, FALSE, &b)
               && b.dwItemData == 87 && GetMenuItemInfoW(root, ACTION, FALSE, &b) && b.dwItemData == 87;
    int gray = EnableMenuItem(root, ACTION, MF_GRAYED) != -1 &&
               (GetMenuState(leaf, ACTION, 0) & MF_GRAYED) &&
               EnableMenuItem(root, ACTION, MF_ENABLED) != -1;
    int radio = CheckMenuRadioItem(root, ACTION, ACTION + 1, ACTION + 1, MF_BYCOMMAND) &&
                (GetMenuState(leaf, ACTION + 1, 0) & MF_CHECKED);
    int def = GetMenuDefaultItem(root, FALSE, GMDI_GOINTOPOPUPS) == ACTION;
    int edit = InsertMenuW(root, ACTION, MF_STRING, 500, L"Before") && GetMenuItemID(leaf, 0) == 500 &&
               RemoveMenu(root, 500, MF_BYCOMMAND) && GetMenuItemID(leaf, 0) == ACTION;
    int bad = !data || !gray || !radio || !def || !edit;
    if (!check || bad)
        printf("MenuDepth/find_%d\tdata=%d gray=%d radio=%d default=%d edit=%d failed=%d\n",
               depth, data, gray, radio, def, edit, bad);
    return bad;
}

/* DestroyMenu、DeleteMenu 递归销毁。RemoveMenu 留下拆下来的整支。 */
static int dispose(int mode, int check)
{
    int ok = 0, live = 0;
    if (mode == 0) ok = DestroyMenu(menus[0]);
    if (mode == 1) ok = DeleteMenu(menus[0], 1, MF_BYPOSITION) && DestroyMenu(menus[0]);
    if (mode == 2) ok = RemoveMenu(menus[0], 1, MF_BYPOSITION) && DestroyMenu(menus[0]);
    for (int i = 0; i <= depth; ++i) live += !!IsMenu(menus[i]);
    int bad = !ok || live != (mode == 2 ? depth : 0) || IsMenu(menus[0]);
    for (int i = 0; i <= depth; ++i) if (IsMenu(menus[i])) DestroyMenu(menus[i]);
    if (!check || bad)
        printf("MenuDepth/drop_%d_%d\tok=%d live=%d failed=%d\n", depth, mode, ok, live, bad);
    return bad;
}

int main(int argc, char **argv)
{
    int check = argc > 1 && !strcmp(argv[1], "check");
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"MenuDepth"};
    if (!RegisterClassW(&c)) return 1;
    HWND w = CreateWindowW(c.lpszClassName, L"", WS_OVERLAPPEDWINDOW, 30, 30, 380, 200,
                           NULL, NULL, c.hInstance, NULL);
    ACCEL key = {FVIRTKEY, VK_F6, ACTION};
    HACCEL table = CreateAcceleratorTableW(&key, 1);
    if (!w || !table) return 1;
    int sizes[] = {1, 2, 14, 15, 16, 17, 18, 24, 25, 26, 32, LIMIT};
    int failed = 0;
    for (unsigned i = 0; i < sizeof sizes / sizeof sizes[0]; ++i) {
        depth = sizes[i];
        int bad = 0;
        for (int mode = 0; mode < 3; ++mode) {
            if (!make_tree(depth)) {
                printf("MenuDepth/build_%d_%d\terror=%lu\n", depth, mode, GetLastError());
                if (menus[0]) DestroyMenu(menus[0]);
                ++bad;
                break;
            }
            if (!mode) {
                bad += inspect(check);
                if (!SetMenu(w, menus[0])) return 1;
                for (int k = 0; k < 4; ++k) bad += translate(w, table, k, check);
                if (!SetMenu(w, NULL)) return 1;
            }
            bad += dispose(mode, check);
        }
        printf("MenuDepth/depth_%d\tfailed=%d\n", depth, bad);
        failed += bad;
        fflush(stdout);
    }
    DestroyAcceleratorTable(table);
    DestroyWindow(w);
    return check && failed;
}
