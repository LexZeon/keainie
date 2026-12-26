// SPDX-License-Identifier: MIT
/* 一串动作：打字、退格、Delete、换着选、替换、清掉、撤回，每一步看字、选中、改没改、撤不撤得回、说了什么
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
static char said[1200]; static HWND p; static HFONT f; static unsigned seed; static int from, now;
static int rnd(int n) { seed = seed * 1103515245u + 12345u; return (seed >> 16) % n; }
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { if (m == WM_COMMAND && strlen(said) < 1100) { DWORD a, b; SendMessageW((HWND)l, EM_GETSEL, (WPARAM)&a, (LPARAM)&b); sprintf(said + strlen(said), " %x:%d,%lu,%lu", HIWORD(w), GetWindowTextLengthW((HWND)l), a, b); } return DefWindowProcW(h, m, w, l); }
static void show(HWND e) { WCHAR t[200]; DWORD a, b; int i; GetWindowTextW(e, t, 200); SendMessageW(e, EM_GETSEL, (WPARAM)&a, (LPARAM)&b); printf(" \""); for (i = 0; t[i]; i++) t[i] == '\r' ? printf("\\r") : t[i] == '\n' ? printf("\\n") : printf("%c", (char)t[i]); printf("\" %lu,%lu m%d u%d n%d {%s}", a, b, (int)SendMessageW(e, EM_GETMODIFY, 0, 0), (int)SendMessageW(e, EM_CANUNDO, 0, 0), (int)SendMessageW(e, EM_GETLINECOUNT, 0, 0), said); said[0] = 0; }
static void body(const char *v)
{
    static const DWORD st[] = { ES_AUTOHSCROLL, ES_MULTILINE | ES_AUTOVSCROLL, ES_MULTILINE | ES_AUTOHSCROLL, ES_MULTILINE | ES_AUTOVSCROLL | ES_AUTOHSCROLL, ES_AUTOHSCROLL | ES_PASSWORD, ES_AUTOHSCROLL | ES_UPPERCASE | ES_RIGHT, ES_MULTILINE }; static const WCHAR *rep[] = { L"X", L"xyz", L"p\r\nq", L"", L"\n", L"four and" }; int a, r, k;
    for (a = 0; a < 7; a++) for (r = 0; r < 14; r++) { HWND e; if (now++ < from) continue; { HANDLE m = OpenFileMappingA(FILE_MAP_ALL_ACCESS, FALSE, "Local\\fullat"); int *at = m ? MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 4) : 0; if (at) { *at = now; UnmapViewOfFile(at); } CloseHandle(m); } e = CreateWindowW(L"EDIT", L"", WS_CHILD | WS_VISIBLE | st[a], 10, 10, 60, (st[a] & ES_MULTILINE) ? 64 : 20, p, (HMENU)7, 0, 0); { int lim = r % 3 == 2 ? 9 : 0;
        seed = a * 1000 + r + 7; SendMessageW(e, WM_SETFONT, (WPARAM)f, 0); SendMessageW(e, EM_SETMARGINS, 3, 0); if (lim) SendMessageW(e, EM_SETLIMITTEXT, lim, 0); if (r & 1) SetWindowTextW(e, (st[a] & ES_MULTILINE) ? L"ab cd\r\nef" : L"ab cdef"); said[0] = 0; printf("%s s%lx r%d lim%d", v, st[a], r, lim);
        for (k = 0; k < 9; k++) { int op = rnd(12), n = GetWindowTextLengthW(e), x = rnd(n + 1), y = rnd(n + 1);
            fflush(stdout); switch (op) {
            case 0: case 1: case 2: x = "abcde fg"[rnd(8)]; printf(" | type%02x", x); SendMessageW(e, WM_CHAR, x, 1); break;
            case 3: printf(" | back"); SendMessageW(e, WM_CHAR, 8, 1); break;
            case 4: printf(" | del"); SendMessageW(e, WM_KEYDOWN, VK_DELETE, 1); break;
            case 5: printf(" | enter"); SendMessageW(e, WM_CHAR, 13, 1); break;
            case 6: case 7: printf(" | sel%d,%d", x, y); SendMessageW(e, EM_SETSEL, x, y); break;
            case 8: case 9: x = rnd(6); y = rnd(4) != 0; printf(" | rep%d,%d", x, y); SendMessageW(e, EM_REPLACESEL, y, (LPARAM)rep[x]); break;
            case 10: printf(" | undo=%d", (int)SendMessageW(e, EM_UNDO, 0, 0)); break;
            case 11: if (rnd(4)) { printf(" | undo=%d", (int)SendMessageW(e, WM_UNDO, 0, 0)); } else { printf(" | empty"); SendMessageW(e, EM_EMPTYUNDOBUFFER, 0, 0); } break; }
            show(e); }
        printf("\n"); fflush(stdout); DestroyWindow(e); } }
}
int main(int argc, char **argv)
{
    WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.lpszClassName = L"seq"; RegisterClassW(&c);
    if (argc < 2) { HANDLE m = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4, "Local\\fullat"); int *at = MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 4), k;
        for (k = 0; k < 400; k++) { STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; char cmd[600], me[500]; DWORD code; GetModuleFileNameA(0, me, 500); sprintf(cmd, "\"%s\" %d", me, *at); fflush(stdout); if (!CreateProcessA(0, cmd, 0, 0, TRUE, 0, 0, 0, &si, &pi)) return 1; WaitForSingleObject(pi.hProcess, 60000); GetExitCodeProcess(pi.hProcess, &code); if (code == STILL_ACTIVE) TerminateProcess(pi.hProcess, 1); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); if (!code) return 0; printf(" crash %lx\n", code); }
        return 0; }
    SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS); from = atoi(argv[1]); p = CreateWindowW(L"seq", L"r", WS_POPUP | WS_VISIBLE, 0, 0, 500, 400, 0, 0, 0, 0);
    f = CreateFontW(-13, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New");
    body("v5"); if (six()) body("v6"); return 0;
}
