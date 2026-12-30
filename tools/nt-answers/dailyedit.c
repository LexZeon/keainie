// SPDX-License-Identifier: MIT
// 微软 Edit Controls、EM_GETSEL、EM_GETFIRSTVISIBLELINE、WM_MOUSEMOVE。
// 拖出下边缘后不动、再动一次、放开，各看选到哪。隐藏控件有没有抓住鼠标也要记，不移动真光标。链接 user32。
#include <windows.h>
#include <stdio.h>
#include <string.h>

static void look(HWND edit, const char *name)
{
    DWORD start = 0, end = 0;
    SendMessageW(edit, EM_GETSEL, (WPARAM)&start, (LPARAM)&end);
    printf("DailyEdit/%s\tcapture=%d first=%ld sel=%lu,%lu\n", name, GetCapture() == edit,
           (LONG)SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0), start, end);
}

static void pump(DWORD ms)
{
    MSG m;
    DWORD start = GetTickCount();
    while (GetTickCount() - start < ms) {
        if (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        else Sleep(5);
    }
}

// EM_POSFROMCHAR、EM_CHARFROMPOS：同一控件里量首字两边、行高和分界，再对照实际按下。
// 用 --measure 另问，不改变原题的六行。
static void measure(HWND edit)
{
    RECT r = {0};
    SendMessageW(edit, EM_GETRECT, 0, (LPARAM)&r);
    printf("DailyEdit/format\t%ld,%ld,%ld,%ld pos", r.left, r.top, r.right, r.bottom);
    for (int i = 0; i <= 7; ++i) {
        LRESULT p = SendMessageW(edit, EM_POSFROMCHAR, i, 0);
        printf(" %d,%d", (short)LOWORD(p), (short)HIWORD(p));
    }
    printf("\nDailyEdit/down\tx:char/sel");
    for (int x = 0; x <= 12; ++x) {
        LPARAM at = MAKELPARAM(x, 4);
        LRESULT c = SendMessageW(edit, EM_CHARFROMPOS, 0, at);
        SendMessageW(edit, WM_LBUTTONDOWN, MK_LBUTTON, at);
        LRESULT sel = SendMessageW(edit, EM_GETSEL, 0, 0);
        SendMessageW(edit, WM_LBUTTONUP, 0, at);
        printf(" %d:%u/%u", x, LOWORD(c), LOWORD(sel));
    }
    printf("\nDailyEdit/drag\ty:sel");
    for (int y = 94; y <= 114; ++y) {
        LPARAM at = MAKELPARAM(24, y);
        SendMessageW(edit, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(4, 4));
        SendMessageW(edit, WM_MOUSEMOVE, MK_LBUTTON, at);
        LRESULT sel = SendMessageW(edit, EM_GETSEL, 0, 0);
        SendMessageW(edit, WM_LBUTTONUP, 0, at);
        printf(" %d:%u", y, HIWORD(sel));
    }
    puts("");
}

int main(int argc, char **argv)
{
    HINSTANCE instance = GetModuleHandleW(NULL);
    HWND parent = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 260, 120, NULL, NULL, instance, NULL);
    if (!parent) return 1;
    HWND edit = CreateWindowW(L"EDIT", L"", WS_CHILD | ES_MULTILINE | ES_AUTOVSCROLL | WS_VSCROLL,
                              0, 0, 240, 96, parent, NULL, instance, NULL);
    if (!edit) { DestroyWindow(parent); return 1; }
    WCHAR lines[800] = {0};
    for (int i = 0; i < 80; ++i) lstrcatW(lines, L"abcde\r\n");
    if (!SetWindowTextW(edit, lines)) { DestroyWindow(parent); return 1; }
    if (argc == 2 && !strcmp(argv[1], "--measure")) {
        measure(edit);
        DestroyWindow(parent);
        return 0;
    }
    SendMessageW(edit, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(4, 4));
    look(edit, "start");
    SendMessageW(edit, WM_MOUSEMOVE, MK_LBUTTON, MAKELPARAM(24, 112));
    look(edit, "move");
    pump(250);
    look(edit, "still250");
    pump(750);
    look(edit, "still1000");
    SendMessageW(edit, WM_MOUSEMOVE, MK_LBUTTON, MAKELPARAM(24, 112));
    look(edit, "again");
    SendMessageW(edit, WM_LBUTTONUP, 0, MAKELPARAM(24, 112));
    pump(250);
    look(edit, "up");
    DestroyWindow(parent);
    return 0;
}
