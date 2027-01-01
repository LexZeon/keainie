/* 子窗口画过（或 ValidateRect 掉）以后，外面几层要重画的还剩哪块 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
static int step; static RECT part;
static void rgn(const char *n, HWND w)
{
    HRGN r = CreateRectRgn(0, 0, 0, 0); char buf[4096]; RGNDATA *d = (RGNDATA *)buf; unsigned i; int k = GetUpdateRgn(w, r, FALSE);
    printf(" %s:", n); if (k == NULLREGION) printf(" none"); else if (GetRegionData(r, sizeof(buf), d)) { const RECT *q = (const RECT *)d->Buffer; for (i = 0; i < d->rdh.nCount; i++) printf(" (%ld,%ld %ld,%ld)", q[i].left, q[i].top, q[i].right, q[i].bottom); } DeleteObject(r);
}
static LRESULT CALLBACK quiet(HWND w, UINT m, WPARAM wp, LPARAM lp) { if (m == WM_ERASEBKGND) return 1; return DefWindowProcW(w, m, wp, lp); }
static LRESULT CALLBACK kid(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    PAINTSTRUCT ps; if (m == WM_ERASEBKGND) return 1;
    if (m == WM_APP) { switch (step) {
        case 0: BeginPaint(w, &ps); printf(" ps %ld,%ld %ld,%ld", ps.rcPaint.left, ps.rcPaint.top, ps.rcPaint.right, ps.rcPaint.bottom); EndPaint(w, &ps); break;
        case 1: ValidateRect(w, NULL); break; case 2: ValidateRect(w, &part); break; case 3: RedrawWindow(w, NULL, 0, RDW_VALIDATE); break; case 4: RedrawWindow(w, NULL, 0, RDW_VALIDATE | RDW_NOCHILDREN); break;
        case 5: UpdateWindow(w); break; case 6: { HRGN r = CreateRectRgnIndirect(&part); ValidateRgn(w, r); DeleteObject(r); break; } case 7: DefWindowProcW(w, WM_PAINT, 0, 0); break; case 8: { RECT r; GetUpdateRect(w, &r, TRUE); break; } case 9: { HDC dc = GetDC(w); ReleaseDC(w, dc); break; } } return 0; }
    return DefWindowProcW(w, m, wp, lp);
}
static HWND make(const WCHAR *c, DWORD st, DWORD ex, int x, int y, int cx, int cy, HWND p) { return CreateWindowExW(ex, c, L"", st, x, y, cx, cy, p, 0, GetModuleHandleW(NULL), 0); }
/* 第二段：外层单独欠着（RDW_NOCHILDREN），子窗口欠多少、怎么叫它画 */
static HWND now_top, now_kid, now_in; static int now_how;
static LRESULT CALLBACK nowp(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    PAINTSTRUCT ps; const char *n = w == now_top ? "top" : w == now_kid ? "kid" : "in";
    if (m == WM_ERASEBKGND) return 1;
    if (m == WM_PAINT && step) { printf(" | %s paints", n); rgn("top", now_top); rgn("kid", now_kid); if (now_how == 1 && w == now_kid) return 0; BeginPaint(w, &ps); rgn("then top", now_top); EndPaint(w, &ps); return 0; }
    return DefWindowProcW(w, m, wp, lp);
}
static void now(void)
{
    static const char *const ops[] = {"update", "update, never validated", "redraw now", "redraw whole now", "redraw part now", "redraw now, no children", "redraw all children now", "erase now", "internal now", "update the top", "update the inner", "draw twice", "move now", "show now", "redraw frame now"};
    static const char *const cs[] = {"whole", "part", "nothing", "inner only", "see-through", "frame", "layered", "hidden below", "parent part"};
    int i, k; RECT r, q = {10, 10, 50, 30};
    for (i = 0; i < 9; i++) for (k = 0; k < 15; k++) {
        HWND sib = 0; step = 0; now_how = k;
        now_top = make(L"nowp", WS_POPUP | WS_VISIBLE, 0, 40, 40, 300, 200, 0); now_kid = make(L"nowp", WS_CHILD | (k == 13 ? 0 : WS_VISIBLE), (i == 4 ? WS_EX_TRANSPARENT : 0) | (i == 5 ? WS_EX_CLIENTEDGE : 0) | (i == 6 ? WS_EX_LAYERED : 0), 20, 20, 100, 60, now_top); if (i == 6) SetLayeredWindowAttributes(now_kid, 0, 128, LWA_ALPHA); now_in = make(L"nowp", WS_CHILD | WS_VISIBLE, 0, 60, 30, 30, 20, now_kid);
        if (i == 7) { sib = make(L"quiet", WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 0, 0, 0, 200, 150, now_top); SetWindowLongW(now_kid, GWL_STYLE, GetWindowLongW(now_kid, GWL_STYLE) | WS_CLIPSIBLINGS); SetWindowPos(sib, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); ValidateRect(sib, NULL); }
        ValidateRect(now_top, NULL); ValidateRect(now_kid, NULL); ValidateRect(now_in, NULL); SetRect(&r, 30, 30, 150, 50);
        RedrawWindow(now_top, i == 8 ? &r : NULL, 0, RDW_INVALIDATE | RDW_NOCHILDREN); if (i != 2 && i != 3) RedrawWindow(now_kid, i == 1 ? &q : NULL, 0, RDW_INVALIDATE | RDW_NOCHILDREN | (i == 5 ? RDW_FRAME : 0)); if (i == 3) InvalidateRect(now_in, NULL, FALSE);
        printf("%s, %s:", cs[i], ops[k]); rgn("top", now_top); rgn("kid", now_kid); rgn("in", now_in); step = 1;
        switch (k) { case 0: case 1: UpdateWindow(now_kid); break; case 2: RedrawWindow(now_kid, NULL, 0, RDW_UPDATENOW); break; case 3: RedrawWindow(now_kid, NULL, 0, RDW_INVALIDATE | RDW_UPDATENOW); break; case 4: RedrawWindow(now_kid, &q, 0, RDW_INVALIDATE | RDW_UPDATENOW); break; case 5: RedrawWindow(now_kid, NULL, 0, RDW_UPDATENOW | RDW_NOCHILDREN); break; case 6: RedrawWindow(now_kid, NULL, 0, RDW_UPDATENOW | RDW_ALLCHILDREN); break; case 7: RedrawWindow(now_kid, NULL, 0, RDW_INVALIDATE | RDW_ERASE | RDW_ERASENOW); break;
        case 8: RedrawWindow(now_kid, NULL, 0, RDW_INTERNALPAINT | RDW_UPDATENOW); break; case 9: UpdateWindow(now_top); break; case 10: UpdateWindow(now_in); break; case 11: UpdateWindow(now_kid); InvalidateRect(now_kid, &q, FALSE); UpdateWindow(now_kid); break; case 12: MoveWindow(now_kid, 30, 30, 100, 60, TRUE); UpdateWindow(now_kid); break; case 13: ShowWindow(now_kid, SW_SHOW); UpdateWindow(now_kid); break; case 14: RedrawWindow(now_kid, NULL, 0, RDW_INVALIDATE | RDW_FRAME | RDW_UPDATENOW); break; }
        step = 0; printf(" | left"); rgn("top", now_top); rgn("kid", now_kid); rgn("in", now_in); printf("\n"); DestroyWindow(now_top);
    }
}
static HWND th_parent, th_kid; static HANDLE ready, done;
static DWORD WINAPI other(void *p) { MSG m; th_kid = make(L"kid", WS_CHILD | WS_VISIBLE, 0, 20, 20, 100, 60, th_parent); ValidateRect(th_kid, NULL); SetEvent(ready); while (GetMessageW(&m, 0, 0, 0)) DispatchMessageW(&m); SetEvent(done); return 0; }
int main(int argc, char **argv)
{
    static const char *const ops[] = {"paint", "validate", "validate part", "redraw validate", "redraw validate no children", "update", "validate region", "default paint", "get update rect", "get dc"};
    static const char *const cs[] = {"plain", "frame", "part dirty", "clean", "parent clips", "half outside", "covered by a sibling", "covered, clips", "deep", "deep, middle clips", "deep, outer clips", "deep, middle clean", "shaped", "parent part dirty", "parent erase", "has a child", "other thread", "covers a sibling", "top layered"};
    WNDCLASSW c = {0}; int i, k; setvbuf(stdout, NULL, _IONBF, 0);
    c.hInstance = GetModuleHandleW(NULL); c.lpfnWndProc = quiet; c.lpszClassName = L"quiet"; RegisterClassW(&c); c.lpfnWndProc = kid; c.lpszClassName = L"kid"; RegisterClassW(&c); c.lpfnWndProc = nowp; c.lpszClassName = L"nowp"; RegisterClassW(&c);
    if (argc > 1) { now(); return 0; }
    for (i = 0; i < 19; i++) for (k = 0; k < 10; k++) {
        HWND top, mid = 0, q, sib = 0, in = 0; DWORD pst = i == 4 ? WS_CLIPCHILDREN : 0; RECT r;
        HANDLE t = 0; DWORD id = 0;
        if (k > 2 && i > 3 && k != 5) continue;
        top = make(L"quiet", WS_POPUP | WS_VISIBLE | (i == 10 ? WS_CLIPCHILDREN : 0) | pst, i == 18 ? WS_EX_LAYERED : 0, 40, 40, 300, 200, 0); if (i == 18) SetLayeredWindowAttributes(top, 0, 255, LWA_ALPHA);
        if (i >= 8 && i <= 11) mid = make(L"quiet", WS_CHILD | WS_VISIBLE | (i == 9 ? WS_CLIPCHILDREN : 0), 0, 10, 10, 200, 150, top);
        if (i == 16) { th_parent = top; ready = CreateEventW(0, 0, 0, 0); done = CreateEventW(0, 0, 0, 0); t = CreateThread(0, 0, other, 0, 0, &id); while (MsgWaitForMultipleObjects(1, &ready, FALSE, 5000, QS_SENDMESSAGE) == 1) { MSG m; PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE); } q = th_kid; }
        else q = make(L"kid", WS_CHILD | WS_VISIBLE | (i == 7 ? WS_CLIPSIBLINGS : 0), i == 1 ? WS_EX_CLIENTEDGE : 0, i == 5 ? 250 : 20, 20, 100, 60, mid ? mid : top);
        if (i == 6 || i == 7 || i == 17) { sib = make(L"quiet", WS_CHILD | WS_VISIBLE | (i == 7 ? WS_CLIPSIBLINGS : 0), 0, 60, 40, 100, 80, top); SetWindowPos(sib, i == 17 ? HWND_BOTTOM : HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
        if (i == 12) SetWindowRgn(q, CreateEllipticRgn(0, 0, 9, 9), FALSE); if (i == 15) in = make(L"quiet", WS_CHILD | WS_VISIBLE, 0, 10, 10, 30, 30, q);
        RedrawWindow(top, NULL, 0, RDW_VALIDATE | RDW_ALLCHILDREN | RDW_NOERASE | RDW_NOFRAME); if (mid) ValidateRect(mid, NULL); ValidateRect(q, NULL); if (sib) ValidateRect(sib, NULL); if (in) ValidateRect(in, NULL);
        if (i == 13) { SetRect(&r, 30, 30, 150, 50); InvalidateRect(top, &r, FALSE); } else InvalidateRect(top, NULL, i == 14); if (mid && i != 11) InvalidateRect(mid, NULL, FALSE);
        if (i == 2) { SetRect(&r, 10, 10, 50, 30); InvalidateRect(q, &r, FALSE); } else if (i != 3) InvalidateRect(q, NULL, FALSE); if (sib) InvalidateRect(sib, NULL, FALSE); if (in) InvalidateRect(in, NULL, FALSE);
        SetRect(&part, 5, 5, 40, 25); printf("%s, %s:", cs[i], ops[k]); step = k; SendMessageW(q, WM_APP, 0, 0);
        rgn("top", top); if (mid) rgn("mid", mid); rgn("kid", q); if (sib) rgn("sib", sib); if (in) rgn("in", in); printf("\n");
        if (t) { PostThreadMessageW(id, WM_QUIT, 0, 0); while (MsgWaitForMultipleObjects(1, &done, FALSE, 5000, QS_SENDMESSAGE) == 1) { MSG m; PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE); } CloseHandle(t); }
        DestroyWindow(top);
    }
    return 0;
}
