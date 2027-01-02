/* SPDX-License-Identifier: MIT
 * 文档「DwmSetWindowAttribute」「DWMWINDOWATTRIBUTE」：每个号认多大的数、设完问回来是什么；
 * 藏起来（DWMWA_CLOAK）的窗口还算不算看得见、点不点得到、激活不激活得了。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
static HRESULT (WINAPI *set)(HWND, DWORD, const void *, DWORD), (WINAPI *get)(HWND, DWORD, void *, DWORD);
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM l) { if (m >= 0x31e && m <= 0x327) printf("  message %x %x\n", m, (int)a); return DefWindowProcA(w, m, a, l); }
static HWND make(const char *t, DWORD style, HWND p, int x) { HWND w = CreateWindowExA(0, "dwmattr", t, style, x, 60, 320, 240, p, 0, 0, 0); return w; }
static void pump(void) { MSG m; DWORD until = GetTickCount() + 200; while (GetTickCount() < until) { while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); Sleep(5); } }
static BOOL CALLBACK count(HWND w, LPARAM l) { if (w == *(HWND *)l) *(HWND *)l = 0; return TRUE; }
static void state(const char *t, HWND w, HWND other)
{
    DWORD c = 77; RECT r; POINT p; HWND at, seen = w; HRESULT hr = get(w, 14, &c, 4); GetWindowRect(w, &r); p.x = r.left + 100; p.y = r.top + 100; at = WindowFromPoint(p); EnumWindows(count, (LPARAM)&seen);
    printf("%s: get %08lx cloaked %lx visible %d at point %s active %s foreground %s listed %d\n", t, (long)hr, c, IsWindowVisible(w), at == w ? "it" : at == other ? "other" : "something", GetActiveWindow() == w ? "it" : GetActiveWindow() == other ? "other" : "none", GetForegroundWindow() == w ? "it" : GetForegroundWindow() == other ? "other" : "someone", !seen);
}
int main(int argc, char **argv)
{
    const char *k = argc > 1 ? argv[1] : "sizes"; WNDCLASSA c = { 0 }; HWND w, kid, gone, hid, other; int i, j; HMODULE d = LoadLibraryA("dwmapi.dll"); DWORD v; BYTE big[64];
    *(FARPROC *)&set = GetProcAddress(d, "DwmSetWindowAttribute"); *(FARPROC *)&get = GetProcAddress(d, "DwmGetWindowAttribute"); c.lpfnWndProc = proc; c.lpszClassName = "dwmattr"; RegisterClassA(&c);
    other = make("other", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 60); w = make("w", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 60); hid = make("hid", WS_OVERLAPPEDWINDOW, 0, 60); kid = make("kid", WS_CHILD | WS_VISIBLE, w, 0); gone = make("gone", 0, 0, 0); DestroyWindow(gone); pump();
    if (!strcmp(k, "sizes")) {
        static const int s[] = { 0, 1, 2, 4, 8, 16, 20 };
        for (i = 0; i <= 40; i++) { printf("set %d:", i); for (j = 0; j < 7; j++) { memset(big, 0, sizeof big); big[0] = 1; printf(" %08lx", (long)set(w, i, big, s[j])); } printf("\n"); pump(); }
    } else if (!strcmp(k, "gets")) {
        static const int s[] = { 0, 1, 2, 4, 8, 16, 20 };
        for (i = 0; i <= 40; i++) { printf("get %d:", i); for (j = 0; j < 7; j++) { memset(big, 0xcc, sizeof big); printf(" %08lx", (long)get(w, i, big, s[j])); } memset(big, 0xcc, sizeof big); if (i != 5 && i != 9 && get(w, i, big, 4) == S_OK) printf(" value %08lx", *(DWORD *)big); printf("\n"); }
    } else if (!strcmp(k, "values")) {
        static const int a[] = { 2, 3, 4, 6, 7, 8, 10, 11, 12, 13, 15, 19, 20 }, t[] = { 0, 1, 2, 3, 4, 0x100, -1 };
        for (i = 0; i < 13; i++) { printf("set %d to", a[i]); for (j = 0; j < 7; j++) { HRESULT hr = set(w, a[i], &t[j], 4); DWORD n = 0xcccccccc, b = 0xcccccccc; HRESULT g = get(w, a[i], &b, 4); get(w, 1, &n, 4); printf(" [%x %08lx", t[j], (long)hr); if (g == S_OK) printf(" back %lx", b); printf(" nc %lx]", n); } v = 0; set(w, a[i], &v, 4); printf("\n"); pump(); }
    } else if (!strcmp(k, "windows")) {
        HWND h[] = { w, kid, gone, 0, hid, GetDesktopWindow() }; static const char *n[] = { "top", "child", "gone", "null", "hidden", "desktop" }; static const int a[] = { 2, 3, 7, 11, 12, 13, 20 };
        for (i = 0; i < 6; i++) { printf("%s:", n[i]); for (j = 0; j < 7; j++) { v = 1; printf(" set %d %08lx", a[j], (long)set(h[i], a[j], &v, 4)); v = 0; set(h[i], a[j], &v, 4); } printf("\n"); }
        for (i = 0; i < 6; i++) { RECT r; printf("%s:", n[i]); v = 0xcccccccc; printf(" get 1 %08lx", (long)get(h[i], 1, &v, 4)); printf(" %lx", v); v = 0xcccccccc; printf(" get 14 %08lx", (long)get(h[i], 14, &v, 4)); printf(" %lx get 5 %08lx get 9 %08lx\n", v, (long)get(h[i], 5, &r, 16), (long)get(h[i], 9, &r, 16)); }
        printf("no data: set %08lx %08lx get %08lx %08lx\n", (long)set(w, 2, 0, 4), (long)set(w, 20, 0, 4), (long)get(w, 1, 0, 4), (long)get(w, 14, 0, 4));
    } else if (!strcmp(k, "buttons")) {
        static const DWORD st[] = { WS_OVERLAPPEDWINDOW, WS_OVERLAPPED | WS_CAPTION, WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU, WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, WS_POPUP, WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME }; RECT r, q;
        for (i = 0; i < 6; i++) { HWND x = make("x", st[i] | WS_VISIBLE, 0, 200); HRESULT hr; pump(); memset(&r, 0xcc, sizeof r); hr = get(x, 5, &r, 16); GetWindowRect(x, &q); printf("style %08lx: %08lx %ld,%ld-%ld,%ld of %ld,%ld\n", st[i], (long)hr, r.left, r.top, r.right, r.bottom, q.right - q.left, q.bottom - q.top); DestroyWindow(x); }
    } else if (!strcmp(k, "cloak")) {
        SetForegroundWindow(w); pump(); state("plain", w, other); v = 1; printf("set %08lx\n", (long)set(w, 13, &v, 4)); state("at once", w, other); pump(); state("cloaked", w, other); SetActiveWindow(other); SetForegroundWindow(other); pump(); state("left", w, other); SetActiveWindow(w); SetForegroundWindow(w); pump(); state("activated", w, other); { DWORD kc = 77; printf("child get %08lx", (long)get(kid, 14, &kc, 4)); printf(" %lx\n", kc); }
        ShowWindow(w, SW_HIDE); pump(); state("hidden", w, other); ShowWindow(w, SW_SHOW); pump(); state("shown", w, other); ShowWindow(w, SW_MINIMIZE); pump(); state("minimized", w, other); ShowWindow(w, SW_RESTORE); pump(); state("restored", w, other); v = 0; printf("set %08lx\n", (long)set(w, 13, &v, 4)); pump(); state("uncloaked", w, other);
        v = 1; set(hid, 13, &v, 4); state("hidden window cloaked", hid, other); ShowWindow(hid, SW_SHOW); pump(); state("  shown", hid, other); { HWND own = make("own", WS_OVERLAPPEDWINDOW | WS_VISIBLE, w, 120); pump(); v = 1; set(w, 13, &v, 4); pump(); state("owner cloaked", w, other); state("  the owned", own, other); }
        { HDC dc = GetDC(w); COLORREF px; RECT r; HBRUSH b = CreateSolidBrush(RGB(10, 200, 30)); SetRect(&r, 0, 0, 200, 200); FillRect(dc, &r, b); px = GetPixel(dc, 50, 50); printf("its own pixels %06lx\n", px); ReleaseDC(w, dc); }
    }
    else if (!strcmp(k, "cloak2")) { /* 主人和被拥有的谁先谁后；别的进程的窗口；弹出窗口、只收消息的 */
        HWND own = make("own", WS_OVERLAPPEDWINDOW | WS_VISIBLE, w, 120), late, pop = make("pop", WS_POPUP | WS_VISIBLE, 0, 60), bare = make("bare", WS_POPUP, 0, 60), msg = CreateWindowExA(0, "dwmattr", "m", 0, 0, 0, 0, 0, HWND_MESSAGE, 0, 0, 0), tray = FindWindowA("Shell_TrayWnd", 0), prog = GetShellWindow();
#define CL(x) ({ DWORD q = 77; get(x, 14, &q, 4); (int)q; })
#define SET(x, n) ({ DWORD q = n; (long)set(x, 13, &q, 4); })
#define DO(t, x, n) { HRESULT r_ = SET(x, n); printf("%s %08lx: owner %d owned %d\n", t, r_, CL(w), CL(own)); }
#define ALONE(t, x) { HRESULT r_ = SET(x, 1), g_; int c_ = CL(x); v = 77; g_ = get(x, 1, &v, 4); printf("%s cloak %08lx %d nc %08lx %lx\n", t, r_, c_, g_, v); }
#define THEIRS(t, x) { HRESULT r_ = SET(x, 0), q_, g_; v = 1; q_ = set(x, 20, &v, 4); v = 77; g_ = get(x, 14, &v, 4); printf("%s %d cloak %08lx dark %08lx get %08lx %lx\n", t, x != 0, r_, q_, g_, v); }
        DO("cloak owner", w, 1); late = make("late", WS_OVERLAPPEDWINDOW | WS_VISIBLE, w, 160); pump(); printf("made later %d\n", CL(late)); DO("uncloak the owned", own, 0); DO("cloak the owned", own, 1); DO("uncloak owner", w, 0); printf("later %d\n", CL(late));
        DO("uncloak the owned", own, 0); DO("cloak the owned", own, 1); DO("cloak owner", w, 1); DO("cloak owner again", w, 1); DO("uncloak owner", w, 0); DO("uncloak owner again", w, 0); DO("uncloak the owned", own, 0);
        ALONE("popup", pop); ALONE("hidden popup", bare); ALONE("message only", msg); THEIRS("tray", tray); THEIRS("shell window", prog);
        v = 1; set(w, 20, &v, 4); v = 77; get(w, 19, &v, 4); printf("20 read as 19: %lx\n", v); v = 0; set(w, 19, &v, 4); v = 77; get(w, 20, &v, 4); printf("19 cleared, 20 is %lx\n", v); v = 77; printf("child dark %08lx", (long)get(kid, 20, &v, 4)); printf(" %lx\n", v);
    } else if (!strcmp(k, "iconic2")) {
        HRESULT (WINAPI *st)(HWND, HBITMAP, DWORD); BITMAPINFO bi = { { sizeof(BITMAPINFOHEADER), 100, -80, 1, 32 } }; void *bits; HBITMAP m = CreateDIBSection(0, &bi, 0, &bits, 0, 0), up; *(FARPROC *)&st = GetProcAddress(d, "DwmSetIconicThumbnail"); bi.bmiHeader.biHeight = 80; up = CreateDIBSection(0, &bi, 0, &bits, 0, 0);
        printf("none %08lx\n", (long)st(w, m, 0)); v = 1; set(w, 7, &v, 4); printf("7 only %08lx\n", (long)st(w, m, 0)); v = 0; set(w, 7, &v, 4); v = 1; set(w, 10, &v, 4); printf("10 only %08lx bottom up %08lx\n", (long)st(w, m, 0), (long)st(w, up, 0)); v = 0; set(w, 10, &v, 4); printf("none again %08lx\n", (long)st(w, m, 0));
    }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
