/* SPDX-License-Identifier: MIT
 * 看得见的那块、很大的坐标（文档「Extended Window Styles」的 WS_EX_TRANSPARENT，「GetRandomRgn」的 SYSRGN，「PathToRegion」「SelectClipPath」
 * 「ScrollWindowEx」）：带 WS_EX_TRANSPARENT 的兄弟、子窗口从 DC 里去不去掉；坐标快到 INT_MAX 的路径换成区域；滚动矩形右、下是 INT_MAX。
 * window.c 在 probe_barmdi() 以后调 probe_seethru()、probe_hugepath()、probe_hugepoly()、probe_hugescroll()。 */
static HWND st_make(HWND parent, DWORD style, DWORD ex, int x, int y, int w, int h)
{
    return CreateWindowExW(ex, L"KeainieSeeThru", L"", (parent ? WS_CHILD : WS_OVERLAPPEDWINDOW) | WS_VISIBLE | style, x, y, w, h, parent, NULL, GetModuleHandleW(NULL), NULL);
}

/* 窗口的 DC 看得见的那块，换成客户区坐标：外框和几块 */
static void st_seen(const char *name, HWND w)
{
    HDC dc = GetDC(w);
    HRGN rgn = CreateRectRgn(0, 0, 0, 0);
    RECT box = {0};
    POINT o = {0, 0};
    char bytes[2000];
    int kind = 0;
    if (GetRandomRgn(dc, rgn, 4) == 1) { ClientToScreen(w, &o); OffsetRgn(rgn, -o.x, -o.y); kind = GetRgnBox(rgn, &box); }
    GetRegionData(rgn, sizeof(bytes), (RGNDATA *)bytes);
    printf("Window/seethru_%s\t%d %ld,%ld,%ld,%ld pieces=%lu\n", name, kind, box.left, box.top, box.right, box.bottom, ((RGNDATA *)bytes)->rdh.nCount);
    DeleteObject(rgn); ReleaseDC(w, dc);
}

static HWND st_open(void)
{
    WNDCLASSW wc = {0};
    HWND top;
    wc.lpfnWndProc = DefWindowProcW; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieSeeThru"; wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&wc);
    top = st_make(NULL, 0, 0, 100, 100, 400, 300);
    bar_pump(50);
    return top;
}

static void probe_seethru(void)
{
    HWND top = st_open(), under, inner, over;
    /* under 里有 inner，over 盖住右半边 */
    under = st_make(top, WS_CLIPSIBLINGS, 0, 10, 10, 100, 80); inner = st_make(under, 0, 0, 0, 0, 100, 80);
    over = st_make(top, WS_CLIPSIBLINGS, 0, 60, 10, 100, 80); SetWindowPos(over, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    st_seen("solid", under); st_seen("solid_inside", inner);
    SetWindowLongW(over, GWL_EXSTYLE, WS_EX_TRANSPARENT); SetWindowPos(over, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
    st_seen("late", under); st_seen("late_inside", inner);
    DestroyWindow(over); over = st_make(top, WS_CLIPSIBLINGS, WS_EX_TRANSPARENT, 60, 10, 100, 80); SetWindowPos(over, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    st_seen("sibling", under); st_seen("sibling_inside", inner);
    SetWindowPos(under, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); st_seen("transparent_below", over);
    DestroyWindow(top); bar_pump(30);
    /* 父窗口有 WS_CLIPCHILDREN */
    top = CreateWindowW(L"KeainieSeeThru", L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN, 100, 100, 400, 300, NULL, NULL, GetModuleHandleW(NULL), NULL);
    over = st_make(top, 0, 0, 60, 10, 100, 80); bar_pump(30); st_seen("parent_solid", top); DestroyWindow(over); over = st_make(top, 0, WS_EX_TRANSPARENT, 60, 10, 100, 80); bar_pump(30); st_seen("parent_transparent", top);
    DestroyWindow(top); bar_pump(30);
}

static void st_shape(HDC dc, int kind, int n)
{
    POINT p[3] = {{-n, -n}, {n, 0}, {-n, n}};
    BeginPath(dc);
    if (kind == 0) Rectangle(dc, -n, -n, n, n);
    if (kind == 1) Polygon(dc, p, 3);
    if (kind == 2) Ellipse(dc, -n, -n, n, n);
    EndPath(dc);
}
static void probe_hugepath(void)
{
    /* 高到 INT_MAX / 20 的算太大；斜的每行一块，再大的要好几秒，不问 */
    static const struct { int kind, n; } asks[] = {{0, 30000}, {0, 1 << 25}, {0, 0x3333333}, {0, 0x3333334}, {0, 0x3fffffe}, {0, 0x7ffffff}, {0, 0x8000000},
        {1, 30000}, {2, 30000}, {2, 0x1000000}};
    static const char *kinds[] = {"rect", "triangle", "ellipse"};
    int i;
    for (i = 0; i < 10; i++) {
        HDC dc = CreateCompatibleDC(NULL);
        HBITMAP bits = CreateBitmap(100, 100, 1, 1, NULL), old = SelectObject(dc, bits);
        RECT box = {0};
        HRGN rgn;
        DWORD start = GetTickCount(), error;
        int kind, k = asks[i].kind, n = asks[i].n;
        BOOL done;
        st_shape(dc, k, n); SetLastError(0xdead); rgn = PathToRegion(dc); error = rgn ? 0 : GetLastError();
        kind = rgn ? GetRgnBox(rgn, &box) : 0;
        printf("Window/hugepath_%s_%x\tregion=%d,%d,%ld,%ld,%ld,%ld error=%lu", kinds[k], n, rgn != NULL, k ? 0 : kind, box.left, box.top, box.right, box.bottom, error);
        if (rgn) DeleteObject(rgn);
        st_shape(dc, k, n); SetLastError(0xdead); done = SelectClipPath(dc, RGN_COPY); error = done ? 0 : GetLastError();
        kind = GetClipBox(dc, &box);
        printf(" clip=%d error=%lu box=%d,%ld,%ld,%ld,%ld in=%d slow=%d\n", done, error, kind, box.left, box.top, box.right, box.bottom, PtVisible(dc, 50, 50), GetTickCount() - start > 5000);
        SelectObject(dc, old); DeleteObject(bits); DeleteDC(dc);
    }
}
/* 顶点很远的多边形区域（文档「CreatePolygonRgn」「CreatePolyPolygonRgn」）：矩形样的四边形，坐标装不下 28.4 定点的 */
static void probe_hugepoly(void)
{
    static const int far_out[] = {30000, 0x3333333, 0x3333334, 0x3fffffe, 0x7fffffe, 0x7ffffff, 0x8000000, 0x8000005, 0x10000005, 0x20000000, 0x7ffffffe, 0x7fffffff};
    int i, k;
    for (i = 0; i < 12; i++) for (k = 0; k < 3; k++) {
        int n = far_out[i];
        POINT box4[4] = {{-n, -n}, {n, -n}, {n, n}, {-n, n}}, half[4] = {{0, 0}, {n, 0}, {n, 10}, {0, 10}}, slope[3] = {{-n, 0}, {n, 0}, {n, 20}};
        RECT box = {0};
        DWORD error, start = GetTickCount();
        HRGN rgn;
        int kind, inside;
        if (k == 2 && n == 0x7ffffff) continue; /* 两头的差也装不下：绕回来的，左边多出一列 */
        SetLastError(0xdead); rgn = CreatePolygonRgn(k == 0 ? box4 : k == 1 ? half : slope, k == 2 ? 3 : 4, WINDING); error = rgn ? 0 : GetLastError();
        kind = rgn ? GetRgnBox(rgn, &box) : 0; inside = rgn ? PtInRegion(rgn, 5, 5) : 0;
        printf("Window/hugepoly_%s_%x\tregion=%d,%d,%ld,%ld,%ld,%ld error=%lu in=%d slow=%d\n", k == 0 ? "box" : k == 1 ? "half" : "slope", n, rgn != NULL, kind, box.left, box.top, box.right, box.bottom, error, inside, GetTickCount() - start > 5000);
        if (rgn) DeleteObject(rgn);
    }
}
static void probe_hugescroll(void)
{
    static const RECT areas[] = {{-10000, -10000, 2000, 2000}, {0, 0, 0x3ffffff, 0x3ffffff}, {0, 0, INT_MAX - 2000, INT_MAX - 2000}, {0, 0, INT_MAX, INT_MAX}};
    int i;
    for (i = 0; i < 4; i++) {
        HWND top = st_open(), kid = st_make(top, 0, 0, 20, 30, 40, 20), low = st_make(top, 0, 0, 20, 100, 40, 20);
        RECT a, b;
        HDC dc = GetDC(top);
        int kind, moved;
        HBRUSH red = CreateSolidBrush(RGB(255, 0, 0));
        RECT spot = {200, 60, 210, 70};
        FillRect(dc, &spot, red); GdiFlush();
        kind = ScrollWindowEx(top, 0, -20, &areas[i], NULL, NULL, NULL, SW_SCROLLCHILDREN | SW_INVALIDATE);
        moved = GetPixel(dc, 205, 45) == RGB(255, 0, 0); DeleteObject(red); ReleaseDC(top, dc);
        GetWindowRect(kid, &a); GetWindowRect(low, &b); MapWindowPoints(NULL, top, (POINT *)&a, 2); MapWindowPoints(NULL, top, (POINT *)&b, 2);
        printf("Window/hugescroll_%d\t%d pixels=%d %ld,%ld %ld,%ld\n", i, kind, moved, a.left, a.top, b.left, b.top);
        DestroyWindow(top); bar_pump(20);
    }
}
