// SPDX-License-Identifier: MIT
/* 换选中的字滚不滚；键盘挪光标、打字滚多少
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
static void at(HWND e, const char *w) { DWORD x = SendMessageW(e, EM_POSFROMCHAR, 0, 0); POINT c = { -9, -9 }; GetCaretPos(&c); printf(" %s:%d,%d(%ld,%ld)", w, (short)LOWORD(x), (short)HIWORD(x), c.x, c.y); }
static void body(const char *v)
{
    static const struct { const char *n; DWORD s; } al[] = { { "single", 0 }, { "single_auto", ES_AUTOHSCROLL }, { "multi", ES_MULTILINE | ES_AUTOVSCROLL }, { "multi_auto", ES_MULTILINE | ES_AUTOVSCROLL | ES_AUTOHSCROLL }, { "multi_none", ES_MULTILINE | ES_AUTOHSCROLL } }; int i, k, w; HWND e;
    for (i = 0; i < 5; i++) for (w = 0; w < 2; w++) {
        e = CreateWindowW(L"EDIT", L"", WS_CHILD | WS_VISIBLE | al[i].s, 10, 10, w ? 100 : 46, 50, p, 0, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); SendMessageW(e, EM_SETMARGINS, 3, 0); SetWindowTextW(e, al[i].s & 4 ? L"abcdefghij klmn opqr stuv\r\n1\r\n2\r\n3\r\n4\r\n5 and a long line at the end" : L"abcdefghij klmn opqr stuv and a long line"); SetFocus(e); printf("%s %s w%d", v, al[i].n, w);
        at(e, "start"); SendMessageW(e, EM_SETSEL, 14, 14); at(e, "sel14"); SendMessageW(e, EM_SETSEL, 0, -1); at(e, "all"); SendMessageW(e, EM_SETSEL, 14, 14); SendMessageW(e, EM_SCROLLCARET, 0, 0); at(e, "scroll14"); SendMessageW(e, EM_SETSEL, 0, 0); at(e, "sel0"); SendMessageW(e, EM_SETSEL, 0, -1); at(e, "all"); SendMessageW(e, EM_SETSEL, 0, 0); SendMessageW(e, EM_SCROLLCARET, 0, 0); at(e, "scroll0");
        for (k = 0; k < 13; k++) { SendMessageW(e, WM_KEYDOWN, VK_RIGHT, 1); at(e, "r"); } for (k = 0; k < 13; k++) { SendMessageW(e, WM_KEYDOWN, VK_LEFT, 1); at(e, "l"); } SendMessageW(e, WM_KEYDOWN, VK_END, 1); at(e, "end"); SendMessageW(e, WM_KEYDOWN, VK_HOME, 1); at(e, "home"); SendMessageW(e, WM_KEYDOWN, VK_DOWN, 1); at(e, "down"); SendMessageW(e, WM_KEYDOWN, VK_DOWN, 1); at(e, "down"); SendMessageW(e, WM_KEYDOWN, VK_DOWN, 1); at(e, "down"); SendMessageW(e, WM_KEYDOWN, VK_DOWN, 1); at(e, "down"); SendMessageW(e, WM_KEYDOWN, VK_DOWN, 1); at(e, "down"); SendMessageW(e, WM_KEYDOWN, VK_END, 1); at(e, "end"); for (k = 0; k < 3; k++) { SendMessageW(e, WM_CHAR, 8, 1); at(e, "back"); }
        printf("\n"); fflush(stdout); DestroyWindow(e); }
}
int main(void)
{
    p = CreateWindowW(L"#32770", L"r", WS_POPUP | WS_VISIBLE, 0, 0, 500, 400, 0, 0, 0, 0); f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New"); body("v5"); if (six()) body("v6"); return 0;
}
