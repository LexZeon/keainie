// SPDX-License-Identifier: MIT
/* 断词函数在按词走、双击选词、删词、改字时怎么叫。
   库：-lgdi32 */
#include <windows.h>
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
static HWND p; static HFONT f, g; static int calls, mode;
static int CALLBACK odd(LPWSTR s, int at, int n, int code)
{
    int r = code == WB_ISDELIMITER ? 0 : mode == 0 ? at - 2 : mode == 1 ? at + 3 : mode == 2 ? n + 5 : mode == 3 ? 3 : mode == 4 ? 0 : mode == 5 ? at : at - 1;
    if (calls++ < 40) printf(" (%d/%d c%d=%d)", at, n, code, r); return r;
}
static int CALLBACK oddA(LPSTR s, int at, int n, int code)
{
    int r = code == WB_ISDELIMITER ? s[at] == ' ' : 0, a = at; if (code == WB_LEFT) { while (a > 0 && s[a - 1] != ' ') a--; r = a; }
    if (calls++ < 40) printf(" (%.5s %d/%d c%d=%d)", s, at, n, code, r); return r;
}
static void lines(const char *n, HWND e)
{
    int i, c = SendMessageW(e, EM_GETLINECOUNT, 0, 0); printf("%s lines %d:", n, c); for (i = 0; i < c && i < 12; i++) printf(" %d", (int)SendMessageW(e, EM_LINEINDEX, i, 0)); printf("\n"); fflush(stdout);
}
static void rect(const char *n, HWND e)
{
    RECT r; DWORD m = SendMessageW(e, EM_GETMARGINS, 0, 0); SendMessageW(e, EM_GETRECT, 0, (LPARAM)&r); printf(" %s %ld,%ld,%ld,%ld m%d,%d n%d;", n, r.left, r.top, r.right, r.bottom, LOWORD(m), HIWORD(m), (int)SendMessageW(e, EM_GETLINECOUNT, 0, 0));
}
static HWND make(DWORD style, DWORD ex, int w, int h, const WCHAR *t) { HWND e = CreateWindowExW(ex, L"EDIT", t, WS_CHILD | style, 0, 0, w, h, p, 0, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); return e; }
static HWND edit(DWORD style, int w, const WCHAR *t)
{
    RECT r = { 0, 0, w, 300 }; HWND e = make(ES_MULTILINE | ES_AUTOVSCROLL | style, 0, 800, 560, L""); SendMessageW(e, EM_SETMARGINS, 3, 0); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); if (t) SetWindowTextW(e, t); return e;
}
static void body(const char *v)
{
    int i, k; HWND e; RECT r; static const WCHAR *txt = L"aaaa bbb cccccccccccccc dd ee ff  gggg    hh";
    for (mode = 0; mode < 7; mode++) if ((mode != 1 && mode != 2) || v[1] == 0x35) for (k = 40; k <= 72; k += 16) { calls = 0; e = edit(0, k, NULL); printf("%s odd_%d_%d", v, mode, k); SendMessageW(e, EM_SETWORDBREAKPROC, 0, (LPARAM)odd); SetWindowTextW(e, txt); lines("", e); DestroyWindow(e); }
    { SetRect(&r, 10, 10, 1000, 1000); e = make(ES_MULTILINE, WS_EX_CLIENTEDGE, 300, 200, txt); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); printf("%s client", v); rect("huge", e); for (k = 9; k <= 21; k += 2) { SetRect(&r, 5, 6, 5 + k, 6 + k + 6); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); rect("small", e); } printf("\n"); DestroyWindow(e); }
    mode = 0; calls = 0; e = edit(0, 40, NULL); printf("%s two_paragraphs", v); SendMessageW(e, EM_SETWORDBREAKPROC, 0, (LPARAM)odd); SetWindowTextW(e, L"aa bbbbb\r\ncc ddddd\r\n\r\neeeeeeeee"); lines("", e); DestroyWindow(e);
    calls = 0; r.left = r.top = 0; r.right = 40; r.bottom = 300; e = CreateWindowExA(0, "EDIT", "", WS_CHILD | ES_MULTILINE, 0, 0, 800, 560, p, 0, 0, 0); SendMessageA(e, WM_SETFONT, (WPARAM)f, 0); SendMessageA(e, EM_SETRECT, 0, (LPARAM)&r); printf("%s ansi", v); if (v[1] == '5') SendMessageA(e, EM_SETWORDBREAKPROC, 0, (LPARAM)oddA); SetWindowTextA(e, "aaaa bbb\r\ncccccccccc dd"); lines("", e); DestroyWindow(e);
    for (i = 0; i < 2; i++) { e = make(ES_MULTILINE | (i ? WS_BORDER : 0), 0, 300, 200, txt); printf("%s setrect_%d", v, i); rect("start", e);
        for (k = 1; k <= 14; k++) { char n[20]; SetRect(&r, 5, 6, 5 + k, 160); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); sprintf(n, "w%d", k); rect(n, e); }
        for (k = 1; k <= 22; k += 3) { char n[20]; SetRect(&r, 5, 6, 105, 6 + k); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); sprintf(n, "h%d", k); rect(n, e); }
        SetRect(&r, 100, 6, 5, 100); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); rect("backwards", e); SetRect(&r, -20, -30, 100, 100); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); rect("negative", e); SetRect(&r, 10, 10, 1000, 1000); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); rect("huge", e); SetRect(&r, 10, 10, 0, 0); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); rect("zero", e); SetRect(&r, 0, 0, 0, 0); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); rect("empty", e);
        SetRect(&r, 10, 10, 100, 100); SendMessageW(e, EM_SETRECT, 1, (LPARAM)&r); rect("wparam1", e); SendMessageW(e, EM_SETRECT, 0, 0); rect("null", e); SendMessageW(e, EM_SETRECTNP, 0, (LPARAM)&r); rect("np", e); printf("\n"); DestroyWindow(e); }
    for (i = 0; i < 3; i++) { e = make(i == 2 ? 0 : ES_MULTILINE, i == 1 ? WS_EX_CLIENTEDGE : 0, 300, 200, txt); printf("%s after_%d", v, i); rect("start", e); SetRect(&r, 20, 10, 120, 100); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); rect("set", e);
        SendMessageW(e, WM_SIZE, SIZE_RESTORED, 0); rect("wm_size", e); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); MoveWindow(e, 0, 0, 340, 220, FALSE); rect("grown", e); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); MoveWindow(e, 0, 0, 280, 220, FALSE); rect("shrunk", e); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); MoveWindow(e, 0, 0, 280, 180, FALSE); rect("lower", e);
        SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); rect("font_again", e); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); SendMessageW(e, WM_SETFONT, (WPARAM)g, 0); rect("font_other", e); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); SendMessageW(e, EM_SETMARGINS, EC_LEFTMARGIN, 60); rect("left60", e); SendMessageW(e, EM_SETMARGINS, EC_RIGHTMARGIN, MAKELPARAM(0, 70)); rect("right70", e); SendMessageW(e, EM_SETMARGINS, 3, MAKELPARAM(5, 5)); rect("back5", e); SendMessageW(e, EM_SETMARGINS, 3, MAKELPARAM(200, 200)); rect("both200", e); SendMessageW(e, EM_SETMARGINS, 3, MAKELPARAM(5, 5)); rect("back5", e); printf("\n"); DestroyWindow(e); }
    for (i = 0; i < 2; i++) { printf("%s narrow_window_%d", v, i); for (k = 0; k <= 26; k += 2) { char n[20]; e = make(i ? 0 : ES_MULTILINE, 0, k, 100, L"abcdefghijkl"); sprintf(n, "w%d", k); rect(n, e); DestroyWindow(e); } printf("\n"); }
    for (i = 0; i < 4; i++) { e = edit(i == 1 ? ES_CENTER : i == 2 ? ES_RIGHT : i == 3 ? ES_AUTOHSCROLL : 0, 46, L"aaaaa bbb  cc   dddddd"); printf("%s push_%d", v, i); for (k = 0; k < 13; k++) { DWORD x; SendMessageW(e, EM_SETSEL, k, k); SendMessageW(e, EM_SCROLLCARET, 0, 0); x = SendMessageW(e, EM_POSFROMCHAR, 0, 0); printf(" %d:%d,%d", k, (short)LOWORD(x), (short)HIWORD(x)); }
        k = SendMessageW(e, EM_LINESCROLL, 2, 0); printf(" linescroll %d", k); { DWORD x = SendMessageW(e, EM_POSFROMCHAR, 0, 0); printf(" %d", (short)LOWORD(x)); } SendMessageW(e, WM_HSCROLL, SB_LINERIGHT, 0); { DWORD x = SendMessageW(e, EM_POSFROMCHAR, 0, 0); printf(" hscroll %d\n", (short)LOWORD(x)); } DestroyWindow(e); }
    { static const char *face[] = { "MS Sans Serif", "System", "Courier", "Terminal" }; for (i = 0; i < 4; i++) for (k = 0; k < 4; k++) { HFONT h = CreateFontA(-13, 0, 0, 0, k & 1 ? 700 : 400, k >> 1, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, face[i]); HDC d = GetDC(p); HGDIOBJ o = SelectObject(d, h); TEXTMETRICW t; SIZE z; DWORD m1, m2; GetTextMetricsW(d, &t); GetTextExtentPointW(d, L"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ", 52, &z); SelectObject(d, o); ReleaseDC(p, d); e = make(0, 0, 300, 40, L""); SendMessageW(e, WM_SETFONT, (WPARAM)h, 0); m1 = SendMessageW(e, EM_GETMARGINS, 0, 0); SendMessageW(e, EM_SETMARGINS, 3, MAKELPARAM(9, 9)); SendMessageW(e, EM_SETMARGINS, 3, -1); m2 = SendMessageW(e, EM_GETMARGINS, 0, 0); printf("%s raster %s b%d i%d font %d,%d use %d,%d overhang %ld avg %ld\n", v, face[i], k & 1, k >> 1, LOWORD(m1), HIWORD(m1), LOWORD(m2), HIWORD(m2), t.tmOverhang, (z.cx / 26 + 1) / 2); DestroyWindow(e); DeleteObject(h); } }
}
int main(void)
{
    p = CreateWindowW(L"#32770", L"r", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 900, 700, 0, 0, 0, 0);
    f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial"); g = CreateFontW(-24, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial");
    body("v5"); if (six()) body("v6"); return 0;
}
