/* SPDX-License-Identifier: MIT
 * 微软 BeginPaint、WM_ERASEBKGND、Class and Private Device Contexts。擦背景时在 wParam 那个 DC 上改的颜色、字体、
 * 原点、裁剪，BeginPaint 答的 DC 里还在不在；放掉再领是不是干净的。类 DC（CS_CLASSDC）几扇窗口同时拿着时画到谁身上。
 * 只看自己的窗口，不等输入。链接 -lgdi32 -luser32。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HDC erased;
static int messing;

static void state(const char *name, HDC dc)
{
    POINT p = {0};
    RECT box = {0};
    GetViewportOrgEx(dc, &p);
    int kind = GetClipBox(dc, &box);
    printf(" %s:color=%06lx mode=%d font=%d brush=%d org=%ld,%ld clip=%d:%ld,%ld,%ld,%ld", name, GetTextColor(dc), GetBkMode(dc),
           GetCurrentObject(dc, OBJ_FONT) == GetStockObject(ANSI_FIXED_FONT),
           GetCurrentObject(dc, OBJ_BRUSH) == GetStockObject(BLACK_BRUSH), p.x, p.y, kind, box.left, box.top, box.right, box.bottom);
}

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_ERASEBKGND) {
        HDC dc = erased = (HDC)wp;
        if (messing) {
            SetTextColor(dc, 0x123456);
            SetBkMode(dc, TRANSPARENT);
            SelectObject(dc, GetStockObject(ANSI_FIXED_FONT));
            SelectObject(dc, GetStockObject(BLACK_BRUSH));
        }
        if (messing > 1) {
            SaveDC(dc);
            SetViewportOrgEx(dc, 3, 4, NULL);
            IntersectClipRect(dc, 0, 0, 30, 20);
        }
        return 1;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

int main(void)
{
    static const struct { UINT style; const char *name; } kinds[] = {{0, "common"}, {CS_OWNDC, "own"}, {CS_CLASSDC, "class"}};
    for (int k = 0; k < 3; ++k) {
        WNDCLASSW cls = {.style = kinds[k].style, .lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"erase-dc"};
        PAINTSTRUCT ps;
        RegisterClassW(&cls);
        HWND a = CreateWindowW(cls.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 20, 20, 96, 80, NULL, NULL, cls.hInstance, NULL);
        HWND b = CreateWindowW(cls.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 140, 20, 96, 80, NULL, NULL, cls.hInstance, NULL);
        HWND kid = CreateWindowW(cls.lpszClassName, L"", WS_CHILD | WS_VISIBLE, 10, 10, 40, 30, a, NULL, cls.hInstance, NULL);
        UpdateWindow(a);
        ValidateRect(a, NULL); ValidateRect(b, NULL); ValidateRect(kid, NULL);
        for (messing = 1; messing <= 2; ++messing) {
            InvalidateRect(a, NULL, TRUE);
            erased = NULL;
            HDC dc = BeginPaint(a, &ps);
            printf("EraseDc/%s_%d\tsame=%d", kinds[k].name, messing, dc == erased);
            state("paint", dc);
            printf(" restore=%d", RestoreDC(dc, 1));
            EndPaint(a, &ps);
            dc = GetDC(a);
            state("next", dc);
            SetTextColor(dc, 0); SetBkMode(dc, OPAQUE); SetViewportOrgEx(dc, 0, 0, NULL); SelectClipRgn(dc, NULL);
            SelectObject(dc, GetStockObject(SYSTEM_FONT)); SelectObject(dc, GetStockObject(WHITE_BRUSH));
            ReleaseDC(a, dc);
            putchar('\n');
        }
        messing = 0;
        /* 同时拿着 */
        HDC one = GetDC(a), two = GetDC(b), three = GetDC(kid), again = GetDC(a);
        printf("EraseDc/%s_held\tsame=%d%d%d from=%d%d%d%d", kinds[k].name, one == two, one == three, one == again,
               WindowFromDC(one) == a, WindowFromDC(two) == b, WindowFromDC(three) == kid, WindowFromDC(again) == a);
        SetTextColor(one, 0xabcdef);
        printf(" color=%06lx,%06lx,%06lx", GetTextColor(two), GetTextColor(three), GetTextColor(again));
        printf(" release=%d", ReleaseDC(a, again));
        printf("%d", ReleaseDC(kid, three));
        printf("%d", ReleaseDC(b, two));
        printf(" left=%d%d", WindowFromDC(one) == a, GetTextColor(one) == 0xabcdef);
        printf(" last=%d", ReleaseDC(a, one));
        putchar('\n');
        /* 画着父窗口时去领子窗口的 */
        InvalidateRect(a, NULL, TRUE);
        HDC paint = BeginPaint(a, &ps), inner = GetDC(kid);
        RECT outer = {0}, inside = {0};
        GetClipBox(inner, &inside);
        int from = WindowFromDC(inner) == kid;
        ReleaseDC(kid, inner);
        GetClipBox(paint, &outer);
        printf("EraseDc/%s_nested\tsame=%d kid=%d,%ld,%ld,%ld,%ld from=%d back=%ld,%ld,%ld,%ld\n", kinds[k].name, paint == inner, from,
               inside.left, inside.top, inside.right, inside.bottom, WindowFromDC(paint) == a, outer.left, outer.top, outer.right, outer.bottom);
        EndPaint(a, &ps);
        DestroyWindow(a); DestroyWindow(b);
        UnregisterClassW(cls.lpszClassName, cls.hInstance);
    }
    return 0;
}
