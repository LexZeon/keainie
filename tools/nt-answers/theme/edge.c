// SPDX-License-Identifier: MIT
/* 部件的图标比给的地方大、父窗口在别的线程、父窗口画底时顺手画了别的窗口、画过部件的线程退了、几条线程同时开主题。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <uxtheme.h>
#include <vssym32.h>
#include <stdio.h>
#include <string.h>
#define W 64
#define H 64
static DWORD *bits; static HDC dc;
static void target(void) { BITMAPINFO bi = { { sizeof(BITMAPINFOHEADER), W, -H, 1, 32 } }; dc = CreateCompatibleDC(0); SelectObject(dc, CreateDIBSection(0, &bi, 0, (void **)&bits, 0, 0)); }
/* 画在外头几个点、里头几个点 */
static void glyph(HTHEME t, const WCHAR *c, int p, int s, int cx, int cy)
{
    RECT r = { 20, 20, 20 + cx, 20 + cy }; int out[3], in[3], same = 1; static DWORD first[W * H];
    for (int k = 0; k < 3; k++)
    {
        for (int i = 0; i < W * H; i++) bits[i] = 0xff00ff00;
        DrawThemeBackground(t, dc, p, s, &r, 0); GdiFlush(); out[k] = in[k] = 0;
        for (int i = 0; i < W * H; i++) if ((bits[i] & 0xffffff) != 0xff00) { POINT q = { i % W, i / W }; if (PtInRect(&r, q)) in[k]++; else out[k]++; }
        if (!k) memcpy(first, bits, sizeof first); else if (memcmp(first, bits, sizeof first)) same = 0;
    }
    printf("%ls part %d %dx%d outside %s inside %s again %s\n", c, p, cx, cy, out[0] ? "painted" : "clean", in[0] ? "painted" : "clean", same ? "same" : "different");
}
static int own_print, own_erase, nested; static HWND other; static HBRUSH red; static char seen[2000];
static LRESULT CALLBACK parent_proc(HWND w, UINT m, WPARAM a, LPARAM l)
{
    if (m == WM_ERASEBKGND || m == WM_PRINTCLIENT || m == WM_CTLCOLORSTATIC) sprintf(seen + strlen(seen), " %x", m);
    if (m == WM_CTLCOLORSTATIC) return (LRESULT)red;
    if (m == WM_PRINTCLIENT && own_print)
    {
        RECT r; GetClientRect(w, &r); FillRect((HDC)a, &r, GetStockObject(WHITE_BRUSH));
        if (nested == 1) DefWindowProcW(other, WM_PRINTCLIENT, a, l);
        if (nested == 2) SendMessageW(other, WM_PRINT, a, PRF_CLIENT | PRF_ERASEBKGND);
        return 0;
    }
    if (m == WM_ERASEBKGND && own_erase) { RECT r; GetClientRect(w, &r); FillRect((HDC)a, &r, GetStockObject(WHITE_BRUSH)); return 1; }
    return DefWindowProcW(w, m, a, l);
}
static HWND made; static HANDLE ready, quit;
static DWORD WINAPI owner(void *x)
{
    MSG m; made = CreateWindowExW(0, L"rev parent", L"", WS_POPUP, 10, 10, 60, 60, 0, 0, 0, 0); SetEvent(ready);
    while (GetMessageW(&m, 0, 0, 0) > 0) DispatchMessageW(&m); return 0;
}
static void ask(const char *s, HWND child, DWORD f)
{
    for (int i = 0; i < W * H; i++) bits[i] = 0xff00ff00;
    seen[0] = 0; HRESULT h = DrawThemeParentBackgroundEx(child, dc, f, 0); GdiFlush();
    printf("%s flags %lx: %lx messages%s pixel %06lx\n", s, f, h, seen, bits[5 * W + 5] & 0xffffff);
}
static DWORD WINAPI painter(void *x) { HTHEME t = OpenThemeData(0, L"Button"); for (int i = 0; i < 3; i++) glyph(t, x, 1, 1, 20, 20); CloseThemeData(t); return 0; }
static LONG failed;
static DWORD WINAPI crowd(void *x)
{
    static const WCHAR *c[] = { L"Button", L"Edit", L"ComboBox", L"ScrollBar", L"Window", L"Tab", L"ToolBar", L"Header" };
    BITMAPINFO bi = { { sizeof(BITMAPINFOHEADER), W, -H, 1, 32 } }; void *b; HDC d = CreateCompatibleDC(0); HBITMAP h = CreateDIBSection(0, &bi, 0, &b, 0, 0); SelectObject(d, h);
    WaitForSingleObject(ready, INFINITE);
    for (int i = 0; i < 400; i++)
    {
        HTHEME t = OpenThemeData(0, c[(i + (INT_PTR)x) % 8]); RECT r = { 0, 0, 10 + (i * 7 + (int)(INT_PTR)x) % 50, 10 + i % 40 }; COLORREF k; MARGINS m; SIZE z;
        if (!t) { InterlockedIncrement(&failed); continue; }
        if (DrawThemeBackground(t, d, 1, i % 5, &r, 0)) InterlockedIncrement(&failed);
        GetThemeColor(t, 1, i % 5, TMT_TEXTCOLOR, &k); GetThemeMargins(t, 0, 1, i % 5, TMT_CONTENTMARGINS, 0, &m); GetThemePartSize(t, 0, 1, i % 5, 0, TS_TRUE, &z); CloseThemeData(t);
    }
    DeleteDC(d); DeleteObject(h); return 0;
}
int main(void)
{
    HANDLE h[8]; WNDCLASSW c = { 0, parent_proc, 0, 0, 0, 0, 0, 0, 0, L"rev parent" }; MSG m;
    SetProcessDPIAware(); setvbuf(stdout, 0, _IONBF, 0);
    ready = CreateEventW(0, 1, 0, 0); red = CreateSolidBrush(RGB(255, 0, 0)); c.hbrBackground = GetStockObject(BLACK_BRUSH); RegisterClassW(&c); c.lpszClassName = L"rev other"; c.lpfnWndProc = DefWindowProcW; RegisterClassW(&c);
    for (int i = 0; i < 8; i++) h[i] = CreateThread(0, 0, crowd, (void *)(INT_PTR)i, 0, 0);
    SetEvent(ready); WaitForMultipleObjects(8, h, 1, INFINITE); printf("crowd failed %ld\n", failed);
    target();
    h[0] = CreateThread(0, 0, painter, L"thread", 0, 0); WaitForSingleObject(h[0], INFINITE); painter(L"main");
    static const struct { const WCHAR *c; int p; } g[] = { { L"ComboBox", 1 }, { L"ComboBox", 6 }, { L"Spin", 1 }, { L"Spin", 2 }, { L"ScrollBar", 1 }, { L"Window", 18 }, { L"Rebar", 4 }, { L"DatePicker", 3 }, { L"Button", 2 }, { L"Button", 3 }, { L"ToolBar", 4 }, { L"Header", 5 }, { L"ScrollBar", 10 }, { L"TreeView", 2 } };
    for (int i = 0; i < ARRAYSIZE(g); i++) { HTHEME t = OpenThemeData(0, g[i].c); glyph(t, g[i].c, g[i].p, 1, 2, 3); glyph(t, g[i].c, g[i].p, 1, 5, 4); glyph(t, g[i].c, g[i].p, 1, 12, 5); CloseThemeData(t); }
    HWND p = CreateWindowExW(0, L"rev parent", L"", WS_POPUP, 10, 10, 60, 60, 0, 0, 0, 0), k = CreateWindowExW(0, L"static", L"", WS_CHILD, 5, 5, 40, 40, p, 0, 0, 0);
    other = CreateWindowExW(0, L"rev other", L"", WS_POPUP, 10, 10, 60, 60, 0, 0, 0, 0);
    for (DWORD f = 0; f < 8; f += 2)
    {
        own_print = own_erase = nested = 0; ask("nothing", k, f); own_erase = 1; ask("own erase", k, f);
        own_erase = 0; own_print = 1; ask("own print", k, f); nested = 1; ask("own print, asks DefWindowProc for another window", k, f); nested = 2; ask("own print, prints another window", k, f);
    }
    ResetEvent(ready); CreateThread(0, 0, owner, 0, 0, 0); WaitForSingleObject(ready, INFINITE);
    HWND far_child = CreateWindowExW(0, L"static", L"", WS_CHILD, 5, 5, 40, 40, made, 0, 0, 0);
    printf("child of another thread %d\n", far_child != 0);
    for (DWORD f = 0; f < 8; f += 2) { own_print = own_erase = nested = 0; ask("other thread nothing", far_child, f); own_print = 1; ask("other thread own print", far_child, f); own_print = 0; own_erase = 1; ask("other thread own erase", far_child, f); }
    while (PeekMessageW(&m, 0, 0, 0, 1)) DispatchMessageW(&m);
    return 0;
}
