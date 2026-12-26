// SPDX-License-Identifier: MIT
/* 断词函数拿到的是 ANSI 字还是宽字：看编辑框是哪一版建的。
   库：-lgdi32 */
#include <windows.h>
#include <stdio.h>
static int CALLBACK any(char *s, int at, int n, int code) { int i; if (code == WB_ISDELIMITER) { printf(" <%d/%d", at, n); for (i = 0; i < 4 && i < n; i++) printf(" %02x", (unsigned char)s[i]); printf(">"); } return 0; }
int main(void)
{
    HWND p = CreateWindowW(L"#32770", L"r", WS_OVERLAPPEDWINDOW, 0, 0, 900, 700, 0, 0, 0, 0), e; int made, set, text, sub; HFONT f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial");
    for (made = 0; made < 2; made++) for (set = 0; set < 2; set++) for (text = 0; text < 2; text++) for (sub = 0; sub < 2; sub++) {
        e = made ? CreateWindowExW(0, L"EDIT", L"", WS_CHILD | ES_MULTILINE, 0, 0, 40, 200, p, 0, 0, 0) : CreateWindowExA(0, "EDIT", "", WS_CHILD | ES_MULTILINE, 0, 0, 40, 200, p, 0, 0, 0);
        if (sub) { if (made) SetWindowLongPtrA(e, GWLP_WNDPROC, GetWindowLongPtrA(e, GWLP_WNDPROC)); else SetWindowLongPtrW(e, GWLP_WNDPROC, GetWindowLongPtrW(e, GWLP_WNDPROC)); }
        SendMessageW(e, WM_SETFONT, (WPARAM)f, 0);
        (set ? SendMessageW : SendMessageA)(e, EM_SETWORDBREAKPROC, 0, (LPARAM)any); printf("made %d set %d text %d sub %d unicode %d", made, set, text, sub, IsWindowUnicode(e)); if (text) SetWindowTextW(e, L"abcx\xe9 def ghi"); else SetWindowTextA(e, "abcd ef ghi"); printf("\n"); DestroyWindow(e); }
    return 0;
}
