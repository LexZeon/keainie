/* SPDX-License-Identifier: MIT
 * 内存 DC、位图、BitBlt（ADR 0281；文档「CreateCompatibleDC」「CreateCompatibleBitmap」「CreateBitmap」「SelectObject」「GetObject」
 * 「BITMAP」「DIBSECTION」「CreateDIBSection」「GetPixel」「SetPixel」「BitBlt」「PatBlt」「FillRect」「CreateSolidBrush」「DeleteDC」
 * 「DeleteObject」「GetCurrentObject」「GetDeviceCaps」「GdiFlush」「Memory Device Contexts」）。
 * 程序先画进内存（内存 DC 里选一张位图，或者自己写 DIB section 的像素），再 BitBlt 一次拷上屏：游戏、播放器、老程序最常见的画法。
 * 只打对错和固定值，不打句柄；颜色打十六进制的 COLORREF（0x00BBGGRR）；和屏幕一样宽的打 W。
 * 有先后的调用先存进变量再打（C 不管 printf 参数谁先算：第一版 set、get 写在同一个 printf 里，mingw 先算了后面的 get）。
 * window.c 在 main 前包含这个文件，probe_fullscreen() 以后调 probe_memdc()。 */

/* BITMAP 的几个字段：宽、高、每行字节、面数、每像素位数、有没有像素指针 */
static void memdc_bitmap_text(char *at, size_t n, HGDIOBJ b)
{
    BITMAP bm;
    int got;
    memset(&bm, 0x55, sizeof bm);
    got = GetObjectW(b, sizeof bm, &bm);
    if (got == 0) {
        snprintf(at, n, "none");
        return;
    }
    snprintf(at, n, "%d:%ldx%ld,%ld,%u,%u,%d", got, bm.bmWidth, bm.bmHeight, bm.bmWidthBytes, (unsigned)bm.bmPlanes,
             (unsigned)bm.bmBitsPixel, bm.bmBits != NULL);
}

static void memdc_dc_text(char *at, size_t n, HDC dc)
{
    char bm[64], horz[16];
    int h = GetDeviceCaps(dc, HORZRES);
    if (h == GetSystemMetrics(SM_CXSCREEN)) snprintf(horz, sizeof horz, "W");
    else snprintf(horz, sizeof horz, "%d", h);
    memdc_bitmap_text(bm, sizeof bm, GetCurrentObject(dc, OBJ_BITMAP));
    snprintf(at, n, "type=%lu bits=%d planes=%d tech=%d horz=%s bitmap=%s", (unsigned long)GetObjectType(dc),
             GetDeviceCaps(dc, BITSPIXEL), GetDeviceCaps(dc, PLANES), GetDeviceCaps(dc, TECHNOLOGY), horz, bm);
}

static LRESULT CALLBACK memdc_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_ERASEBKGND) return 1; /* 不擦：客户区只有程序画的 */
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        BeginPaint(w, &ps);
        EndPaint(w, &ps);
        return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static void memdc_pump(void)
{
    MSG msg;
    int i;
    for (i = 0; i < 64 && PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE); i++) DispatchMessageW(&msg);
}

/* 一个 32 位、`h` 为负（从上往下）或者正（从下往上）的 DIB section */
static HBITMAP memdc_dib(HDC dc, int w, int h, void **bits)
{
    BITMAPINFO bi;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    *bits = NULL;
    return CreateDIBSection(dc, &bi, DIB_RGB_COLORS, bits, NULL, 0);
}

static void probe_memdc(void)
{
    WNDCLASSW wc = {0};
    HINSTANCE self = GetModuleHandleW(NULL);
    HWND w;
    HDC wdc, m, m2, m3, nul;
    HBITMAP b, b2, b3, zero, dib, up, mono, old, def;
    HBRUSH brush, white;
    RECT r;
    char t1[160], t2[160], t3[160];
    DWORD *px;
    void *bits;
    DIBSECTION ds;
    BOOL ok[8];

    wc.lpfnWndProc = memdc_proc;
    wc.hInstance = self;
    wc.lpszClassName = L"KeainieMemDC";
    RegisterClassW(&wc);
    w = CreateWindowExW(WS_EX_TOPMOST, L"KeainieMemDC", L"m", WS_POPUP | WS_VISIBLE, 40, 40, 64, 48, NULL, NULL, self, NULL);
    if (!w) {
        printf("Window/memdc_new\twindow=0\n");
        return;
    }
    memdc_pump();
    wdc = GetDC(w);

    /* 内存 DC：给窗口 DC、给 NULL；选着的是 1×1 单色的那张 */
    m = CreateCompatibleDC(wdc);
    nul = CreateCompatibleDC(NULL);
    memdc_dc_text(t1, sizeof t1, m);
    memdc_dc_text(t2, sizeof t2, nul);
    def = (HBITMAP)GetCurrentObject(m, OBJ_BITMAP);
    printf("Window/memdc_new\twindow=%s null=%s same_default=%d\n", t1, t2, def == GetCurrentObject(nul, OBJ_BITMAP));

    /* 兼容位图：跟着窗口 DC 的、跟着还选着单色那张的内存 DC 的、宽高 0 的；GetObject 要多大 */
    b = CreateCompatibleBitmap(wdc, 16, 8);
    b2 = CreateCompatibleBitmap(m, 16, 8);
    zero = CreateCompatibleBitmap(wdc, 0, 0);
    memdc_bitmap_text(t1, sizeof t1, b);
    memdc_bitmap_text(t2, sizeof t2, b2);
    memdc_bitmap_text(t3, sizeof t3, zero);
    printf("Window/memdc_bitmap\twindow=%s memory=%s zero=%s type=%lu size=%d,%d\n", t1, t2, t3, (unsigned long)GetObjectType(b),
           GetObjectW(b, 0, NULL), GetObjectW(b, sizeof(DIBSECTION), &ds));

    /* 选位图：答原来那张；再选一次答它自己；同一张选进第二个 DC；单色的选进跟屏幕的 DC */
    m2 = CreateCompatibleDC(wdc);
    old = (HBITMAP)SelectObject(m, b);
    ok[0] = old == def;
    ok[1] = GetCurrentObject(m, OBJ_BITMAP) == b;
    ok[2] = SelectObject(m, b) == b;
    ok[3] = SelectObject(m2, b) != NULL;
    ok[4] = SelectObject(m2, b2) != NULL;
    memdc_dc_text(t1, sizeof t1, m);
    printf("Window/memdc_select\told_default=%d current=%d again=%d second_dc=%d mono=%d dc=%s\n", ok[0], ok[1], ok[2], ok[3],
           ok[4], t1);

    /* 在内存 DC 里画：新位图里原来是什么、FillRect、PatBlt 几种、SetPixel、位图外的点 */
    brush = CreateSolidBrush(RGB(10, 20, 30));
    white = (HBRUSH)GetStockObject(WHITE_BRUSH);
    printf("Window/memdc_fill\tfresh=%06lX", (unsigned long)GetPixel(m, 0, 0));
    SetRect(&r, 2, 1, 10, 5);
    ok[0] = FillRect(m, &r, brush) != 0;
    printf(" fill=%d %06lX,%06lX,%06lX,%06lX", ok[0], (unsigned long)GetPixel(m, 2, 1), (unsigned long)GetPixel(m, 9, 4),
           (unsigned long)GetPixel(m, 10, 5), (unsigned long)GetPixel(m, 1, 1));
    SelectObject(m, brush);
    ok[0] = PatBlt(m, 0, 6, 4, 2, PATCOPY);
    ok[1] = PatBlt(m, 4, 6, 4, 2, BLACKNESS);
    ok[2] = PatBlt(m, 8, 6, 4, 2, WHITENESS);
    ok[3] = PatBlt(m, 2, 1, 2, 2, DSTINVERT);
    printf(" pat=%d%d%d%d %06lX,%06lX,%06lX,%06lX", ok[0], ok[1], ok[2], ok[3], (unsigned long)GetPixel(m, 0, 6),
           (unsigned long)GetPixel(m, 4, 6), (unsigned long)GetPixel(m, 8, 6), (unsigned long)GetPixel(m, 2, 1));
    {
        COLORREF set = SetPixel(m, 12, 2, RGB(1, 2, 3));
        COLORREF got = GetPixel(m, 12, 2);
        COLORREF set_out = SetPixel(m, 16, 0, RGB(1, 2, 3));
        printf(" set=%06lX,%06lX set_outside=%08lX outside=%08lX,%08lX,%08lX\n", (unsigned long)set, (unsigned long)got,
               (unsigned long)set_out, (unsigned long)GetPixel(m, 16, 0), (unsigned long)GetPixel(m, -1, 0),
               (unsigned long)GetPixel(m, 0, 8));
    }

    /* 单色位图：设几种颜色，SetPixel 答什么、读回来是什么（分清按亮度、按和背景色一样不一样、按最近的颜色） */
    {
        static const COLORREF tries[] = {RGB(255, 255, 255), RGB(0, 0, 0),       RGB(10, 20, 30),    RGB(200, 200, 200),
                                         RGB(127, 127, 127), RGB(128, 128, 128), RGB(255, 0, 0),     RGB(0, 255, 0),
                                         RGB(0, 0, 255),     RGB(255, 255, 0),   RGB(128, 128, 127), RGB(192, 192, 192)};
        int i;
        printf("Window/memdc_mono\tfresh=%06lX", (unsigned long)GetPixel(m2, 0, 0));
        for (i = 0; i < (int)(sizeof tries / sizeof tries[0]); i++) {
            COLORREF set = SetPixel(m2, i, 0, tries[i]);
            printf(" %06lX=%06lX,%06lX", (unsigned long)tries[i], (unsigned long)set, (unsigned long)GetPixel(m2, i, 0));
        }
        printf("\n");
    }

    /* BitBlt 内存到内存：整块、挪一下、来源出界、宽给负的、几种光栅操作 */
    m3 = CreateCompatibleDC(wdc);
    b3 = CreateCompatibleBitmap(wdc, 16, 8);
    SelectObject(m3, b3);
    PatBlt(m3, 0, 0, 16, 8, WHITENESS);
    SetPixel(m, 0, 0, RGB(0x11, 0x22, 0x33));
    SetPixel(m, 15, 7, RGB(0x44, 0x55, 0x66));
    ok[0] = BitBlt(m3, 0, 0, 16, 8, m, 0, 0, SRCCOPY);
    printf("Window/memdc_blt\tcopy=%d %06lX,%06lX,%06lX", ok[0], (unsigned long)GetPixel(m3, 0, 0), (unsigned long)GetPixel(m3, 15, 7),
           (unsigned long)GetPixel(m3, 2, 1));
    PatBlt(m3, 0, 0, 16, 8, WHITENESS);
    ok[0] = BitBlt(m3, 4, 2, 4, 4, m, 0, 0, SRCCOPY);
    printf(" offset=%d %06lX,%06lX,%06lX", ok[0], (unsigned long)GetPixel(m3, 4, 2), (unsigned long)GetPixel(m3, 3, 2),
           (unsigned long)GetPixel(m3, 8, 2));
    PatBlt(m3, 0, 0, 16, 8, WHITENESS);
    ok[0] = BitBlt(m3, 0, 0, 8, 4, m, 12, 6, SRCCOPY);
    printf(" past=%d %06lX,%06lX,%06lX", ok[0], (unsigned long)GetPixel(m3, 3, 1), (unsigned long)GetPixel(m3, 4, 1),
           (unsigned long)GetPixel(m3, 3, 2));
    PatBlt(m3, 0, 0, 16, 8, WHITENESS);
    ok[0] = BitBlt(m3, 8, 0, -4, 4, m, 0, 0, SRCCOPY);
    printf(" negative=%d %06lX,%06lX,%06lX\n", ok[0], (unsigned long)GetPixel(m3, 4, 0), (unsigned long)GetPixel(m3, 7, 0),
           (unsigned long)GetPixel(m3, 8, 0));

    PatBlt(m3, 0, 0, 16, 8, WHITENESS);
    SetPixel(m3, 0, 0, RGB(0xF0, 0x0F, 0x55));
    SetPixel(m3, 1, 0, RGB(0xF0, 0x0F, 0x55));
    SetPixel(m3, 2, 0, RGB(0xF0, 0x0F, 0x55));
    SetPixel(m3, 3, 0, RGB(0xF0, 0x0F, 0x55));
    ok[0] = BitBlt(m3, 0, 0, 1, 1, m, 0, 0, SRCINVERT);
    ok[1] = BitBlt(m3, 1, 0, 1, 1, m, 0, 0, SRCAND);
    ok[2] = BitBlt(m3, 2, 0, 1, 1, m, 0, 0, SRCPAINT);
    ok[3] = BitBlt(m3, 3, 0, 1, 1, m, 0, 0, NOTSRCCOPY);
    ok[4] = BitBlt(m3, 4, 0, 1, 1, m, 0, 0, BLACKNESS);
    ok[5] = BitBlt(m3, 5, 0, 1, 1, NULL, 0, 0, WHITENESS);
    ok[6] = BitBlt(m3, 6, 0, 1, 1, NULL, 0, 0, SRCCOPY);
    printf("Window/memdc_rop\tok=%d%d%d%d%d%d%d %06lX,%06lX,%06lX,%06lX,%06lX,%06lX\n", ok[0], ok[1], ok[2], ok[3], ok[4], ok[5], ok[6],
           (unsigned long)GetPixel(m3, 0, 0), (unsigned long)GetPixel(m3, 1, 0), (unsigned long)GetPixel(m3, 2, 0),
           (unsigned long)GetPixel(m3, 3, 0), (unsigned long)GetPixel(m3, 4, 0), (unsigned long)GetPixel(m3, 5, 0));

    /* 上屏：先把客户区涂白，内存拷到窗口 DC，再从窗口 DC 读回来；窗口 DC 拷回内存 */
    SetRect(&r, 0, 0, 64, 48);
    FillRect(wdc, &r, white);
    ok[0] = BitBlt(wdc, 0, 0, 16, 8, m, 0, 0, SRCCOPY);
    GdiFlush();
    printf("Window/memdc_window\tto_window=%d %06lX,%06lX,%06lX", ok[0], (unsigned long)GetPixel(wdc, 0, 0),
           (unsigned long)GetPixel(wdc, 2, 1), (unsigned long)GetPixel(wdc, 15, 7));
    SetRect(&r, 20, 10, 30, 20);
    FillRect(wdc, &r, brush);
    PatBlt(m3, 0, 0, 16, 8, WHITENESS);
    ok[0] = BitBlt(m3, 0, 0, 16, 8, wdc, 18, 8, SRCCOPY);
    printf(" from_window=%d %06lX,%06lX outside=%08lX\n", ok[0], (unsigned long)GetPixel(m3, 2, 2), (unsigned long)GetPixel(m3, 1, 1),
           (unsigned long)GetPixel(wdc, 64, 0));

    /* DIB section：程序直接写像素、GDI 画了程序读得到；从上往下的、从下往上的；GetObject 答 DIBSECTION */
    dib = memdc_dib(wdc, 8, -4, &bits);
    px = (DWORD *)bits;
    memset(&ds, 0x55, sizeof ds);
    ok[0] = GetObjectW(dib, sizeof ds, &ds);
    printf("Window/memdc_dib\tthere=%d bits=%d getobject=%d,%d %ldx%ld,%ld,%u bmbits=%d header=%lu,%ld,%ld,%u,%lu,%lu",
           dib != NULL, bits != NULL, ok[0], GetObjectW(dib, 0, NULL), ds.dsBm.bmWidth, ds.dsBm.bmHeight, ds.dsBm.bmWidthBytes,
           (unsigned)ds.dsBm.bmBitsPixel, ds.dsBm.bmBits == bits, (unsigned long)ds.dsBmih.biSize, ds.dsBmih.biWidth,
           ds.dsBmih.biHeight, (unsigned)ds.dsBmih.biBitCount, (unsigned long)ds.dsBmih.biSizeImage,
           (unsigned long)ds.dsBmih.biCompression);
    if (dib && px) {
        printf(" zero=%08lX", (unsigned long)px[0]);
        px[0] = 0x00112233;
        px[9] = 0xFF445566;
        SelectObject(m3, dib);
        printf(" read=%06lX,%06lX", (unsigned long)GetPixel(m3, 0, 0), (unsigned long)GetPixel(m3, 1, 1));
        SetRect(&r, 2, 0, 4, 1);
        FillRect(m3, &r, brush);
        SetPixel(m3, 7, 3, RGB(0xAB, 0xCD, 0xEF));
        GdiFlush();
        printf(" wrote=%08lX,%08lX,%08lX", (unsigned long)px[2], (unsigned long)px[3], (unsigned long)px[31]);
        ok[1] = BitBlt(wdc, 32, 0, 8, 4, m3, 0, 0, SRCCOPY);
        GdiFlush();
        printf(" to_window=%d %06lX", ok[1], (unsigned long)GetPixel(wdc, 32, 0));
        SelectObject(m3, b3);
    }
    printf("\n");
    up = memdc_dib(NULL, 4, 4, &bits);
    px = (DWORD *)bits;
    if (up && px) {
        px[0] = 0x000000FF;
        SelectObject(m3, up);
        printf("Window/memdc_dib_up\tbottom=%06lX top=%06lX\n", (unsigned long)GetPixel(m3, 0, 3), (unsigned long)GetPixel(m3, 0, 0));
        SelectObject(m3, b3);
    } else {
        printf("Window/memdc_dib_up\tthere=%d\n", up != NULL);
    }

    /* CreateBitmap 自己给像素：1 位、32 位 */
    {
        static const WORD mono_bits[2] = {0x00A0, 0x0050}; /* 每行 2 字节对齐：第 0 行 1010…、第 1 行 0101… */
        static const DWORD color_bits[4] = {0x00102030, 0x00405060, 0x00708090, 0x00A0B0C0};
        HBITMAP c;
        mono = CreateBitmap(4, 2, 1, 1, mono_bits);
        c = CreateBitmap(2, 2, 1, 32, color_bits);
        memdc_bitmap_text(t1, sizeof t1, mono);
        memdc_bitmap_text(t2, sizeof t2, c);
        SelectObject(m3, mono);
        printf("Window/memdc_create_bitmap\tmono=%s %06lX,%06lX,%06lX color=%s", t1, (unsigned long)GetPixel(m3, 0, 0),
               (unsigned long)GetPixel(m3, 1, 0), (unsigned long)GetPixel(m3, 0, 1), t2);
        SelectObject(m3, c);
        printf(" %06lX,%06lX\n", (unsigned long)GetPixel(m3, 0, 0), (unsigned long)GetPixel(m3, 1, 1));
        SelectObject(m3, b3);
        DeleteObject(c);
    }

    /* 单色和彩色互拷：单色来源到彩色目标看目标 DC 的文字、背景颜色；彩色来源到单色目标看来源 DC 的背景颜色 */
    {
        HDC mc = CreateCompatibleDC(wdc), cc = CreateCompatibleDC(wdc);
        HBITMAP mb = CreateBitmap(4, 1, 1, 1, NULL), cb = CreateCompatibleBitmap(wdc, 4, 1);
        COLORREF c[4];
        int i;
        SelectObject(mc, mb);
        SelectObject(cc, cb);
        SetPixel(mc, 0, 0, RGB(255, 255, 255));
        SetPixel(mc, 1, 0, RGB(0, 0, 0));
        SetTextColor(cc, RGB(0x11, 0x22, 0x33));
        SetBkColor(cc, RGB(0x44, 0x55, 0x66));
        SetTextColor(mc, RGB(0x77, 0x88, 0x99));
        SetBkColor(mc, RGB(0xAA, 0xBB, 0xCC));
        ok[0] = BitBlt(cc, 0, 0, 2, 1, mc, 0, 0, SRCCOPY);
        for (i = 0; i < 2; i++) c[i] = GetPixel(cc, i, 0);
        printf("Window/memdc_mono_blt\tto_color=%d %06lX,%06lX", ok[0], (unsigned long)c[0], (unsigned long)c[1]);
        SetPixel(cc, 0, 0, RGB(0xAA, 0xBB, 0xCC));
        SetPixel(cc, 1, 0, RGB(0x44, 0x55, 0x66));
        SetPixel(cc, 2, 0, RGB(255, 255, 255));
        SetPixel(cc, 3, 0, RGB(0, 0, 0));
        SetBkColor(cc, RGB(0x44, 0x55, 0x66));
        SetBkColor(mc, RGB(0xAA, 0xBB, 0xCC));
        ok[0] = BitBlt(mc, 0, 0, 4, 1, cc, 0, 0, SRCCOPY);
        for (i = 0; i < 4; i++) c[i] = GetPixel(mc, i, 0);
        printf(" to_mono=%d %06lX,%06lX,%06lX,%06lX\n", ok[0], (unsigned long)c[0], (unsigned long)c[1], (unsigned long)c[2],
               (unsigned long)c[3]);
        DeleteDC(mc);
        DeleteDC(cc);
        DeleteObject(mb);
        DeleteObject(cb);
    }

    /* 宽高给负的：是照镜子、挪过去，还是不画（来源每个点都不一样才分得清） */
    {
        HDC s1 = CreateCompatibleDC(wdc), d1 = CreateCompatibleDC(wdc);
        HBITMAP sb = CreateCompatibleBitmap(wdc, 8, 2), db = CreateCompatibleBitmap(wdc, 8, 2);
        COLORREF c[8];
        int i;
        SelectObject(s1, sb);
        SelectObject(d1, db);
        for (i = 0; i < 8; i++) {
            SetPixel(s1, i, 0, RGB(i + 1, 0, 0));
            SetPixel(s1, i, 1, RGB(0, i + 1, 0));
        }
        PatBlt(d1, 0, 0, 8, 2, WHITENESS);
        ok[0] = BitBlt(d1, 6, 0, -4, 1, s1, 2, 0, SRCCOPY);
        for (i = 0; i < 8; i++) c[i] = GetPixel(d1, i, 0);
        printf("Window/memdc_negative\twidth=%d", ok[0]);
        for (i = 0; i < 8; i++) printf("%s%lX", i ? "," : " ", (unsigned long)c[i]);
        PatBlt(d1, 0, 0, 8, 2, WHITENESS);
        ok[0] = BitBlt(d1, 0, 2, 2, -2, s1, 0, 2, SRCCOPY);
        c[0] = GetPixel(d1, 0, 0);
        c[1] = GetPixel(d1, 0, 1);
        printf(" height=%d %lX,%lX", ok[0], (unsigned long)c[0], (unsigned long)c[1]);
        PatBlt(d1, 0, 0, 8, 2, WHITENESS);
        ok[0] = PatBlt(d1, 4, 0, -2, 1, BLACKNESS);
        for (i = 0; i < 8; i++) c[i] = GetPixel(d1, i, 0);
        printf(" pat=%d", ok[0]);
        for (i = 0; i < 8; i++) printf("%s%lX", i ? "," : " ", (unsigned long)c[i]);
        printf("\n");
        DeleteDC(s1);
        DeleteDC(d1);
        DeleteObject(sb);
        DeleteObject(db);
    }

    /* DIBSECTION 里别的格子、24 位的 DIB、GetObject 只给 BITMAP 那么大 */
    {
        BITMAPINFO bi;
        HBITMAP d24;
        BYTE *b24 = NULL;
        HDC dc24 = CreateCompatibleDC(wdc);
        memset(&ds, 0x55, sizeof ds);
        printf("Window/memdc_dib_more\tsmall=%d", GetObjectW(dib, sizeof(BITMAP), &ds));
        memset(&ds, 0x55, sizeof ds);
        printf(" between=%d", GetObjectW(dib, sizeof(BITMAP) + 8, &ds));
        memset(&ds, 0x55, sizeof ds);
        ok[0] = GetObjectW(dib, sizeof ds, &ds);
        printf(" fields=%lX,%lX,%lX section=%d offset=%lu pels=%ld,%ld used=%lu,%lu planes=%u", (unsigned long)ds.dsBitfields[0],
               (unsigned long)ds.dsBitfields[1], (unsigned long)ds.dsBitfields[2], ds.dshSection != NULL, (unsigned long)ds.dsOffset,
               ds.dsBmih.biXPelsPerMeter, ds.dsBmih.biYPelsPerMeter, (unsigned long)ds.dsBmih.biClrUsed,
               (unsigned long)ds.dsBmih.biClrImportant, (unsigned)ds.dsBmih.biPlanes);
        memset(&bi, 0, sizeof bi);
        bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
        bi.bmiHeader.biWidth = 3;
        bi.bmiHeader.biHeight = -2;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 24;
        bi.bmiHeader.biCompression = BI_RGB;
        d24 = CreateDIBSection(wdc, &bi, DIB_RGB_COLORS, (void **)&b24, NULL, 0);
        memset(&ds, 0x55, sizeof ds);
        ok[1] = GetObjectW(d24, sizeof ds, &ds);
        printf(" d24=%d %d %ldx%ld,%ld,%u image=%lu", d24 != NULL, ok[1], ds.dsBm.bmWidth, ds.dsBm.bmHeight, ds.dsBm.bmWidthBytes,
               (unsigned)ds.dsBm.bmBitsPixel, (unsigned long)ds.dsBmih.biSizeImage);
        if (d24 && b24) {
            COLORREF c0, c1;
            b24[0] = 0x33;
            b24[1] = 0x22;
            b24[2] = 0x11;
            SelectObject(dc24, d24);
            c0 = GetPixel(dc24, 0, 0);
            SetPixel(dc24, 0, 1, RGB(0xAB, 0xCD, 0xEF));
            GdiFlush();
            c1 = GetPixel(dc24, 2, 1);
            printf(" read=%06lX row1=%02X%02X%02X,%02X right=%06lX", (unsigned long)c0, b24[12], b24[13], b24[14], b24[9],
                   (unsigned long)c1);
        }
        printf("\n");
        DeleteDC(dc24);
        DeleteObject(d24);
    }

    /* 删：选着的位图 DeleteObject、选着位图的 DC DeleteDC，之后那张还在不在、还能不能选 */
    ok[0] = DeleteObject(b);
    ok[1] = GetObjectType(b) == OBJ_BITMAP;
    ok[2] = DeleteDC(m);
    ok[3] = GetObjectType(b) == OBJ_BITMAP;
    ok[4] = DeleteDC(m2);
    ok[5] = GetObjectType(b2) == OBJ_BITMAP;
    ok[6] = SelectObject(m3, b2) != NULL;
    ok[7] = DeleteObject(b3);
    printf("Window/memdc_delete\tselected=%d still=%d dc=%d after_dc=%d dc2=%d kept=%d reselect=%d unselected=%d", ok[0], ok[1],
           ok[2], ok[3], ok[4], ok[5], ok[6], ok[7]);
    ok[0] = DeleteDC(m3);
    ok[1] = DeleteObject(b2);
    ok[2] = DeleteObject(b2);
    ok[3] = DeleteObject(dib);
    ok[4] = DeleteObject(up);
    ok[5] = DeleteObject(mono);
    ok[6] = DeleteObject(zero);
    ok[7] = GetObjectType(zero) == OBJ_BITMAP;
    printf(" rest=%d%d%d%d%d%d%d%d\n", ok[0], ok[1], ok[2], ok[3], ok[4], ok[5], ok[6], ok[7]);

    /* DeleteObject 给 DC：第一版真 Windows 答 1、可 DC 还在。看它是不是什么都不做（之后 DeleteDC 还成不成）。
     * 借来的 gdi32 把它当 DeleteDC，系统调用这一层分不出，单独成一行 */
    {
        HDC lone = CreateCompatibleDC(NULL);
        BOOL by_object = DeleteObject(lone);
        DWORD after = GetObjectType(lone);
        BOOL by_dc = DeleteDC(lone);
        DWORD last = GetObjectType(lone);
        printf("Window/memdc_delete_dc\tby_object=%d after=%lu by_dc=%d last=%lu null_dc=%d\n", by_object, (unsigned long)after, by_dc,
               (unsigned long)last, DeleteDC(nul));
    }

    DeleteObject(brush);
    ReleaseDC(w, wdc);
    DestroyWindow(w);
    memdc_pump();
}
