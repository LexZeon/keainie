// SPDX-License-Identifier: MIT
/* 微软 GetDCEx、WM_NCPAINT、GetRandomRgn、SaveDC。接 chromium/xdraw 的 dcx_region。
   不查已经交给系统的区域句柄。另取一个普通 DC，看刚才哪些点真的变白。
   库：-lgdi32 -luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>

static int watch, hits;
static HRGN kept;

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (watch && msg == WM_NCPAINT && wp > 1) {
        RECT win, box, clip;
        int kind = GetRgnBox((HRGN)wp, &box);
        GetWindowRect(w, &win);
        HDC dc = GetDCEx(w, (HRGN)wp, DCX_WINDOW | DCX_INTERSECTRGN);
        if (!dc) return 0;
        OffsetRect(&box, -win.left, -win.top);
        int actual = GetClipBox(dc, &clip);
        printf("DCX/frame\t%d %ld,%ld,%ld,%ld same=%d\n", kind, box.left, box.top, box.right, box.bottom,
               actual == kind && EqualRect(&box, &clip));
        /* 在 WM_NCPAINT 返回前反复建、删别的区域。留到返回后用的那一个不能被系统一起收走。 */
        for (int i = 0; i < 255; ++i) {
            if (kept) DeleteObject(kept);
            kept = CreateRectRgn(3, 4, 5, 6);
        }
        ReleaseDC(w, dc);
        hits++;
        return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static HWND make(HWND parent, int x, int y, DWORD style)
{
    HWND w = CreateWindowW(L"dcx", L"", (parent ? WS_CHILD : WS_POPUP) | WS_VISIBLE | style,
                           x, y, 200, 120, parent, NULL, GetModuleHandleW(NULL), NULL);
    if (w) UpdateWindow(w);
    return w;
}

static void outside(HWND w)
{
    HRGN area = CreateRectRgn(0, 0, 7, 9);
    HDC dc = GetDCEx(w, area, DCX_CACHE | DCX_INTERSECTRGN);
    RECT box = {0};
    int kind = GetClipBox(dc, &box);
    printf("DCX/outside\tdc=%d box=%d %ld,%ld,%ld,%ld first=%08lx\n",
           dc != NULL, kind, box.left, box.top, box.right, box.bottom, GetPixel(dc, 5, 5));
    if (dc) ReleaseDC(w, dc);
    else DeleteObject(area);
}

/* 拿着 DC 平移窗口。原屏幕位置和原客户区位置还各能不能画？ */
static void moved(HWND w, DWORD flag)
{
    POINT at = {0, 0};
    ClientToScreen(w, &at);
    HRGN area = CreateRectRgn(at.x + 50, at.y + 10, at.x + 60, at.y + 20);
    HDC dc = GetDCEx(w, area, DCX_CACHE | flag);
    UINT flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE;
    if (!dc) {
        DeleteObject(area);
        return;
    }
    int ok = SetWindowPos(w, NULL, at.x + 30, at.y, 0, 0, flags);
    RECT box = {0};
    int kind = GetClipBox(dc, &box);
    printf("DCX/move_%lx\tok=%d box=%d %ld,%ld,%ld,%ld screen=%d client=%d\n",
           flag, ok, kind, box.left, box.top, box.right, box.bottom, !!PtVisible(dc, 25, 15), !!PtVisible(dc, 55, 15));
    ReleaseDC(w, dc);
    SetWindowPos(w, NULL, at.x, at.y, 0, 0, flags);
}

static void check(HWND w, const char *name, DWORD flags, int shape)
{
    POINT o = {0, 0};
    RECT r, box = {0};
    int n = 0, live = 0, sys = 0, white = 0, bad = 0;
    HRGN area = CreateRectRgn(1, 2, 13, 10), hole = CreateRectRgn(4, 4, 8, 7);
    if (shape == 1) CombineRgn(area, area, hole, RGN_DIFF);
    if (shape == 2) SetRectRgn(area, 0, 0, 0, 0);
    if (flags & DCX_WINDOW) {
        GetWindowRect(w, &r);
        o.x = r.left;
        o.y = r.top;
    } else ClientToScreen(w, &o);
    OffsetRgn(area, o.x, o.y);
    HDC plain = (flags & DCX_WINDOW) ? GetWindowDC(w) : GetDC(w);
    PatBlt(plain, 0, 0, 16, 12, BLACKNESS);
    HDC dc = GetDCEx(w, area, flags | DCX_CACHE);
    if (!dc) {
        printf("DCX/%s_%lx_%d\tfailed %lu\n", name, flags, shape, GetLastError());
        DeleteObject(area);
        DeleteObject(hole);
        ReleaseDC(w, plain);
        return;
    }
    if (!(flags & (DCX_INTERSECTRGN | DCX_EXCLUDERGN))) DeleteObject(area);
    int app = GetClipRgn(dc, hole);
    int saved = SaveDC(dc);
    IntersectClipRect(dc, 0, 0, 1, 1);
    int restored = RestoreDC(dc, saved);
    SelectClipRgn(dc, NULL);
    int kind = GetClipBox(dc, &box);
    int got = GetRandomRgn(dc, hole, SYSRGN);
    PatBlt(dc, 0, 0, 16, 12, WHITENESS);
    GdiFlush();
    for (int y = 0; y < 12; ++y) for (int x = 0; x < 16; ++x) {
        int in = shape != 2 && 1 <= x && x < 13 && 2 <= y && y < 10 &&
                 !(shape == 1 && 4 <= x && x < 8 && 4 <= y && y < 7);
        int want = (flags & DCX_INTERSECTRGN) ? in : (flags & DCX_EXCLUDERGN) ? !in : 1;
        int v = !!PtVisible(dc, x, y);
        int s = got == 1 && PtInRegion(hole, o.x + x, o.y + y);
        int p = GetPixel(plain, x, y) == RGB(255, 255, 255);
        live += v;
        sys += s;
        white += p;
        n += want;
        bad += v != want || s != want || p != want;
    }
    printf("DCX/%s_%lx_%d\tbox=%d %ld,%ld,%ld,%ld app=%d restore=%d want=%d visible=%d sys=%d white=%d bad=%d\n",
           name, flags, shape, kind, box.left, box.top, box.right, box.bottom, app, restored, n, live, sys, white, bad);
    ReleaseDC(w, dc);
    ReleaseDC(w, plain);
    DeleteObject(hole);
}

int main(void)
{
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = proc;
    wc.lpszClassName = L"dcx";
    wc.hInstance = GetModuleHandleW(NULL);
    if (!RegisterClassW(&wc)) return 1;
    HWND top = make(NULL, 100, 100, 0);
    if (!top) return 2;
    outside(top);
    HWND child = make(top, 32, 24, WS_BORDER);
    if (!child) return 3;
    for (int target = 0; target < 3; ++target) {
        HWND w = target ? child : top;
        const char *name = target == 0 ? "top" : target == 1 ? "child" : "window";
        DWORD base = target == 2 ? DCX_WINDOW : 0;
        check(w, name, base, 1);
        for (int shape = 0; shape < 3; ++shape) {
            check(w, name, base | DCX_INTERSECTRGN, shape);
            check(w, name, base | DCX_EXCLUDERGN, shape);
        }
    }
    RECT part = {-1, -1, 20, 12};
    watch = 1;
    RedrawWindow(child, &part, NULL, RDW_FRAME | RDW_INVALIDATE | RDW_UPDATENOW);
    watch = 0;
    printf("DCX/end\tframe=%d kept=%d\n", hits, kept && PtInRegion(kept, 3, 4));
    if (kept) DeleteObject(kept);
    moved(top, DCX_INTERSECTRGN);
    moved(top, DCX_EXCLUDERGN);
    DestroyWindow(top);
    return 0;
}
