/* SPDX-License-Identifier: MIT
 * 窗口很小、放不下边框和滚动条时，DefWindowProc 怎么算客户区（文档「WM_NCCALCSIZE」没写）：谁让、谁不让、先算谁。
 * 滚动条在左边的（WS_EX_LEFTSCROLLBAR）底座整个还没做，没放进来。
 * 每一行一种样式、一个高度，依次是各个宽度：客户区左上角离窗口左上角多远，宽×高。
 * 库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }
int main(void)
{
    static const struct { const char *name; DWORD style, ex; } kinds[] = {
        {"plain", WS_CHILD, 0}, {"v", WS_CHILD | WS_VSCROLL, 0}, {"h", WS_CHILD | WS_HSCROLL, 0}, {"vh", WS_CHILD | WS_VSCROLL | WS_HSCROLL, 0},
        {"edge", WS_CHILD, WS_EX_CLIENTEDGE}, {"edge_v", WS_CHILD | WS_VSCROLL, WS_EX_CLIENTEDGE}, {"edge_h", WS_CHILD | WS_HSCROLL, WS_EX_CLIENTEDGE}, {"edge_vh", WS_CHILD | WS_VSCROLL | WS_HSCROLL, WS_EX_CLIENTEDGE},
        {"border", WS_CHILD | WS_BORDER, 0}, {"border_v", WS_CHILD | WS_BORDER | WS_VSCROLL, 0}, {"border_edge", WS_CHILD | WS_BORDER, WS_EX_CLIENTEDGE}, {"border_edge_v", WS_CHILD | WS_BORDER | WS_VSCROLL, WS_EX_CLIENTEDGE},
        {"static", WS_CHILD, WS_EX_STATICEDGE}, {"modal", WS_CHILD, WS_EX_DLGMODALFRAME}, {"thick", WS_CHILD | WS_THICKFRAME, 0}, {"thick_v", WS_CHILD | WS_THICKFRAME | WS_VSCROLL, 0},
        {"popup_v", WS_POPUP | WS_VSCROLL | WS_HSCROLL, 0}, {"over", WS_OVERLAPPEDWINDOW, 0}, {"over_edge_vh", WS_OVERLAPPEDWINDOW | WS_VSCROLL | WS_HSCROLL, WS_EX_CLIENTEDGE}, {"dlg", WS_CHILD | WS_DLGFRAME, 0}};
    static const int sizes[] = {0, 1, 2, 3, 4, 5, 6, 16, 17, 18, 19, 20, 21, 22, 23, 24, 38, 39, 40, 60, 100, -5};
    WNDCLASSW c; HWND top; unsigned k, i, j; memset(&c, 0, sizeof c); c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"cs"; RegisterClassW(&c);
    top = CreateWindowExW(0, L"cs", L"", WS_OVERLAPPEDWINDOW, 10, 10, 400, 300, NULL, NULL, c.hInstance, NULL);
    for (k = 0; k < sizeof kinds / sizeof *kinds; k++) {
        HWND w = CreateWindowExW(kinds[k].ex, L"cs", L"", kinds[k].style, 0, 0, 300, 200, kinds[k].style & WS_CHILD ? top : NULL, NULL, c.hInstance, NULL);
        for (i = 0; i < sizeof sizes / sizeof *sizes; i++) {
            printf("ClientSmall/%s_h%d\t", kinds[k].name, sizes[i]);
            for (j = 0; j < sizeof sizes / sizeof *sizes; j++) {
                RECT r = {1000, 500, 1000 + sizes[j], 500 + sizes[i]}; DefWindowProcW(w, WM_NCCALCSIZE, FALSE, (LPARAM)&r);
                printf("%s%ld,%ld,%ldx%ld", j ? " " : "", r.left - 1000, r.top - 500, r.right - r.left, r.bottom - r.top);
            }
            printf("\n");
        }
        DestroyWindow(w);
    }
    printf("ClientSmall/END\tok\n"); return 0;
}
