// SPDX-License-Identifier: MIT
/* EM_SCROLLCARET、光标的位置：窗口看不看得见、有没有焦点、单行多行、横着滚不滚
   库：-lgdi32 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>
/* 换成第 6 版公共控件（写在清单里的那种） */
static BOOL six(void)
{
    static const char text[] = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency></assembly>";
    char path[MAX_PATH]; FILE *f; ACTCTXA c = { sizeof c }; HANDLE k; ULONG_PTR cookie; HMODULE m; BOOL (WINAPI *init)(void);
    GetTempPathA(MAX_PATH - 20, path); strcat(path, "editsix.manifest");
    if (!(f = fopen(path, "wb"))) return FALSE;
    fputs(text, f); fclose(f); c.lpSource = path; k = CreateActCtxA(&c); DeleteFileA(path);
    if (k == INVALID_HANDLE_VALUE || !ActivateActCtx(k, &cookie)) return FALSE;
    m = LoadLibraryW(L"comctl32.dll"); init = (void *)GetProcAddress(m, "InitCommonControls"); if (!init) return FALSE;
    init(); return TRUE;
}
static HWND p; static HFONT f;
static void body(const char *v)
{
    static const struct { const char *n; DWORD s; } al[] = { { "single", 0 }, { "single_auto", ES_AUTOHSCROLL }, { "multi", ES_MULTILINE | ES_AUTOVSCROLL }, { "multi_auto", ES_MULTILINE | ES_AUTOVSCROLL | ES_AUTOHSCROLL }, { "multi_auto_center", ES_MULTILINE | ES_AUTOHSCROLL | ES_CENTER }, { "multi_hscroll", ES_MULTILINE | WS_HSCROLL }, { "single_auto_right", ES_AUTOHSCROLL | ES_RIGHT } };
    int i, vis, foc, k; HWND e;
    for (i = 0; i < 7; i++) for (vis = 0; vis < 2; vis++) for (foc = 0; foc < 2; foc++) {
        e = CreateWindowW(L"EDIT", L"", WS_CHILD | al[i].s | (vis ? WS_VISIBLE : 0), 10, 10, 46, 40, p, 0, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); SendMessageW(e, EM_SETMARGINS, 3, 0); SetWindowTextW(e, L"abcdefghij klmn opqr stuv"); SetFocus(foc ? e : p); printf("%s %s vis%d foc%d(%d)", v, al[i].n, vis, foc, GetFocus() == e);
        for (k = 0; k <= 25; k += (k < 8 ? 1 : 4)) { DWORD x; POINT c = { -9, -9 }; SendMessageW(e, EM_SETSEL, k, k); SendMessageW(e, EM_SCROLLCARET, 0, 0); x = SendMessageW(e, EM_POSFROMCHAR, 0, 0); if (foc) GetCaretPos(&c); printf(" %d:%d,%d,%d(%ld,%ld)", k, (short)LOWORD(x), (short)HIWORD(x), (int)SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0), c.x, c.y); }
        for (k = 24; k >= 0; k -= 6) { DWORD x; SendMessageW(e, EM_SETSEL, k, k); SendMessageW(e, EM_SCROLLCARET, 0, 0); x = SendMessageW(e, EM_POSFROMCHAR, 0, 0); printf(" back%d:%d,%d", k, (short)LOWORD(x), (int)SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0)); }
        for (k = 0; k < 9; k++) { DWORD x; SendMessageW(e, EM_REPLACESEL, 0, (LPARAM)L"x"); x = SendMessageW(e, EM_POSFROMCHAR, 0, 0); printf(" type%d", (short)LOWORD(x)); }
        printf("\n"); fflush(stdout); DestroyWindow(e); }
}
int main(void)
{
    p = CreateWindowW(L"#32770", L"r", WS_POPUP | WS_VISIBLE, 0, 0, 500, 400, 0, 0, 0, 0); SetForegroundWindow(p);
    f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New");
    body("v5"); if (six()) body("v6"); return 0;
}
