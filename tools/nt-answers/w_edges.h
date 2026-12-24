/* SPDX-License-Identifier: MIT
 * 窗口边上点在哪（v5-94；文档「WM_NCHITTEST」）：几种样式的 300×200 窗口，一行一行、一列一列问 DefWindowProc 答什么，
 * 连着一样的合成一段（「号x几个」）。he_activate_*：最小化着的窗口激活，WM_ACTIVATE 的 wParam 高 16 位（文档「WM_ACTIVATE」）。
 * window.c 在 main 前包含这个文件，调 probe_edges()。 */

static WPARAM he_last;

static LRESULT CALLBACK he_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_ACTIVATE) he_last = wp;
    return DefWindowProcW(w, m, wp, lp);
}

static void he_line(HWND w, const char *name, int across, int at, int from, int to)
{
    RECT r;
    int i, run = 0;
    LRESULT was = -999;
    GetWindowRect(w, &r);
    printf("Window/he_%s_%s%d\t", name, across ? "y" : "x", at);
    for (i = from; i <= to; i++) {
        int x = across ? i : at, y = across ? at : i;
        LRESULT hit = i == to ? -998 : DefWindowProcW(w, WM_NCHITTEST, 0, MAKELPARAM(r.left + x, r.top + y));
        if (hit != was) {
            if (run) printf("%ldx%d ", (long)was, run);
            was = hit; run = 0;
        }
        run++;
    }
    printf("\n");
}

static void probe_edges(void)
{
    static const struct { const char *name; DWORD style, ex; } kinds[] = {
        {"full", WS_OVERLAPPEDWINDOW, 0}, {"nomax", WS_OVERLAPPEDWINDOW & ~WS_MAXIMIZEBOX, 0}, {"noboxes", WS_OVERLAPPEDWINDOW & ~(WS_MAXIMIZEBOX | WS_MINIMIZEBOX), 0},
        {"fixed", WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, 0}, {"caption", WS_CAPTION, 0}, {"tool", WS_CAPTION | WS_SYSMENU | WS_THICKFRAME, WS_EX_TOOLWINDOW},
        {"dialog", WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_EX_DLGMODALFRAME}, {"thick", WS_POPUP | WS_THICKFRAME, 0}, {"border", WS_POPUP | WS_BORDER, 0},
        {"popup", WS_POPUP, 0}, {"scroll", WS_OVERLAPPEDWINDOW | WS_VSCROLL | WS_HSCROLL, 0}, {"edge", WS_POPUP, WS_EX_CLIENTEDGE}};
    WNDCLASSEXW wc;
    HWND w;
    size_t i;
    int k;

    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = he_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieEdges"; wc.hIcon = LoadIconW(NULL, (LPCWSTR)IDI_APPLICATION);
    RegisterClassExW(&wc);
    for (i = 0; i < sizeof kinds / sizeof kinds[0]; i++) {
        static const int rows[] = {-1, 0, 3, 7, 8, 12, 20, 29, 30, 31, 100, 185, 191, 192, 199, 200}, columns[] = {-1, 0, 5, 7, 8, 20, 150, 290, 292, 299, 300};
        w = CreateWindowExW(kinds[i].ex, L"KeainieEdges", L"e", kinds[i].style, 60, 50, 300, 200, NULL, NULL, wc.hInstance, NULL);
        ShowWindow(w, SW_SHOWNA);
        for (k = 0; k < (int)(sizeof rows / sizeof rows[0]); k++) he_line(w, kinds[i].name, 1, rows[k], -2, 302);
        for (k = 0; k < (int)(sizeof columns / sizeof columns[0]); k++) he_line(w, kinds[i].name, 0, columns[k], -2, 202);
        DestroyWindow(w);
    }
    /* 最大化着的 */
    w = CreateWindowExW(0, L"KeainieEdges", L"e", WS_OVERLAPPEDWINDOW, 60, 50, 300, 200, NULL, NULL, wc.hInstance, NULL);
    ShowWindow(w, SW_SHOWMAXIMIZED);
    he_line(w, "max", 1, 0, 0, 200); he_line(w, "max", 1, 12, 0, 200); he_line(w, "max", 0, 5, 0, 200); he_line(w, "max", 0, 100, 0, 200);
    printf("Window/he_activate_max\t%lx\n", (unsigned long)he_last);
    he_last = 0; ShowWindow(w, SW_SHOWMINIMIZED); ShowWindow(w, SW_HIDE); he_last = 0; ShowWindow(w, SW_SHOWMINIMIZED);
    printf("Window/he_activate_min\t%lx\n", (unsigned long)he_last);
    he_last = 0; ShowWindow(w, SW_RESTORE);
    printf("Window/he_activate_restore\t%lx\n", (unsigned long)he_last);
    ShowWindow(w, SW_SHOWMINIMIZED); he_last = 0; ShowWindow(w, SW_MINIMIZE);
    {
        HWND other = CreateWindowExW(0, L"KeainieEdges", L"o", WS_OVERLAPPEDWINDOW, 60, 50, 300, 200, NULL, NULL, wc.hInstance, NULL);
        SetWindowLongPtrW(other, GWLP_WNDPROC, (LONG_PTR)DefWindowProcW);
        ShowWindow(other, SW_SHOW); he_last = 0; SetForegroundWindow(w);
        printf("Window/he_activate_iconic\t%lx\n", (unsigned long)he_last);
        he_last = 0x77; SetForegroundWindow(other);
        printf("Window/he_deactivate_iconic\t%lx\n", (unsigned long)he_last);
        DestroyWindow(other);
    }
    DestroyWindow(w);
    UnregisterClassW(L"KeainieEdges", GetModuleHandleW(NULL));
}
