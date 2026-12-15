/* SPDX-License-Identifier: MIT
 * 显示器和屏幕的格式（ADR 0291；文档「EnumDisplayMonitors」「MonitorEnumProc」「GetDpiForMonitor」「EnumDisplaySettingsW」「DEVMODEW」
 * 「GetDoubleClickTime」「SetDoubleClickTime」「GetDIBits」「CreateDIBSection」「SetProcessDpiAwarenessContext」）。
 * 真游戏（SDL3 的程序）一开头就问这些，底座以前不答，SDL 起不来。和机器有关的数一律打差或只打有没有（两台、两版 Windows 要一样）。
 * dm_enum_*：EnumDisplayMonitors 不给 DC、给屏幕 DC、给窗口 DC、给内存 DC、坏的 DC，给不给裁剪的矩形，回调答 FALSE，回调收到什么、答几；
 * dm_dpi_*：GetDpiForMonitor 三种、坏的种类、坏的显示器、空指针；
 * dm_settings_*：EnumDisplaySettingsW 现在的、注册表里的、第 0 种、按名字、坏名字、坏的第几种、dmSize 给 0，填了哪些字段；
 * dm_dblclk_*：GetDoubleClickTime 默认、SetDoubleClickTime 改了再问（0、太大），最后改回去；
 * dm_masks_*：GetDIBits 第二次问 BI_BITFIELDS 的掩码写不写、读像素时写不写；
 * dm_bitfields_*：CreateDIBSection 32 位 BI_BITFIELDS 标准掩码、反过来的掩码、16 位 5-6-5、24 位的，画一点再 BitBlt 到 BI_RGB 的看颜色；
 * dm_awareness_*：SetProcessDpiAwarenessContext 第一次、第二次、坏的值（放在最后：改了这个进程的 DPI 感知）。
 * window.c 在 main 前包含这个文件，probe_enable() 以后调 probe_monitor()。 */

typedef HRESULT (WINAPI *dm_dpi_fn)(HMONITOR, int, UINT *, UINT *);
typedef BOOL (WINAPI *dm_set_awareness_fn)(HANDLE);
typedef HANDLE (WINAPI *dm_get_context_fn)(void);
typedef int (WINAPI *dm_awareness_of_fn)(HANDLE);

struct dm_seen {
    int calls, primary_calls, answer_after;
    HMONITOR primary;
    HDC hdc;
    RECT rect;
    LPARAM lparam;
};

static BOOL CALLBACK dm_enum_proc(HMONITOR m, HDC dc, LPRECT r, LPARAM lp)
{
    struct dm_seen *s = (struct dm_seen *)lp;
    if (m == s->primary) {
        s->primary_calls++;
        s->rect = *r;
    }
    s->hdc = dc;
    s->lparam = lp;
    s->calls++;
    return s->calls < s->answer_after;
}

/* 一个坐标：正好是屏幕宽、高的打 cx、cy，别的照原样（两台机器、本机的屏幕不一样大） */
static void dm_print_value(LONG v, int cx, int cy)
{
    if (v == cx)
        printf("cx");
    else if (v == cy)
        printf("cy");
    else
        printf("%ld", v);
}

static void dm_print_rect(const char *name, RECT r, int cx, int cy)
{
    printf(" %s=", name);
    dm_print_value(r.left, cx, cy);
    printf(",");
    dm_print_value(r.top, cx, cy);
    printf(",");
    dm_print_value(r.right, cx, cy);
    printf(",");
    dm_print_value(r.bottom, cx, cy);
}

/* 只打主显示器那一次（跑题的机器只有一个显示器，本机可能有几个）：主显示器回调了几次、收到的矩形；
 * 回调答 FALSE 的那一题（answer_after 是 1）第一次就停，主显示器以外的数不进答案 */
static void dm_enum(const char *key, HDC dc, const RECT *clip, int answer_after, int cx, int cy)
{
    struct dm_seen s;
    BOOL ret;
    DWORD error;
    memset(&s, 0, sizeof s);
    s.answer_after = answer_after;
    s.primary = MonitorFromPoint((POINT){0, 0}, MONITOR_DEFAULTTOPRIMARY);
    SetLastError(0xdead);
    ret = EnumDisplayMonitors(dc, clip, dm_enum_proc, (LPARAM)&s);
    error = GetLastError();
    printf("Window/dm_enum_%s\tret=%d error=%lu primary=%d", key, ret, error, answer_after == 1 ? s.calls : s.primary_calls);
    if (s.calls)
        printf(" hdc_same=%d lparam_same=%d", s.hdc == dc, s.lparam == (LPARAM)&s);
    if (s.primary_calls) dm_print_rect("rect", s.rect, cx, cy);
    printf("\n");
}

static void dm_print_mode(const char *key, BOOL ret, DWORD error, const DEVMODEW *d, int cx, int cy)
{
    printf("Window/dm_settings_%s\tret=%d error=%lu", key, ret, error);
    if (ret) {
        printf(" size=%u extra=%u spec=%04x fields=%08lx bpp=%lu w=%+ld h=%+ld freq_ok=%d pos=%ld,%ld orient=%lu fixed=%lu flags=%lu name_len=%d log_pixels=%u",
               d->dmSize, d->dmDriverExtra, d->dmSpecVersion, d->dmFields, d->dmBitsPerPel,
               (long)d->dmPelsWidth - cx, (long)d->dmPelsHeight - cy, d->dmDisplayFrequency > 0 && d->dmDisplayFrequency < 1000,
               d->dmPosition.x, d->dmPosition.y, d->dmDisplayOrientation, d->dmDisplayFixedOutput, d->dmDisplayFlags,
               (int)wcslen(d->dmDeviceName) > 0, d->dmLogPixels);
    }
    printf("\n");
}

static void dm_settings(int cx, int cy)
{
    DEVMODEW d;
    BOOL ret;
    DWORD error;
    MONITORINFOEXW info;
    int count = 0;
    WCHAR bad[] = L"\\\\.\\DISPLAY99";

    memset(&d, 0x55, sizeof d);
    d.dmSize = sizeof d;
    d.dmDriverExtra = 0;
    SetLastError(0xdead);
    ret = EnumDisplaySettingsW(NULL, ENUM_CURRENT_SETTINGS, &d);
    error = GetLastError();
    dm_print_mode("current", ret, error, &d, cx, cy);

    memset(&d, 0x55, sizeof d);
    d.dmSize = sizeof d;
    d.dmDriverExtra = 0;
    SetLastError(0xdead);
    ret = EnumDisplaySettingsW(NULL, ENUM_REGISTRY_SETTINGS, &d);
    error = GetLastError();
    dm_print_mode("registry", ret, error, &d, cx, cy);

    memset(&d, 0, sizeof d);
    d.dmSize = sizeof d;
    SetLastError(0xdead);
    ret = EnumDisplaySettingsW(NULL, 0, &d);
    error = GetLastError();
    printf("Window/dm_settings_index0\tret=%d error=%lu fields=%08lx bpp_ok=%d", ret, error, d.dmFields,
           d.dmBitsPerPel == 8 || d.dmBitsPerPel == 16 || d.dmBitsPerPel == 32);
    for (count = 0; count < 100000; count++) {
        memset(&d, 0, sizeof d);
        d.dmSize = sizeof d;
        if (!EnumDisplaySettingsW(NULL, count, &d)) break;
    }
    SetLastError(0xdead);
    printf(" count_ok=%d", count > 0);
    memset(&d, 0, sizeof d);
    d.dmSize = sizeof d;
    ret = EnumDisplaySettingsW(NULL, count, &d);
    printf(" past_end=%d error=%lu\n", ret, GetLastError());

    memset(&info, 0, sizeof info);
    info.cbSize = sizeof info;
    GetMonitorInfoW(MonitorFromPoint((POINT){0, 0}, MONITOR_DEFAULTTOPRIMARY), (MONITORINFO *)&info);
    memset(&d, 0x55, sizeof d);
    d.dmSize = sizeof d;
    d.dmDriverExtra = 0;
    SetLastError(0xdead);
    ret = EnumDisplaySettingsW(info.szDevice, ENUM_CURRENT_SETTINGS, &d);
    error = GetLastError();
    dm_print_mode("named", ret, error, &d, cx, cy);

    memset(&d, 0, sizeof d);
    d.dmSize = sizeof d;
    SetLastError(0xdead);
    ret = EnumDisplaySettingsW(bad, ENUM_CURRENT_SETTINGS, &d);
    printf("Window/dm_settings_bad_name\tret=%d error=%lu\n", ret, GetLastError());

    memset(&d, 0, sizeof d);
    d.dmSize = sizeof d;
    SetLastError(0xdead);
    ret = EnumDisplaySettingsW(NULL, 0x7fffffff, &d);
    printf("Window/dm_settings_bad_mode\tret=%d error=%lu\n", ret, GetLastError());

    memset(&d, 0x55, sizeof d);
    d.dmSize = 0;
    d.dmDriverExtra = 0;
    SetLastError(0xdead);
    ret = EnumDisplaySettingsW(NULL, ENUM_CURRENT_SETTINGS, &d);
    error = GetLastError();
    dm_print_mode("size0", ret, error, &d, cx, cy);
}

static void dm_dpi(void)
{
    HMODULE shcore = LoadLibraryA("shcore.dll");
    dm_dpi_fn dpi = shcore ? (dm_dpi_fn)(void (*)(void))GetProcAddress(shcore, "GetDpiForMonitor") : NULL;
    HMONITOR primary = MonitorFromPoint((POINT){0, 0}, MONITOR_DEFAULTTOPRIMARY);
    UINT x, y;
    HRESULT hr;
    int type;
    if (!dpi) {
        printf("Window/dm_dpi_effective\tno_function\n");
        return;
    }
    x = y = 12345;
    hr = dpi(primary, 0, &x, &y);
    printf("Window/dm_dpi_effective\thr=%08lx x=%u y=%u\n", (unsigned long)hr, x, y);
    for (type = 1; type <= 2; type++) {
        x = y = 12345;
        hr = dpi(primary, type, &x, &y);
        printf("Window/dm_dpi_type%d\thr=%08lx same=%d set=%d\n", type, (unsigned long)hr, x == y, x != 12345);
    }
    x = y = 12345;
    hr = dpi(primary, 3, &x, &y);
    printf("Window/dm_dpi_bad_type\thr=%08lx x=%u y=%u\n", (unsigned long)hr, x, y);
    x = y = 12345;
    SetLastError(0xdead);
    hr = dpi((HMONITOR)(ULONG_PTR)0x1234, 0, &x, &y);
    printf("Window/dm_dpi_bad_monitor\thr=%08lx x=%u y=%u\n", (unsigned long)hr, x, y);
    x = 12345;
    hr = dpi(primary, 0, &x, NULL);
    printf("Window/dm_dpi_null\thr=%08lx x=%u\n", (unsigned long)hr, x);
}

static void dm_dblclk(void)
{
    UINT before = GetDoubleClickTime();
    BOOL r;
    printf("Window/dm_dblclk_default\ttime=%u cx=%d cy=%d\n", before, GetSystemMetrics(SM_CXDOUBLECLK),
           GetSystemMetrics(SM_CYDOUBLECLK));
    r = SetDoubleClickTime(300);
    printf("Window/dm_dblclk_set\tret=%d time=%u", r, GetDoubleClickTime());
    r = SetDoubleClickTime(0);
    printf(" zero=%d time=%u", r, GetDoubleClickTime());
    r = SetDoubleClickTime(6000);
    printf(" big=%d time=%u", r, GetDoubleClickTime());
    r = SetDoubleClickTime(1);
    printf(" one=%d time=%u\n", r, GetDoubleClickTime());
    SetDoubleClickTime(before);
}

static void dm_masks(void)
{
    HDC screen = GetDC(NULL);
    HBITMAP bm = CreateCompatibleBitmap(screen, 2, 2);
    struct { BITMAPINFOHEADER h; DWORD masks[3]; } info;
    DWORD pixels[4];
    int r1, r2, r3;
    memset(&info, 0, sizeof info);
    info.h.biSize = sizeof info.h;
    r1 = GetDIBits(screen, bm, 0, 0, NULL, (BITMAPINFO *)&info, DIB_RGB_COLORS);
    info.masks[0] = info.masks[1] = info.masks[2] = 0x55555555;
    r2 = GetDIBits(screen, bm, 0, 1, NULL, (BITMAPINFO *)&info, DIB_RGB_COLORS);
    printf("Window/dm_masks_second\tfirst=%d comp=%lu ret=%d bits=%u comp=%lu size=%lu masks=%08lX,%08lX,%08lX\n", r1,
           info.h.biCompression, r2, info.h.biBitCount, info.h.biCompression, info.h.biSizeImage, info.masks[0],
           info.masks[1], info.masks[2]);
    info.masks[0] = info.masks[1] = info.masks[2] = 0x55555555;
    memset(pixels, 0x77, sizeof pixels);
    r3 = GetDIBits(screen, bm, 0, 2, pixels, (BITMAPINFO *)&info, DIB_RGB_COLORS);
    printf("Window/dm_masks_read\tret=%d comp=%lu masks=%08lX,%08lX,%08lX pixel=%08lX\n", r3, info.h.biCompression,
           info.masks[0], info.masks[1], info.masks[2], pixels[0]);
    memset(&info, 0, sizeof info);
    info.h.biSize = sizeof info.h;
    info.h.biWidth = 2;
    info.h.biHeight = 2;
    info.h.biPlanes = 1;
    info.h.biBitCount = 32;
    info.h.biCompression = BI_RGB;
    info.masks[0] = info.masks[1] = info.masks[2] = 0x55555555;
    r2 = GetDIBits(screen, bm, 0, 1, NULL, (BITMAPINFO *)&info, DIB_RGB_COLORS);
    printf("Window/dm_masks_rgb\tret=%d comp=%lu masks=%08lX,%08lX,%08lX\n", r2, info.h.biCompression, info.masks[0],
           info.masks[1], info.masks[2]);
    DeleteObject(bm);
    ReleaseDC(NULL, screen);
}

/* 建一张 2×1 的 DIB section，左边那一点写 `value`，BitBlt 到 32 位 BI_RGB 的，打它变成什么 */
static void dm_bitfields(const char *key, WORD bpp, DWORD compression, DWORD r, DWORD g, DWORD b, DWORD value)
{
    HDC screen = GetDC(NULL);
    HDC from = CreateCompatibleDC(screen), to = CreateCompatibleDC(screen);
    struct { BITMAPINFOHEADER h; DWORD masks[3]; } info;
    BITMAPINFO out;
    void *bits = NULL, *out_bits = NULL;
    HBITMAP section, target;
    DIBSECTION ds;
    int got;
    memset(&info, 0, sizeof info);
    info.h.biSize = sizeof info.h;
    info.h.biWidth = 2;
    info.h.biHeight = -1;
    info.h.biPlanes = 1;
    info.h.biBitCount = bpp;
    info.h.biCompression = compression;
    info.masks[0] = r;
    info.masks[1] = g;
    info.masks[2] = b;
    SetLastError(0xdead);
    section = CreateDIBSection(screen, (BITMAPINFO *)&info, DIB_RGB_COLORS, &bits, NULL, 0);
    printf("Window/dm_bitfields_%s\tmade=%d", key, section != NULL);
    if (!section) {
        printf(" error=%lu\n", GetLastError());
        DeleteDC(from);
        DeleteDC(to);
        ReleaseDC(NULL, screen);
        return;
    }
    memset(&ds, 0, sizeof ds);
    got = GetObjectW(section, sizeof ds, &ds);
    printf(" object=%d comp=%lu fields=%08lX,%08lX,%08lX", got, ds.dsBmih.biCompression, ds.dsBitfields[0],
           ds.dsBitfields[1], ds.dsBitfields[2]);
    if (bpp == 16)
        ((WORD *)bits)[0] = (WORD)value;
    else
        ((DWORD *)bits)[0] = value;
    memset(&out, 0, sizeof out);
    out.bmiHeader.biSize = sizeof out.bmiHeader;
    out.bmiHeader.biWidth = 2;
    out.bmiHeader.biHeight = -1;
    out.bmiHeader.biPlanes = 1;
    out.bmiHeader.biBitCount = 32;
    out.bmiHeader.biCompression = BI_RGB;
    target = CreateDIBSection(screen, &out, DIB_RGB_COLORS, &out_bits, NULL, 0);
    SelectObject(from, section);
    SelectObject(to, target);
    BitBlt(to, 0, 0, 2, 1, from, 0, 0, SRCCOPY);
    GdiFlush();
    printf(" pixel=%08lX getpixel=%08lX\n", ((DWORD *)out_bits)[0], GetPixel(from, 0, 0));
    DeleteDC(from);
    DeleteDC(to);
    DeleteObject(section);
    DeleteObject(target);
    ReleaseDC(NULL, screen);
}

static void dm_awareness(void)
{
    HMODULE user = GetModuleHandleA("user32.dll");
    dm_set_awareness_fn set = (dm_set_awareness_fn)(void (*)(void))GetProcAddress(user, "SetProcessDpiAwarenessContext");
    dm_get_context_fn get = (dm_get_context_fn)(void (*)(void))GetProcAddress(user, "GetThreadDpiAwarenessContext");
    dm_awareness_of_fn of =
        (dm_awareness_of_fn)(void (*)(void))GetProcAddress(user, "GetAwarenessFromDpiAwarenessContext");
    BOOL r;
    DWORD error;
    if (!set || !get || !of) {
        printf("Window/dm_awareness_first\tno_function\n");
        return;
    }
    printf("Window/dm_awareness_before\tawareness=%d\n", of(get()));
    SetLastError(0xdead);
    r = set((HANDLE)(LONG_PTR)-100);
    error = GetLastError();
    printf("Window/dm_awareness_bad\tret=%d error=%lu awareness=%d\n", r, error, of(get()));
    SetLastError(0xdead);
    r = set((HANDLE)(LONG_PTR)-4);
    error = GetLastError();
    printf("Window/dm_awareness_first\tret=%d error=%lu awareness=%d\n", r, error, of(get()));
    SetLastError(0xdead);
    r = set((HANDLE)(LONG_PTR)-1);
    error = GetLastError();
    printf("Window/dm_awareness_again\tret=%d error=%lu awareness=%d\n", r, error, of(get()));
}

static void probe_monitor(void)
{
    int cx = GetSystemMetrics(SM_CXSCREEN), cy = GetSystemMetrics(SM_CYSCREEN);
    RECT clip = {10, 20, 30, 40}, outside = {-30000, -30000, -29990, -29990}, empty = {5, 5, 5, 5};
    RECT dc_clip = {10, 10, 50, 60};
    HDC screen = GetDC(NULL), memdc = CreateCompatibleDC(NULL), window_dc;
    HWND w = CreateWindowExW(0, L"STATIC", L"dm", WS_POPUP | WS_VISIBLE, 100, 120, 300, 200, NULL, NULL, NULL, NULL);
    HWND off = CreateWindowExW(0, L"STATIC", L"dm2", WS_POPUP | WS_VISIBLE, -50, -40, 300, 200, NULL, NULL, NULL, NULL);
    MSG msg;
    while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);

    dm_enum("all", NULL, NULL, 100, cx, cy);
    dm_enum("stop", NULL, NULL, 1, cx, cy);
    dm_enum("clip", NULL, &clip, 100, cx, cy);
    dm_enum("clip_outside", NULL, &outside, 100, cx, cy);
    dm_enum("clip_empty", NULL, &empty, 100, cx, cy);
    dm_enum("screen_dc", screen, NULL, 100, cx, cy);
    window_dc = GetDC(w);
    dm_enum("window_dc", window_dc, NULL, 100, cx, cy);
    dm_enum("window_dc_clip", window_dc, &dc_clip, 100, cx, cy);
    ReleaseDC(w, window_dc);
    window_dc = GetDC(off);
    dm_enum("offscreen_dc", window_dc, NULL, 100, cx, cy);
    ReleaseDC(off, window_dc);
    dm_enum("memory_dc", memdc, NULL, 100, cx, cy);
    dm_enum("bad_dc", (HDC)(ULONG_PTR)0x12345, NULL, 100, cx, cy);
    DestroyWindow(w);
    DestroyWindow(off);
    DeleteDC(memdc);
    ReleaseDC(NULL, screen);

    dm_dpi();
    dm_settings(cx, cy);
    dm_dblclk();
    dm_masks();
    dm_bitfields("standard", 32, BI_BITFIELDS, 0xff0000, 0xff00, 0xff, 0x00112233);
    dm_bitfields("swapped", 32, BI_BITFIELDS, 0xff, 0xff00, 0xff0000, 0x00112233);
    dm_bitfields("565", 16, BI_BITFIELDS, 0xf800, 0x07e0, 0x001f, 0x1234);
    dm_bitfields("24", 24, BI_BITFIELDS, 0xff0000, 0xff00, 0xff, 0x00112233);
    dm_bitfields("zero_masks", 32, BI_BITFIELDS, 0, 0, 0, 0x00112233);
    dm_awareness();
}
