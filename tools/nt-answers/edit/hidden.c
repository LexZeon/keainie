// SPDX-License-Identifier: MIT
/* 父窗口藏着、自己藏着时滚不滚；显示出来以后补不补滚；换字体、改大小以后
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
static void at(HWND e, const char *w) { DWORD x = SendMessageW(e, EM_POSFROMCHAR, 0, 0); printf(" %s:%d,%d,%d", w, (short)LOWORD(x), (short)HIWORD(x), (int)SendMessageW(e, EM_GETFIRSTVISIBLELINE, 0, 0)); }
static void body(const char *v)
{
    static const struct { const char *n; DWORD s; } al[] = { { "single_auto", ES_AUTOHSCROLL }, { "multi", ES_MULTILINE | ES_AUTOVSCROLL }, { "multi_auto", ES_MULTILINE | ES_AUTOVSCROLL | ES_AUTOHSCROLL } }; int i, h; HWND e;
    for (i = 0; i < 3; i++) for (h = 0; h < 4; h++) {
        ShowWindow(p, h & 1 ? SW_HIDE : SW_SHOW); e = CreateWindowW(L"EDIT", L"", WS_CHILD | (h & 2 ? 0 : WS_VISIBLE) | al[i].s, 10, 10, 60, 50, p, 0, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); SetWindowTextW(e, al[i].s & 4 ? L"abcdefghij klmn opqr stuv\r\n1\r\n2\r\n3\r\n4\r\n5 and a long line at the end" : L"abcdefghij klmn opqr stuv and a long line"); printf("%s %s parent_hidden%d hidden%d", v, al[i].n, h & 1, h >> 1);
        SendMessageW(e, EM_SETSEL, 14, 14); at(e, "sel"); SendMessageW(e, EM_SCROLLCARET, 0, 0); at(e, "scroll"); SendMessageW(e, EM_SETSEL, 40, 40); SendMessageW(e, EM_REPLACESEL, 0, (LPARAM)L"new words"); at(e, "replace"); SendMessageW(e, EM_SETSEL, 200, 200); SendMessageW(e, EM_REPLACESEL, 0, (LPARAM)L"\r\nnew line"); at(e, "append"); SendMessageW(e, WM_CHAR, 'x', 1); at(e, "type"); SendMessageW(e, EM_LINESCROLL, 1, 1); at(e, "linescroll"); SendMessageW(e, WM_VSCROLL, SB_BOTTOM, 0); at(e, "bottom"); SendMessageW(e, EM_SETSEL, 0, 0); SendMessageW(e, EM_SCROLLCARET, 0, 0); at(e, "home"); SendMessageW(e, EM_SETSEL, 200, 200); SendMessageW(e, EM_SCROLLCARET, 0, 0); at(e, "end");
        ShowWindow(p, SW_SHOW); at(e, "pshow"); ShowWindow(e, SW_SHOW); at(e, "show"); SetFocus(e); at(e, "focus"); SendMessageW(e, EM_SCROLLCARET, 0, 0); at(e, "scroll"); MoveWindow(e, 10, 10, 100, 60, 1); at(e, "move"); SetFocus(0);
        printf("\n"); fflush(stdout); DestroyWindow(e); }
}
int main(void)
{
    p = CreateWindowW(L"#32770", L"r", WS_POPUP, 0, 0, 500, 400, 0, 0, 0, 0); f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New"); body("v5"); if (six()) body("v6"); return 0;
}
