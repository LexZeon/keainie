/* 标题栏自己画的窗口（火狐、Chrome、VS Code 这类）：WM_NCCALCSIZE 把客户区留到窗口顶上，DefWindowProc 的 WM_NCPAINT 不许画到客户区里 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
static int mode;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_NCCALCSIZE && wp) {
        NCCALCSIZE_PARAMS *p = (void *)lp; RECT r = p->rgrc[0];
        LRESULT l = DefWindowProcW(w, m, wp, lp);
        if (mode & 1) p->rgrc[0].top = r.top;      /* 顶上不留，左右下照旧 */
        return l;
    }
    if (m == WM_PAINT) {
        PAINTSTRUCT ps; HDC dc = BeginPaint(w, &ps); RECT r; HBRUSH b = CreateSolidBrush(RGB(10, 200, 30));
        GetClientRect(w, &r); FillRect(dc, &r, b); DeleteObject(b); EndPaint(w, &ps); return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}
static void pump(void) { MSG m; DWORD end = GetTickCount() + 400; while (GetTickCount() < end) { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(10); } }
int main(int argc, char **argv)
{
    WNDCLASSW c = { 0 }; HWND w; RECT r, k; POINT o = { 0, 0 }; HDC dc; int i;
    c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(0); c.lpszClassName = L"nccalc"; RegisterClassW(&c);
    for (mode = 0; mode < 2; mode++) {
        w = CreateWindowExW(0, L"nccalc", L"x", WS_OVERLAPPEDWINDOW, 100, 100, 400, 300, 0, 0, c.hInstance, 0);
        SetWindowPos(w, 0, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        ShowWindow(w, SW_SHOWNOACTIVATE); UpdateWindow(w); pump();
        GetWindowRect(w, &r); GetClientRect(w, &k); ClientToScreen(w, &o);
        printf("答 mode%d_rects 窗=%ld,%ld 客户=%ldx%ld 在=%ld,%ld\n", mode, r.right - r.left, r.bottom - r.top, k.right, k.bottom, o.x - r.left, o.y - r.top);
        /* 客户区顶上几行，从窗口的 DC 看：是不是自己画的颜色 */
        for (i = 0; i < 2; i++) {
            dc = i ? GetWindowDC(w) : GetDC(w);
            { int dx = i ? o.x - r.left : 0, dy = i ? o.y - r.top : 0;
              printf("答 mode%d_dc%d 上=%06lx 四行=%06lx 三十=%06lx 中=%06lx\n", mode, i, GetPixel(dc, dx + 50, dy), GetPixel(dc, dx + 50, dy + 4), GetPixel(dc, dx + 50, dy + 30), GetPixel(dc, dx + 150, dy + 100)); }
            ReleaseDC(w, dc);
        }
        /* 再叫一次画框，看盖不盖 */
        RedrawWindow(w, 0, 0, RDW_FRAME | RDW_INVALIDATE | RDW_UPDATENOW); SendMessageW(w, WM_NCACTIVATE, 0, 0); SendMessageW(w, WM_NCACTIVATE, 1, 0); SetWindowTextW(w, L"y");
        dc = GetDC(w); printf("答 mode%d_after 上=%06lx 四行=%06lx 三十=%06lx\n", mode, GetPixel(dc, 50, 0), GetPixel(dc, 50, 4), GetPixel(dc, 50, 30)); ReleaseDC(w, dc);
        if (argc > 1) Sleep(atoi(argv[1]));
        DestroyWindow(w); o.x = o.y = 0;
    }
    return 0;
}
