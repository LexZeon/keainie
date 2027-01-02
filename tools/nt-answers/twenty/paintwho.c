// 好几扇窗口都等着重画时，取消息先给谁的 WM_PAINT
#define UNICODE
#include <windows.h>
#include <stdio.h>
#include <string.h>
static HWND w[16]; static int count; static char heard[400];
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM a, LPARAM l)
{
    if (m == WM_PAINT) { PAINTSTRUCT p; char c = '?'; for (int i = 0; i < count; i++) if (w[i] == h) c = 'A' + i; size_t n = strlen(heard); if (n < sizeof(heard) - 2) { heard[n] = c; heard[n + 1] = 0; } BeginPaint(h, &p); EndPaint(h, &p); return 0; }
    return DefWindowProcW(h, m, a, l);
}
static HWND add(HWND parent, DWORD style, DWORD ex, int x, int y, int cx, int cy) { HWND h = CreateWindowExW(ex, L"PaintWho", L"w", style, x, y, cx, cy, parent, 0, GetModuleHandleW(0), 0); w[count++] = h; return h; }
static void pump(int ms) { DWORD t = GetTickCount(); MSG m; do { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(5); } while (GetTickCount() - t < (DWORD)ms); }
static void say(const char *what) { heard[0] = 0; pump(250); printf("%s: %s\n", what, heard); }
static void dirty(const char *which) { for (; *which; which++) InvalidateRect(w[*which - 'A'], 0, TRUE); }
static void over(void) { for (int i = count; i--;) if (IsWindow(w[i])) DestroyWindow(w[i]); pump(50); count = 0; }
int main(int argc, char **argv)
{
    const char *g = argc > 1 ? argv[1] : "tops"; setvbuf(stdout, 0, _IONBF, 0);
    WNDCLASSW c = { 0 }; c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(0); c.lpszClassName = L"PaintWho"; c.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); RegisterClassW(&c);
    DWORD top = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
    if (!strcmp(g, "tops"))
    {
        add(0, top, 0, 0, 0, 200, 200); add(0, top, 0, 220, 0, 200, 200); add(0, top, 0, 440, 0, 200, 200); say("three just made");
        dirty("ABC"); say("asked A B C"); dirty("CBA"); say("asked C B A"); dirty("BAC"); say("asked B A C");
        SetWindowPos(w[0], HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); pump(100); dirty("ABC"); say("A on top, asked A B C"); dirty("CBA"); say("A on top, asked C B A");
        SetActiveWindow(w[1]); pump(100); dirty("ABC"); say("B active, asked A B C");
        SetWindowPos(w[2], HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); pump(100); dirty("ABC"); say("C topmost, asked A B C");
        over();
    }
    if (!strcmp(g, "owned"))
    {
        add(0, top, 0, 0, 0, 300, 300); add(w[0], WS_POPUP | WS_CAPTION | WS_VISIBLE, 0, 50, 50, 150, 150); say("owner and owned just made");
        dirty("AB"); say("asked A B"); dirty("BA"); say("asked B A"); over();
        add(0, top & ~WS_VISIBLE, 0, 0, 0, 300, 300); add(0, top & ~WS_VISIBLE, 0, 50, 50, 150, 150); ShowWindow(w[0], SW_SHOW); ShowWindow(w[1], SW_SHOW); say("shown A then B"); over();
        add(0, top & ~WS_VISIBLE, 0, 0, 0, 300, 300); add(0, top & ~WS_VISIBLE, 0, 400, 50, 150, 150); ShowWindow(w[1], SW_SHOW); ShowWindow(w[0], SW_SHOW); say("shown B then A"); over();
        add(0, top & ~WS_VISIBLE, 0, 0, 0, 300, 300); add(0, WS_POPUP | WS_CAPTION, WS_EX_DLGMODALFRAME, 50, 50, 150, 150); ShowWindow(w[0], SW_SHOWNORMAL); ShowWindow(w[1], SW_SHOWNORMAL); EnableWindow(w[0], FALSE); say("a box over a disabled one"); over();
    }
    if (!strcmp(g, "kids"))
    {
        DWORD kid = WS_CHILD | WS_VISIBLE; add(0, top, 0, 0, 0, 500, 400); add(w[0], kid, 0, 0, 0, 100, 100); add(w[0], kid, 0, 110, 0, 100, 100); add(w[1], kid, 0, 0, 0, 50, 50); add(w[2], kid, 0, 0, 0, 50, 50); say("parent and kids just made");
        dirty("ABCDE"); say("asked A B C D E"); dirty("EDCBA"); say("asked E D C B A"); dirty("DE"); say("asked D E"); dirty("ED"); say("asked E D"); dirty("DC"); say("asked D C");
        SetWindowPos(w[1], HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); pump(100); dirty("ABCDE"); say("B at the bottom, asked A B C D E");
        add(0, top, 0, 520, 0, 200, 200); add(w[5], kid, 0, 0, 0, 50, 50); pump(200); dirty("ABCDEFG"); say("another one with a kid"); dirty("EG"); say("only the kids E G"); dirty("GE"); say("only the kids G E"); SetWindowPos(w[0], HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); pump(100); dirty("GE"); say("A on top, G E");
        over();
    }
    if (!strcmp(g, "again"))
    {
        // 一边画一边又要重画：轮着来还是一直给头一扇
        add(0, top, 0, 0, 0, 200, 200); add(0, top, 0, 220, 0, 200, 200); add(0, top, 0, 440, 0, 200, 200); pump(200); dirty("ABC"); heard[0] = 0;
        for (int i = 0; i < 9; i++) { MSG m; if (!PeekMessageW(&m, 0, WM_PAINT, WM_PAINT, PM_REMOVE)) { printf("nothing at %d\n", i); break; } DispatchMessageW(&m); InvalidateRect(m.hwnd, 0, TRUE); }
        printf("always dirty: %s\n", heard); heard[0] = 0; dirty("ABC");
        for (int i = 0; i < 6; i++) { MSG m; if (!PeekMessageW(&m, 0, WM_PAINT, WM_PAINT, PM_REMOVE)) break; size_t n = strlen(heard); for (int k = 0; k < count; k++) if (w[k] == m.hwnd) { heard[n] = 'A' + k; heard[n + 1] = 0; } }
        printf("taken, never painted: %s\n", heard); over();
    }
    return 0;
}
