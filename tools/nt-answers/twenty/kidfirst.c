/* 父窗口还没画、也不避开子窗口时，子窗口要求马上画：先画谁，最后屏幕上剩谁 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>
static int say; static WNDPROC old_bar;
static LRESULT CALLBACK parent(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_ERASEBKGND && say) printf(" P-erase"); if (m == WM_PAINT && say) printf(" P-paint"); if (m == WM_CTLCOLORSTATIC && say) printf(" P-colour");
    return DefWindowProcW(w, m, wp, lp);
}
static LRESULT CALLBACK child(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    PAINTSTRUCT ps; if (m == WM_ERASEBKGND && say) printf(" C-erase");
    if (m == WM_PAINT) { HDC dc; RECT r; if (say) printf(" C-paint"); dc = BeginPaint(w, &ps); GetClientRect(w, &r); FillRect(dc, &r, GetStockObject(BLACK_BRUSH)); EndPaint(w, &ps); return 0; }
    return DefWindowProcW(w, m, wp, lp);
}
static LRESULT CALLBACK bar(HWND w, UINT m, WPARAM wp, LPARAM lp) { if (m == WM_PAINT && say) printf(" B-paint"); if (m == WM_ERASEBKGND && say) printf(" B-erase"); return CallWindowProcW(old_bar, w, m, wp, lp); }
static void pump(void) { MSG m; int i; for (i = 0; i < 60; i++) { if (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); else break; } }
int main(void)
{
    static const char *const n[] = {"update", "redraw now", "redraw erase now", "draw on a dc", "range", "pos", "focus", "update, parent partly dirty", "update, parent dirty elsewhere", "update, no erase asked"};
    WNDCLASSW c = {0}; int i, clip, k; INITCOMMONCONTROLSEX icc = {sizeof(icc), ICC_BAR_CLASSES};
    setvbuf(stdout, NULL, _IONBF, 0); InitCommonControlsEx(&icc);
    c.hInstance = GetModuleHandleW(NULL); c.lpfnWndProc = parent; c.hbrBackground = GetStockObject(WHITE_BRUSH); c.lpszClassName = L"early"; RegisterClassW(&c); c.lpfnWndProc = child; c.lpszClassName = L"child"; c.hbrBackground = GetStockObject(GRAY_BRUSH); RegisterClassW(&c);
    for (clip = 0; clip < 2; clip++) for (i = 0; i < 10; i++) {
        int isbar = i >= 4 && i <= 6; HWND w, q; HDC dc; int black = 0, other = 0; RECT r = {0, 0, 60, 60}, far_ = {200, 120, 260, 160};
        say = 1; printf("%s%s: create", n[i], clip ? ", clips children" : "");
        w = CreateWindowExW(0, L"early", L"a", WS_OVERLAPPEDWINDOW | (clip ? WS_CLIPCHILDREN : 0) | WS_VISIBLE, 40, 40, 300, 220, 0, 0, c.hInstance, 0);
        if (i >= 7) { UpdateWindow(w); ValidateRect(w, NULL); InvalidateRect(w, i == 8 ? &far_ : &r, i != 9); }
        q = CreateWindowExW(0, isbar ? TRACKBAR_CLASSW : L"child", L"", WS_CHILD | WS_VISIBLE, 10, 10, 120, 40, w, 0, c.hInstance, 0);
        if (isbar) old_bar = (WNDPROC)SetWindowLongPtrW(q, GWLP_WNDPROC, (LONG_PTR)bar);
        printf(" | now");
        switch (i) { case 1: RedrawWindow(q, NULL, 0, RDW_INVALIDATE | RDW_UPDATENOW); break; case 2: RedrawWindow(q, NULL, 0, RDW_INVALIDATE | RDW_ERASE | RDW_ERASENOW); break; case 3: dc = GetDC(q); { RECT a = {0, 0, 500, 500}; FillRect(dc, &a, GetStockObject(BLACK_BRUSH)); } ReleaseDC(q, dc); ValidateRect(q, NULL); break; case 4: SendMessageW(q, TBM_SETRANGE, TRUE, MAKELONG(0, 10)); break; case 5: SendMessageW(q, TBM_SETPOS, TRUE, 3); break; case 6: SendMessageW(q, WM_SETFOCUS, 0, 0); break; default: UpdateWindow(q); }
        printf(" dirty %d %d |", GetUpdateRect(w, NULL, FALSE), GetUpdateRect(q, NULL, FALSE)); pump(); say = 0;
        dc = GetDC(w); for (k = 0; k < 110; k++) { COLORREF x = GetPixel(dc, 15 + k, 22); if (!x) black++; if (x != RGB(255, 255, 255)) other++; } ReleaseDC(w, dc); printf(" black %s, seen %s\n", black > 90 ? "yes" : "no", other ? "yes" : "no"); DestroyWindow(w); pump();
    }
    return 0;
}
