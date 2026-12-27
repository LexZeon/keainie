// SPDX-License-Identifier: MIT
// Learn「WM_PAINT」「RedrawWindow」：RDW_INTERNALPAINT 没有更新区时不必 BeginPaint，只该来一次。
// 问真 Windows：同一个窗口取走消息但不画，内部重画和有更新区的重画各来几次？
// gcc -O2 taskpaint.c -o taskpaint.exe -luser32
#include <windows.h>
#include <stdio.h>

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_GETMINMAXINFO)
    {
        ((MINMAXINFO *)b)->ptMaxTrackSize.y = 100000;
        return 0;
    }
    if (m == WM_PAINT && !GetUpdateRect(w, NULL, FALSE)) return 0;
    return DefWindowProcW(w, m, a, b);
}

static void check(HWND w, int h, int flags, UINT redraw)
{
    MSG m;
    int seen = 0, count = 0;
    RedrawWindow(w, NULL, NULL, RDW_VALIDATE | RDW_NOFRAME | RDW_NOINTERNALPAINT);
    RedrawWindow(w, NULL, NULL, redraw);
    for (int i = 0; i < 2; i++) seen += !!PeekMessageW(&m, w, WM_PAINT, WM_PAINT, PM_NOREMOVE);
    // 只取走，不派发。带更新区的仍要画，给它一次 DispatchMessage 后就该停。
    while (count < 64 && PeekMessageW(&m, w, WM_PAINT, WM_PAINT, PM_REMOVE))
    {
        count++;
        if (count >= 2 || !(redraw & RDW_INVALIDATE)) DispatchMessageW(&m);
    }
    printf("%d/%d/%u\tseen=%d paint=%d pending=%d\n", h, flags, redraw, seen, count, GetUpdateRect(w, NULL, FALSE));
}

int main(void)
{
    const int heights[] = {300, 13413, 40000};
    WNDCLASSW cls = {0};
    cls.lpfnWndProc = proc;
    cls.hInstance = GetModuleHandleW(NULL);
    cls.lpszClassName = L"PaintProbe";
    if (!RegisterClassW(&cls)) return 1;
    for (unsigned k = 0; k < ARRAYSIZE(heights); k++) for (int i = 0; i < 8; i++)
    {
        int h = heights[k];
        RECT r;
        HWND owner = NULL, w;
        DWORD style = WS_POPUP | WS_VISIBLE | ((i & 1) ? WS_CAPTION : 0) | ((i & 2) ? WS_VSCROLL : 0);
        if (i & 4)
        {
            owner = CreateWindowW(cls.lpszClassName, NULL, WS_POPUP, 0, 0, 200, 200, NULL, NULL, NULL, NULL);
            if (!owner || !DestroyWindow(owner)) return 1;
        }
        w = CreateWindowW(cls.lpszClassName, L"Probe", style, 0, (720-h)/2, 587, h, owner, NULL, NULL, NULL);
        if (!w) { printf("%d/%d/create\tfailed %lu\n", h, i, GetLastError()); continue; }
        GetWindowRect(w, &r);
        printf("%d/%d/size\t%ld %ld\n", h, i, r.right-r.left, r.bottom-r.top);
        UpdateWindow(w);
        check(w, h, i, RDW_INTERNALPAINT);
        check(w, h, i, RDW_INVALIDATE);
        check(w, h, i, RDW_INTERNALPAINT | RDW_INVALIDATE);
        DestroyWindow(w);
    }
    puts("END");
    return 0;
}
