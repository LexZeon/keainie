// SPDX-License-Identifier: MIT
/* 有左右边距时横着滚多少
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
static void at(HWND e, int k) { DWORD x; POINT c = { -9, -9 }; SendMessageW(e, EM_SETSEL, k, k); SendMessageW(e, EM_SCROLLCARET, 0, 0); x = SendMessageW(e, EM_POSFROMCHAR, 0, 0); GetCaretPos(&c); printf(" %d:%d(%ld,%ld)", k, (short)LOWORD(x), c.x, c.y); }
static void body(const char *v)
{
    static const struct { int l, r, w; } m[] = { { 0, 0, 77 }, { 2, 1, 60 }, { 20, 0, 77 }, { 0, 20, 77 }, { 13, 6, 77 }, { 30, 9, 101 } }; int i, k, b; HWND e;
    for (b = 0; b < 3; b++) for (i = 0; i < 6; i++) {
        e = CreateWindowExW(b == 2 ? WS_EX_CLIENTEDGE : 0, L"EDIT", L"", WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL | (b ? ES_MULTILINE : 0), 10, 10, m[i].w, 50, p, 0, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); SendMessageW(e, EM_SETMARGINS, 3, MAKELONG(m[i].l, m[i].r)); SetWindowTextW(e, L"abcdefghij klmn opqr stuv and a long line"); SetFocus(e); printf("%s kind%d margins %d %d", v, b, m[i].l, m[i].r);
        for (k = 0; k < 42; k++) at(e, k); printf(" |"); for (k = 41; k >= 0; k--) at(e, k); printf(" |"); for (k = 0; k < 42; k += 15) { at(e, k); at(e, k / 3); }
        printf("\n"); fflush(stdout); DestroyWindow(e); }
}
int main(void)
{
    p = CreateWindowW(L"#32770", L"r", WS_POPUP | WS_VISIBLE, 0, 0, 500, 400, 0, 0, 0, 0); f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New"); body("v5"); if (six()) body("v6"); return 0;
}
