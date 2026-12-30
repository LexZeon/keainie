/* SPDX-License-Identifier: MIT
 * 微软《WM_MENUSELECT》《EnableMenuItem》《SetMenuItemInfoW》《RemoveMenu》
 * 《TrackPopupMenuEx》《WM_COMMAND》。接 Window/popup_click_grayed、popup_mnemonic、
 * barchar_alt_command。选中时改菜单，下一次回车或这次助记键还能选中命令吗？
 * 只给本窗口投消息，只记命令号。库：-luser32 */
#include <windows.h>
#include <stdio.h>

enum edit { KEEP, GRAY, DISABLE, STATE, ENABLE, TWICE, REMOVE, REPLACE, OTHER, CHECK, LINE };
enum route { RET, POST, BAR, SUB, PARENT };
static HMENU target, child;
static int op, route, letter, changed, failed, opened, idle, commands, running;
static UINT command;

static BOOL edit_item(void)
{
    MENUITEMINFOW info = {.cbSize = sizeof info, .fMask = MIIM_STATE, .fState = MFS_DISABLED};
    switch (op) {
    case GRAY: return EnableMenuItem(target, 0, MF_BYPOSITION | MF_GRAYED) != -1;
    case DISABLE: return EnableMenuItem(target, 0, MF_BYPOSITION | MF_DISABLED) != -1;
    case STATE: return SetMenuItemInfoW(target, 0, TRUE, &info);
    case ENABLE: case TWICE:
        if (op == TWICE && EnableMenuItem(target, 0, MF_BYPOSITION | MF_GRAYED) == -1) return FALSE;
        return EnableMenuItem(target, 0, MF_BYPOSITION | MF_ENABLED) != -1;
    case REMOVE: return RemoveMenu(target, 0, MF_BYPOSITION);
    case REPLACE: return DeleteMenu(target, 0, MF_BYPOSITION)
        && InsertMenuW(target, 0, MF_BYPOSITION | MF_STRING, 42, L"&A");
    case OTHER: return EnableMenuItem(target, 1, MF_BYPOSITION | MF_DISABLED) != -1;
    case CHECK: return CheckMenuItem(target, 0, MF_BYPOSITION | MF_CHECKED) != (DWORD)-1;
    case LINE:
        info.fMask = MIIM_FTYPE;
        info.fType = MFT_SEPARATOR;
        return SetMenuItemInfoW(target, 0, TRUE, &info);
    default: return TRUE;
    }
}

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (!running) return DefWindowProcW(w, msg, wp, lp);
    if (msg == WM_INITMENUPOPUP && child && (HMENU)wp == child) ++opened;
    if (msg == WM_MENUSELECT && !changed && (HMENU)lp == target &&
        LOWORD(wp) == (route == PARENT ? 0 : 41)) {
        changed = 1;
        if (!edit_item()) failed = 1;
    }
    if (msg == WM_COMMAND) {
        ++commands;
        command = LOWORD(wp);
        return 0;
    }
    if (msg == WM_ENTERIDLE && wp == MSGF_MENU) {
        UINT key = 0;
        if (route == BAR) {
            if (!idle && !letter) key = VK_RETURN;
        } else if (route == SUB) {
            if (!idle) key = VK_DOWN;
            if (idle == 1) key = VK_RIGHT;
            if (idle == 2) key = letter ? 'A' : VK_RETURN;
        } else {
            if (!idle) key = letter ? 'A' : VK_DOWN;
            if (idle == 1 && !letter) key = VK_RETURN;
        }
        ++idle;
        if (!key) EndMenu();
        else if (!PostMessageW(w, WM_KEYDOWN, key, 1)) failed = 1;
        return 0;
    }
    if (msg == WM_TIMER && wp == 1) {
        failed = 1;
        EndMenu();
        return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static int ask(HWND w)
{
    static const char *paths[] = {"ret", "post", "bar", "sub", "parent"};
    static const char *ops[] = {"keep", "gray", "disable", "state", "enable", "twice",
                                "remove", "replace", "other", "check", "line"};
    HMENU root = route == BAR ? CreateMenu() : CreatePopupMenu();
    child = NULL;
    if (!root) return 1;
    if (route == SUB || route == PARENT) {
        child = CreatePopupMenu();
        if (!child || !AppendMenuW(root, MF_POPUP, (UINT_PTR)child, L"&A")) return 1;
    }
    HMENU leaf = child ? child : root;
    if (!AppendMenuW(leaf, MF_STRING | (op == ENABLE ? MF_GRAYED : 0), 41, L"&A")) return 1;
    target = route == SUB ? child : root;
    /* 同号的第二项不能影响第一项的状态。 */
    if (!AppendMenuW(target, MF_STRING, 41, L"&B")) return 1;
    if (route == BAR && !SetMenu(w, root)) return 1;
    if (!SetTimer(w, 1, 1500, NULL)) return 1;
    running = 1;
    changed = opened = failed = commands = idle = 0;
    command = 0;
    UINT ret = 0;
    if (route == BAR) SendMessageW(w, WM_SYSCOMMAND, SC_KEYMENU, letter ? 'a' : 0);
    else ret = TrackPopupMenuEx(root, route == POST ? 0 : TPM_RETURNCMD, 80, 90, w, NULL);
    KillTimer(w, 1);
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    running = 0;
    if (route == BAR && !SetMenu(w, NULL)) failed = 1;
    if (!DestroyMenu(root)) failed = 1;
    if (child && IsMenu(child) && !DestroyMenu(child)) failed = 1;
    printf("MenuPick/%s_%s_%s\tseen=%d open=%d ret=%u cmd=%u count=%d idle=%d failed=%d\n",
           paths[route], letter ? "key" : "enter", ops[op], changed, opened, ret, command, commands, idle, failed);
    fflush(stdout);
    return failed;
}

int main(void)
{
    WNDCLASSW c = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"MenuPick"};
    if (!RegisterClassW(&c)) return 1;
    HWND w = CreateWindowExW(0, c.lpszClassName, L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                             30, 30, 400, 250, NULL, NULL, c.hInstance, NULL);
    if (!w) return 1;
    UpdateWindow(w);
    int bad = 0;
    for (route = RET; route <= PARENT; ++route)
        for (letter = 0; letter <= 1; ++letter)
            for (op = KEEP; op <= LINE; ++op) {
                if (route == PARENT && op > STATE) continue;
                if (route == BAR && letter && op == ENABLE) continue;
                bad |= ask(w);
            }
    DestroyWindow(w);
    return bad;
}
