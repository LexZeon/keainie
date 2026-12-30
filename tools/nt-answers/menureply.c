/* SPDX-License-Identifier: MIT
 * 微软《WM_MENUCHAR》《WM_MENUSELECT》《InsertMenuW》《RemoveMenu》《WM_MENUCOMMAND》《DRAWITEMSTRUCT》。
 * 菜单开着时，窗口先改菜单再答当前位置。原第二项前后都是别的命令。只给本线程投键，收到命令只计数。
 * check 核对仍在的目标。默认另问新插项、原位重建和越界答复。库：-luser32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { BAR, POP, NEST, POS, RET };
enum { KEEP, INSERT, REMOVE, LONGER, CHECKED, GRAY, CHILD, SAME, DRAW, NEW, REPLACE, PAST };
static const char *paths[] = {"bar", "pop", "nest", "pos", "ret"};
static const char *ops[] = {"keep", "insert", "remove", "longer", "checked", "gray", "child", "same", "draw",
                            "new", "replace", "past"};
static struct {
    HMENU menu, child;
    UINT at, id, pos, sel, flags, init, draw, keys[6];
    int on, op, select, idle, replies, cmds, positions, failed;
} s;

static BOOL change(void)
{
    switch (s.op) {
    case KEEP: return TRUE;
    case REMOVE:
        s.at = 0;
        return RemoveMenu(s.menu, 0, MF_BYPOSITION);
    case DRAW:
        if (CheckMenuItem(s.menu, 1, MF_BYPOSITION | MF_CHECKED) == (DWORD)-1) return FALSE;
        break;
    case CHECKED: return CheckMenuItem(s.menu, 1, MF_BYPOSITION | MF_CHECKED) != (DWORD)-1;
    case GRAY: return EnableMenuItem(s.menu, 1, MF_BYPOSITION | MF_GRAYED) != -1;
    case LONGER:
        if (!InsertMenuW(s.menu, 0, MF_BYPOSITION, 45, L"Extra")) return FALSE;
        ++s.at;
        break;
    case REPLACE:
        return RemoveMenu(s.menu, 1, MF_BYPOSITION) && InsertMenuW(s.menu, 1, MF_BYPOSITION, 44, L"New");
    case NEW: return InsertMenuW(s.menu, 1, MF_BYPOSITION, 44, L"New");
    case PAST:
        s.at = 2;
        return RemoveMenu(s.menu, 0, MF_BYPOSITION);
    }
    ++s.at;
    return InsertMenuW(s.menu, 0, MF_BYPOSITION, s.op == SAME ? 42 : 44, L"First");
}

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_MEASUREITEM && ((MEASUREITEMSTRUCT *)lp)->CtlType == ODT_MENU) {
        MEASUREITEMSTRUCT *i = (void *)lp;
        i->itemWidth = 50;
        i->itemHeight = 20;
        return TRUE;
    }
    if (m == WM_DRAWITEM && ((DRAWITEMSTRUCT *)lp)->CtlType == ODT_MENU) {
        DRAWITEMSTRUCT *i = (void *)lp;
        if (s.on && s.replies && i->itemID == 42 && (i->itemState & ODS_SELECTED)) s.draw = i->itemState;
        return TRUE;
    }
    if (!s.on) return DefWindowProcW(w, m, wp, lp);
    if (m == WM_MENUCHAR && (HMENU)lp == s.menu) {
        if (++s.replies != 1 || !change()) s.failed = 1;
        return MAKELRESULT(s.at, s.select ? MNC_SELECT : MNC_EXECUTE);
    }
    if (m == WM_MENUSELECT && (HMENU)lp == s.menu && s.replies) {
        s.sel = LOWORD(wp);
        s.flags = HIWORD(wp);
    }
    if (m == WM_INITMENUPOPUP && (HMENU)wp == s.child) s.init = LOWORD(lp);
    if (m == WM_COMMAND) { ++s.cmds; s.id = LOWORD(wp); return 0; }
    if (m == WM_MENUCOMMAND) {
        ++s.positions;
        s.pos = (UINT)wp;
        s.id = GetMenuItemID((HMENU)lp, s.pos);
        if ((HMENU)lp != (s.child ? s.child : s.menu)) s.failed = 1;
        return 0;
    }
    if (m == WM_ENTERIDLE && wp == MSGF_MENU) {
        UINT key = s.idle < 6 ? s.keys[s.idle++] : 0;
        if (!key) EndMenu();
        else if (!PostMessageW(w, WM_KEYDOWN, key, 1)) s.failed = 1;
        return 0;
    }
    if (m == WM_TIMER && wp == 1) { s.failed = 1; EndMenu(); return 0; }
    return DefWindowProcW(w, m, wp, lp);
}

static int ask(HWND w, int path, int op, int select, int check)
{
    memset(&s, 0, sizeof s);
    s.at = 1;
    s.op = op;
    s.select = select;
    HMENU root = path == BAR ? CreateMenu() : CreatePopupMenu();
    if (!root) return 1;
    int n = 0;
    s.menu = root;
    if (path == NEST) {
        s.menu = CreatePopupMenu();
        if (!s.menu || !AppendMenuW(root, MF_POPUP, (UINT_PTR)s.menu, L"&Group")) return 1;
        s.keys[n++] = 'G';
    }
    if (!AppendMenuW(s.menu, MF_STRING, 41, L"Left")) return 1;
    if (op == CHILD) {
        s.child = CreatePopupMenu();
        if (!s.child || !AppendMenuW(s.child, MF_STRING, 42, L"Inside") ||
            !AppendMenuW(s.menu, MF_POPUP, (UINT_PTR)s.child, L"Sub")) return 1;
    } else if (op == DRAW) {
        if (!AppendMenuW(s.menu, MF_OWNERDRAW, 42, (LPCWSTR)(UINT_PTR)42)) return 1;
    } else if (!AppendMenuW(s.menu, MF_STRING, 42, L"Target")) return 1;
    if (!AppendMenuW(s.menu, MF_STRING, op == SAME ? 42 : 43, L"Right")) return 1;
    if (path == POS || (op == SAME && path != RET)) {
        MENUINFO info = {.cbSize = sizeof info, .fMask = MIM_STYLE | MIM_APPLYTOSUBMENUS, .dwStyle = MNS_NOTIFYBYPOS};
        if (!SetMenuInfo(root, &info)) return 1;
    }
    if (path == BAR) {
        if (!SetMenu(w, root)) return 1;
    } else s.keys[n++] = 'X';
    if (select && op != GRAY) s.keys[n++] = VK_RETURN;
    if (op == CHILD) s.keys[n++] = VK_RETURN;
    if (!SetTimer(w, 1, 1500, NULL)) return 1;
    s.on = 1;
    UINT ret = 0;
    if (path == BAR) SendMessageW(w, WM_SYSCOMMAND, SC_KEYMENU, 'x');
    else ret = TrackPopupMenuEx(root, path == RET ? TPM_RETURNCMD : 0, 80, 90, w, NULL);
    KillTimer(w, 1);
    MSG msg;
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
    s.on = 0;
    if (path == BAR && !SetMenu(w, NULL)) return 1;
    if (!DestroyMenu(root)) return 1;
    int bad = s.failed || s.replies != 1;
    if (op < NEW) {
        if (op == GRAY) bad |= s.cmds || s.positions || (path == RET && ret);
        else if (path == RET) bad |= ret != 42 || s.positions || s.cmds;
        else if (path == POS || op == SAME)
            bad |= s.positions != 1 || s.cmds || s.pos != (s.child ? 0 : s.at) || s.id != 42;
        else bad |= s.cmds != 1 || s.positions || s.id != 42;
        if (op == CHILD) bad |= s.sel != s.at || !(s.flags & MF_POPUP) || s.init != s.at;
        if (op == DRAW) bad |= !(s.draw & ODS_CHECKED) || !(s.flags & MF_CHECKED);
        if (op == CHECKED) bad |= !(s.flags & MF_CHECKED);
        if (op == GRAY) bad |= !(s.flags & MF_GRAYED);
    }
    if (!check || bad)
        printf("MenuReply/%s_%s_%s\tat=%u sel=%u,%x init=%u draw=%x ret=%u cmd=%d pos=%d,%u id=%u failed=%d\n",
               paths[path], select ? "select" : "run", ops[op], s.at, s.sel, s.flags, s.init, s.draw, ret,
               s.cmds, s.positions, s.pos, s.id, bad);
    return bad;
}

int main(int argc, char **argv)
{
    int check = argc > 1 && !strcmp(argv[1], "check");
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"MenuReply"};
    if (!RegisterClassW(&c)) return 1;
    HWND w = CreateWindowExW(0, c.lpszClassName, L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                             30, 30, 400, 250, NULL, NULL, c.hInstance, NULL);
    if (!w) return 1;
    UpdateWindow(w);
    for (int path = BAR; path <= RET; ++path) {
        int bad = 0;
        for (int select = 0; select <= 1; ++select)
            for (int op = KEEP; op <= (check ? DRAW : PAST); ++op)
                bad += ask(w, path, op, select, check);
        if (check) printf("MenuReply/%s\tfailed=%d\n", paths[path], bad);
    }
    DestroyWindow(w);
    return 0;
}
