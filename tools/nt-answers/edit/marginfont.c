// SPDX-License-Identifier: MIT
/* 默认边距还没问清的：换成空字体、矢量字体、多窄就不留、改小以后、光标落在挂出去的空格上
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
static void m(HWND e, const char *w) { RECT r; DWORD x = SendMessageW(e, EM_GETMARGINS, 0, 0); SendMessageW(e, EM_GETRECT, 0, (LPARAM)&r); printf(" %s:%d,%d(%ld,%ld,%ld,%ld)", w, LOWORD(x), HIWORD(x), r.left, r.top, r.right, r.bottom); }
static HFONT mk(const WCHAR *n, int h) { return CreateFontW(h, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, n); }
static void body(const char *v)
{
    static const WCHAR *vec[] = { L"Modern", L"Roman", L"Script" }; static const struct { const WCHAR *n; int h; } tt[] = { { L"Arial", -13 }, { L"Tahoma", -11 }, { L"Times New Roman", -16 }, { L"Arial", -32 }, { L"Tahoma", -40 }, { L"Times New Roman", -60 }, { L"MS Shell Dlg", -11 } };
    int k, i, w; HWND e; HFONT a = mk(L"Arial", -20), f; DWORD st[] = { 0, ES_MULTILINE };
    for (k = 0; k < 2; k++) {
        e = CreateWindowExW(WS_EX_CLIENTEDGE, L"EDIT", L"", WS_CHILD | WS_VISIBLE | st[k], 0, 0, 200, 80, p, 0, 0, 0); printf("%s null kind%d", v, k); m(e, "new"); SendMessageW(e, WM_SETFONT, 0, 0); m(e, "null"); SendMessageW(e, WM_SETFONT, (WPARAM)a, 0); m(e, "arial"); SendMessageW(e, WM_SETFONT, 0, 0); m(e, "null"); SendMessageW(e, EM_SETMARGINS, 3, MAKELONG(EC_USEFONTINFO, EC_USEFONTINFO)); m(e, "use"); SendMessageW(e, WM_SETFONT, (WPARAM)a, 0); SendMessageW(e, EM_SETMARGINS, 3, MAKELONG(9, 7)); m(e, "set"); SendMessageW(e, WM_SETFONT, 0, 0); m(e, "null"); SendMessageW(e, WM_SETFONT, (WPARAM)a, 0); m(e, "arial"); printf("\n"); DestroyWindow(e);
        for (i = 0; i < 3; i++) { TEXTMETRICW tm; HDC d = GetDC(p); f = mk(vec[i], -24); SelectObject(d, f); GetTextMetricsW(d, &tm); ReleaseDC(p, d); e = CreateWindowExW(WS_EX_CLIENTEDGE, L"EDIT", L"", WS_CHILD | WS_VISIBLE | st[k], 0, 0, 200, 80, p, 0, 0, 0); printf("%s vector%d kind%d pitch %x overhang %ld ave %ld", v, i, k, tm.tmPitchAndFamily, tm.tmOverhang, tm.tmAveCharWidth); m(e, "new"); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); m(e, "font"); SendMessageW(e, EM_SETMARGINS, 3, MAKELONG(EC_USEFONTINFO, EC_USEFONTINFO)); m(e, "use"); SendMessageW(e, WM_SETFONT, (WPARAM)a, 0); m(e, "arial"); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); m(e, "font"); printf("\n"); DestroyWindow(e); }
    }
    for (i = 0; i < 7; i++) {
        TEXTMETRICW tm; SIZE z; HDC d = GetDC(p); f = mk(tt[i].n, tt[i].h); SelectObject(d, f); GetTextMetricsW(d, &tm); GetTextExtentPoint32W(d, L"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz", 52, &z); ReleaseDC(p, d); printf("%s font%d ave %ld ext %ld", v, i, tm.tmAveCharWidth, z.cx);
        for (k = 0; k < 2; k++) { int last = -1; for (w = 0; w < 260; w++) { DWORD x; e = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE | st[k], 0, 0, w, 80, p, 0, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); SendMessageW(e, EM_SETMARGINS, 3, MAKELONG(EC_USEFONTINFO, EC_USEFONTINFO)); x = SendMessageW(e, EM_GETMARGINS, 0, 0); if ((int)x != last) printf(" kind%d w%d:%d,%d", k, w, LOWORD(x), HIWORD(x)); last = x; DestroyWindow(e); } }
        printf("\n"); fflush(stdout);
    }
    for (k = 0; k < 2; k++) { e = CreateWindowExW(WS_EX_CLIENTEDGE, L"EDIT", L"abc", WS_CHILD | WS_VISIBLE | st[k], 0, 0, 200, 80, p, 0, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)a, 0); printf("%s size kind%d", v, k); SendMessageW(e, EM_SETMARGINS, 3, MAKELONG(30, 40)); m(e, "set");
        for (w = 120; w >= 0; w -= (w > 60 ? 20 : 10)) { char n[20]; MoveWindow(e, 0, 0, w, w / 2, 1); sprintf(n, "w%d", w); m(e, n); } MoveWindow(e, 0, 0, 200, 80, 1); m(e, "back"); printf("\n"); DestroyWindow(e); }
    for (k = 0; k < 3; k++) { static const DWORD al[] = { ES_LEFT, ES_CENTER, ES_RIGHT }; f = mk(L"Courier New", -13); e = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE | ES_MULTILINE | ES_AUTOVSCROLL | al[k], 0, 0, 40, 80, p, 0, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); SendMessageW(e, EM_SETMARGINS, 3, 0); SetWindowTextW(e, L"abcde fgh  ijklm   no"); SetFocus(e); printf("%s hang align%d", v, k);
        for (i = 0; i <= 21; i++) { DWORD x = SendMessageW(e, EM_POSFROMCHAR, i, 0); POINT c; SendMessageW(e, EM_SETSEL, i, i); GetCaretPos(&c); printf(" %d:%d,%d/%ld,%ld", i, (short)LOWORD(x), (short)HIWORD(x), c.x, c.y); } printf("\n"); DestroyWindow(e); }
    fflush(stdout);
}
int main(void)
{
    p = CreateWindowW(L"#32770", L"r", WS_POPUP | WS_VISIBLE, 0, 0, 500, 400, 0, 0, 0, 0); body("v5"); if (six()) body("v6"); return 0;
}
