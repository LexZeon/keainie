// SPDX-License-Identifier: MIT
/* 接 movepaint.c 的 clean_calc100、200、300。文档 WM_NCCALCSIZE、
 * NCCALCSIZE_PARAMS、SetWindowPos。问子窗口坐标真的变了，还是只有重画区挪了。
 * 库 -luser32 -lgdi32。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static UINT answer, custom;
static int record;

static void box(RECT r)
{
    printf(" %ld,%ld,%ld,%ld", r.left, r.top, r.right, r.bottom);
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    LRESULT result = DefWindowProcW(h, m, w, l);
    if (m == WM_NCCALCSIZE && w && record) {
        NCCALCSIZE_PARAMS *p = (NCCALCSIZE_PARAMS *)l;
        // 文档 NCCALCSIZE_PARAMS：后两个矩形分别给保留部分的目标和来源。
        if (custom == 4 || custom == 5) {
            p->rgrc[1] = p->rgrc[2];
            OffsetRect(&p->rgrc[1], 4, 2);
        }
        if (custom == 6) p->rgrc[0].left += 2;
        printf(" calc");
        for (int i = 0; i < 3; ++i) box(p->rgrc[i]);
        return answer;
    }
    return result;
}

static void readback(HWND parent, HWND child)
{
    RECT screen, update, client;
    if (!GetWindowRect(child, &screen) || !GetClientRect(parent, &client)) {
        printf(" failed %lu", GetLastError());
        return;
    }
    printf(" screen");
    box(screen);
    MapWindowPoints(NULL, parent, (POINT *)&screen, 2);
    printf(" relative");
    box(screen);
    printf(" parent");
    box(client);
    if (GetUpdateRect(child, &update, FALSE)) {
        printf(" pending");
        box(update);
    }
}

/* 接真机 MovePaint/clean_calc200_wider。原卷涂的是整块同色，另画单点分清
 * 保留的像素是否和子窗一起走，第二次再改宽看偏移会不会累加。 */
static int detail(HWND p, HWND child)
{
    RECT r;
    HRGN region = CreateRectRgn(0, 0, 0, 0);
    if (!region) return 5;
    int kind = GetUpdateRgn(p, region, FALSE);
    if (kind == ERROR || !GetRgnBox(region, &r)) {
        DeleteObject(region);
        return 6;
    }
    printf(" owed%d", kind);
    box(r);
    printf(" points%d%d%d", PtInRegion(region, 10, 10), PtInRegion(region, 192, 10), PtInRegion(region, 10, 152));
    DeleteObject(region);
    HDC dc = GetDC(p);
    if (!dc) return 7;
    printf(" mark");
    for (int y = 45; y <= 68; ++y)
        for (int x = 55; x <= 90; ++x)
            if (GetPixel(dc, x, y) == RGB(31, 83, 149)) printf("(%d,%d)", x, y);
    ReleaseDC(p, dc);
    readback(p, child);
    return 0;
}

static int again(const WNDCLASSW *c)
{
    static const UINT flags[] = {0, SWP_FRAMECHANGED, SWP_NOCOPYBITS, SWP_NOREDRAW, 0, 0, 0, 0, 0};
    for (unsigned i = 0; i < sizeof(flags) / sizeof(flags[0]); ++i) {
        HWND p = CreateWindowExW(i == 7 ? WS_EX_LAYOUTRTL : 0, c->lpszClassName, L"",
            WS_POPUP | WS_DLGFRAME, 200, 150, 200, 160, NULL, NULL, c->hInstance, NULL);
        if (!p) return 2;
        HWND h = CreateWindowW(L"Static", L"", WS_CHILD | WS_VISIBLE | WS_BORDER, 10, 10, 60, 40,
                               p, NULL, c->hInstance, NULL);
        if (!h) return 3;
        ShowWindow(p, SW_SHOWNA);
        RedrawWindow(p, NULL, NULL, RDW_UPDATENOW | RDW_ALLCHILDREN);
        HDC dc = GetDC(p);
        if (!dc || SetPixel(dc, 80, 60, RGB(31, 83, 149)) == CLR_INVALID) return 8;
        ReleaseDC(p, dc);
        if (i == 8) {
            RECT part = {8, 8, 20, 20};
            InvalidateRect(p, &part, FALSE);
        }
        answer = i == 5 ? WVR_VALIDRECTS : WVR_VREDRAW;
        custom = i;
        for (int step = 0; step < 2; ++step) {
            printf("Again/%u_%d", i, step);
            record = 1;
            if (!SetWindowPos(p, NULL, 200, 150, 240 + step * 20, 160,
                              SWP_NOACTIVATE | SWP_NOZORDER | flags[i])) return 4;
            record = 0;
            int status = detail(p, h);
            if (status) return status;
            puts("");
            RedrawWindow(p, NULL, NULL, RDW_UPDATENOW | RDW_ALLCHILDREN);
        }
        DestroyWindow(p);
    }
    return 0;
}

int main(int argc, char **argv)
{
    static const UINT flags[] = {0, WVR_HREDRAW, WVR_VREDRAW, WVR_REDRAW};
    static const int sizes[][2] = {{240, 160}, {200, 190}, {160, 130}};
    WNDCLASSW c = {0};
    c.lpszClassName = L"FrameFollow";
    c.lpfnWndProc = proc;
    c.hInstance = GetModuleHandleW(NULL);
    c.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    if (!RegisterClassW(&c)) return 1;
    if (argc > 1) return strcmp(argv[1], "again") ? 9 : again(&c);
    for (unsigned i = 0; i < sizeof(flags) / sizeof(flags[0]); ++i)
    for (unsigned j = 0; j < sizeof(sizes) / sizeof(sizes[0]); ++j)
    for (int move = 0; move < 2; ++move) {
        HWND p = CreateWindowW(c.lpszClassName, L"", WS_POPUP | WS_DLGFRAME, 200, 150, 200, 160,
                               NULL, NULL, c.hInstance, NULL);
        if (!p) return 2;
        HWND h = CreateWindowW(L"Static", L"", WS_CHILD | WS_VISIBLE | WS_BORDER, 10, 10, 60, 40,
                               p, NULL, c.hInstance, NULL);
        if (!h) return 3;
        ShowWindow(p, SW_SHOWNA);
        RedrawWindow(p, NULL, NULL, RDW_UPDATENOW | RDW_ALLCHILDREN);
        answer = flags[i];
        printf("Follow/%x_%u_%d", answer, j, move);
        readback(p, h);
        record = 1;
        if (!SetWindowPos(p, NULL, move ? 230 : 200, move ? 170 : 150,
                          sizes[j][0], sizes[j][1], SWP_NOACTIVATE | SWP_NOZORDER)) return 4;
        record = 0;
        readback(p, h);
        puts("");
        DestroyWindow(p);
    }
    return 0;
}
