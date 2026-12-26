// SPDX-License-Identifier: MIT
/* 默认左右边距（EC_USEFONTINFO、WM_SETFONT）各种字体、大小、字符集是多少。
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
static HWND p;
static void one(const char *v, const char *face, int h, int cs, int wide, DWORD style, int w)
{
    HFONT f = CreateFontA(h, 0, 0, 0, 400, 0, 0, 0, cs, 0, 0, NONANTIALIASED_QUALITY, 0, face);
    HWND e = wide ? CreateWindowExW(0, L"EDIT", L"", WS_CHILD | style, 0, 0, w, 100, p, 0, 0, 0) : CreateWindowExA(0, "EDIT", "", WS_CHILD | style, 0, 0, w, 100, p, 0, 0, 0);
    HDC d = GetDC(e); HGDIOBJ o = SelectObject(d, f); TEXTMETRICW t; ABC abc[256]; int i, a = 0, c = 0, aA = 0, cA = 0; SIZE z; DWORD m0, m1, m2, m3; char got[64]; FONTSIGNATURE fs = {{0}}; int tc;
    GetTextFaceA(d, 64, got); GetTextMetricsW(d, &t); GetTextExtentPointW(d, L"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ", 52, &z); tc = GetTextCharsetInfo(d, &fs, 0);
    if (GetCharABCWidthsW(d, 0, 255, abc)) for (i = 0; i < 256; i++) { if (-abc[i].abcA > a) a = -abc[i].abcA; if (-abc[i].abcC > c) c = -abc[i].abcC; } else a = c = -9;
    if (GetCharABCWidthsA(d, 0, 255, abc)) for (i = 0; i < 256; i++) { if (-abc[i].abcA > aA) aA = -abc[i].abcA; if (-abc[i].abcC > cA) cA = -abc[i].abcC; } else aA = cA = -9;
    SelectObject(d, o); ReleaseDC(e, d);
    m0 = SendMessageW(e, EM_GETMARGINS, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); m1 = SendMessageW(e, EM_GETMARGINS, 0, 0);
    SendMessageW(e, EM_SETMARGINS, 3, MAKELPARAM(5, 6)); SendMessageW(e, EM_SETMARGINS, 3, MAKELPARAM(EC_USEFONTINFO, EC_USEFONTINFO)); m2 = SendMessageW(e, EM_GETMARGINS, 0, 0);
    SendMessageW(e, EM_SETMARGINS, 3, MAKELPARAM(5, 6)); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); m3 = SendMessageW(e, EM_GETMARGINS, 0, 0);
    printf("%s %s(%s) %d cs%d %c %lx w%d | new %d,%d font %d,%d use %d,%d again %d,%d\n", v, face, got, h, cs, wide ? 'W' : 'A', style, w,
           LOWORD(m0), HIWORD(m0), LOWORD(m1), HIWORD(m1), LOWORD(m2), HIWORD(m2), LOWORD(m3), HIWORD(m3));
    DestroyWindow(e); DeleteObject(f);
}
int main(void)
{
    static const char *faces[] = { "Courier New", "Arial", "Tahoma", "Segoe UI", "MS Shell Dlg", "Times New Roman", "MS Sans Serif", "SimSun", "Symbol", "Consolas", "Verdana", "Microsoft Sans Serif", "Georgia", "MS Gothic" };
    static const int hs[] = { -8, -11, -12, -13, -16, -24, -48, -96, 20 }; int v, i, h, k;
    p = CreateWindowW(L"#32770", L"r", WS_OVERLAPPEDWINDOW, 0, 0, 900, 700, 0, 0, 0, 0);
    for (v = 5; v <= 6; v++) {
        char n[4]; sprintf(n, "v%d", v); if (v == 6 && !six()) { printf("no six\n"); break; }
        for (i = 0; i < 14; i++) for (h = 0; h < 9; h++) one(n, faces[i], hs[h], DEFAULT_CHARSET, 1, 0, 600);
        for (i = 0; i < 14; i++) { one(n, faces[i], -13, DEFAULT_CHARSET, 0, 0, 600); one(n, faces[i], -24, DEFAULT_CHARSET, 0, ES_MULTILINE, 600); one(n, faces[i], -24, DEFAULT_CHARSET, 1, ES_MULTILINE, 600); one(n, faces[i], -24, ANSI_CHARSET, 1, 0, 600); one(n, faces[i], -24, SHIFTJIS_CHARSET, 1, 0, 600); one(n, faces[i], -24, GB2312_CHARSET, 0, 0, 600); }
        for (k = 0; k < 130; k += (k < 60 ? 5 : 10)) { one(n, "Arial", -16, DEFAULT_CHARSET, 1, 0, k); one(n, "Arial", -16, DEFAULT_CHARSET, 1, ES_MULTILINE, k); one(n, "Courier New", -24, DEFAULT_CHARSET, 1, 0, k); }
    }
    return 0;
}
