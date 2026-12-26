// SPDX-License-Identifier: MIT
/* 控制符在单行里占多宽；粘贴接不接着前面打的字撤回；撤回以后光标在哪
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
static HWND p; static HFONT f[2];
static void clip(const WCHAR *s) { HGLOBAL g = GlobalAlloc(GMEM_MOVEABLE, 40); lstrcpyW(GlobalLock(g), s); GlobalUnlock(g); OpenClipboard(p); EmptyClipboard(); SetClipboardData(CF_UNICODETEXT, g); CloseClipboard(); }
static void st(HWND e) { WCHAR t[99]; DWORD a, b; GetWindowTextW(e, t, 99); SendMessageW(e, EM_GETSEL, (WPARAM)&a, (LPARAM)&b); printf(" \"%ls\" %lu,%lu u%d", t, a, b, (int)SendMessageW(e, EM_CANUNDO, 0, 0)); }
static void body(const char *v)
{
    static const WCHAR *tx[] = { L"ab\r\ncd\tef\x01g\x7fh", L"\r\r\r\r", L"\n\n\n", L"a\x200b\x200e\x85z", L"\x01\x02\x1f" }; int i, k, j; HWND e; static const DWORD sty[] = { ES_AUTOHSCROLL, ES_AUTOHSCROLL | ES_MULTILINE, ES_AUTOHSCROLL | ES_AUTOVSCROLL | ES_MULTILINE, ES_AUTOHSCROLL | ES_PASSWORD };
    for (j = 0; j < 2; j++) for (i = 0; i < 5; i++) { HDC dc; SIZE z; e = CreateWindowW(L"EDIT", L"", WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL, 10, 10, 400, 20, p, 0, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)f[j], 0); SetWindowTextW(e, tx[i]); printf("%s width f%d t%d:", v, j, i); for (k = 0; k < lstrlenW(tx[i]); k++) printf(" %d", (short)LOWORD(SendMessageW(e, EM_POSFROMCHAR, k, 0))); dc = GetDC(e); SelectObject(dc, f[j]); printf(" dc"); for (k = 1; k <= lstrlenW(tx[i]); k++) { GetTextExtentPoint32W(dc, tx[i], k, &z); printf(" %d", (int)z.cx); } ReleaseDC(e, dc); printf("\n"); DestroyWindow(e); }
    for (j = 0; j < 4; j++) for (i = 0; i < 7; i++) { e = CreateWindowW(L"EDIT", L"hello", WS_CHILD | WS_VISIBLE | sty[j], 10, 10, 400, 60, p, 0, 0, 0); printf("%s undo s%lx k%d:", v, sty[j], i); SendMessageW(e, EM_SETSEL, 3, 3);
        #define T(c) SendMessageW(e, WM_CHAR, c, 1)
        #define P(s) (clip(s), SendMessageW(e, WM_PASTE, 0, 0))
        switch (i) {
        case 0: T('a'); P(L"PQ"); break;
        case 1: P(L"PQ"); T('a'); break;
        case 2: P(L"PQ"); P(L"RS"); break;
        case 3: T('a'); SendMessageW(e, EM_SETSEL, 1, 1); T('b'); break;
        case 4: T('a'); T('b'); SendMessageW(e, EM_SETSEL, 3, 3); T('c'); break;
        case 5: T('a'); SendMessageW(e, EM_REPLACESEL, 1, (LPARAM)L"Z"); T('b'); break;
        case 6: SendMessageW(e, WM_KEYDOWN, VK_DELETE, 1); SendMessageW(e, EM_SETSEL, 0, 1); P(L"M"); break; }
        st(e); for (k = 0; k < 3; k++) { SendMessageW(e, EM_UNDO, 0, 0); st(e); } printf("\n"); DestroyWindow(e); } fflush(stdout);
}
int main(void)
{
    p = CreateWindowW(L"#32770", L"r", WS_POPUP | WS_VISIBLE, 0, 0, 500, 400, 0, 0, 0, 0); f[0] = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New"); f[1] = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial");
    body("v5"); if (six()) body("v6"); return 0;
}
