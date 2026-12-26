// SPDX-License-Identifier: MIT
/* 程序自己的断词函数（EM_SETWORDBREAKPROC）：自动换行时怎么叫它，照它断在哪。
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
static HWND p; static HFONT f; static int quiet, calls; static WCHAR *base;
static int CALLBACK word(LPWSTR s, int at, int n, int code)
{
    int r = 0, a = at;
    if (code == WB_ISDELIMITER) r = s[at] == ' ';
    else if (code == WB_LEFT) { while (a > 0 && s[a - 1] != ' ') a--; r = a; }
    else { while (a < n && s[a] != ' ') a++; while (a < n && s[a] == ' ') a++; r = a; }
    if (!quiet && calls++ < 60) printf(" [%.6ls %d/%d c%d=%d]", n ? s : L"", at, n, code, r);
    return r;
}
static int CALLBACK never(LPWSTR s, int at, int n, int code) { if (calls++ < 60) printf(" (%d/%d c%d)", at, n, code); return 0; }
static int CALLBACK here(LPWSTR s, int at, int n, int code) { if (calls++ < 60) printf(" (%d/%d c%d)", at, n, code); return at; }
static int CALLBACK far_off(LPWSTR s, int at, int n, int code) { if (calls++ < 60) printf(" (%d/%d c%d)", at, n, code); return n + 5; }
static int CALLBACK back2(LPWSTR s, int at, int n, int code) { if (calls++ < 60) printf(" (%d/%d c%d)", at, n, code); return at > 2 ? at - 2 : 0; }
static void lines(const char *n, HWND e)
{
    int i, c = SendMessageW(e, EM_GETLINECOUNT, 0, 0); printf("\n%s lines %d:", n, c);
    for (i = 0; i < c && i < 12; i++) printf(" %d", (int)SendMessageW(e, EM_LINEINDEX, i, 0));
    printf("\n"); fflush(stdout);
}
static HWND edit(DWORD style, int w, const WCHAR *t)
{
    RECT r = { 0, 0, w, 300 }; HWND e = CreateWindowW(L"EDIT", L"", WS_CHILD | ES_MULTILINE | ES_AUTOVSCROLL | style, 0, 0, 800, 560, p, 0, 0, 0);
    SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); SendMessageW(e, EM_SETMARGINS, 3, 0); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); if (t) SetWindowTextW(e, t); return e;
}
static void where(const char *n, HWND e)
{
    int i, len = GetWindowTextLengthW(e); POINT c; printf("%s pos", n);
    for (i = 0; i <= len && i < 24; i++) { DWORD x = SendMessageW(e, EM_POSFROMCHAR, i, 0); printf(" %d,%d", (short)LOWORD(x), (short)HIWORD(x)); }
    printf(" | caret"); SetFocus(e);
    for (i = 0; i <= len && i < 24; i++) { SendMessageW(e, EM_SETSEL, i, i); GetCaretPos(&c); printf(" %ld,%ld", c.x, c.y); }
    printf(" | from"); for (i = 0; i < 70; i += 6) printf(" %x", (int)SendMessageW(e, EM_CHARFROMPOS, 0, MAKELPARAM(i, 4)));
    printf("\n"); fflush(stdout);
}
static void body(const char *v)
{
    static const struct { const char *n; EDITWORDBREAKPROCW w; } ps[] = { { "word", word }, { "never", never }, { "here", here }, { "far", far_off }, { "back2", back2 } };
    static const struct { const char *n; DWORD s; } al[] = { { "left", 0 }, { "center", ES_CENTER }, { "right", ES_RIGHT }, { "auto", ES_AUTOHSCROLL }, { "center_auto", ES_CENTER | ES_AUTOHSCROLL }, { "right_auto", ES_RIGHT | ES_AUTOHSCROLL } };
    int i, k; HWND e; char n[80];
    for (i = 0; i < 5; i++) for (k = 40; k <= 88; k += 24) {
        quiet = calls = 0; printf("%s proc_%s_%d", v, ps[i].n, k); e = edit(0, k, NULL); SendMessageW(e, EM_SETWORDBREAKPROC, 0, (LPARAM)ps[i].w);
        SetWindowTextW(e, L"aaaa bbb cccccccccccccc dd ee"); lines(" text", e); calls = 0; SendMessageW(e, EM_SETSEL, 5, 5); SendMessageW(e, EM_REPLACESEL, 0, (LPARAM)L"x"); lines(" insert", e); DestroyWindow(e);
    }
    e = edit(0, 60, L"aaaa bbb cccc dd ee"); printf("%s setproc_later", v); calls = 0; SendMessageW(e, EM_SETWORDBREAKPROC, 0, (LPARAM)back2); lines(" now", e); SendMessageW(e, EM_REPLACESEL, 0, (LPARAM)L"x"); lines(" typed", e); DestroyWindow(e);
    for (i = 0; i < 6; i++) for (k = 40; k <= 49; k += 3) {
        e = edit(al[i].s, k, L"aaaaa bbb  cc   dddddd"); sprintf(n, "%s align_%s_%d", v, al[i].n, k); printf("%s style %lx", n, GetWindowLongW(e, GWL_STYLE)); lines("", e); where(n, e); DestroyWindow(e);
    }
    e = edit(0, 48, L"aa bbb cc ddddd"); SendMessageW(e, EM_SETPASSWORDCHAR, '*', 0); printf("%s password style %lx char %x", v, GetWindowLongW(e, GWL_STYLE), (int)SendMessageW(e, EM_GETPASSWORDCHAR, 0, 0)); lines("", e); SetWindowTextW(e, L"ii iii ii iiiii"); lines("password again", e); where("password", e); DestroyWindow(e);
    e = edit(ES_PASSWORD, 48, L"aa bbb cc ddddd"); printf("%s es_password style %lx char %x", v, GetWindowLongW(e, GWL_STYLE), (int)SendMessageW(e, EM_GETPASSWORDCHAR, 0, 0)); lines("", e); DestroyWindow(e);
    for (k = 1; k <= 25; k += 3) { e = edit(0, k, L"WWW WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW WWWW"); RECT r; SendMessageW(e, EM_GETRECT, 0, (LPARAM)&r); printf("%s narrow_%d rect %ld..%ld len %d", v, k, r.left, r.right, (int)SendMessageW(e, EM_LINELENGTH, 0, 0)); lines("", e); DestroyWindow(e); }
    for (k = 24; k <= 96; k += 12) { e = edit(0, k, L"\x5d0\x5d1\x5d2 \x5d3\x5d4\x5d5\x5d6 \x5d7\x5d8 abc \x5d9\x5da\x5db 12 \x5dc\x5dd"); sprintf(n, "%s hebrew_%d", v, k); printf("%s", n); lines("", e); where(n, e); DestroyWindow(e); }
    for (k = 24; k <= 96; k += 12) { e = edit(0, k, L"\x627\x644\x633\x644\x627\x645 \x639\x644\x64a\x643\x645 \x648\x631\x62d\x645\x629 abc"); sprintf(n, "%s arabic_%d", v, k); printf("%s", n); lines("", e); DestroyWindow(e); }
}
int main(void)
{
    p = CreateWindowW(L"#32770", L"r", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 900, 700, 0, 0, 0, 0);
    f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New");
    body("v5"); if (six()) body("v6"); return 0;
}
