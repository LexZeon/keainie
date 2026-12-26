// SPDX-License-Identifier: MIT
/* 随手拼的字（空格、连字号、单独的 \r、\n、制表符）在各种字体、宽度里折在哪；一行一种情况。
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
static HWND p; static unsigned seed; static int rnd(int n) { seed = seed * 1103515245 + 12345; return (seed >> 16) % n; }
static void body(const char *v)
{
    static const WCHAR *bits[] = { L" ", L"a", L"b", L"cc", L"-", L"  ", L"ddd", L"\r\n", L"eeeeee", L"!", L"(", L"/", L"\t", L"$", L"\n", L"\r", L"\r\r\n", L"." };
    static const struct { const WCHAR *f; int h; } fonts[] = { { L"Courier New", -13 }, { L"Arial", -13 }, { L"Tahoma", -11 }, { L"Times New Roman", -16 } }; int g, i, j, k, n; WCHAR t[4000];
    for (g = 0; g < 4; g++) { HFONT f = CreateFontW(fonts[g].h, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, fonts[g].f);
    for (i = 0; i < 120; i++) {
        RECT r = { 0, 0, 30 + i % 97, 300 }; HWND e = CreateWindowW(L"EDIT", L"", WS_CHILD | ES_MULTILINE | ES_AUTOVSCROLL, 0, 0, 800, 560, p, 0, 0, 0); seed = i * 7919 + 1;
        SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); SendMessageW(e, EM_SETMARGINS, 3, 0); SendMessageW(e, EM_SETRECT, 0, (LPARAM)&r); t[0] = 0; for (k = 0; k < 12; k++) lstrcatW(t, bits[rnd(18)]); SetWindowTextW(e, t);
        n = SendMessageW(e, EM_GETLINECOUNT, 0, 0); printf("%s font %d case %d w%ld '", v, g, i, r.right); for (j = 0; t[j]; j++) printf(t[j] < 32 ? "<%x>" : "%c", t[j]); printf("'"); for (j = 0; j < n; j++) printf(" %d", (int)SendMessageW(e, EM_LINEINDEX, j, 0)); printf("\n"); DestroyWindow(e); }
    fflush(stdout); DeleteObject(f); }
}
int main(void)
{
    p = CreateWindowW(L"#32770", L"r", WS_OVERLAPPEDWINDOW, 0, 0, 900, 700, 0, 0, 0, 0); body("v5"); if (six()) body("v6"); return 0;
}
