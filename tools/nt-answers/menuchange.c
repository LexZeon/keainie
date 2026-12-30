/* SPDX-License-Identifier: MIT
 * 微软《WM_MEASUREITEM》《WM_DRAWITEM》《MEASUREITEMSTRUCT》《DRAWITEMSTRUCT》
 * 《RemoveMenu》《InsertMenuItemW》。接 Window/poplook_own_insert、own_again。
 * 同一个菜单开两次。第一次量或画第一项时改菜单，问还量、画了谁，下次是否沿用。
 * 数据只用小整数，不解引用。每项的号相同，打印的是数据。库：-luser32 */
#include <windows.h>
#include <stdio.h>

enum operation { KEEP, DROP_NEXT, DROP_SELF, REPLACE, SAME, INSERT, CHANGE, PICTURE, REDRAW };
static HMENU menu;
static enum operation op;
static int drawing, picture, changed, failed, stale, running, second;

static BOOL add(UINT pos, UINT data)
{
    MENUITEMINFOW i = {.cbSize = sizeof i, .fMask = MIIM_FTYPE | MIIM_ID | MIIM_DATA,
                       .fType = MFT_OWNERDRAW, .wID = 7, .dwItemData = data};
    if (picture) {
        i.fMask |= MIIM_BITMAP | MIIM_STRING;
        i.fType = MFT_STRING;
        i.hbmpItem = HBMMENU_CALLBACK;
        i.dwTypeData = (LPWSTR)L"X";
    }
    return InsertMenuItemW(menu, pos, TRUE, &i);
}

static BOOL change(HWND w)
{
    MENUITEMINFOW i = {.cbSize = sizeof i, .fMask = MIIM_DATA, .dwItemData = 4};
    switch (op) {
    case DROP_NEXT: return RemoveMenu(menu, 1, MF_BYPOSITION);
    case DROP_SELF: return RemoveMenu(menu, 0, MF_BYPOSITION);
    case REPLACE: case SAME: return DeleteMenu(menu, 0, MF_BYPOSITION) && add(0, op == SAME ? 1 : 4);
    case INSERT: return add(0, 4);
    case CHANGE: return SetMenuItemInfoW(menu, 1, TRUE, &i);
    case PICTURE:
        i.fMask = MIIM_BITMAP;
        i.hbmpItem = HBMMENU_CALLBACK;
        return SetMenuItemInfoW(menu, 0, TRUE, &i);
    case REDRAW: return DrawMenuBar(w);
    default: return TRUE;
    }
}

static void note(HWND w, int draw, UINT data)
{
    MENUITEMINFOW info = {.cbSize = sizeof info, .fMask = MIIM_DATA};
    int found = 0;
    for (int k = 0; k < GetMenuItemCount(menu); ++k)
        if (GetMenuItemInfoW(menu, k, TRUE, &info) && info.dwItemData == data) found = 1;
    if (!found) ++stale;
    printf(" %c%u%s", draw ? 'd' : 'm', data, found ? "" : "!");
    if (!second && !changed && data == 1 && drawing == draw && op != KEEP) {
        changed = 1;
        printf(" *");
        if (!change(w)) failed = 1;
    }
}

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (running && msg == WM_MEASUREITEM) {
        MEASUREITEMSTRUCT *i = (MEASUREITEMSTRUCT *)lp;
        UINT data = (UINT)i->itemData;
        int original = !changed;
        note(w, 0, data);
        i->itemWidth = 20 + data * 10;
        i->itemHeight = 10 + data + (data == 1 && !original ? 5 : 0);
        return TRUE;
    }
    if (running && msg == WM_DRAWITEM) {
        DRAWITEMSTRUCT *i = (DRAWITEMSTRUCT *)lp;
        note(w, 1, (UINT)i->itemData);
        printf("(%ldx%ld)", i->rcItem.right - i->rcItem.left, i->rcItem.bottom - i->rcItem.top);
        return TRUE;
    }
    if (running && msg == WM_ENTERIDLE && wp == MSGF_MENU) {
        EndMenu();
        return 0;
    }
    if (msg == WM_TIMER && wp == 1) {
        failed = 1;
        EndMenu();
        return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static int ask(HWND w, int bar, int mode)
{
    static const char *names[] = {"keep", "next", "self", "replace", "same", "insert", "data", "picture", "redraw"};
    op = mode;
    menu = bar ? CreateMenu() : CreatePopupMenu();
    if (!menu || !add(0, 1) || !add(1, 2) || !add(2, 3)) return 1;
    printf("MenuChange/%s_%s_%s_%s\t", bar ? "bar" : "popup", picture ? "pic" : "own",
           drawing ? "draw" : "measure", names[mode]);
    changed = failed = stale = 0;
    running = 1;
    for (second = 0; second < 2; ++second) {
        if (second) printf(" |");
        if (bar) {
            if (!(second ? DrawMenuBar(w) : SetMenu(w, menu))) failed = 1;
        } else {
            if (!SetTimer(w, 1, 1000, NULL)) return 1;
            TrackPopupMenuEx(menu, TPM_RETURNCMD, 80, 90, w, NULL);
            KillTimer(w, 1);
        }
    }
    running = 0;
    if (bar && !SetMenu(w, NULL)) failed = 1;
    if (!DestroyMenu(menu)) failed = 1;
    printf(" changed=%d stale=%d failed=%d\n", changed, stale, failed);
    fflush(stdout);
    return failed || (mode != KEEP && !changed);
}

int main(void)
{
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"MenuChange"};
    if (!RegisterClassW(&c)) return 1;
    HWND w = CreateWindowExW(0, c.lpszClassName, L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                             30, 30, 600, 300, NULL, NULL, c.hInstance, NULL);
    if (!w) return 1;
    UpdateWindow(w);
    int bad = 0;
    for (int bar = 0; bar <= 1; ++bar)
        for (picture = 0; picture <= 1; ++picture)
            for (drawing = 0; drawing <= 1; ++drawing)
                for (int k = KEEP; k <= REDRAW; ++k) {
                    if (k == REDRAW && !bar) continue;
                    if (k == PICTURE && !picture) continue;
                    bad |= ask(w, bar, k);
                }
    DestroyWindow(w);
    return bad;
}
