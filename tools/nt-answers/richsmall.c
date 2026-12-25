/* SPDX-License-Identifier: MIT
 * 很小的 richedit（客户区高度、宽度是 0 或者几个点）放了几行字：滚动条在不在、范围和页是多少、一共重算了几回客户区。
 * wxWidgets 先建成 0 高的再摆大；页要是算成负数交给 SetScrollInfo，会被当成很大的页、把条藏掉（ScrollPage/shown_0），又显示就没完没了。
 * 库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>
static WNDPROC old; static int sizes, moved, depth, deepest;
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    LRESULT r; if (m == WM_NCCALCSIZE) sizes++;
    if (m == WM_WINDOWPOSCHANGED) { moved++; if (++depth > deepest) deepest = depth; }
    r = CallWindowProcW(old, h, m, w, l); if (m == WM_WINDOWPOSCHANGED) depth--; return r;
}
int main(void)
{
    static const struct { const char *name; const WCHAR *dll, *class; } kinds[] = {{"20", L"riched20.dll", L"RichEdit20W"}, {"50", L"msftedit.dll", L"RichEdit50W"}};
    static const int cx[] = {18, 200, 18, 1, 200}, cy[] = {0, 0, 1, 40, 40};
    HWND top = CreateWindowExW(0, L"Static", L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 10, 10, 500, 400, NULL, NULL, GetModuleHandleW(NULL), NULL); int k, s, e;
    for (k = 0; k < 2; k++) for (s = 0; s < 5; s++) for (e = 0; e < 2; e++) {
        HWND w; SCROLLINFO v = {sizeof v, SIF_ALL, 0, 0, 0, 0, 0}, z = {sizeof z, SIF_ALL, 0, 0, 0, 0, 0}; LONG style; RECT r; MSG m;
        LoadLibraryW(kinds[k].dll);
        w = CreateWindowExW(e ? WS_EX_CLIENTEDGE : 0, kinds[k].class, L"", WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL, 0, 0, 300, 200, top, NULL, GetModuleHandleW(NULL), NULL);
        if (!w) { printf("RichSmall/%s_%d_%d\t没建成 %lu\n", kinds[k].name, s, e, GetLastError()); continue; }
        SetWindowTextW(w, L"one two three four five six\r\nseven\r\neight nine ten eleven\r\ntwelve\r\nthirteen fourteen\r\nfifteen");
        old = (WNDPROC)SetWindowLongPtrW(w, GWLP_WNDPROC, (LONG_PTR)proc); sizes = moved = deepest = 0;
        MoveWindow(w, 0, 0, cx[s], cy[s], TRUE); while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        style = GetWindowLongW(w, GWL_STYLE); GetScrollInfo(w, SB_VERT, &v); GetScrollInfo(w, SB_HORZ, &z); GetClientRect(w, &r);
        printf("RichSmall/%s_%d_%d\tvscroll=%d hscroll=%d page=%d more=%d client=%ldx%ld nccalc=%d changed=%d deepest=%d\n", kinds[k].name, s, e, (style & WS_VSCROLL) != 0, (style & WS_HSCROLL) != 0,
               (int)v.nPage, v.nMax > (int)v.nPage, r.right, r.bottom, sizes, moved, deepest); fflush(stdout); DestroyWindow(w);
    }
    printf("RichSmall/END\tok\n"); return 0;
}
