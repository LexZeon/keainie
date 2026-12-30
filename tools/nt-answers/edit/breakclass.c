// SPDX-License-Identifier: MIT
/* 套着编辑框的类（A 版、W 版登记，A 版、W 版建）里，断词函数、EM_GETHANDLE 给哪种字。
   库：-lgdi32 */
#include <windows.h>
#include <stdio.h>
static WNDPROC inner; static int callW;
static int CALLBACK any(char *s, int at, int n, int code) { int i; if (code == WB_ISDELIMITER) { printf(" <%d/%d", at, n); for (i = 0; i < 4 && i < n; i++) printf(" %02x", (unsigned char)s[i]); printf(">"); } return 0; }
static LRESULT CALLBACK pa(HWND h, UINT m, WPARAM w, LPARAM l) { return callW ? CallWindowProcW(inner, h, m, w, l) : CallWindowProcA(inner, h, m, w, l); }
static void look(HWND e)
{
    HLOCAL m; unsigned char *b; int i; if (!e) { printf(" none\n"); return; }
    SendMessageW(e, WM_SETFONT, (WPARAM)CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial"), 0);
    SendMessageW(e, EM_SETWORDBREAKPROC, 0, (LPARAM)any); printf(" unicode %d", IsWindowUnicode(e)); SetWindowTextW(e, L"abcx\xe9 def ghi"); m = (HLOCAL)SendMessageW(e, EM_GETHANDLE, 0, 0); printf(" handle %d:", m != 0); b = LocalLock(m); for (i = 0; b && i < 28; i++) printf(" %02x", b[i]); LocalUnlock(m);
    if ((m = LocalAlloc(LMEM_MOVEABLE, 40))) { b = LocalLock(m); memset(b, 0, 40); memcpy(b, "h\0i\0 \0x\0\0\0", 10); LocalUnlock(m); SendMessageW(e, EM_SETHANDLE, (WPARAM)m, 0); printf(" set %d", (int)SendMessageW(e, WM_GETTEXTLENGTH, 0, 0)); }
    printf("\n"); DestroyWindow(e);
}
int main(int argc, char **argv)
{
    /* 真机原卷里，登记与取来的过程不同版时，有的把窄串当宽串读，有的没建起来。
       matched 只核对两边同版的转交，仍交叉改变建窗函数和 CallWindowProc。 */
    int matched = argc == 2 && !strcmp(argv[1], "matched");
    HWND p = CreateWindowW(L"#32770", L"r", WS_OVERLAPPEDWINDOW, 0, 0, 900, 700, 0, 0, 0, 0); int reg, info, mk; WNDCLASSA a; WNDCLASSW w; char na[20]; WCHAR nw[20];
    printf("\nplain A"); look(CreateWindowExA(0, "EDIT", "", WS_CHILD | ES_MULTILINE, 0, 0, 40, 200, p, 0, 0, 0)); printf("plain W"); look(CreateWindowExW(0, L"EDIT", L"", WS_CHILD | ES_MULTILINE, 0, 0, 40, 200, p, 0, 0, 0));
    for (reg = 0; reg < 2; reg++) for (info = 0; info < 2; info++) for (callW = 0; callW < 2; callW++) for (mk = 0; mk < 2; mk++) {
        if (matched && reg != info) continue;
        GetClassInfoA(0, "EDIT", &a); GetClassInfoW(0, L"EDIT", &w); inner = info ? w.lpfnWndProc : a.lpfnWndProc; sprintf(na, "c%d%d%d%d", reg, info, callW, mk); MultiByteToWideChar(0, 0, na, -1, nw, 20);
        a.lpfnWndProc = w.lpfnWndProc = pa; a.lpszClassName = na; w.lpszClassName = nw; a.hInstance = w.hInstance = GetModuleHandleW(0); if (reg) RegisterClassW(&w); else RegisterClassA(&a);
        printf("reg%c info%c call%c make%c", "AW"[reg], "AW"[info], "AW"[callW], "AW"[mk]); look(mk ? CreateWindowExW(0, nw, L"", WS_CHILD | ES_MULTILINE, 0, 0, 40, 200, p, 0, 0, 0) : CreateWindowExA(0, na, "", WS_CHILD | ES_MULTILINE, 0, 0, 40, 200, p, 0, 0, 0)); fflush(stdout); }
    return 0;
}
