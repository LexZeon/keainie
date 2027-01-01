/* 父窗口没画过时一个接一个开看得见的子窗口、开一个就让它画一个：前一个还在不在 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
static int say; static WNDPROC old_bar;
static LRESULT CALLBACK parent(HWND w, UINT m, WPARAM wp, LPARAM lp) { if (say && m == WM_ERASEBKGND) { RECT r; GetClipBox((HDC)wp, &r); printf(" P-erase %ld-%ld", r.left, r.right); } if (say && m == WM_PAINT) { RECT u; GetUpdateRect(w, &u, FALSE); printf(" P-paint %ld-%ld", u.left, u.right); } if (say && m == WM_PARENTNOTIFY) printf(" P-notify"); return DefWindowProcW(w, m, wp, lp); }
static LRESULT CALLBACK child(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    PAINTSTRUCT ps; char k = (char)('A' + GetWindowLongW(w, GWL_ID)); if (say && m == WM_ERASEBKGND) printf(" %c-erase", k); if (say && m == WM_NCPAINT) printf(" %c-frame", k);
    if (m == WM_PAINT) { HDC dc; RECT r; if (say) printf(" %c-paint", k); dc = BeginPaint(w, &ps); GetClientRect(w, &r); FillRect(dc, &r, GetStockObject(BLACK_BRUSH)); EndPaint(w, &ps); return 0; }
    return DefWindowProcW(w, m, wp, lp);
}
static LRESULT CALLBACK bar(HWND w, UINT m, WPARAM wp, LPARAM lp) { char k = (char)('A' + GetWindowLongW(w, GWL_ID)); if (m == WM_PAINT && say) printf(" %c-paint", k); if (m == WM_ERASEBKGND && say) printf(" %c-erase", k); return CallWindowProcW(old_bar, w, m, wp, lp); }
static void pump(void) { MSG m; int i; for (i = 0; i < 60; i++) { if (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); else break; } }
int main(void)
{
    static const char *const n[] = {"plain, update", "plain, left alone", "slider, range", "slider, range twice", "slider, left alone", "plain, parent painted first", "slider, parent painted first", "plain, hidden then shown", "plain, moved", "plain, parent shown last", "slider, parent shown last"};
    WNDCLASSW c = {0}; int i, k, j; INITCOMMONCONTROLSEX icc = {sizeof(icc), ICC_BAR_CLASSES};
    setvbuf(stdout, NULL, _IONBF, 0); InitCommonControlsEx(&icc);
    c.hInstance = GetModuleHandleW(NULL); c.lpfnWndProc = parent; c.hbrBackground = GetStockObject(WHITE_BRUSH); c.lpszClassName = L"two"; RegisterClassW(&c); c.lpfnWndProc = child; c.lpszClassName = L"kid"; c.hbrBackground = GetStockObject(GRAY_BRUSH); RegisterClassW(&c);
    for (i = 0; i < 11; i++) {
        int isbar = i == 2 || i == 3 || i == 4 || i == 6 || i == 10; HWND w, q[3]; HDC dc;
        say = 1; printf("%s:", n[i]); w = CreateWindowExW(0, L"two", L"a", WS_OVERLAPPEDWINDOW | (i >= 9 ? 0 : WS_VISIBLE), 40, 40, 500, 220, 0, 0, c.hInstance, 0);
        if (i == 5 || i == 6) pump();
        for (k = 0; k < 3; k++) {
            printf(" | %c", 'A' + k); q[k] = CreateWindowExW(0, isbar ? TRACKBAR_CLASSW : L"kid", L"", WS_CHILD | (i == 7 ? 0 : WS_VISIBLE), 10 + 130 * k, 10, 120, 40, w, (HMENU)(INT_PTR)k, c.hInstance, 0);
            if (isbar) old_bar = (WNDPROC)SetWindowLongPtrW(q[k], GWLP_WNDPROC, (LONG_PTR)bar);
            if (i == 7) ShowWindow(q[k], SW_SHOW); if (i == 8) SetWindowPos(q[k], 0, 12 + 130 * k, 12, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
            if (isbar && i != 4) SendMessageW(q[k], TBM_SETRANGE, TRUE, MAKELONG(0, 10)); if (i == 3) SendMessageW(q[k], TBM_SETRANGE, TRUE, MAKELONG(0, 12)); if (!isbar && i != 1) UpdateWindow(q[k]);
        }
        printf(" | then"); if (i >= 9) ShowWindow(w, SW_SHOW); pump(); say = 0; printf(" | seen");
        dc = GetDC(w); for (k = 0; k < 3; k++) { int other = 0; for (j = 0; j < 100; j++) if (GetPixel(dc, 20 + 130 * k + j, isbar ? 20 : 30) != RGB(255, 255, 255)) other++; printf(" %s", other ? "yes" : "no"); } ReleaseDC(w, dc); printf("\n"); DestroyWindow(w); pump();
    }
    return 0;
}
