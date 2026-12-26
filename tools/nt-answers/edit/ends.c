// SPDX-License-Identifier: MIT
/* \r、\n、\r\n、\r\r\n 各算几行，字的位置，点行末答哪里，方向键一步走几个字。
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
int main(void)
{
    static const WCHAR *s[] = { L"a\n", L"a\nb", L"a\rb", L"a\r\n\nb", L"a\n\r\nb", L"a\r\r\nb", L"\n", L"ab\ncd\n", L"a\r", L"aaaa\nbb", L"aaaa\rbb", L"a\r\nb\n", L"ab \ncd" };
    int v6, k, i, n, w; HWND p, e; HFONT f; char b[200];
    p = CreateWindowW(L"#32770", L"r", WS_OVERLAPPEDWINDOW, 0, 0, 900, 700, 0, 0, 0, 0);
    f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New");
    for (v6 = 0; v6 < 2; v6++) {
        if (v6) six();
        for (w = 0; w < 3; w++) for (k = 0; k < 13; k++) { RECT r = { 0, 0, 0, 500 }; WCHAR g[40]; int len = lstrlenW(s[k]);
            e = CreateWindowW(L"EDIT", L"", WS_CHILD | ES_MULTILINE | ES_AUTOVSCROLL | (w == 1 ? ES_AUTOHSCROLL : 0), 0, 0, 800, 560, p, 0, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0);
            r.right = w == 2 ? 36 : 800; SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); SetWindowTextW(e, s[k]);
            n = (int)SendMessageW(e, EM_GETLINECOUNT, 0, 0); printf("%d w%d s%d", v6 + 5, w, k);
            for (i = 0; i < n; i++) { int c, j, at = (int)SendMessageW(e, EM_LINEINDEX, i, 0); g[0] = 39; c = (int)SendMessageW(e, EM_GETLINE, i, (LPARAM)g); printf(" [%d l%d g%d:", at, (int)SendMessageW(e, EM_LINELENGTH, at, 0), c); for (j = 0; j < c && j < 20; j++) printf(g[j] < 32 ? "%x." : "%c", g[j]);
                c = (int)SendMessageW(e, EM_CHARFROMPOS, 0, MAKELPARAM(300, 5 + i * 15)); printf(" c%d/%d]", LOWORD(c), HIWORD(c)); }
            printf(" p"); for (i = 0; i <= len; i++) { DWORD x = (DWORD)SendMessageW(e, EM_POSFROMCHAR, i, 0); printf(" %d,%d", (short)LOWORD(x), (short)HIWORD(x)); }
            /* 右键走一遍、退格删一次 */
            SendMessageW(e, EM_SETSEL, 0, 0); printf(" m"); for (i = 0; i < len + 1; i++) { DWORD a, z; SendMessageW(e, WM_KEYDOWN, VK_RIGHT, 0); SendMessageW(e, EM_GETSEL, (WPARAM)&a, (LPARAM)&z); printf(" %d", (int)z); }
            printf(" b"); for (i = 0; i < len + 1; i++) { DWORD a, z; SendMessageW(e, WM_KEYDOWN, VK_LEFT, 0); SendMessageW(e, EM_GETSEL, (WPARAM)&a, (LPARAM)&z); printf(" %d", (int)z); }
            GetWindowTextA(e, b, 100); printf(" n%d\n", (int)strlen(b)); fflush(stdout); DestroyWindow(e); }
    }
    return 0;
}
