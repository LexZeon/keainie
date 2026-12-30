// SPDX-License-Identifier: MIT
/* edit/top.c、comboitem.c 问的是建好那一刻。换样式、改宽、换字体以后，
 * 组合框里各部分从哪里算？据 GetComboBoxInfo、SetWindowPos、WM_SETFONT。
 * 两种位数各编一次，库 -luser32 -lgdi32。 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>

static void report(HWND h, const char *at)
{
    COMBOBOXINFO info = {0};
    RECT r, c, e = {0};
    info.cbSize = sizeof(info);
    if (!GetComboBoxInfo(h, &info) || !GetWindowRect(h, &r) || !GetClientRect(h, &c)) {
        printf(" %s failed %lu", at, GetLastError());
        return;
    }
    if (info.hwndItem && info.hwndItem != h && GetWindowRect(info.hwndItem, &e))
        MapWindowPoints(NULL, h, (POINT *)&e, 2);
    printf(" %s %lx %ldx%ld/%ldx%ld item %ld..%ld button %ld..%ld edit %ld..%ld",
           at, GetWindowLongW(h, GWL_EXSTYLE), r.right - r.left, r.bottom - r.top, c.right, c.bottom,
           info.rcItem.left, info.rcItem.right, info.rcButton.left, info.rcButton.right, e.left, e.right);
}

int main(void)
{
    static const DWORD edge[] = {0, WS_EX_RIGHT, WS_EX_LEFTSCROLLBAR, WS_EX_STATICEDGE};
    HWND parent = CreateWindowW(L"#32770", L"", WS_POPUP, 0, 0, 500, 400, NULL, NULL, NULL, NULL);
    if (!parent) return 1;
    for (unsigned i = 0; i < sizeof(edge) / sizeof(edge[0]); ++i) {
        for (DWORD kind = CBS_SIMPLE; kind <= CBS_DROPDOWNLIST; ++kind) {
            HWND h = CreateWindowExW(edge[i], L"COMBOBOX", L"", WS_CHILD | WS_THICKFRAME | kind,
                                     5, 5, 240, 150, parent, (HMENU)1, NULL, NULL);
            if (!h) return 2;
            printf("Follow/%lx_%lx", edge[i], kind);
            report(h, "new");
            SetWindowLongW(h, GWL_EXSTYLE, GetWindowLongW(h, GWL_EXSTYLE) ^ WS_EX_RIGHT);
            report(h, "style");
            SetWindowPos(h, NULL, 0, 0, 200, 100, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            report(h, "size");
            SendMessageW(h, WM_SETFONT, (WPARAM)GetStockObject(DEFAULT_GUI_FONT), FALSE);
            report(h, "font");
            puts("");
            DestroyWindow(h);
        }
    }
    DestroyWindow(parent);
    return 0;
}
