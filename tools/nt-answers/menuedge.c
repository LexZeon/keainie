// SPDX-License-Identifier: MIT
// 微软《TrackPopupMenuEx》《WM_ENTERIDLE》《GetWindowRect》《GetMenuItemRect》《EndMenu》。
// Window/menutall_pop_work_edge 已问过默认对齐。这里每屏先量一次，再问居中后刚好放下和差一行。
// 只在隔离桌面运行。不发键鼠输入，不改屏幕。用 MinGW 链接 -luser32。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

static HMENU menu;
static RECT popup, item;
static int seen, screens, failed;

static LRESULT CALLBACK proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_ENTERIDLE && wp == MSGF_MENU) {
        seen = GetWindowRect((HWND)lp, &popup) && GetMenuItemRect(NULL, menu, 0, &item);
        EndMenu();
        return 0;
    }
    if (msg == WM_TIMER && wp == 1) {
        EndMenu();
        return 0;
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

static int ask(HWND owner, const char *name, UINT flags, LONG x, LONG y)
{
    seen = 0;
    if (!SetTimer(owner, 1, 2000, NULL)) return 0;
    TrackPopupMenuEx(menu, TPM_RETURNCMD | flags, x, y, owner, NULL);
    KillTimer(owner, 1);
    if (!seen) {
        printf("MenuEdge/%d/%s\tno rect\n", screens, name);
        return 0;
    }
    printf("MenuEdge/%d/%s\tflags=%x at=%ld,%ld rect=%ld,%ld,%ld,%ld item=%ld,%ld,%ld,%ld\n",
           screens, name, flags, x, y, popup.left, popup.top, popup.right, popup.bottom,
           item.left, item.top, item.right, item.bottom);
    return 1;
}

static int probe(HWND owner, RECT work)
{
    LONG x = work.left + (work.right - work.left) / 2;
    LONG y = work.top + (work.bottom - work.top) / 2;
    if (!ask(owner, "plain", 0, x, y)) return 0;
    LONG h = popup.bottom - popup.top;
    LONG last = work.bottom - (h - h / 2);
    return h > 0 && ask(owner, "fit", 0, x, work.bottom - h)
        && ask(owner, "short", 0, x, work.bottom - h + 1)
        && ask(owner, "center", TPM_CENTERALIGN | TPM_VCENTERALIGN, x, y)
        && ask(owner, "middle-fit", TPM_VCENTERALIGN, x, last)
        && ask(owner, "middle-short", TPM_VCENTERALIGN, x, last + 1)
        && ask(owner, "bottom", TPM_BOTTOMALIGN, x, work.top + 1)
        && ask(owner, "corner", TPM_RIGHTALIGN | TPM_BOTTOMALIGN, work.left + 1, work.top + 1);
}

static BOOL CALLBACK visit(HMONITOR monitor, HDC dc, RECT *area, LPARAM data)
{
    MONITORINFO info = {.cbSize = sizeof info};
    (void)dc;
    (void)area;
    if (!GetMonitorInfoW(monitor, &info)) return FALSE;
    RECT r = info.rcWork;
    HWND owner = CreateWindowExW(0, L"MenuEdge", L"", WS_POPUP | WS_VISIBLE, r.left + 10, r.top + 10,
                                 80, 40, NULL, NULL, (HINSTANCE)data, NULL);
    if (!owner) return FALSE;
    ++screens;
    printf("MenuEdge/%d/work\tdpi=%u rect=%ld,%ld,%ld,%ld\n", screens, GetDpiForWindow(owner),
           r.left, r.top, r.right, r.bottom);
    if (!probe(owner, r)) failed = 1;
    DestroyWindow(owner);
    return !failed;
}

int main(void)
{
    WNDCLASSW cls = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"MenuEdge"};
    if (!SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) || !RegisterClassW(&cls)) return 1;
    menu = CreatePopupMenu();
    if (!menu) return 1;
    int ok = AppendMenuW(menu, MF_STRING, 1, L"One") && AppendMenuW(menu, MF_SEPARATOR, 0, NULL)
        && AppendMenuW(menu, MF_STRING, 2, L"Two")
        && EnumDisplayMonitors(NULL, NULL, visit, (LPARAM)cls.hInstance);
    DestroyMenu(menu);
    return !ok || !screens || failed;
}
