/* SPDX-License-Identifier: MIT
 * 微软《About Menus》《SetMenuItemInfoW》《RemoveMenu》《WM_MENUCHAR》《WM_MENUCOMMAND》。
 * 选中第一项后、下一键前换助记键或去掉相邻项。只给本线程投键，命令只计数。
 * check 看目标仍在原布局里的情形。默认另问新项、重建、删当前项和重号助记键。库：-luser32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { BAR, POP, NEST, POS, RET };
enum { KEEP, MOVE, DIGIT, ESCAPE, INSERT, REMOVE, SAME, GRAY, CHILD, NONE, REPLY,
       NEXT_DEL, NEXT_LINE, PREV_DEL, PREV_LINE, NEW, AGAIN, LOST, DUP_KEY };
static const char *paths[] = {"bar", "pop", "nest", "pos", "ret"};
static const char *ops[] = {"keep", "move", "digit", "escape", "insert", "remove", "same", "gray",
                            "child", "none", "reply", "next_del", "next_line", "prev_del", "prev_line",
                            "new", "again", "lost", "double"};
static struct {
    HMENU menu, child;
    int on, op, in_select, changed, idle, failed, cmds, positions, chars, opened;
    UINT keys[6], id, pos, sel, flags, init;
} s;

static BOOL rename_at(UINT pos, WCHAR *text)
{
    MENUITEMINFOW info = {.cbSize = sizeof info, .fMask = MIIM_STRING, .dwTypeData = text};
    return SetMenuItemInfoW(s.menu, pos, TRUE, &info);
}

static BOOL change(void)
{
    MENUITEMINFOW line = {.cbSize = sizeof line, .fMask = MIIM_FTYPE, .fType = MFT_SEPARATOR};
    s.changed = 1;
    switch (s.op) {
    case KEEP: return TRUE;
    case NEXT_DEL: return RemoveMenu(s.menu, 1, MF_BYPOSITION);
    case PREV_DEL: return RemoveMenu(s.menu, 2, MF_BYPOSITION);
    case NEXT_LINE: return SetMenuItemInfoW(s.menu, 1, TRUE, &line);
    case PREV_LINE: return SetMenuItemInfoW(s.menu, 2, TRUE, &line);
    case LOST: return RemoveMenu(s.menu, 0, MF_BYPOSITION);
    case DUP_KEY: return rename_at(2, L"&Also");
    case REMOVE:
        return RemoveMenu(s.menu, 1, MF_BYPOSITION) && rename_at(1, L"&After");
    case AGAIN:
        return RemoveMenu(s.menu, 1, MF_BYPOSITION) && InsertMenuW(s.menu, 1, MF_BYPOSITION, 42, L"&Again");
    }
    if (!rename_at(1, s.op == ESCAPE ? L"&&A" : L"Old")) return FALSE;
    if (s.op == NONE || s.op == REPLY) return TRUE;
    if (s.op == NEW) return InsertMenuW(s.menu, 1, MF_BYPOSITION, 44, L"&Added");
    if (!rename_at(2, s.op == DIGIT ? L"&7" : L"T&arget")) return FALSE;
    if (s.op == INSERT) return InsertMenuW(s.menu, 0, MF_BYPOSITION, 44, L"Extra");
    if (s.op == SAME) return CheckMenuItem(s.menu, 2, MF_BYPOSITION | MF_CHECKED) != (DWORD)-1;
    if (s.op == GRAY) return EnableMenuItem(s.menu, 2, MF_BYPOSITION | MF_GRAYED) != -1;
    return TRUE;
}

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (!s.on) return DefWindowProcW(w, m, wp, lp);
    if (m == WM_MENUSELECT && (HMENU)lp == s.menu) {
        s.sel = LOWORD(wp);
        s.flags = HIWORD(wp);
        if (s.sel == 41 && s.in_select && !s.changed && !change()) s.failed = 1;
    }
    if (m == WM_MENUCHAR && (HMENU)lp == s.menu) {
        ++s.chars;
        return MAKELRESULT(2, s.op == REPLY ? MNC_EXECUTE : MNC_CLOSE);
    }
    if (m == WM_INITMENUPOPUP && (HMENU)wp == s.child) { ++s.opened; s.init = LOWORD(lp); }
    if (m == WM_COMMAND) { ++s.cmds; s.id = LOWORD(wp); return 0; }
    if (m == WM_MENUCOMMAND) {
        ++s.positions;
        s.pos = (UINT)wp;
        s.id = GetMenuItemID((HMENU)lp, s.pos);
        if ((HMENU)lp != (s.child ? s.child : s.menu)) s.failed = 1;
        return 0;
    }
    if (m == WM_ENTERIDLE && wp == MSGF_MENU) {
        if (s.sel == 41 && !s.in_select && !s.changed && !change()) s.failed = 1;
        UINT key = s.idle < 6 ? s.keys[s.idle++] : 0;
        if (!key) EndMenu();
        else if (!PostMessageW(w, WM_KEYDOWN, key, 1)) s.failed = 1;
        return 0;
    }
    if (m == WM_TIMER && wp == 1) { s.failed = 1; EndMenu(); return 0; }
    return DefWindowProcW(w, m, wp, lp);
}

static int ask(HWND w, int path, int op, int in_select, int check)
{
    memset(&s, 0, sizeof s);
    s.op = op;
    s.in_select = in_select;
    HMENU root = path == BAR ? CreateMenu() : CreatePopupMenu();
    if (!root) return 1;
    int n = 0;
    s.menu = root;
    if (path == NEST) {
        s.menu = CreatePopupMenu();
        if (!s.menu || !AppendMenuW(root, MF_POPUP, (UINT_PTR)s.menu, L"&Group")) return 1;
        s.keys[n++] = 'G';
    } else if (path != BAR) s.keys[n++] = VK_DOWN;
    if (!AppendMenuW(s.menu, MF_STRING, 41, L"Start") ||
        !AppendMenuW(s.menu, MF_STRING, 42, op == DIGIT ? L"&7" : L"&A")) return 1;
    if (op == CHILD) {
        s.child = CreatePopupMenu();
        if (!s.child || !AppendMenuW(s.child, MF_STRING, 43, L"Inside") ||
            !AppendMenuW(s.menu, MF_POPUP, (UINT_PTR)s.child, L"Sub")) return 1;
    } else if (!AppendMenuW(s.menu, MF_STRING, op == SAME ? 42 : 43, L"Last")) return 1;
    int by_pos = path == POS || (op == SAME && path != RET);
    if (by_pos) {
        MENUINFO info = {.cbSize = sizeof info, .fMask = MIM_STYLE | MIM_APPLYTOSUBMENUS, .dwStyle = MNS_NOTIFYBYPOS};
        if (!SetMenuInfo(root, &info)) return 1;
    }
    int prev = op == PREV_DEL || op == PREV_LINE;
    int arrow = prev || op == NEXT_DEL || op == NEXT_LINE || op == LOST;
    if (arrow) s.keys[n++] = path == BAR ? (prev ? VK_LEFT : VK_RIGHT) : (prev ? VK_UP : VK_DOWN);
    else s.keys[n++] = op == DIGIT ? '7' : 'A';
    if (arrow || op == CHILD) s.keys[n++] = VK_RETURN;
    if (path == BAR && !SetMenu(w, root)) return 1;
    if (!SetTimer(w, 1, 1500, NULL)) return 1;
    s.on = 1;
    UINT ret = 0;
    if (path == BAR) SendMessageW(w, WM_SYSCOMMAND, SC_KEYMENU, 0);
    else ret = TrackPopupMenuEx(root, path == RET ? TPM_RETURNCMD : 0, 80, 90, w, NULL);
    KillTimer(w, 1);
    MSG msg;
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
    s.on = 0;
    if (path == BAR && !SetMenu(w, NULL)) return 1;
    if (!DestroyMenu(root)) return 1;
    int bad = s.failed || !s.changed;
    if (op < NEW) {
        UINT want = op == KEEP || op == SAME || prev ? 42 : 43;
        UINT pos = op == CHILD ? 0 : op == INSERT ? 3 : op == KEEP || op == REMOVE || op == NEXT_DEL || prev ? 1 : 2;
        bad |= s.chars != (op == NONE || op == REPLY);
        if (op == GRAY || op == NONE) bad |= s.cmds || s.positions || (path == RET && ret);
        else if (path == RET) bad |= s.cmds || s.positions || ret != want;
        else if (by_pos) bad |= s.cmds || s.positions != 1 || s.pos != pos || s.id != want;
        else bad |= s.cmds != 1 || s.positions || s.id != want;
        if (op == SAME) bad |= !(s.flags & MF_CHECKED);
        if (op == CHILD) bad |= s.opened != 1 || s.init != 2 || !(s.flags & MF_POPUP);
    }
    if (!check || bad)
        printf("Live/%s_%s_%s\tchanged=%d char=%d sel=%u,%x init=%d,%u ret=%u cmd=%d pos=%d,%u id=%u %s=%d\n",
               paths[path], in_select ? "select" : "idle", ops[op], s.changed, s.chars, s.sel, s.flags,
               s.opened, s.init, ret, s.cmds, s.positions, s.pos, s.id, op < NEW ? "failed" : "setup_failed", bad);
    return bad;
}

int main(int argc, char **argv)
{
    int check = argc > 1 && !strcmp(argv[1], "check");
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"Live"};
    if (!RegisterClassW(&c)) return 1;
    HWND w = CreateWindowExW(0, c.lpszClassName, L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                             30, 30, 400, 250, NULL, NULL, c.hInstance, NULL);
    if (!w) return 1;
    UpdateWindow(w);
    for (int path = BAR; path <= RET; ++path) {
        int bad = 0;
        for (int in_select = 0; in_select <= 1; ++in_select)
            for (int op = KEEP; op <= (check ? PREV_LINE : DUP_KEY); ++op)
                bad += ask(w, path, op, in_select, check);
        if (check) printf("Live/%s\tfailed=%d\n", paths[path], bad);
    }
    DestroyWindow(w);
    return 0;
}
