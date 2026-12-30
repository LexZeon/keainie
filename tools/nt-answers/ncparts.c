// SPDX-License-Identifier: MIT
/* 接 ncclip 的 Clip/bars_activate 和 Clip/bars_bar。把窗口涂满，分开数客户区、两条滚动条的
 * 箭头和槽、交角、菜单和其余边框改了多少点。另数默认过程问图标和自绘菜单的次数。
 * 隔离桌面，100% 缩放。库：-luser32 -lgdi32 */
#include <windows.h>
#include <stdio.h>

static int icons, measures, draws;
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_GETICON) icons++;
    if (m == WM_MEASUREITEM && !w) {
        MEASUREITEMSTRUCT *a = (MEASUREITEMSTRUCT *)l;
        measures++;
        a->itemWidth = 32;
        a->itemHeight = 16;
        return TRUE;
    }
    if (m == WM_DRAWITEM && !w) {
        DRAWITEMSTRUCT *a = (DRAWITEMSTRUCT *)l;
        draws++;
        FillRect(a->hDC, &a->rcItem, GetSysColorBrush(COLOR_MENU));
        return TRUE;
    }
    return DefWindowProcW(h, m, w, l);
}

static int sample(HWND h, const char *name, int action, int menu)
{
    static const char *const modes[] = {"on", "again", "off", "quiet", "h", "v", "same", "page", "pos"};
    RECT win, client, all;
    POINT at = {0};
    SCROLLINFO info = {sizeof info, SIF_ALL, 0, 100, 10, 70, 0};
    int x, y, n[8] = {0}, ok;
    int ax = GetSystemMetrics(SM_CXHSCROLL), ay = GetSystemMetrics(SM_CYVSCROLL);
    int width = GetSystemMetrics(SM_CXVSCROLL), height = GetSystemMetrics(SM_CYHSCROLL);
    HDC dc;
    const COLORREF mark = RGB(250, 3, 252);
    if (!GetWindowRect(h, &win) || !GetClientRect(h, &client) || !ClientToScreen(h, &at)) return 0;
    OffsetRect(&client, at.x - win.left, at.y - win.top);
    SetRect(&all, 0, 0, win.right - win.left, win.bottom - win.top);
    if (!(dc = GetWindowDC(h))) return 0;
    SetBkColor(dc, mark);
    ok = ExtTextOutW(dc, 0, 0, ETO_OPAQUE, &all, NULL, 0, NULL);
    ReleaseDC(h, dc);
    if (!ok) return 0;
    icons = measures = draws = 0;
    if (action < 4)
        DefWindowProcW(h, WM_NCACTIVATE, action != 2, action == 3 ? -1 : 0);
    else if (action == 8)
        SetScrollPos(h, SB_VERT, 20, TRUE);
    else {
        if (action == 7) info.nPage = 25;
        SetScrollInfo(h, action == 4 ? SB_HORZ : SB_VERT, &info, TRUE);
    }
    if (!(dc = GetWindowDC(h))) return 0;
    for (y = 0; y < all.bottom; y++) for (x = 0; x < all.right; x++) {
        COLORREF c = GetPixel(dc, x, y);
        int col = x - client.right, row = y - client.bottom;
        int inside_x = x >= client.left && col < 0, inside_y = y >= client.top && row < 0;
        int horz = !menu && row >= 0 && row < height;
        int vert = !menu && col >= 0 && col < width;
        if (c == CLR_INVALID) { ReleaseDC(h, dc); return 0; }
        if (c == mark) continue;
        if (inside_x && inside_y) n[0]++;
        else if (inside_x && horz) n[x < client.left + ax || col >= -ax ? 1 : 2]++;
        else if (inside_y && vert) n[y < client.top + ay || row >= -ay ? 3 : 4]++;
        else if (horz && vert) n[5]++;
        else if (menu && inside_x && y >= client.left && y < client.top) n[6]++;
        else n[7]++;
    }
    ReleaseDC(h, dc);
    printf("Parts/%s_%s client=%d h=%d,%d v=%d,%d corner=%d menu=%d frame=%d icon=%d measure=%d draw=%d\n",
           name, modes[action], n[0], n[1], n[2], n[3], n[4], n[5], n[6], n[7], icons, measures, draws);
    return 1;
}

int main(void)
{
    static const char *const names[] = {"bars", "borderbars", "menu", "owner"};
    WNDCLASSW c = {0};
    HWND top;
    int i, j;
    c.hInstance = GetModuleHandleW(NULL);
    c.lpfnWndProc = proc;
    c.lpszClassName = L"ncparts";
    if (!RegisterClassW(&c)) return 1;
    top = CreateWindowW(c.lpszClassName, L"", WS_POPUP, 20, 20, 320, 260, NULL, NULL, c.hInstance, NULL);
    if (!top) return 2;
    ShowWindow(top, SW_SHOWNA);
    for (i = 0; i < 4; i++) {
        int menu = i >= 2;
        DWORD style = menu ? WS_POPUP : WS_CHILD | WS_HSCROLL | WS_VSCROLL;
        SCROLLINFO info = {sizeof info, SIF_ALL, 0, 100, 10, 40, 0};
        HWND h = CreateWindowW(c.lpszClassName, L"", style | (i ? WS_BORDER : 0), 40, 40, 180, 140,
                               menu ? NULL : top, NULL, c.hInstance, NULL);
        if (!h) return 3;
        if (menu) {
            HMENU m = CreateMenu();
            if (!m || !AppendMenuW(m, i == 3 ? MF_OWNERDRAW : MF_STRING, 1, L"File") || !SetMenu(h, m)) return 4;
        }
        ShowWindow(h, SW_SHOWNA);
        if (!menu) {
            SetScrollInfo(h, SB_VERT, &info, TRUE);
            SetScrollInfo(h, SB_HORZ, &info, TRUE);
        }
        UpdateWindow(h);
        for (j = 0; j < (menu ? 4 : 9); j++) if (!sample(h, names[i], j, menu)) return 5;
        DestroyWindow(h);
    }
    DestroyWindow(top);
    return 0;
}
