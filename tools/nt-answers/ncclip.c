/* SPDX-License-Identifier: MIT
 * DefWindowProc 画边框画到哪为止（文档「WM_NCPAINT」：wParam 是要重画的区域，裁到边框里）。
 *
 * Clip/<窗口>_<怎么叫>：先把整个窗口（GetWindowDC）涂成一种颜色，再叫 DefWindowProc 画，数哪些点变了：
 *   frame 边框、滚动条、菜单条那里，在给的区域里头的 / 外头的；client 客户区里头的（该是 0，客户区归 WM_PAINT）。
 *   bare 开头的是程序答 WM_NCCALCSIZE 0，客户区铺满整个窗口的（自己画边框的窗口）。
 * Told/<窗口>_<怎么动>：系统发的 WM_NCPAINT 里区域是哪几块（窗口坐标），过后客户区错几个点。
 * Keep/<样式>_<怎么动>：换样式、改大小、画边框以后，客户区里和整个重画的差几个点：换样式以后，SWP_FRAMECHANGED 以后。
 *
 * 编：x86_64-w64-mingw32-gcc -O1 -static -o ncclip.exe ncclip.c -lgdi32 -luser32 */
#include <stdio.h>
#include <string.h>
#include <windows.h>

#define MARK RGB(250, 3, 252)
#define STILL (SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE)
static int bare, telling;
static HDC memory;
static DWORD *bits;

static COLORREF cell(int x, int y) { return RGB(40, x / 16 * 37 & 255, y / 16 * 59 & 255); }

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    PAINTSTRUCT ps;
    RECT c, r;
    int x, y;

    if (m == WM_PAINT) {
        BeginPaint(h, &ps);
        GetClientRect(h, &c);
        for (y = 0; y < c.bottom; y += 16) for (x = 0; x < c.right; x += 16) {
            SetRect(&r, x, y, x + 16, y + 16);
            SetBkColor(ps.hdc, cell(x, y));
            ExtTextOutW(ps.hdc, 0, 0, ETO_OPAQUE, &r, NULL, 0, NULL);
        }
        EndPaint(h, &ps);
        return 0;
    }
    if (m == WM_ERASEBKGND) return 1;
    if (m == WM_NCPAINT && telling) {
        DWORD room[600];
        RGNDATA *data = (RGNDATA *)room;
        RECT all;
        DWORD i;
        GetWindowRect(h, &all);
        if (w == 1) printf(" all");
        else if (!GetRegionData((HRGN)w, sizeof room, data)) printf(" none");
        else for (i = 0; i < data->rdh.nCount && i < 8; i++) {
            r = ((RECT *)data->Buffer)[i];
            printf(" %ld,%ld,%ld,%ld", r.left - all.left, r.top - all.top, r.right - all.left, r.bottom - all.top);
        }
        printf(" |");
        fflush(stdout);
    }
    if (m == WM_NCCALCSIZE && w && bare && !(bare == 1 && GetWindowLongW(h, GWL_STYLE) & WS_CHILD)) return 0;
    return DefWindowProcW(h, m, w, l);
}

static void pump(void)
{
    MSG m;
    int i;
    for (i = 0; i < 3; i++) { while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(1); }
}

static HWND make(HWND top, DWORD style, DWORD ex, int w, int h)
{
    HWND window = CreateWindowExW(ex, L"ncclip", L"Title", style, 60, 50, w, h, top, NULL, GetModuleHandleW(NULL), NULL);
    ShowWindow(window, SW_SHOWNA);
    pump();
    return window;
}

static HWND parent(DWORD style)
{
    HWND top;
    if (!(style & WS_CHILD)) return NULL;
    top = CreateWindowExW(0, L"ncclip", L"", WS_POPUP, 20, 20, 500, 400, NULL, NULL, GetModuleHandleW(NULL), NULL);
    ShowWindow(top, SW_SHOWNA);
    return top;
}

static const char *const HOWS[] = {"all", "corner", "inside", "empty", "null", "two", "activate", "bar", "menubar", "sync"};

static void clip(const char *name, DWORD style, DWORD ex, int how, int with_menu)
{
    HWND top, h;
    HMENU menu = NULL;
    HRGN region = NULL, other;
    HDC dc;
    RECT w, c, r;
    POINT at = {0, 0};
    SCROLLINFO info = {sizeof info, SIF_ALL, 0, 100, 10, 40, 0};
    int x, y, in = 0, out = 0, client = 0;

    bare = strncmp(name, "bare", 4) ? 0 : 2;
    top = parent(style);
    h = make(top, style, ex, 180, 140);
    if (bare) { SetWindowPos(h, NULL, 0, 0, 0, 0, STILL | SWP_FRAMECHANGED); pump(); }
    if (with_menu) { menu = CreateMenu(); AppendMenuW(menu, MF_STRING, 1, L"File"); SetMenu(h, menu); pump(); }
    if (style & WS_VSCROLL) { SetScrollInfo(h, SB_VERT, &info, TRUE); pump(); }
    GetWindowRect(h, &w);
    GetClientRect(h, &c);
    ClientToScreen(h, &at);
    OffsetRect(&c, at.x - w.left, at.y - w.top);
    dc = GetWindowDC(h);
    SetRect(&r, 0, 0, w.right - w.left, w.bottom - w.top);
    SetBkColor(dc, MARK);
    ExtTextOutW(dc, 0, 0, ETO_OPAQUE, &r, NULL, 0, NULL);
    ReleaseDC(h, dc);
    if (how == 1) region = CreateRectRgn(w.left, w.top, w.left + 90, w.top + 50);
    if (how == 2) region = CreateRectRgn(w.left + 70, w.top + 70, w.left + 90, w.top + 90);
    if (how == 3) region = CreateRectRgn(0, 0, 0, 0);
    if (how == 5) {
        region = CreateRectRgn(w.left, w.top + 60, w.left + 40, w.top + 100);
        other = CreateRectRgn(w.right - 40, w.bottom - 40, w.right, w.bottom);
        CombineRgn(region, region, other, RGN_OR);
        DeleteObject(other);
    }
    switch (how) {
    case 0: DefWindowProcW(h, WM_NCPAINT, 1, 0); break;
    case 4: DefWindowProcW(h, WM_NCPAINT, 0, 0); break;
    case 6: DefWindowProcW(h, WM_NCACTIVATE, TRUE, 0); break;
    case 7: info.nPos = 70; SetScrollInfo(h, SB_VERT, &info, TRUE); break;
    case 8: DrawMenuBar(h); break;
    case 9: SetRect(&r, 0, 0, 30, 30); RedrawWindow(h, &r, NULL, RDW_INVALIDATE | RDW_FRAME | RDW_ERASENOW); break;
    default: DefWindowProcW(h, WM_NCPAINT, (WPARAM)region, 0);
    }
    dc = GetWindowDC(h);
    BitBlt(memory, 0, 0, 200, 160, dc, 0, 0, SRCCOPY);
    GdiFlush();
    ReleaseDC(h, dc);
    for (y = 0; y < w.bottom - w.top; y++) for (x = 0; x < w.right - w.left; x++) {
        DWORD p = bits[y * 800 + x];
        POINT here = {x, y};
        if (RGB(p >> 16 & 255, p >> 8 & 255, p & 255) == MARK) continue;
        if (PtInRect(&c, here)) client++;
        else if (!region || PtInRegion(region, x + w.left, y + w.top)) in++;
        else out++;
    }
    printf("Clip/%s_%s\tclient %ld,%ld,%ld,%ld ; frame %d %d client %d\n", name, HOWS[how], c.left, c.top, c.right, c.bottom, in, out,
           client);
    fflush(stdout);
    if (region) DeleteObject(region);
    DestroyWindow(h);
    if (menu) DestroyMenu(menu);
    if (top) DestroyWindow(top);
    pump();
}

static int wrong(HWND h)
{
    HDC dc = GetDC(h);
    RECT r;
    int x, y, n = 0;
    GetClientRect(h, &r);
    BitBlt(memory, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
    GdiFlush();
    ReleaseDC(h, dc);
    for (y = 0; y < r.bottom; y++) for (x = 0; x < r.right; x++) {
        DWORD p = bits[y * 800 + x];
        n += RGB(p >> 16 & 255, p >> 8 & 255, p & 255) != cell(x, y);
    }
    return n;
}

/* 系统发的 WM_NCPAINT 给的是哪一块（窗口坐标）：客户区在不在里头 */
static void told(const char *name, DWORD style, int how)
{
    HWND top = parent(style), h;
    RECT r = {50, 50, 60, 60};

    bare = strncmp(name, "bare", 4) ? 0 : 2;
    h = make(top, style, 0, 180, 140);
    SetWindowPos(h, NULL, 0, 0, 0, 0, STILL | SWP_FRAMECHANGED);
    pump();
    printf("Told/%s_%d\t", name, how);
    telling = 1;
    if (how == 0) SetWindowPos(h, NULL, 0, 0, 0, 0, STILL | SWP_FRAMECHANGED);
    if (how == 1) SetWindowPos(h, NULL, 0, 0, 200, 150, STILL & ~SWP_NOSIZE);
    if (how == 2) RedrawWindow(h, &r, NULL, RDW_INVALIDATE | RDW_FRAME);
    if (how == 3) RedrawWindow(h, NULL, NULL, RDW_INVALIDATE | RDW_FRAME);
    if (how == 4) { SetRect(&r, -5, -5, 10, 10); RedrawWindow(h, &r, NULL, RDW_INVALIDATE | RDW_FRAME); }
    if (how == 5) SetWindowPos(h, NULL, 0, 0, 0, 0, STILL | SWP_FRAMECHANGED | SWP_NOCOPYBITS);
    if (how == 6) {
        SetWindowLongW(h, GWL_STYLE, GetWindowLongW(h, GWL_STYLE) ^ WS_THICKFRAME);
        RedrawWindow(h, NULL, NULL, RDW_INVALIDATE | RDW_FRAME);
    }
    pump();
    telling = 0;
    printf(" ; wrong %d\n", wrong(h));
    fflush(stdout);
    DestroyWindow(h);
    if (top) DestroyWindow(top);
    pump();
}

static void keep(const char *name, DWORD style, DWORD change, int how)
{
    HWND top = parent(style), h;
    HRGN g;
    RECT r;

    bare = 0;
    h = make(top, style, 0, 200, 160);
    printf("Keep/%s_%d\t%d", name, how, wrong(h));
    if (how == 1) SetWindowPos(h, NULL, 0, 0, 230, 180, STILL & ~SWP_NOSIZE);
    if (how == 4) {
        SetWindowPos(h, NULL, 0, 0, 0, 0, STILL | SWP_FRAMECHANGED);
        pump();
        printf(" %d", wrong(h));
        bare = 1;
        change = 0;
    }
    if (change) SetWindowLongW(h, GWL_STYLE, GetWindowLongW(h, GWL_STYLE) ^ change);
    SetRect(&r, 50, 50, 60, 60);
    if (how == 0) RedrawWindow(h, &r, NULL, RDW_INVALIDATE | RDW_FRAME);
    if (how == 2) InvalidateRect(h, &r, FALSE);
    if (how == 3) { g = CreateRectRgn(100, 100, 110, 110); SendMessageW(h, WM_NCPAINT, (WPARAM)g, 0); DeleteObject(g); }
    pump();
    printf(" %d", wrong(h));
    SetWindowPos(h, NULL, 0, 0, 0, 0, STILL | SWP_FRAMECHANGED);
    pump();
    GetClientRect(h, &r);
    printf(" ; %ldx%ld %d\n", r.right, r.bottom, wrong(h));
    fflush(stdout);
    DestroyWindow(h);
    if (top) DestroyWindow(top);
    pump();
}

int main(void)
{
    WNDCLASSW c = {0};
    BITMAPINFO info = {0};
    int how;

    c.lpfnWndProc = proc;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpszClassName = L"ncclip";
    RegisterClassW(&c);
    info.bmiHeader.biSize = sizeof info.bmiHeader;
    info.bmiHeader.biWidth = 800;
    info.bmiHeader.biHeight = -600;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    memory = CreateCompatibleDC(NULL);
    SelectObject(memory, CreateDIBSection(memory, &info, DIB_RGB_COLORS, (void **)&bits, NULL, 0));
    for (how = 0; how < 10; how++) {
        static const struct { const char *name; DWORD style, ex; } KINDS[] = {
            {"border", WS_BORDER, 0}, {"dlg", WS_DLGFRAME, 0}, {"thick", WS_THICKFRAME, 0}, {"edge", 0, WS_EX_CLIENTEDGE},
            {"bars", WS_VSCROLL | WS_HSCROLL, 0}, {"borderbar", WS_BORDER | WS_VSCROLL, 0}, {"caption", WS_CAPTION, 0},
        };
        char name[40];
        unsigned i;
        for (i = 0; i < sizeof KINDS / sizeof *KINDS; i++) {
            if (how == 7 && !(KINDS[i].style & WS_VSCROLL)) continue;
            clip(KINDS[i].name, WS_CHILD | KINDS[i].style, KINDS[i].ex, how, 0);
            sprintf(name, "bare_%s", KINDS[i].name);
            clip(name, WS_CHILD | KINDS[i].style, KINDS[i].ex, how, 0);
            if (KINDS[i].style == WS_CAPTION) continue;
            sprintf(name, "bare_top_%s", KINDS[i].name);
            clip(name, WS_POPUP | KINDS[i].style, KINDS[i].ex, how, 0);
        }
        clip("menu", WS_POPUP | WS_BORDER, 0, how, 1);
        clip("bare_menu", WS_POPUP | WS_BORDER, 0, how, 1);
        clip("bare_over_menu", WS_OVERLAPPEDWINDOW, 0, how, 1);
        clip("bare_over", WS_OVERLAPPEDWINDOW, 0, how, 0);
    }
    for (how = 0; how < 7; how++) {
        told("border", WS_CHILD | WS_BORDER, how);
        told("bare_border", WS_CHILD | WS_BORDER, how);
        told("caption", WS_CHILD | WS_CAPTION, how);
        told("bare_caption", WS_CHILD | WS_CAPTION, how);
        told("bare_dlg", WS_POPUP | WS_DLGFRAME, how);
        told("bare_over", WS_OVERLAPPEDWINDOW, how);
    }
    for (how = 0; how < 5; how++) {
        const DWORD kid = WS_CHILD | WS_CLIPSIBLINGS;
        keep("kid_caption", kid, WS_CAPTION, how);
        keep("kid_thick", kid, WS_THICKFRAME, how);
        keep("kid_border", kid, WS_BORDER, how);
        keep("kid_vscroll", kid, WS_VSCROLL, how);
        keep("pop_dlg", WS_POPUP, WS_DLGFRAME, how);
        keep("pop_border", WS_POPUP, WS_BORDER, how);
        keep("pop_vscroll", WS_POPUP, WS_VSCROLL, how);
        keep("popdlg", WS_POPUP | WS_DLGFRAME, WS_BORDER, how);
        keep("popborder", WS_POPUP | WS_BORDER, WS_DLGFRAME, how);
        keep("over", WS_OVERLAPPEDWINDOW, WS_CAPTION | WS_THICKFRAME, how);
    }
    printf("Clip/END\tok\n");
    return 0;
}
