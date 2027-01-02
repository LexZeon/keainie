/* SPDX-License-Identifier: MIT
 * spy.exe <几秒> <记到哪> <程序> [参数…]：把自己（spy.dll）放进那个程序，记它头一条线程的窗口收到的每一条消息、答了什么。
 * 真 Windows 和底座各跑一遍，对着看差在哪。只用公开的钩子，不改程序做的事。 */
#include <windows.h>
#include <stdio.h>
#ifdef DLL
static FILE *out; static HINSTANCE self; static DWORD start, main_id; static int deep;
static void name(HWND w, char *n) { char c[64] = ""; if (!w) { strcpy(n, "-"); return; } GetClassNameA(w, c, 40); sprintf(n, "%s", c[0] ? c : "?"); }
static int dull(UINT m) { return m == WM_TIMER || m == WM_NCHITTEST || m == WM_GETICON || m == WM_PAINT || m == WM_ERASEBKGND || m == WM_ENTERIDLE; }
static void line(const char *k, HWND w, UINT m, WPARAM a, LPARAM l)
{
    char n[80]; if (dull(m)) return; name(w, n);
    fprintf(out, "%5lu %*s%s %s %04x %llx %llx", GetTickCount() - start, deep * 2, "", k, n, m, (unsigned long long)a, (unsigned long long)l);
    if (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED) { WINDOWPOS *p = (WINDOWPOS *)l; if (!IsBadReadPtr(p, sizeof *p)) fprintf(out, " flags %x %d,%d %dx%d", p->flags, p->x, p->y, p->cx, p->cy); }
    if (m >= 0xc000) { char s[80] = ""; GetClipboardFormatNameA(m, s, 79); fprintf(out, " \"%s\"", s); }
    fprintf(out, "\n"); fflush(out);
}
static LRESULT CALLBACK call(int c, WPARAM w, LPARAM l) { CWPSTRUCT *s = (CWPSTRUCT *)l; if (c >= 0) { line("sent", s->hwnd, s->message, s->wParam, s->lParam); deep++; } return CallNextHookEx(0, c, w, l); }
static LRESULT CALLBACK back(int c, WPARAM w, LPARAM l) { if (c >= 0 && deep) deep--; return CallNextHookEx(0, c, w, l); }
static LRESULT CALLBACK got(int c, WPARAM w, LPARAM l) { MSG *s = (MSG *)l; if (c >= 0 && w == PM_REMOVE) line("took", s->hwnd, s->message, s->wParam, s->lParam); return CallNextHookEx(0, c, w, l); }
static LRESULT CALLBACK cbt(int c, WPARAM w, LPARAM l)
{
    static const char *const n[] = { "movesize", "minmax", "qs", "create", "destroy", "activate", "click", "key", "syscommand", "setfocus" }; char a[80];
    if (c >= 0 && c < 10 && c != 6 && c != 7) { name((HWND)w, a); fprintf(out, "%5lu %*scbt %s %s\n", GetTickCount() - start, deep * 2, "", n[c], a); fflush(out); }
    return CallNextHookEx(0, c, w, l);
}
static BOOL CALLBACK any(HWND w, LPARAM l) { *(int *)l = 1; return FALSE; }
static DWORD WINAPI wait(void *p)
{
    int seen = 0;
    GUITHREADINFO g = { sizeof g }; int i; HHOOK h = 0;
    /* 线程还没有窗口时挂上的钩子在真 Windows 上不算数 */
    for (i = 0; i < 30000 && !seen; i++) { EnumThreadWindows(main_id, any, (LPARAM)&seen); if (!seen) { HWND m = 0; DWORD t; while ((m = FindWindowExA(HWND_MESSAGE, m, 0, 0))) if (GetWindowThreadProcessId(m, &t) == main_id) { seen = 1; break; } } if (!seen) Sleep(1); }
    for (i = 0; i < 30000 && !h; i++) { h = SetWindowsHookExA(WH_CALLWNDPROC, call, self, main_id); if (!h) Sleep(1); }
    fprintf(out, "hooked after %d\n", i); SetWindowsHookExA(WH_CALLWNDPROCRET, back, self, main_id); SetWindowsHookExA(WH_GETMESSAGE, got, self, main_id); SetWindowsHookExA(WH_CBT, cbt, self, main_id);
    fflush(out); Sleep(INFINITE); return 0; /* 挂钩子的线程一退，钩子就拆了 */
}
__declspec(dllexport) DWORD WINAPI begin(void *p) { return 0; }
BOOL WINAPI DllMain(HINSTANCE h, DWORD why, void *r)
{
    char f[MAX_PATH] = "", id[20] = ""; if (why != DLL_PROCESS_ATTACH) return TRUE;
    self = h; start = GetTickCount(); GetEnvironmentVariableA("SPY_OUT", f, MAX_PATH); GetEnvironmentVariableA("SPY_MAIN", id, 20); main_id = 0;
    out = fopen(f, "w"); if (!out) return TRUE;
    { char m[64]; HANDLE map; DWORD *v; sprintf(m, "spy-%lu", GetCurrentProcessId()); map = OpenFileMappingA(FILE_MAP_READ, FALSE, m); v = map ? MapViewOfFile(map, FILE_MAP_READ, 0, 0, 4) : 0; main_id = v ? *v : 0; }
    CloseHandle(CreateThread(0, 0, wait, 0, 0, 0)); return TRUE;
}
#else
int main(int argc, char **argv)
{
    STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; char dll[MAX_PATH], cmd[4000] = "", m[64]; int i; HANDLE map, t; DWORD *v; void *at; SIZE_T n;
    GetModuleFileNameA(0, dll, MAX_PATH); strcpy(strrchr(dll, '.'), ".dll"); SetEnvironmentVariableA("SPY_OUT", argv[2]);
    for (i = 3; i < argc; i++) sprintf(cmd + strlen(cmd), "%s\"%s\"", i > 3 ? " " : "", argv[i]);
    if (!CreateProcessA(0, cmd, 0, 0, FALSE, CREATE_SUSPENDED, 0, 0, &si, &pi)) return printf("cannot start %lu\n", GetLastError()), 1;
    sprintf(m, "spy-%lu", pi.dwProcessId); map = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 4096, m); v = MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, 4); *v = pi.dwThreadId;
    at = VirtualAllocEx(pi.hProcess, 0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE); WriteProcessMemory(pi.hProcess, at, dll, strlen(dll) + 1, &n);
    t = CreateRemoteThread(pi.hProcess, 0, 0, (LPTHREAD_START_ROUTINE)GetProcAddress(GetModuleHandleA("kernel32"), "LoadLibraryA"), at, 0, 0);
    if (!t) printf("no thread %lu\n", GetLastError()); else { DWORD e = 0; WaitForSingleObject(t, 10000); GetExitCodeThread(t, &e); printf("loaded %d\n", e != 0); }
    ResumeThread(pi.hThread); i = WaitForSingleObject(pi.hProcess, atoi(argv[1]) * 1000); if (i) TerminateProcess(pi.hProcess, 0); printf("done\n"); return 0;
}
#endif
