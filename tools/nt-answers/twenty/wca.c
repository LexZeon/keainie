/* SPDX-License-Identifier: MIT
 * user32 的 SetWindowCompositionAttribute：{ 号, 数据在哪, 多大 }。公开文档只列了名字；号和大小是各家开源软件里都写着的
 * （19 是底色的花样，26 是标题栏用深色）。问：哪些号、多大的数据、哪些窗口答成。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
typedef struct { DWORD id; void *data; SIZE_T size; } DATA;
static BOOL (WINAPI *set)(HWND, DATA *), (WINAPI *get)(HWND, DATA *);
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM l) { return DefWindowProcA(w, m, a, l); }
static void tell(const char *t, BOOL r) { DWORD e = GetLastError(); printf(" %s%d", t, r); if (!r) printf("/%lu", e); SetLastError(0); }
int main(int argc, char **argv)
{
    const char *k = argc > 1 ? argv[1] : "set"; WNDCLASSA c = { 0 }; HWND w, kid, gone, other; DATA d; DWORD v[16]; int i, j; static const int s[] = { 0, 1, 2, 4, 8, 16, 20, 64 };
    *(FARPROC *)&set = GetProcAddress(GetModuleHandleA("user32.dll"), "SetWindowCompositionAttribute"); *(FARPROC *)&get = GetProcAddress(GetModuleHandleA("user32.dll"), "GetWindowCompositionAttribute"); printf("there %d %d\n", set != 0, get != 0);
    c.lpfnWndProc = proc; c.lpszClassName = "wca"; RegisterClassA(&c); w = CreateWindowExA(0, "wca", "w", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 300, 200, 0, 0, 0, 0); kid = CreateWindowExA(0, "wca", "k", WS_CHILD | WS_VISIBLE, 0, 0, 30, 20, w, 0, 0, 0); gone = CreateWindowExA(0, "wca", "g", 0, 0, 0, 30, 20, 0, 0, 0, 0); DestroyWindow(gone); other = FindWindowA("Shell_TrayWnd", 0); SetLastError(0);
    if (!strcmp(k, "set") || !strcmp(k, "get")) for (i = 0; i < 32; i++) { printf("%s %d:", k, i); for (j = 0; j < 8; j++) { memset(v, 0, sizeof v); d.id = i; d.data = v; d.size = s[j]; tell("", k[0] == 's' ? set(w, &d) : get(w, &d)); } printf("\n"); fflush(stdout); }
    else if (!strcmp(k, "accent")) {
        for (i = -1; i < 9; i++) { BOOL r; memset(v, 0, sizeof v); v[0] = i; v[1] = 2; v[2] = 0x80202020; d.id = 19; d.data = v; d.size = 16; printf("state %d:", i); r = set(w, &d); tell("set ", r); memset(v, 0xcc, sizeof v); r = get(w, &d); tell("get ", r); if (r) printf(" %lx %lx %lx %lx", v[0], v[1], v[2], v[3]); printf("\n"); }
        for (i = 0; i < 3; i++) { BOOL r; memset(v, 0, sizeof v); v[0] = i; d.id = 26; d.data = v; d.size = 4; printf("dark %d:", i); r = set(w, &d); tell("set ", r); memset(v, 0xcc, sizeof v); r = get(w, &d); tell("get ", r); if (r) printf(" %lx", v[0]); { HRESULT (WINAPI *q)(HWND, DWORD, void *, DWORD); DWORD x = 77; *(FARPROC *)&q = GetProcAddress(LoadLibraryA("dwmapi.dll"), "DwmGetWindowAttribute"); { long h = q(w, 20, &x, 4); printf(" dwm %08lx %lx\n", h, x); } } }
    } else if (!strcmp(k, "cross")) { /* 这边设、dwmapi 那边问；dwmapi 那边设、这边问 */
        static const int g[] = { 1, 5, 12, 18, 20, 21, 23, 24, 25, 26 }, sets[] = { 2, 9, 17, 20, 24, 25, 26 }, asks[] = { 1, 14, 15, 19, 20 }, other[] = { 2, 13, 20 };
        HRESULT (WINAPI *q)(HWND, DWORD, void *, DWORD), (WINAPI *s2)(HWND, DWORD, void *, DWORD); int a, n; *(FARPROC *)&q = GetProcAddress(LoadLibraryA("dwmapi.dll"), "DwmGetWindowAttribute"); *(FARPROC *)&s2 = GetProcAddress(LoadLibraryA("dwmapi.dll"), "DwmSetWindowAttribute");
#define LOOK() do { for (a = 0; a < 5; a++) { DWORD x = 77; long h = q(w, asks[a], &x, 4); printf(" d%d %08lx %lx", asks[a], h, x); } printf(" |"); for (a = 0; a < 10; a++) { BOOL r; memset(v, 0xcc, sizeof v); d.id = g[a]; d.data = v; d.size = g[a] == 5 ? 16 : g[a] == 12 ? 20 : 4; r = get(w, &d); printf(" w%d %d", g[a], r); for (n = 0; r && n < d.size / 4; n++) printf(" %lx", v[n]); } printf("\n"); fflush(stdout); } while (0)
        printf("plain"); LOOK();
        for (i = 0; i < 7; i++) for (j = 1; j >= 0; j--) { BOOL r; memset(v, 0, sizeof v); v[0] = j; d.id = sets[i]; d.data = v; d.size = 4; r = set(w, &d); printf("w%d=%d %d", sets[i], j, r); LOOK(); }
        for (i = 0; i < 3; i++) for (j = 1; j >= 0; j--) { DWORD x = j; long h = s2(w, other[i], &x, 4); printf("d%d=%d %08lx", other[i], j, h); LOOK(); }
    } else if (!strcmp(k, "windows")) { HWND h[] = { w, kid, gone, 0, GetDesktopWindow(), other }; static const char *n[] = { "top", "child", "gone", "null", "desktop", "theirs" };
        for (i = 0; i < 6; i++) { printf("%s:", n[i]); memset(v, 0, sizeof v); d.id = 19; d.data = v; d.size = 16; SetLastError(0); tell("accent ", set(h[i], &d)); d.id = 26; d.size = 4; tell("dark ", set(h[i], &d)); printf("\n"); }
        SetLastError(0); d.id = 19; d.data = 0; d.size = 16; tell("no data ", set(w, &d)); tell("nothing ", set(w, 0)); printf("\n"); }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
