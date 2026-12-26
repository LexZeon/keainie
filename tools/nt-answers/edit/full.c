// SPDX-License-Identifier: MIT
/* 不能横滚的单行、不能竖滚的多行放不下时：哪些字留下，说了什么，撤得回去吗。真 Windows 自带的那版单行框在一个字都放不下、又一次放几个时自己会崩，崩了接着问下一条。
   库：-lgdi32 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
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
static char said[300];
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_COMMAND && strlen(said) < 280) sprintf(said + strlen(said), " %x", HIWORD(w)); return DefWindowProcW(h, m, w, l); }
static HWND p; static HFONT f; static int from, now;
static void show(HWND e) { WCHAR t[200]; DWORD a, b; int i; GetWindowTextW(e, t, 200); SendMessageW(e, EM_GETSEL, (WPARAM)&a, (LPARAM)&b); printf(" \""); for (i = 0; t[i]; i++) t[i] == '\r' ? printf("\\r") : t[i] == '\n' ? printf("\\n") : printf("%c", (char)t[i]); printf("\" %lu,%lu m%d u%d n%d {%s}", a, b, (int)SendMessageW(e, EM_GETMODIFY, 0, 0), (int)SendMessageW(e, EM_CANUNDO, 0, 0), (int)SendMessageW(e, EM_GETLINECOUNT, 0, 0), said); said[0] = 0; }
static void body(const char *v)
{
    static const struct { DWORD s; int w, h; } st[] = { { 0, 48, 20 }, { ES_AUTOHSCROLL, 48, 20 }, { ES_MULTILINE, 48, 48 }, { ES_MULTILINE | ES_AUTOHSCROLL, 48, 48 }, { ES_RIGHT, 48, 20 }, { ES_PASSWORD, 48, 20 } };
    static const WCHAR *text[] = { L"", L"abc", L"abcdef", L"abcdefghij", L"ab\r\ncd\r\nef", L"abcdefghijklmnopqr", L"ab\r\ncd\r\nef\r\ngh\r\nij" };
    static const int sel[][2] = { { 0, 0 }, { 2, 2 }, { 99, 99 }, { 0, 1 }, { 1, 3 }, { 3, 6 }, { 0, -1 } }; static const WCHAR *ins[] = { L"X", L"XYZ", L"XYZUVWXYZ", L"P\r\nQ", L"" }; int a, b, c, d, how;
    for (a = 0; a < 6; a++) for (b = 0; b < 7; b++) for (c = 0; c < 7; c++) for (d = 0; d < 5; d++) for (how = 0; how < 3; how++) { HWND e; int i;
        if ((a == 0 || a == 1 || a >= 4) && (b == 4 || b == 6)) continue; if (how == 1 && d == 3) continue; if (how == 2 && d > 1) continue; if (now++ < from || now % 7 != 1) continue; { DWORD n; HANDLE m = OpenFileMappingA(FILE_MAP_ALL_ACCESS, FALSE, "Local\\fullat"); int *at = m ? MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 4) : 0; if (at) { *at = now; UnmapViewOfFile(at); } CloseHandle(m); (void)n; }
        e = CreateWindowW(L"EDIT", L"", WS_CHILD | WS_VISIBLE | st[a].s, 10, 10, st[a].w, st[a].h, p, (HMENU)7, 0, 0); SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); SendMessageW(e, EM_SETMARGINS, 3, 0); SetWindowTextW(e, text[b]); SendMessageW(e, EM_SETSEL, sel[c][0], sel[c][1]); said[0] = 0;
        printf("%s s%lx t%d sel%d ins%d how%d", v, st[a].s, b, c, d, how); fflush(stdout);
        if (how == 0) SendMessageW(e, EM_REPLACESEL, 1, (LPARAM)ins[d]); else if (how == 1) for (i = 0; ins[d][i]; i++) SendMessageW(e, WM_CHAR, ins[d][i], 1); else SendMessageW(e, WM_CHAR, d ? 13 : 8, 1);
        show(e); SendMessageW(e, EM_UNDO, 0, 0); printf(" undo"); show(e); printf("\n"); DestroyWindow(e); } fflush(stdout);
}
int main(int argc, char **argv)
{
    WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.lpszClassName = L"full"; RegisterClassW(&c);
    if (argc < 2) { HANDLE m = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4, "Local\\fullat"); int *at = MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 4), k;
        for (k = 0; k < 400; k++) { STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; char cmd[600], me[500]; DWORD code; GetModuleFileNameA(0, me, 500); sprintf(cmd, "\"%s\" %d", me, *at); fflush(stdout); if (!CreateProcessA(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) return 1; WaitForSingleObject(pi.hProcess, 60000); GetExitCodeProcess(pi.hProcess, &code); if (code == STILL_ACTIVE) TerminateProcess(pi.hProcess, 1); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); if (!code) return 0; printf(" crash %lx\n", code); }
        return 0; }
    SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS); from = atoi(argv[1]); p = CreateWindowW(L"full", L"r", WS_POPUP | WS_VISIBLE, 0, 0, 500, 400, 0, 0, 0, 0);
    f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New");
    body("v5"); if (six()) body("v6"); return 0;
}
