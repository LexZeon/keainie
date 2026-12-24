/* SPDX-License-Identifier: MIT
 * 分层窗口（文档「Window Features」的 Layered Windows、「UpdateLayeredWindow」「SetLayeredWindowAttributes」「GetLayeredWindowAttributes」
 * 「BLENDFUNCTION」「Extended Window Styles」的 WS_EX_LAYERED、「WindowFromPoint」）。GTK 的主窗口、菜单、提示，Qt 的半透明窗口、菜单阴影都靠它。
 * 底下先垫一扇纯色的置顶窗口（颜色 0x204060 这种），上面的分层窗口也置顶，屏幕上读几个点看混成了什么；再问点上去归谁、收到哪些消息、
 * 两套（给一个总的透明度、自己交一张带透明度的图）换着用时答什么。屏幕上的颜色等合成器一会儿再读。
 * window.c 在 main 前包含这个文件，probe_send() 以后调 probe_layered()。 */

static HWND lay_under;
static COLORREF lay_color = RGB(0x20, 0x40, 0x60);
static char lay_log[1500];
static int lay_on;

static LRESULT CALLBACK lay_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    size_t at = strlen(lay_log);
    if (lay_on && at + 40 < sizeof(lay_log) && m != 0x7f && m != 0x31f && m < 0xc000)
        snprintf(lay_log + at, sizeof(lay_log) - at, "%s%04x", at ? " " : "", m);
    if (m == WM_PAINT) { PAINTSTRUCT p; HDC d = BeginPaint(w, &p); RECT r = {0, 0, 400, 400}; HBRUSH b = CreateSolidBrush(RGB(0xE0, 0x10, 0x80)); FillRect(d, &r, b); DeleteObject(b); EndPaint(w, &p); return 0; }
    return DefWindowProcW(w, m, wp, lp);
}

static LRESULT CALLBACK lay_under_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_PAINT) { PAINTSTRUCT p; HDC d = BeginPaint(w, &p); RECT r = {0, 0, 400, 400}; HBRUSH b = CreateSolidBrush(lay_color); FillRect(d, &r, b); DeleteObject(b); EndPaint(w, &p); return 0; }
    return DefWindowProcW(w, m, wp, lp);
}

static void lay_pump(int ms)
{
    DWORD end = GetTickCount() + ms; MSG m;
    do { while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(5); } while (GetTickCount() < end);
}

static unsigned long lay_pixel(int x, int y)
{
    HDC d = GetDC(NULL); COLORREF c = GetPixel(d, x, y); ReleaseDC(NULL, d);
    return (unsigned long)c;
}

/* 屏幕上 (120 + x, 120 + y) 那一点，等到连着两次一样 */
static unsigned long lay_at(int x, int y)
{
    unsigned long a, b = 0; int i;
    for (i = 0; i < 20; i++) { a = lay_pixel(120 + x, 120 + y); lay_pump(40); b = lay_pixel(120 + x, 120 + y); if (a == b && i > 1) break; }
    return b;
}

static void lay_back(COLORREF c)
{
    lay_color = c; InvalidateRect(lay_under, NULL, FALSE); UpdateWindow(lay_under); lay_pump(60);
}

static HWND lay_make(DWORD ex, DWORD style, int show)
{
    HWND w = CreateWindowExW(ex | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, L"KeainieLayered", L"l", style, 120, 120, 100, 80, NULL, NULL, GetModuleHandleW(NULL), NULL);
    if (show) ShowWindow(w, SW_SHOWNOACTIVATE);
    lay_pump(30);
    return w;
}

static const char *lay_who(HWND w, int x, int y)
{
    POINT p = {120 + x, 120 + y}; HWND h = WindowFromPoint(p);
    return h == w ? "me" : h == lay_under ? "under" : h ? "other" : "none";
}

/* w×h 的 32 位 DIB，(x, y) 是 f(x, y) 的 0xAARRGGBB */
static HDC lay_picture(int w, int h, DWORD (*f)(int, int), HBITMAP *out)
{
    BITMAPINFO bi; void *bits = NULL; HDC d = CreateCompatibleDC(NULL); int x, y;
    ZeroMemory(&bi, sizeof bi); bi.bmiHeader.biSize = sizeof(bi.bmiHeader); bi.bmiHeader.biWidth = w; bi.bmiHeader.biHeight = -h; bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32;
    *out = CreateDIBSection(d, &bi, DIB_RGB_COLORS, &bits, NULL, 0); SelectObject(d, *out);
    for (y = 0; y < h; y++) for (x = 0; x < w; x++) ((DWORD *)bits)[y * w + x] = f(x, y);
    return d;
}

/* 每 10 点一格：0 全透明，1 几乎透明的黑，2 半透明的红（预乘），3 不透明的绿，4 没预乘的（颜色比透明度大），5 0x01 的白，6 0x80 的黑，7 0xC0 的蓝 */
static DWORD lay_steps(int x, int y)
{
    static const DWORD c[10] = {0x00000000, 0x01000000, 0x80800000, 0xFF00FF00, 0x40FFFFFF, 0x01010101, 0x80000000, 0xC00000C0, 0x00FFFFFF, 0xFF123456};
    (void)y; return c[x / 10 % 10];
}
static DWORD lay_solid(int x, int y) { (void)x; (void)y; return 0xFF336699; }
static DWORD lay_ramp(int x, int y) { DWORD a = (DWORD)(y * 100 + x) & 0xff; (void)y; return a << 24 | (a * 0xC8 / 255) << 16 | (a / 2) << 8; }

static void lay_row(char *t, size_t n)
{
    int i; size_t at = 0;
    for (i = 0; i < 10; i++) at += (size_t)snprintf(t + at, n - at, "%s%06lX", i ? "," : "", lay_at(i * 10 + 5, 5));
}

static BOOL lay_give(HWND w, POINT *to, SIZE *size, HDC from, POINT *at, COLORREF key, int alpha, int format, DWORD flags)
{
    BLENDFUNCTION b = {AC_SRC_OVER, 0, (BYTE)alpha, (BYTE)format};
    SetLastError(0);
    return UpdateLayeredWindow(w, NULL, to, size, from, at, key, alpha < 0 ? NULL : &b, flags);
}

static void lay_attributes(void)
{
    static const int alphas[] = {0, 1, 2, 64, 127, 128, 200, 254, 255};
    static const COLORREF backs[] = {RGB(0x20, 0x40, 0x60), RGB(255, 255, 255), RGB(0, 0, 0)};
    HWND w = lay_make(WS_EX_LAYERED, WS_POPUP, 1); COLORREF key = 0x99; BYTE a = 0x99; DWORD f = 0x99; BOOL ok; unsigned i, j; char t[400]; size_t at; DWORD e;
    SetLastError(0); ok = GetLayeredWindowAttributes(w, &key, &a, &f); e = GetLastError();
    printf("Window/layered_untouched\tget=%d error=%lu key=%lx alpha=%x flags=%lx visible=%d pixel=%06lX at=%s\n", ok, e, key, a, f, IsWindowVisible(w), lay_at(5, 5), lay_who(w, 5, 5));
    SetLastError(0); ok = SetLayeredWindowAttributes(w, 0x123456, 128, LWA_ALPHA); e = GetLastError();
    key = 0x99; a = 0x99; f = 0x99; GetLayeredWindowAttributes(w, &key, &a, &f);
    printf("Window/layered_alpha_get\tset=%d error=%lu key=%lx alpha=%x flags=%lx\n", ok, e, key, a, f);
    for (j = 0; j < 3; j++) {
        lay_back(backs[j]); at = 0;
        for (i = 0; i < sizeof(alphas) / sizeof(alphas[0]); i++) { SetLayeredWindowAttributes(w, 0, (BYTE)alphas[i], LWA_ALPHA); lay_pump(60); at += (size_t)snprintf(t + at, sizeof(t) - at, "%s%d:%06lX/%s", i ? " " : "", alphas[i], lay_at(5, 5), lay_who(w, 5, 5)); }
        printf("Window/layered_alpha_%u\t%s\n", j, t);
    }
    lay_back(RGB(0x20, 0x40, 0x60));
    ok = SetLayeredWindowAttributes(w, RGB(0xE0, 0x10, 0x80), 128, LWA_COLORKEY); lay_pump(60); key = 0x99; a = 0x99; f = 0x99; GetLayeredWindowAttributes(w, &key, &a, &f);
    printf("Window/layered_key\tset=%d pixel=%06lX at=%s get=%lx,%x,%lx\n", ok, lay_at(5, 5), lay_who(w, 5, 5), key, a, f);
    { HDC d = GetDC(w); RECT r = {0, 0, 40, 40}; HBRUSH b = CreateSolidBrush(RGB(0xE1, 0x10, 0x80)); FillRect(d, &r, b); DeleteObject(b); ReleaseDC(w, d); GdiFlush(); lay_pump(60); }
    printf("Window/layered_key_near\tin=%06lX/%s out=%06lX/%s\n", lay_at(5, 5), lay_who(w, 5, 5), lay_at(60, 5), lay_who(w, 60, 5));
    ok = SetLayeredWindowAttributes(w, RGB(0xE0, 0x10, 0x80), 128, LWA_COLORKEY | LWA_ALPHA); lay_pump(60);
    printf("Window/layered_key_alpha\tset=%d in=%06lX/%s out=%06lX/%s\n", ok, lay_at(5, 5), lay_who(w, 5, 5), lay_at(60, 5), lay_who(w, 60, 5));
    ok = SetLayeredWindowAttributes(w, 0, 128, 0); e = GetLastError(); lay_pump(60); key = 0x99; a = 0x99; f = 0x99; GetLayeredWindowAttributes(w, &key, &a, &f);
    printf("Window/layered_no_flags\tset=%d pixel=%06lX at=%s get=%lx,%x,%lx\n", ok, lay_at(5, 5), lay_who(w, 5, 5), key, a, f);
    SetLastError(0); ok = SetLayeredWindowAttributes(w, 0, 128, 4); e = GetLastError(); printf("Window/layered_bad_flags\tset=%d error=%lu\n", ok, e);
    SetLastError(0); ok = GetLayeredWindowAttributes(w, NULL, NULL, NULL); e = GetLastError(); printf("Window/layered_get_null\tok=%d error=%lu\n", ok, e);
    /* 拿掉样式再放回来 */
    SetLayeredWindowAttributes(w, 0, 100, LWA_ALPHA);
    SetWindowLongW(w, GWL_EXSTYLE, GetWindowLongW(w, GWL_EXSTYLE) & ~WS_EX_LAYERED); lay_pump(60);
    SetLastError(0); ok = GetLayeredWindowAttributes(w, &key, &a, &f); e = GetLastError();
    printf("Window/layered_style_off\tget=%d error=%lu ex=%lx pixel=%06lX at=%s\n", ok, e, GetWindowLongW(w, GWL_EXSTYLE), lay_at(5, 5), lay_who(w, 5, 5));
    SetLastError(0); ok = SetLayeredWindowAttributes(w, 0, 100, LWA_ALPHA); e = GetLastError(); printf("Window/layered_set_plain\tset=%d error=%lu\n", ok, e);
    SetWindowLongW(w, GWL_EXSTYLE, GetWindowLongW(w, GWL_EXSTYLE) | WS_EX_LAYERED); lay_pump(60);
    SetLastError(0); ok = GetLayeredWindowAttributes(w, &key, &a, &f); e = GetLastError();
    printf("Window/layered_style_on_again\tget=%d error=%lu ex=%lx pixel=%06lX at=%s\n", ok, e, GetWindowLongW(w, GWL_EXSTYLE), lay_at(5, 5), lay_who(w, 5, 5));
    SetLastError(0); ok = SetLayeredWindowAttributes((HWND)(ULONG_PTR)0x7777, 0, 100, LWA_ALPHA); e = GetLastError(); printf("Window/layered_bad_window\tset=%d error=%lu\n", ok, e);
    SetLayeredWindowAttributes(w, 0, 255, LWA_ALPHA); SetWindowLongW(w, GWL_EXSTYLE, GetWindowLongW(w, GWL_EXSTYLE) | WS_EX_TRANSPARENT); lay_pump(60);
    printf("Window/layered_transparent\tpixel=%06lX at=%s\n", lay_at(5, 5), lay_who(w, 5, 5));
    DestroyWindow(w); lay_pump(30);
}

static void lay_update(void)
{
    HBITMAP bs, bo, br; HDC steps = lay_picture(100, 80, lay_steps, &bs), solid = lay_picture(50, 40, lay_solid, &bo), ramp = lay_picture(100, 3, lay_ramp, &br);
    HWND w = lay_make(WS_EX_LAYERED, WS_POPUP, 1); SIZE s = {100, 80}, half = {50, 40}, big = {60, 40}, zero = {0, 0}; POINT o = {0, 0}, to = {120, 120}, off = {130, 125}, p5 = {5, 5}; char t[400]; BOOL ok; DWORD e; RECT r; COLORREF key; BYTE a; DWORD f; unsigned i;
    lay_back(RGB(0x20, 0x40, 0x60)); lay_log[0] = 0; lay_on = 1;
    ok = lay_give(w, NULL, &s, steps, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); lay_pump(60); lay_on = 0;
    printf("Window/layered_update\tok=%d error=%lu seen=%s\n", ok, e, lay_log); lay_row(t, sizeof t); printf("Window/layered_update_pixels\t%s\n", t);
    printf("Window/layered_update_hit\t"); for (i = 0; i < 10; i++) printf("%s%s", i ? "," : "", lay_who(w, (int)i * 10 + 5, 5)); printf("\n");
    lay_back(RGB(255, 255, 255)); lay_row(t, sizeof t); printf("Window/layered_update_white\t%s\n", t); lay_back(RGB(0x20, 0x40, 0x60));
    ok = lay_give(w, NULL, &s, steps, &o, 0, 128, AC_SRC_ALPHA, ULW_ALPHA); lay_pump(60); lay_row(t, sizeof t); printf("Window/layered_update_half\tok=%d %s hit=%s,%s\n", ok, t, lay_who(w, 5, 5), lay_who(w, 35, 5));
    ok = lay_give(w, NULL, &s, steps, &o, 0, 0, AC_SRC_ALPHA, ULW_ALPHA); lay_pump(60); lay_row(t, sizeof t); printf("Window/layered_update_none\tok=%d %s hit=%s,%s\n", ok, t, lay_who(w, 5, 5), lay_who(w, 35, 5));
    ok = lay_give(w, NULL, &s, steps, &o, 0, 128, 0, ULW_ALPHA); lay_pump(60); lay_row(t, sizeof t); printf("Window/layered_update_constant\tok=%d %s hit=%s,%s\n", ok, t, lay_who(w, 5, 5), lay_who(w, 35, 5));
    ok = lay_give(w, NULL, &s, steps, &o, RGB(0, 255, 0), 128, AC_SRC_ALPHA, ULW_COLORKEY); e = GetLastError(); lay_pump(60); lay_row(t, sizeof t); printf("Window/layered_update_key\tok=%d error=%lu %s hit=%s,%s\n", ok, e, t, lay_who(w, 5, 5), lay_who(w, 35, 5));
    ok = lay_give(w, NULL, &s, steps, &o, RGB(0, 255, 0), 255, AC_SRC_ALPHA, ULW_COLORKEY | ULW_ALPHA); e = GetLastError(); lay_pump(60); lay_row(t, sizeof t); printf("Window/layered_update_key_alpha\tok=%d error=%lu %s hit=%s,%s\n", ok, e, t, lay_who(w, 5, 5), lay_who(w, 35, 5));
    ok = lay_give(w, NULL, &s, steps, &o, 0, 128, AC_SRC_ALPHA, ULW_OPAQUE); e = GetLastError(); lay_pump(60); lay_row(t, sizeof t); printf("Window/layered_update_opaque\tok=%d error=%lu %s hit=%s,%s\n", ok, e, t, lay_who(w, 5, 5), lay_who(w, 35, 5));
    /* 画在窗口 DC 上、要它重画：看不看得见 */
    lay_give(w, NULL, &s, steps, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); lay_pump(60);
    { HDC d = GetDC(w); RECT q = {0, 0, 100, 40}; HBRUSH b = CreateSolidBrush(RGB(1, 2, 3)); FillRect(d, &q, b); DeleteObject(b); lay_pump(60); printf("Window/layered_update_draw\tback=%06lX screen=%06lX\n", GetPixel(d, 35, 5), lay_at(35, 5)); ReleaseDC(w, d); }
    lay_log[0] = 0; lay_on = 1; InvalidateRect(w, NULL, TRUE); lay_pump(80); lay_on = 0; printf("Window/layered_update_paint\tseen=%s pixel=%06lX\n", lay_log, lay_at(35, 5));
    SetLastError(0); ok = GetLayeredWindowAttributes(w, &key, &a, &f); e = GetLastError(); printf("Window/layered_update_get\tget=%d error=%lu\n", ok, e);
    /* 只挪、只改大小、都改 */
    lay_log[0] = 0; lay_on = 1; ok = lay_give(w, &off, NULL, NULL, NULL, 0, -1, 0, 0); e = GetLastError(); lay_pump(60); lay_on = 0; GetWindowRect(w, &r);
    printf("Window/layered_move\tok=%d error=%lu at=%ld,%ld %ldx%ld pixel=%06lX seen=%s\n", ok, e, r.left, r.top, r.right - r.left, r.bottom - r.top, lay_at(45, 10), lay_log);
    lay_log[0] = 0; lay_on = 1; ok = lay_give(w, &to, &half, solid, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); lay_pump(60); lay_on = 0; GetWindowRect(w, &r);
    printf("Window/layered_resize\tok=%d error=%lu at=%ld,%ld %ldx%ld in=%06lX out=%06lX seen=%s\n", ok, e, r.left, r.top, r.right - r.left, r.bottom - r.top, lay_at(5, 5), lay_at(60, 5), lay_log);
    ok = lay_give(w, NULL, &big, solid, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); GetWindowRect(w, &r); printf("Window/layered_source_small\tok=%d error=%lu %ldx%ld\n", ok, e, r.right - r.left, r.bottom - r.top);
    ok = lay_give(w, NULL, &half, solid, &p5, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); printf("Window/layered_source_offset_small\tok=%d error=%lu\n", ok, e);
    ok = lay_give(w, NULL, &half, steps, &p5, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); lay_pump(60); printf("Window/layered_source_offset\tok=%d error=%lu %06lX %06lX\n", ok, e, lay_at(25, 5), lay_at(26, 5));
    ok = lay_give(w, NULL, &zero, solid, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); printf("Window/layered_size_zero\tok=%d error=%lu\n", ok, e);
    ok = lay_give(w, NULL, NULL, solid, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); printf("Window/layered_size_null\tok=%d error=%lu\n", ok, e);
    ok = lay_give(w, NULL, &half, solid, NULL, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); printf("Window/layered_from_null\tok=%d error=%lu\n", ok, e);
    ok = lay_give(w, NULL, &half, NULL, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); printf("Window/layered_no_source\tok=%d error=%lu\n", ok, e);
    ok = lay_give(w, NULL, &half, solid, &o, 0, -1, 0, ULW_ALPHA); e = GetLastError(); printf("Window/layered_no_blend\tok=%d error=%lu\n", ok, e);
    ok = lay_give(w, NULL, &half, solid, &o, 0, 255, AC_SRC_ALPHA, 0); e = GetLastError(); printf("Window/layered_flags_0\tok=%d error=%lu\n", ok, e);
    ok = lay_give(w, NULL, &half, solid, &o, 0, 255, AC_SRC_ALPHA, 0x10); e = GetLastError(); printf("Window/layered_flags_10\tok=%d error=%lu\n", ok, e);
    ok = lay_give(w, NULL, &half, solid, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA | ULW_OPAQUE); e = GetLastError(); printf("Window/layered_flags_6\tok=%d error=%lu\n", ok, e);
    { UPDATELAYEREDWINDOWINFO u; BLENDFUNCTION b = {AC_SRC_OVER, 0, 255, AC_SRC_ALPHA}; RECT dirty = {0, 0, 20, 40}; BOOL (WINAPI *indirect)(HWND, const UPDATELAYEREDWINDOWINFO *) = (void *)GetProcAddress(GetModuleHandleW(L"user32.dll"), "UpdateLayeredWindowIndirect");
      SIZE fit = {50, 40}; ZeroMemory(&u, sizeof u); u.cbSize = sizeof u; u.psize = &fit; u.hdcSrc = solid; u.pptSrc = &o; u.pblend = &b; u.dwFlags = ULW_ALPHA; lay_give(w, &to, &half, steps, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); lay_pump(60);
      u.prcDirty = &dirty; SetLastError(0); ok = indirect(w, &u); e = GetLastError(); lay_pump(60); printf("Window/layered_dirty\tok=%d error=%lu in=%06lX out=%06lX\n", ok, e, lay_at(5, 5), lay_at(35, 5));
      u.prcDirty = NULL; u.dwFlags = ULW_ALPHA | 8; SetLastError(0); ok = indirect(w, &u); e = GetLastError(); printf("Window/layered_no_resize_same\tok=%d error=%lu\n", ok, e);
      fit.cx = 30; SetLastError(0); ok = indirect(w, &u); e = GetLastError(); GetWindowRect(w, &r); printf("Window/layered_no_resize\tok=%d error=%lu %ldx%ld\n", ok, e, r.right - r.left, r.bottom - r.top);
      u.cbSize = 8; SetLastError(0); ok = indirect(w, &u); e = GetLastError(); printf("Window/layered_info_size\tok=%d error=%lu\n", ok, e); }
    /* 换到另一套 */
    SetLastError(0); ok = SetLayeredWindowAttributes(w, 0, 128, LWA_ALPHA); e = GetLastError(); lay_pump(60); f = 0x99; { BOOL g = GetLayeredWindowAttributes(w, &key, &a, &f); printf("Window/layered_update_then_set\tset=%d error=%lu get=%d,%lx pixel=%06lX\n", ok, e, g, f, lay_at(5, 5)); }
    ok = lay_give(w, NULL, &half, solid, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); printf("Window/layered_set_then_update\tok=%d error=%lu\n", ok, e);
    SetWindowLongW(w, GWL_EXSTYLE, GetWindowLongW(w, GWL_EXSTYLE) & ~WS_EX_LAYERED); ok = lay_give(w, NULL, &half, solid, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); printf("Window/layered_update_plain\tok=%d error=%lu\n", ok, e);
    SetWindowLongW(w, GWL_EXSTYLE, GetWindowLongW(w, GWL_EXSTYLE) | WS_EX_LAYERED); ok = lay_give(w, NULL, &half, solid, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); lay_pump(60); printf("Window/layered_reset_then_update\tok=%d error=%lu pixel=%06lX\n", ok, e, lay_at(5, 5));
    ok = lay_give((HWND)(ULONG_PTR)0x7777, NULL, &half, solid, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); printf("Window/layered_update_bad_window\tok=%d error=%lu\n", ok, e);
    /* SetWindowPos 改大、改小、挪 */
    SetWindowPos(w, NULL, 120, 120, 90, 60, SWP_NOZORDER | SWP_NOACTIVATE); lay_pump(60); printf("Window/layered_grown\tin=%06lX out=%06lX hit=%s,%s\n", lay_at(5, 5), lay_at(70, 5), lay_who(w, 5, 5), lay_who(w, 70, 5));
    /* 藏起来再显示：图还在 */
    ShowWindow(w, SW_HIDE); lay_pump(60); ShowWindow(w, SW_SHOWNOACTIVATE); lay_pump(60); printf("Window/layered_shown_again\tpixel=%06lX\n", lay_at(5, 5)); DestroyWindow(w); lay_pump(30);
    /* 半透明的每一级 */
    w = lay_make(WS_EX_LAYERED, WS_POPUP, 1); { SIZE rs = {100, 3}; ok = lay_give(w, NULL, &rs, ramp, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); lay_pump(120); }
    printf("Window/layered_ramp\tok=%d ", ok); for (i = 0; i < 256; i += 15) printf("%s%06lX", i ? "," : "", lay_at((int)i % 100, (int)i / 100)); printf("\n"); DestroyWindow(w);
    /* 先交图、后显示；带标题栏的；没显示时的消息 */
    w = lay_make(WS_EX_LAYERED, WS_OVERLAPPEDWINDOW, 0); lay_log[0] = 0; lay_on = 1; ok = lay_give(w, NULL, &s, steps, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); lay_pump(40);
    { RECT c; GetWindowRect(w, &r); GetClientRect(w, &c); printf("Window/layered_hidden\tok=%d error=%lu %ldx%ld client=%ldx%ld seen=%s\n", ok, e, r.right - r.left, r.bottom - r.top, c.right, c.bottom, lay_log); }
    lay_log[0] = 0; ShowWindow(w, SW_SHOWNOACTIVATE); lay_pump(80); lay_on = 0; lay_row(t, sizeof t); printf("Window/layered_framed\t%s hit=%s,%s seen=%s\n", t, lay_who(w, 5, 5), lay_who(w, 35, 5), lay_log); DestroyWindow(w);
    /* 子窗口（文档：Windows 8 起行） */
    w = lay_make(0, WS_POPUP, 1); { HWND c = CreateWindowExW(WS_EX_LAYERED, L"KeainieLayered", L"c", WS_CHILD | WS_VISIBLE, 10, 10, 40, 40, w, NULL, NULL, NULL); SetLastError(0); ok = SetLayeredWindowAttributes(c, 0, 128, LWA_ALPHA); e = GetLastError(); lay_pump(80);
      printf("Window/layered_child\tthere=%d ex=%lx set=%d error=%lu in=%06lX out=%06lX\n", c != NULL, GetWindowLongW(c, GWL_EXSTYLE), ok, e, lay_at(20, 20), lay_at(80, 20)); }
    DestroyWindow(w); DeleteDC(steps); DeleteDC(solid); DeleteDC(ramp); DeleteObject(bs); DeleteObject(bo); DeleteObject(br);
}

/* 第二批：给显示着的、藏着的普通窗口补上样式；拿掉再放回来记不记得；prcDirty；子窗口（Windows 8 的程序才行，没写 manifest 的不行）；
 * 总的透明度把像素压没了点上去归谁；24 位的来源；自己交图的窗口 DC 能画的地方；换成给总透明度以后的消息 */
static void lay_style(HWND w, int on) { LONG x = GetWindowLongW(w, GWL_EXSTYLE); SetWindowLongW(w, GWL_EXSTYLE, on ? x | WS_EX_LAYERED : x & ~WS_EX_LAYERED); }
static void lay_get(const char *id, HWND w)
{
    COLORREF key = 0x99; BYTE a = 0x99; DWORD f = 0x99, e; BOOL ok; SetLastError(0); ok = GetLayeredWindowAttributes(w, &key, &a, &f); e = GetLastError();
    printf("Window/%s\tget=%d error=%lu key=%lx alpha=%x flags=%lx pixel=%06lX at=%s\n", id, ok, e, key, a, f, lay_at(5, 5), lay_who(w, 5, 5));
}

static void probe_layered_more(void)
{
    HBITMAP bs, bo; HDC steps, solid; HWND w; SIZE s = {100, 80}; POINT o = {0, 0}; BOOL ok; char t[400]; RECT r; int i;
    steps = lay_picture(100, 80, lay_steps, &bs); solid = lay_picture(100, 80, lay_solid, &bo);
    lay_back(RGB(0x20, 0x40, 0x60));
    w = lay_make(0, WS_POPUP, 1); lay_log[0] = 0; lay_on = 1; lay_style(w, 1); lay_pump(60); lay_on = 0; lay_get("layered_added_shown", w); printf("Window/layered_added_seen\t%s\n", lay_log);
    SetLayeredWindowAttributes(w, 0x11, 100, LWA_ALPHA); lay_get("layered_added_set", w); lay_style(w, 0); lay_pump(60); lay_style(w, 1); lay_pump(60); lay_get("layered_again", w);
    ok = lay_give(w, NULL, &s, solid, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); lay_pump(60); printf("Window/layered_again_update\tok=%d pixel=%06lX\n", ok, lay_at(5, 5)); lay_get("layered_again_updated", w); DestroyWindow(w); lay_pump(30);
    w = lay_make(0, WS_POPUP, 0); lay_style(w, 1); lay_get("layered_added_hidden", w); ShowWindow(w, SW_SHOWNOACTIVATE); lay_pump(60); lay_get("layered_added_hidden_shown", w); DestroyWindow(w); lay_pump(30);
    w = lay_make(WS_EX_LAYERED, WS_POPUP, 0); SetLayeredWindowAttributes(w, 0, 128, LWA_ALPHA); lay_log[0] = 0; lay_on = 1; ShowWindow(w, SW_SHOWNOACTIVATE); lay_pump(80); lay_on = 0; lay_get("layered_set_then_shown", w); printf("Window/layered_shown_seen\t%s\n", lay_log); DestroyWindow(w); lay_pump(30);
    w = lay_make(WS_EX_LAYERED, WS_POPUP, 0); lay_log[0] = 0; lay_on = 1; ShowWindow(w, SW_SHOWNOACTIVATE); lay_pump(80); printf("Window/layered_untouched_seen\t%s\n", lay_log);
    lay_log[0] = 0; lay_give(w, NULL, &s, solid, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); lay_pump(80); printf("Window/layered_first_update_seen\t%s\n", lay_log);
    { HDC d = GetDC(w); int k = GetClipBox(d, &r); HBRUSH b = CreateSolidBrush(RGB(9, 9, 9)); printf("Window/layered_update_dc\tclip=%d %ld,%ld,%ld,%ld bpp=%d", k, r.left, r.top, r.right, r.bottom, GetDeviceCaps(d, BITSPIXEL)); SetRect(&r, 0, 0, 50, 50); ok = FillRect(d, &r, b); printf(" fill=%d", ok); printf(" pixel=%06lX\n", GetPixel(d, 5, 5)); DeleteObject(b); ReleaseDC(w, d); }
    { PAINTSTRUCT p; HDC d; InvalidateRect(w, NULL, TRUE); d = BeginPaint(w, &p); printf("Window/layered_update_begin\tdc=%d rect=%ld,%ld,%ld,%ld clip=%d\n", d != NULL, p.rcPaint.left, p.rcPaint.top, p.rcPaint.right, p.rcPaint.bottom, GetClipBox(d, &r)); EndPaint(w, &p); }
    lay_log[0] = 0; ok = SetLayeredWindowAttributes(w, 0, 255, LWA_ALPHA); lay_pump(80); lay_on = 0; printf("Window/layered_switch_seen\tok=%d %s\n", ok, lay_log); lay_get("layered_switched", w); DestroyWindow(w); lay_pump(30);
    /* 压得几乎没有了：0x01 乘 128 */
    w = lay_make(WS_EX_LAYERED, WS_POPUP, 1); for (i = 0; i < 4; i++) { static const int a[] = {255, 128, 127, 1}; lay_give(w, NULL, &s, steps, &o, 0, a[i], AC_SRC_ALPHA, ULW_ALPHA); lay_pump(60); lay_row(t, sizeof t); printf("Window/layered_faint_%d\t%s hit=%s,%s,%s,%s\n", a[i], t, lay_who(w, 15, 5), lay_who(w, 25, 5), lay_who(w, 35, 5), lay_who(w, 85, 5)); }
    { DWORD x = GetWindowLongW(w, GWL_EXSTYLE); SetWindowLongW(w, GWL_EXSTYLE, x | WS_EX_TRANSPARENT); lay_give(w, NULL, &s, steps, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); lay_pump(60); printf("Window/layered_update_transparent\tpixel=%06lX at=%s\n", lay_at(35, 5), lay_who(w, 35, 5)); SetWindowLongW(w, GWL_EXSTYLE, x); }
    DestroyWindow(w); lay_pump(30); DeleteDC(steps); DeleteDC(solid); DeleteObject(bs); DeleteObject(bo);
}

/* 第二批的后一半（一趟问不完，分开跑） */
static void probe_layered_rest(void)
{
    HBITMAP bs, bo, bt = NULL; HDC steps, solid, thin; HWND w; SIZE s = {100, 80}; POINT o = {0, 0}; BOOL ok; DWORD e; char t[400]; RECT r; int i;
    steps = lay_picture(100, 80, lay_steps, &bs); solid = lay_picture(100, 80, lay_solid, &bo);
    lay_back(RGB(0x20, 0x40, 0x60)); w = lay_make(WS_EX_LAYERED, WS_POPUP, 1);
    /* 三种 prcDirty：每次先整张交一遍 */
    { UPDATELAYEREDWINDOWINFO u; BLENDFUNCTION b = {AC_SRC_OVER, 0, 255, AC_SRC_ALPHA}; static const RECT dirty[] = {{0, 0, 40, 80}, {0, 0, 100, 80}, {20, 0, 200, 80}, {50, 0, 50, 80}}; BOOL (WINAPI *indirect)(HWND, const UPDATELAYEREDWINDOWINFO *) = (void *)GetProcAddress(GetModuleHandleW(L"user32.dll"), "UpdateLayeredWindowIndirect");
      for (i = 0; i < 4; i++) { ZeroMemory(&u, sizeof u); u.cbSize = sizeof u; u.psize = &s; u.hdcSrc = solid; u.pptSrc = &o; u.pblend = &b; u.dwFlags = ULW_ALPHA; u.prcDirty = &dirty[i]; ok = lay_give(w, NULL, &s, steps, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); lay_pump(60); SetLastError(0); ok = indirect(w, &u); e = GetLastError(); lay_pump(60); lay_row(t, sizeof t); printf("Window/layered_dirty_%d\tok=%d error=%lu %s hit=%s\n", i, ok, e, t, lay_who(w, 5, 5)); } }
    /* 24 位的来源、和屏幕一样的位图 */
    { BITMAPINFO bi; void *bits = NULL; int x; ZeroMemory(&bi, sizeof bi); bi.bmiHeader.biSize = sizeof(bi.bmiHeader); bi.bmiHeader.biWidth = 100; bi.bmiHeader.biHeight = -80; bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 24; thin = CreateCompatibleDC(NULL); bt = CreateDIBSection(thin, &bi, DIB_RGB_COLORS, &bits, NULL, 0); SelectObject(thin, bt); for (x = 0; x < 300 * 80; x++) ((BYTE *)bits)[x] = 0x5A;
      ok = lay_give(w, NULL, &s, thin, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); e = GetLastError(); lay_pump(60); printf("Window/layered_from_24_alpha\tok=%d error=%lu pixel=%06lX\n", ok, e, lay_at(5, 5)); ok = lay_give(w, NULL, &s, thin, &o, 0, 255, 0, ULW_ALPHA); e = GetLastError(); lay_pump(60); printf("Window/layered_from_24\tok=%d error=%lu pixel=%06lX\n", ok, e, lay_at(5, 5)); }
    { HDC sd = GetDC(NULL), md = CreateCompatibleDC(NULL); HBITMAP bm = CreateCompatibleBitmap(sd, 100, 80); HBRUSH b = CreateSolidBrush(RGB(7, 8, 9)); SelectObject(md, bm); SetRect(&r, 0, 0, 100, 80); FillRect(md, &r, b); ok = lay_give(w, NULL, &s, md, &o, 0, 255, 0, ULW_ALPHA); lay_pump(60); printf("Window/layered_from_ddb\tok=%d pixel=%06lX", ok, lay_at(5, 5)); ok = lay_give(w, NULL, &s, md, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); lay_pump(60); printf(" alpha=%d,%06lX hit=%s\n", ok, lay_at(5, 5), lay_who(w, 5, 5)); DeleteDC(md); DeleteObject(bm); DeleteObject(b); ReleaseDC(NULL, sd); }
    /* 自己交过图的又藏、改大小：图拉不拉 */
    lay_give(w, NULL, &s, solid, &o, 0, 255, AC_SRC_ALPHA, ULW_ALPHA); SetWindowPos(w, NULL, 120, 120, 60, 40, SWP_NOZORDER | SWP_NOACTIVATE); lay_pump(60); printf("Window/layered_shrunk\tin=%06lX out=%06lX\n", lay_at(5, 5), lay_at(70, 5)); SetWindowPos(w, NULL, 120, 120, 100, 80, SWP_NOZORDER | SWP_NOACTIVATE); lay_pump(60); printf("Window/layered_back_again\tin=%06lX out=%06lX\n", lay_at(5, 5), lay_at(70, 5)); DestroyWindow(w); lay_pump(30);
    /* 子窗口：父窗口先画成别的颜色 */
    w = lay_make(0, WS_POPUP, 1); { HWND c = CreateWindowExW(WS_EX_LAYERED, L"KeainieLayered", L"c", WS_CHILD | WS_VISIBLE, 10, 10, 40, 40, w, NULL, NULL, NULL); HDC d; HBRUSH b = CreateSolidBrush(RGB(0, 0xff, 0)); lay_pump(80); d = GetDC(w); SetRect(&r, 0, 0, 100, 80); FillRect(d, &r, b); ReleaseDC(w, d); GdiFlush(); lay_pump(60); printf("Window/layered_child_untouched\tin=%06lX out=%06lX\n", lay_at(20, 20), lay_at(80, 20)); SetLastError(0); ok = SetLayeredWindowAttributes(c, 0, 128, LWA_ALPHA); e = GetLastError(); lay_pump(80); printf("Window/layered_child_alpha\tset=%d error=%lu in=%06lX out=%06lX\n", ok, e, lay_at(20, 20), lay_at(80, 20)); SetLayeredWindowAttributes(c, RGB(0xE0, 0x10, 0x80), 0, LWA_COLORKEY); lay_pump(80); printf("Window/layered_child_key\tin=%06lX\n", lay_at(20, 20)); DeleteObject(b); }
    DestroyWindow(w); DeleteDC(steps); DeleteDC(solid); DeleteDC(thin); DeleteObject(bs); DeleteObject(bo); DeleteObject(bt);
}

static void lay_start(void)
{
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = lay_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieLayered"; RegisterClassW(&wc);
    wc.lpfnWndProc = lay_under_proc; wc.lpszClassName = L"KeainieUnder"; RegisterClassW(&wc);
    lay_under = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, L"KeainieUnder", L"u", WS_POPUP | WS_VISIBLE, 100, 100, 200, 160, NULL, NULL, wc.hInstance, NULL);
    lay_pump(200);
    printf("Window/layered_backdrop\tpixel=%06lX\n", lay_at(5, 5));
}

static void probe_layered(void)
{
    lay_start(); lay_attributes(); lay_update(); probe_layered_more(); probe_layered_rest();
    DestroyWindow(lay_under);
}
