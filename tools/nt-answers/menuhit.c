/* SPDX-License-Identifier: MIT
 * 微软《TrackPopupMenuEx》《MENUINFO》《WM_MEASUREITEM》《WM_DRAWITEM》《WM_MENUSELECT》。
 * Window/menutall_uneven、popup_click_outside 的补问。只在隔离 Windows 桌面用，
 * 每次手动点一下下箭头，再试黑条或窗外。只画自己的菜单，不代按键鼠，不执行命令。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

static RECT popup;
static int seen, drawn, timed_out;

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_MEASUREITEM) {
        MEASUREITEMSTRUCT *m = (MEASUREITEMSTRUCT *)lp;
        m->itemWidth = 80;
        m->itemHeight = (UINT)m->itemData;
        return TRUE;
    }
    if (msg == WM_DRAWITEM) {
        DRAWITEMSTRUCT *d = (DRAWITEMSTRUCT *)lp;
        int brush = d->itemID == 4 ? BLACK_BRUSH : WHITE_BRUSH;
        FillRect(d->hDC, &d->rcItem, (HBRUSH)GetStockObject(brush));
        if (d->itemID == 4) {
            ++drawn;
            printf(" draw4=%ld..%ld", d->rcItem.top, d->rcItem.bottom);
        }
        return TRUE;
    }
    if (msg == WM_ENTERIDLE && wp == MSGF_MENU && !seen) {
        if (GetWindowRect((HWND)lp, &popup)) {
            seen = 1;
            printf(" size=%ldx%ld", popup.right - popup.left, popup.bottom - popup.top);
        }
    }
    if (msg == WM_MENUSELECT && lp) printf(" sel=%u", (unsigned)LOWORD(wp));
    if (msg == WM_TIMER && wp == 1) {
        timed_out = 1;
        EndMenu();
        return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static int ask(HWND owner, HMENU menu)
{
    const UINT heights[] = {30, 30, 20, 100};
    MENUINFO info = {.cbSize = sizeof info, .fMask = MIM_MAXHEIGHT, .cyMax = 100};
    POINT p = {80, 40};
    if (!SetMenuInfo(menu, &info) || !ClientToScreen(owner, &p)) return 1;
    for (UINT i = 0; i < 4; ++i)
        if (!AppendMenuW(menu, MF_OWNERDRAW, i + 1, (LPCWSTR)(UINT_PTR)heights[i])) return 1;
    if (!SetTimer(owner, 1, 20000, NULL)) return 1;
    printf("MenuHit/roll\tdpi=%u", GetDpiForWindow(owner));
    UINT cmd = TrackPopupMenuEx(menu, TPM_RETURNCMD, p.x, p.y, owner, NULL);
    KillTimer(owner, 1);
    if (seen && GetCursorPos(&p))
        printf(" x=%ld from_bottom=%ld", p.x - popup.left, p.y - popup.bottom);
    printf(" ret=%u drawn=%d timeout=%d\n", cmd, drawn, timed_out);
    return !seen || timed_out;
}

int main(void)
{
    WNDCLASSW cls = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL),
                     .hbrBackground = (HBRUSH)GetStockObject(GRAY_BRUSH), .lpszClassName = L"MenuHit"};
    if (!SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) || !RegisterClassW(&cls)) return 1;
    HWND owner = CreateWindowExW(0, cls.lpszClassName, L"", WS_POPUP | WS_VISIBLE,
                                 80, 80, 320, 300, NULL, NULL, cls.hInstance, NULL);
    if (!owner) return 1;
    UpdateWindow(owner);
    HMENU menu = CreatePopupMenu();
    int result = menu ? ask(owner, menu) : 1;
    if (menu) DestroyMenu(menu);
    DestroyWindow(owner);
    return result;
}
