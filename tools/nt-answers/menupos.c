/* SPDX-License-Identifier: MIT
 * 微软《MENUINFO》《WM_MENUCOMMAND》《WM_COMMAND》《TrackPopupMenuEx》。
 * 同号命令靠位置区分，收到消息后用菜单和位置读回数据。只投本线程按键，不执行命令。
 * check 核文档预期。默认另问上下层样式不同、选中时插项、退出时改样式和投递时机。库：-luser32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum route { BAR, BAR_SUB, POP, SUB, DEEP };
enum mode { NORMAL, POSITION, ENTER, LETTER, CLEAR, GRAY, CANCEL, RETURN_ID, SILENT, LEAF, ROOT, SHIFT, EXIT_CLEAR };
static const char *paths[] = {"bar", "bar_sub", "pop", "sub", "deep"};
static const char *modes[] = {"id", "pos", "enter", "letter", "clear", "gray", "cancel", "ret", "silent",
                              "leaf", "root", "shift", "exit_clear"};
static struct {
    HMENU leaf;
    int running, mode, index, idle, shifted, error, exited, back;
    UINT keys[8], id, pos, data;
    int commands, positions, same, phase;
} s;

static BOOL style(HMENU m, BOOL on, BOOL all)
{
    MENUINFO info = {.cbSize = sizeof info, .fMask = MIM_STYLE | (all ? MIM_APPLYTOSUBMENUS : 0),
                     .dwStyle = on ? MNS_NOTIFYBYPOS : 0};
    return SetMenuInfo(m, &info);
}

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (!s.running) return DefWindowProcW(w, msg, wp, lp);
    if (msg == WM_MENUSELECT && (HMENU)lp == s.leaf && s.mode == SHIFT && !s.shifted) {
        s.shifted = 1;
        if (!InsertMenuW(s.leaf, 0, MF_BYPOSITION | MF_STRING, 41, L"&C")) s.error = 1;
    }
    if (msg == WM_MENUCHAR && s.mode == LETTER && (HMENU)lp == s.leaf)
        return MAKELRESULT(s.index, MNC_EXECUTE);
    if (msg == WM_EXITMENULOOP) {
        s.exited = 1;
        if (s.mode == EXIT_CLEAR && !style(s.leaf, FALSE, FALSE)) s.error = 1;
    }
    if (msg == WM_COMMAND || msg == WM_MENUCOMMAND) {
        s.phase = s.back ? 3 : s.exited ? 2 : 1;
        if (msg == WM_COMMAND) {
            ++s.commands;
            s.id = (UINT)wp;
            if (lp) s.error = 1;
        } else {
            MENUITEMINFOW i = {.cbSize = sizeof i, .fMask = MIIM_DATA};
            ++s.positions;
            s.pos = (UINT)wp;
            s.same = (HMENU)lp == s.leaf;
            if (!GetMenuItemInfoW((HMENU)lp, s.pos, TRUE, &i)) s.error = 1;
            s.data = (UINT)i.dwItemData;
        }
        return 0;
    }
    if (msg == WM_ENTERIDLE && wp == MSGF_MENU) {
        UINT key = s.idle < 8 ? s.keys[s.idle++] : 0;
        if (!key) EndMenu();
        else if (!PostMessageW(w, WM_KEYDOWN, key, 1)) s.error = 1;
        return 0;
    }
    if (msg == WM_TIMER && wp == 1) { s.error = 1; EndMenu(); return 0; }
    return DefWindowProcW(w, msg, wp, lp);
}

static int ask(HWND w, int route, int mode, int second, int check)
{
    int bar = route <= BAR_SUB, depth = route == DEEP ? 2 : route == SUB || route == BAR_SUB;
    HMENU root = bar ? CreateMenu() : CreatePopupMenu();
    if (!root) return 1;
    memset(&s, 0, sizeof s);
    s.mode = mode;
    s.leaf = root;
    int n = 0;
    for (int j = 0; j < depth; ++j) {
        HMENU child = CreatePopupMenu();
        if (!child || !AppendMenuW(s.leaf, MF_POPUP, (UINT_PTR)child, L"&File")) return 1;
        s.leaf = child;
        if (!bar || j) s.keys[n++] = 'F';
    }
    /* 分隔线也占一个位置。菜单栏不加分隔线。 */
    int gap = route != BAR;
    for (int i = 0; i < 2; ++i) {
        if (i && gap && !AppendMenuW(s.leaf, MF_SEPARATOR, 0, NULL)) return 1;
        MENUITEMINFOW item = {.cbSize = sizeof item, .fMask = MIIM_ID | MIIM_STRING | MIIM_DATA | MIIM_STATE,
                              .wID = 41, .dwItemData = 81 + i, .dwTypeData = i ? L"&B" : L"&A",
                              .fState = mode == GRAY && second == i ? MFS_GRAYED : 0};
        if (!InsertMenuItemW(s.leaf, (UINT)-1, TRUE, &item)) return 1;
    }
    if (mode != NORMAL && !style(mode == LEAF ? s.leaf : root, TRUE, mode != LEAF && mode != ROOT)) return 1;
    if (mode == CLEAR && !style(root, FALSE, TRUE)) return 1;
    if (bar && !SetMenu(w, root)) return 1;
    UINT key = second ? 'B' : 'A';
    s.index = second * (1 + gap);
    if (mode == LETTER) key = 'X';
    if (mode == ENTER) {
        /* 菜单栏和按助记键展开的子菜单已经选中第一项。 */
        if (route == POP) s.keys[n++] = VK_DOWN;
        if (second) s.keys[n++] = route == BAR ? VK_RIGHT : VK_DOWN;
        s.keys[n++] = VK_RETURN;
    } else if (route != BAR) s.keys[n++] = mode == CANCEL ? VK_ESCAPE : key;
    if (!SetTimer(w, 1, 1500, NULL)) return 1;
    s.running = 1;
    UINT ret = 0;
    if (bar) SendMessageW(w, WM_SYSCOMMAND, SC_KEYMENU, depth ? 'f' : (mode == CANCEL || mode == ENTER) ? 0 : key + 32);
    else ret = TrackPopupMenuEx(root, mode == RETURN_ID ? TPM_RETURNCMD : mode == SILENT ? TPM_NONOTIFY : 0,
                                80, 90, w, NULL);
    s.back = 1;
    KillTimer(w, 1);
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    s.running = 0;
    if (bar && !SetMenu(w, NULL)) s.error = 1;
    if (!DestroyMenu(root)) s.error = 1;
    int bad = s.error;
    if (mode == POSITION || mode == ENTER || mode == LETTER)
        bad |= s.commands || s.positions != 1 || !s.same || s.pos != (UINT)s.index
               || s.data != (UINT)(81 + second);
    else if (mode == NORMAL || mode == CLEAR) bad |= s.positions || s.commands != 1 || s.id != 41;
    else if (mode <= SILENT) bad |= s.positions || s.commands || (mode == RETURN_ID && ret != 41);
    if (!check || bad)
        printf("MenuPos/%s_%s_%d\tret=%u cmd=%d,%u pos=%d,%u same=%d data=%u phase=%d shift=%d failed=%d\n",
               paths[route], modes[mode], second, ret, s.commands, s.id, s.positions, s.pos, s.same,
               s.data, s.phase, s.shifted, bad);
    return bad;
}

/* MENUINFO 的 MIM_APPLYTOSUBMENUS 要覆盖每个子菜单。分两级，单张菜单不必塞上千项。 */
static int tree(void)
{
    HMENU root = CreatePopupMenu(), leaves[32][32];
    if (!root) return 1;
    for (int i = 0; i < 32; ++i) {
        HMENU branch = CreatePopupMenu();
        if (!branch || !AppendMenuW(root, MF_POPUP, (UINT_PTR)branch, L"Group")) return 1;
        for (int j = 0; j < 32; ++j) {
            HMENU m = leaves[i][j] = CreatePopupMenu();
            if (!m || !AppendMenuW(branch, MF_POPUP, (UINT_PTR)m, L"List") ||
                !AppendMenuW(m, MF_STRING, 41, L"Item")) return 1;
        }
    }
    int missing = 0, stuck = 0;
    for (int on = 1; on >= 0; --on) {
        if (!style(root, on, TRUE)) return 1;
        for (int i = 0; i < 32; ++i) for (int j = 0; j < 32; ++j) {
            MENUINFO info = {.cbSize = sizeof info, .fMask = MIM_STYLE};
            if (!GetMenuInfo(leaves[i][j], &info)) return 1;
            int set = !!(info.dwStyle & MNS_NOTIFYBYPOS);
            missing += on && !set;
            stuck += !on && set;
        }
    }
    if (!DestroyMenu(root)) return 1;
    printf("MenuPos/tree\tmissing=%d stuck=%d\n", missing, stuck);
    return missing || stuck;
}

int main(int argc, char **argv)
{
    int check = argc > 1 && !strcmp(argv[1], "check");
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"MenuPos"};
    if (!RegisterClassW(&c)) return 1;
    HWND w = CreateWindowExW(0, c.lpszClassName, L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                             30, 30, 400, 250, NULL, NULL, c.hInstance, NULL);
    if (!w) return 1;
    UpdateWindow(w);
    int bad = tree();
    for (int route = BAR; route <= DEEP; ++route) {
        int failed = 0;
        for (int mode = NORMAL; mode <= (check ? SILENT : EXIT_CLEAR); ++mode) {
            if (route <= BAR_SUB && (mode == RETURN_ID || mode == SILENT)) continue;
            for (int i = 0; i < 2; ++i) failed += ask(w, route, mode, i, check);
        }
        printf("MenuPos/%s\tfailed=%d\n", paths[route], failed);
        fflush(stdout);
        bad |= failed;
    }
    DestroyWindow(w);
    return check && bad;
}
