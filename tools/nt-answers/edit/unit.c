// SPDX-License-Identifier: MIT
/* 横滚一格是多宽、最窄能放多宽、矮一点的框什么时候不收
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
static HWND p;
static void body(const char *v)
{
    static const struct { const WCHAR *n; int h, b; } tt[] = { { L"Arial", -20, 400 }, { L"Arial", -13, 400 }, { L"Tahoma", -11, 400 }, { L"Times New Roman", -16, 400 }, { L"Courier New", -13, 400 }, { L"Arial", -32, 700 }, { L"Tahoma", -40, 400 }, { L"System", 16, 700 } }; int i, w, last; HWND e; RECT r;
    for (i = 0; i < 8; i++) {
        TEXTMETRICW tm; SIZE z; HDC d = GetDC(p); HFONT f = CreateFontW(tt[i].h, 0, 0, 0, tt[i].b, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, tt[i].n); SelectObject(d, f); GetTextMetricsW(d, &tm); GetTextExtentPoint32W(d, L"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz", 52, &z); ReleaseDC(p, d); printf("%s font%d ave %ld ext %ld:", v, i, tm.tmAveCharWidth, z.cx);
        e = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE | ES_MULTILINE | ES_AUTOHSCROLL | ES_AUTOVSCROLL, 0, 0, 200, 200, p, 0, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); SendMessageW(e, EM_SETMARGINS, 3, 0); SetWindowTextW(e, L"the quick brown fox jumps over the lazy dog the quick brown fox jumps over the lazy dog\r\n\ttab");
        for (w = 1; w < 4; w++) { SendMessageW(e, EM_LINESCROLL, 1, 0); printf(" scroll%d %d", w, (short)LOWORD(SendMessageW(e, EM_POSFROMCHAR, 0, 0))); } SendMessageW(e, WM_HSCROLL, SB_LINERIGHT, 0); printf(" right %d", (short)LOWORD(SendMessageW(e, EM_POSFROMCHAR, 0, 0))); SendMessageW(e, WM_HSCROLL, SB_LINELEFT, 0); printf(" left %d", (short)LOWORD(SendMessageW(e, EM_POSFROMCHAR, 0, 0))); SendMessageW(e, WM_HSCROLL, SB_LEFT, 0); SendMessageW(e, WM_HSCROLL, SB_PAGERIGHT, 0); printf(" page %d", (short)LOWORD(SendMessageW(e, EM_POSFROMCHAR, 0, 0))); SendMessageW(e, WM_HSCROLL, SB_LEFT, 0); printf(" tab %d", (short)LOWORD(SendMessageW(e, EM_POSFROMCHAR, 90, 0)));
        for (last = -1, w = 60; w >= 0; w--) { MoveWindow(e, 0, 0, w, 200, 1); SendMessageW(e, EM_GETRECT, 0, (LPARAM)&r); if (r.right != w) { printf(" narrowest %ld", r.right); break; } } MoveWindow(e, 0, 0, 200, 200, 1);
        for (w = 150; w >= 0; w--) { MoveWindow(e, 0, 0, 200, w, 1); SendMessageW(e, EM_GETRECT, 0, (LPARAM)&r); if (r.bottom != last) printf(" h%d:%ld", w, r.bottom), last = r.bottom; if (r.bottom > w) break; }
        printf("\n"); DestroyWindow(e); DeleteObject(f); } fflush(stdout);
}
int main(void) { p = CreateWindowW(L"#32770", L"r", WS_POPUP | WS_VISIBLE, 0, 0, 500, 400, 0, 0, 0, 0); body("v5"); if (six()) body("v6"); return 0; }
