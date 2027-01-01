/* 单行编辑框：窄的时候放进字、滚到后面，再变宽，头一个字还在不在看得见的地方 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
static HWND top; static HFONT font;
static int nomargin;
static int at(HWND e, int i) { LRESULT r = SendMessageW(e, EM_POSFROMCHAR, i, 0); return r == -1 ? -999 : (short)LOWORD(r); }
static const char *side(int x) { return x == -999 ? "none" : x < 0 ? "left" : x < 6 ? "start" : "in"; }
static void say(HWND e, const char *n) { DWORD a, b; SendMessageW(e, EM_GETSEL, (WPARAM)&a, (LPARAM)&b); printf("  %s: first %d char0 %s char5 %s sel %lu %lu\n", n, (int)SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0), side(at(e, 0)), side(at(e, 5)), a, b); }
static HWND edit(DWORD st, int w) { HWND e; st |= 0; e = CreateWindowExW(0, L"Edit", L"", WS_CHILD | WS_VISIBLE | st, 0, 0, w, 20, top, 0, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)font, 0); if (nomargin) SendMessageW(e, EM_SETMARGINS, 3, 0); return e; }
int main(int c, char **v) {
    static const DWORD styles[] = {ES_AUTOHSCROLL, 0, ES_AUTOHSCROLL | ES_RIGHT, ES_AUTOHSCROLL | ES_CENTER}; static const char *const names[] = {"auto", "plain", "right", "centre"}; int s, w, k;
    top = CreateWindowExW(0, L"Static", L"t", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 800, 200, 0, 0, 0, 0); font = CreateFontW(-16, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, L"Courier New");
    nomargin = c > 1 && !strcmp(v[1], "margin0");
    for (s = 0; s < 4; s++) for (w = 0; w <= 60; w += w < 2 ? 1 : w == 2 ? 28 : 30) for (k = 0; k < 8; k++) {
        HWND e = edit(styles[s], w); if (k & 4) SetFocus(e); SetWindowTextW(e, L"C:\\Program Files\\Common"); printf("%s %d way %d\n", names[s], w, k); say(e, "set");
        if ((k & 3) == 1) { SendMessageW(e, EM_SETSEL, 0, -1); say(e, "all"); }
        if ((k & 3) == 2) { SendMessageW(e, EM_SETSEL, 23, 23); SendMessageW(e, EM_SCROLLCARET, 0, 0); say(e, "end"); }
        if ((k & 3) == 3) { SendMessageW(e, EM_SETSEL, 0, -1); SendMessageW(e, EM_SCROLLCARET, 0, 0); say(e, "all caret"); }
        SetWindowPos(e, 0, 0, 0, 120, 20, SWP_NOZORDER | SWP_NOMOVE); say(e, "120"); SetWindowPos(e, 0, 0, 0, 500, 20, SWP_NOZORDER | SWP_NOMOVE); say(e, "500"); SetWindowPos(e, 0, 0, 0, 40, 20, SWP_NOZORDER | SWP_NOMOVE); say(e, "40"); SetWindowPos(e, 0, 0, 0, 500, 20, SWP_NOZORDER | SWP_NOMOVE); SetWindowTextW(e, L"D:\\x"); say(e, "text"); DestroyWindow(e);
    }
    return 0;
}
