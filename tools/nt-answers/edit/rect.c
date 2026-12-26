// SPDX-License-Identifier: MIT
/* 多行编辑框写字的范围：平常的、EM_SETRECT 设过的、换了字体以后的、设了边距以后的。
   库：-lgdi32 */
#include <windows.h>
#include <stdio.h>
static HWND p;
static void show(const char *n, HWND e)
{
    RECT r, c;
    DWORD m = (DWORD)SendMessageW(e, EM_GETMARGINS, 0, 0);
    SendMessageW(e, EM_GETRECT, 0, (LPARAM)&r), GetClientRect(e, &c);
    printf("%s rect %ld,%ld,%ld,%ld of %ld margins %d,%d starts %d\n", n, r.left, r.top, r.right, r.bottom, c.right, LOWORD(m), HIWORD(m),
           (int)SendMessageW(e, EM_LINEINDEX, 1, 0));
    fflush(stdout);
}
int main(void)
{
    static const struct { const char *n; DWORD style, ex; } kinds[] = {
        { "plain", 0, 0 }, { "border", WS_BORDER, 0 }, { "client", 0, WS_EX_CLIENTEDGE }, { "scroll", WS_VSCROLL, 0 } };
    static const int heights[] = { -11, -13, -24, -48 };
    p = CreateWindowW(L"#32770", L"r", WS_OVERLAPPEDWINDOW, 0, 0, 900, 700, 0, 0, 0, 0);
    WCHAR t[600];
    for (int i = 0; i < 599; i++) t[i] = 'x';
    t[599] = 0;
    for (int k = 0; k < 4; k++) for (int h = 0; h < 4; h++) {
        char n[80];
        HFONT f = CreateFontW(heights[h], 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial");
        HWND e = CreateWindowExW(kinds[k].ex, L"EDIT", t, WS_CHILD | ES_MULTILINE | ES_AUTOVSCROLL | kinds[k].style, 0, 0, 400, 300, p, 0, 0, 0);
        RECT r = { 0, 0, 320, 200 }, q = { 20, 10, 340, 200 };
        sprintf(n, "%s_%d_new", kinds[k].n, -heights[h]), show(n, e);
        SendMessageW(e, WM_SETFONT, (WPARAM)f, 0), sprintf(n, "%s_%d_font", kinds[k].n, -heights[h]), show(n, e);
        SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r), sprintf(n, "%s_%d_set", kinds[k].n, -heights[h]), show(n, e);
        SendMessageW(e, EM_SETRECT, 0, (LPARAM)&q), sprintf(n, "%s_%d_set20", kinds[k].n, -heights[h]), show(n, e);
        SendMessageW(e, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, MAKELPARAM(7, 9)), sprintf(n, "%s_%d_margins", kinds[k].n, -heights[h]), show(n, e);
        SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r), sprintf(n, "%s_%d_margins_set", kinds[k].n, -heights[h]), show(n, e);
        SendMessageW(e, EM_SETRECT, 0, 0), sprintf(n, "%s_%d_margins_none", kinds[k].n, -heights[h]), show(n, e);
        MoveWindow(e, 0, 0, 350, 300, FALSE), sprintf(n, "%s_%d_size", kinds[k].n, -heights[h]), show(n, e);
        DestroyWindow(e), DeleteObject(f);
    }
    return 0;
}
