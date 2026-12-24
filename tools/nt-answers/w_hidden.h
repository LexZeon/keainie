/* SPDX-License-Identifier: MIT
 * 藏着的窗口的 DC（文档「GetDC」「GetWindowDC」「GetDCEx」没写裁剪区是什么）：裁剪区空不空、画上去落在哪、
 * 藏着的子窗口画不画到父窗口上；父窗口藏着、自己带 WS_VISIBLE 的；先拿 DC 再藏、再显示的。
 * window.c 在 probe_frame() 以后调 probe_hidden()。 */
static HWND hi_top, hi_kid;

static void hi_box(const char *name, HDC dc)
{
    RECT r = {-7, -7, -7, -7};
    HRGN region = CreateRectRgn(0, 0, 1, 1);
    int kind = GetClipBox(dc, &r), system = GetRandomRgn(dc, region, SYSRGN), box;
    RECT s = {-7, -7, -7, -7};
    box = GetRgnBox(region, &s);
    printf(" %s=%d:%ld,%ld:sys%d,%d:%ld,%ld:vis%d", name, kind, r.right - r.left, r.bottom - r.top, system, box,
           s.right - s.left, s.bottom - s.top, RectVisible(dc, &r));
    DeleteObject(region);
}

static LRESULT CALLBACK hi_proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_ERASEBKGND) return 1;
    if (m == WM_PAINT) { ValidateRect(w, NULL); return 0; }
    return DefWindowProcW(w, m, a, b);
}

static COLORREF hi_under(int x, int y)
{
    HDC dc = GetDC(hi_top);
    COLORREF c;
    GdiFlush();
    c = GetPixel(dc, x, y);
    ReleaseDC(hi_top, dc);
    return c;
}

static void hi_white(void)
{
    HDC dc = GetDC(hi_top);
    RECT r = {0, 0, 200, 200};
    FillRect(dc, &r, GetStockObject(WHITE_BRUSH));
    ReleaseDC(hi_top, dc);
}

static void probe_hidden(void)
{
    WNDCLASSW wc = {0};
    HDC dc;
    RECT all = {0, 0, 60, 60};
    wc.lpfnWndProc = hi_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieHidden";
    RegisterClassW(&wc);
    hi_top = CreateWindowExW(0, wc.lpszClassName, L"P", WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN, 60, 60, 200, 200, NULL, NULL, wc.hInstance, NULL);
    hi_kid = CreateWindowExW(0, wc.lpszClassName, L"C", WS_CHILD | WS_BORDER, 20, 20, 60, 60, hi_top, NULL, wc.hInstance, NULL);

    hi_white();
    printf("Window/hidden_child_dc\t");
    dc = GetDC(hi_kid); hi_box("client", dc);
    FillRect(dc, &all, GetStockObject(BLACK_BRUSH));
    printf(" pixel=%06lx set=%d", GetPixel(dc, 5, 5), SetPixelV(dc, 6, 6, 0)); ReleaseDC(hi_kid, dc);
    dc = GetWindowDC(hi_kid); hi_box("window", dc);
    FillRect(dc, &all, GetStockObject(BLACK_BRUSH)); ReleaseDC(hi_kid, dc);
    printf(" under=%06lx,%06lx\n", hi_under(20, 20), hi_under(40, 40));

    hi_white();
    printf("Window/hidden_child_dcx\t");
    dc = GetDCEx(hi_kid, NULL, DCX_CACHE | DCX_CLIPSIBLINGS); hi_box("cache", dc); ReleaseDC(hi_kid, dc);
    dc = GetDCEx(hi_kid, NULL, DCX_CACHE | DCX_PARENTCLIP); hi_box("parentclip", dc); ReleaseDC(hi_kid, dc);
    printf("\n");

    /* 藏着的边框也不画 */
    hi_white();
    DefWindowProcW(hi_kid, WM_NCPAINT, 1, 0);
    printf("Window/hidden_child_ncpaint\tunder=%06lx\n", hi_under(20, 20));

    /* 拿着 DC 的时候显示、藏起来 */
    dc = GetDC(hi_kid);
    printf("Window/hidden_child_held\t"); hi_box("before", dc);
    ShowWindow(hi_kid, SW_SHOWNA); hi_box("shown", dc);
    FillRect(dc, &all, GetStockObject(BLACK_BRUSH));
    printf(" under=%06lx", hi_under(40, 40));
    ShowWindow(hi_kid, SW_HIDE); hi_box("hidden", dc);
    ReleaseDC(hi_kid, dc);
    printf("\n");

    /* 自己带 WS_VISIBLE、父窗口藏着 */
    ShowWindow(hi_kid, SW_SHOWNA);
    ShowWindow(hi_top, SW_HIDE);
    printf("Window/hidden_parent_dc\t");
    dc = GetDC(hi_kid); hi_box("child", dc); ReleaseDC(hi_kid, dc);
    dc = GetDC(hi_top); hi_box("top", dc);
    FillRect(dc, &all, GetStockObject(BLACK_BRUSH));
    printf(" pixel=%06lx", GetPixel(dc, 5, 5)); ReleaseDC(hi_top, dc);
    dc = GetWindowDC(hi_top); hi_box("topwindow", dc); ReleaseDC(hi_top, dc);
    printf("\n");
    /* WM_SETREDRAW FALSE 的窗口也一样 */
    ShowWindow(hi_top, SW_SHOWNA); hi_white();
    SendMessageW(hi_kid, WM_SETREDRAW, FALSE, 0);
    dc = GetDC(hi_kid);
    printf("Window/hidden_noredraw_dc\t"); hi_box("child", dc);
    FillRect(dc, &all, GetStockObject(BLACK_BRUSH)); ReleaseDC(hi_kid, dc);
    printf(" under=%06lx\n", hi_under(40, 40));
    DestroyWindow(hi_top);
    UnregisterClassW(wc.lpszClassName, wc.hInstance);
}
