/* SPDX-License-Identifier: MIT
 * DefWindowProc 对文档里写着的消息各答什么、替程序又发了哪些（文档「DefWindowProcW」和各条消息自己的页）。
 * 老式界面靠它：右键松开变成 WM_CONTEXTMENU、滚轮和右键菜单往父窗口传、WM_PRINT 换成擦底和 WM_PRINTCLIENT、
 * Alt+F4、F10、WM_SETREDRAW、图标、系统命令。一个顶层窗口 P、它的子窗口 C，直接对窗口调 DefWindowProcW，记收到的消息
 * （P:、C: 后面是消息:wParam:lParam；0xAF 文档里没有，不记）。window.c 在 probe_cbt() 以后调 probe_defproc()。 */
#include <commctrl.h>

static HWND df_top, df_kid;
static HDC df_dc;
static char df_text[4096];
static int df_on;

static void df_log(const char *format, ...)
{
    char one[128];
    va_list args;
    va_start(args, format);
    vsnprintf(one, sizeof(one), format, args);
    va_end(args);
    if (strlen(df_text) + strlen(one) + 2 > sizeof(df_text)) return;
    strcat(df_text, " ");
    strcat(df_text, one);
}

/* 句柄每次不一样：换成名字 */
static const char *df_value(ULONG_PTR v, char *room)
{
    if (v == (ULONG_PTR)df_top) return "P";
    if (v == (ULONG_PTR)df_kid) return "C";
    if (df_dc && v == (ULONG_PTR)df_dc) return "DC";
    sprintf(room, "%llx", (unsigned long long)v);
    return room;
}

/* 不记的：带指针的、别处问过的（位置、标题栏、光标、图标） */
static int df_quiet(UINT m)
{
    return m == WM_NCHITTEST || m == WM_SETCURSOR || m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED || m == WM_NCCALCSIZE
        || m == WM_GETMINMAXINFO || m == WM_GETICON || m == WM_NCPAINT || m == WM_PAINT || m == WM_STYLECHANGING || m == WM_STYLECHANGED
        || m == WM_GETTEXT || m == WM_GETTEXTLENGTH || m >= 0xC000 || m == WM_GETOBJECT || m == 0x31F || m == 0x60 || m == 0x61
        || m == 0xAF || m == WM_IME_SETCONTEXT || m == WM_IME_NOTIFY || m == WM_NCMOUSEMOVE || m == WM_MOUSEMOVE || (m >= 0x90 && m <= 0x9F);
}

static LRESULT CALLBACK df_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char a[32], b[32];
    if (df_on && !df_quiet(m)) {
        df_log("%s:%x:%s:%s", w == df_top ? "P" : w == df_kid ? "C" : "x", m,
               m == WM_ERASEBKGND && wp && (HDC)wp != df_dc ? "dc" : df_value(wp, a),
               /* 最大化多大看屏幕，线程号每次不一样 */
               m == WM_SIZE && wp == SIZE_MAXIMIZED ? "big" : m == WM_ACTIVATEAPP && lp ? "thread" : df_value((ULONG_PTR)lp, b));
    }
    return DefWindowProcW(w, m, wp, lp);
}

static LRESULT df_ask(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    LRESULT r;
    df_text[0] = 0; df_on = 1;
    r = DefWindowProcW(w, m, wp, lp);
    df_on = 0;
    return r;
}

static void df_one(const char *name, HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    LRESULT r = df_ask(w, m, wp, lp);
    printf("Window/defproc_%s\t%llx%s\n", name, (unsigned long long)r, df_text);
    df_text[0] = 0;
}

/* 文档里有页的、能放心给 0 的（要指针的、会进循环的、会关窗口的在后面单独问） */
static const WORD df_list[] = {
    0x0000, 0x0003, 0x0005, 0x0006, 0x0007, 0x0008, 0x000A, 0x000B, 0x0011, 0x0013, 0x0015, 0x0016, 0x0018, 0x001A, 0x001C, 0x001E, 0x001F, 0x0021,
    0x0022, 0x0023, 0x0028, 0x002E, 0x002F, 0x0030, 0x0031, 0x0032, 0x0033, 0x0037, 0x003D, 0x0041, 0x0048, 0x0050, 0x0051, 0x0052, 0x0054, 0x0055,
    0x007B, 0x007E, 0x0082, 0x0087, 0x0088, 0x00A0, 0x00A2, 0x00A3, 0x00A4, 0x00A5, 0x00A6, 0x00A7, 0x00A8, 0x00A9, 0x00AB, 0x00AC, 0x00AD,
    0x0100, 0x0101, 0x0102, 0x0103, 0x0104, 0x0105, 0x0106, 0x0107, 0x0109, 0x010E, 0x010F, 0x0110, 0x0111, 0x0112, 0x0113, 0x0114, 0x0115,
    0x0116, 0x0117, 0x011F, 0x0120, 0x0121, 0x0122, 0x0123, 0x0124, 0x0125, 0x0126, 0x0127, 0x0128, 0x0129, 0x0132, 0x0133, 0x0134, 0x0135, 0x0136,
    0x0137, 0x0138, 0x0200, 0x0201, 0x0202, 0x0203, 0x0204, 0x0205, 0x0206, 0x0207, 0x0208, 0x0209, 0x020A, 0x020B, 0x020C, 0x020D, 0x020E, 0x0210,
    0x0211, 0x0212, 0x0213, 0x0214, 0x0215, 0x0216, 0x0218, 0x0219, 0x0220, 0x0221, 0x0222, 0x0223, 0x0224, 0x0225, 0x0226, 0x0227, 0x0228, 0x0229,
    0x0230, 0x0231, 0x0232, 0x0233, 0x0234, 0x0281, 0x0282, 0x0283, 0x0284, 0x0285, 0x0286, 0x0288, 0x0290, 0x0291, 0x02A0, 0x02A1, 0x02A2,
    0x02A3, 0x02B1, 0x0300, 0x0301, 0x0302, 0x0303, 0x0304, 0x0305, 0x0306, 0x0307, 0x0308, 0x0309, 0x030A, 0x030B, 0x030C, 0x030D, 0x030E, 0x030F,
    0x0310, 0x0311, 0x0312, 0x0317, 0x0318, 0x0319, 0x031A, 0x031D, 0x031E, 0x0320, 0x0321, 0x033F, 0x0400, 0x8000, 0xC000,
};

static void df_pump(void)
{
    MSG m;
    DWORD start = GetTickCount();
    while (GetTickCount() - start < 100) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    }
}

static void df_icons(void)
{
    HICON one = LoadIconW(NULL, (LPCWSTR)IDI_APPLICATION), two = LoadIconW(NULL, (LPCWSTR)IDI_ERROR);
    LRESULT a, b, c, d, e;
    a = DefWindowProcW(df_top, WM_GETICON, ICON_BIG, 0);
    b = DefWindowProcW(df_top, WM_SETICON, ICON_BIG, (LPARAM)one);
    c = DefWindowProcW(df_top, WM_SETICON, ICON_BIG, (LPARAM)two);
    d = DefWindowProcW(df_top, WM_GETICON, ICON_BIG, 0);
    e = DefWindowProcW(df_top, WM_SETICON, ICON_BIG, 0);
    printf("Window/defproc_icon_big\t%d %d %d %d %d none=%d\n", a == 0, b == 0, c == (LRESULT)one, d == (LRESULT)two, e == (LRESULT)two,
           DefWindowProcW(df_top, WM_GETICON, ICON_BIG, 0) == 0);
    a = DefWindowProcW(df_top, WM_SETICON, ICON_SMALL, (LPARAM)one);
    b = DefWindowProcW(df_top, WM_GETICON, ICON_SMALL, 0);
    c = DefWindowProcW(df_top, WM_GETICON, ICON_SMALL2, 0);
    d = DefWindowProcW(df_top, WM_GETICON, ICON_BIG, 0);
    e = DefWindowProcW(df_top, WM_SETICON, 7, (LPARAM)one);
    printf("Window/defproc_icon_small\told=%d got=%d small2=%d big=%d bad=%d\n", a == 0, b == (LRESULT)one, c == (LRESULT)one, d != 0, e == 0);
    a = DefWindowProcW(df_top, WM_SETICON, ICON_SMALL, 0);
    b = DefWindowProcW(df_top, WM_SETICON, ICON_BIG, (LPARAM)one);
    c = DefWindowProcW(df_top, WM_GETICON, ICON_SMALL, 0);
    d = DefWindowProcW(df_top, WM_GETICON, ICON_SMALL2, 0);
    printf("Window/defproc_icon_from_big\tsmall=%d small2=%d same=%d\n", c != 0, d != 0, c == (LRESULT)one || d == (LRESULT)one);
    DefWindowProcW(df_top, WM_SETICON, ICON_BIG, 0);
}

/* 带边框的子窗口（客户区红色）打到 DC 里，红的那块在哪 */
static void df_red_at(const char *name, HWND w, UINT flags)
{
    int x, y, left = 9999, top = 9999, right = -1, bottom = -1;
    PatBlt(df_dc, 0, 0, 400, 300, BLACKNESS);
    DefWindowProcW(w, WM_PRINT, (WPARAM)df_dc, flags);
    for (y = 0; y < 300; y++)
        for (x = 0; x < 400; x++)
            if (GetPixel(df_dc, x, y) == RGB(255, 0, 0)) {
                if (x < left) left = x;
                if (x > right) right = x;
                if (y < top) top = y;
                if (y > bottom) bottom = y;
            }
    printf(" %s=%d,%d,%d,%d", name, left, top, right, bottom);
}

static void df_red(void)
{
    WNDCLASSEXW wc = {0};
    HWND red, in;
    HBRUSH brush = CreateSolidBrush(RGB(255, 0, 0));
    wc.cbSize = sizeof(wc); wc.lpfnWndProc = DefWindowProcW; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieDefRed"; wc.hbrBackground = brush;
    RegisterClassExW(&wc);
    red = CreateWindowExW(WS_EX_CLIENTEDGE, wc.lpszClassName, L"R", WS_CHILD | WS_VISIBLE | WS_BORDER, 130, 40, 60, 50, df_top, NULL, wc.hInstance, NULL);
    printf("Window/defproc_print_border\t");
    df_red_at("own", red, PRF_CLIENT | PRF_ERASEBKGND);
    df_red_at("own_frame", red, PRF_CLIENT | PRF_ERASEBKGND | PRF_NONCLIENT);
    df_red_at("from_parent", df_top, PRF_CLIENT | PRF_ERASEBKGND | PRF_CHILDREN);
    df_red_at("from_parent_frame", df_top, PRF_CLIENT | PRF_ERASEBKGND | PRF_CHILDREN | PRF_NONCLIENT);
    df_red_at("from_parent_noerase", df_top, PRF_CLIENT | PRF_CHILDREN);
    DestroyWindow(red);
    /* 孙辈：红的在 C 里 */
    in = CreateWindowExW(0, wc.lpszClassName, L"R", WS_CHILD | WS_VISIBLE, 7, 9, 30, 20, df_kid, NULL, wc.hInstance, NULL);
    df_red_at("grandchild", df_top, PRF_CLIENT | PRF_ERASEBKGND | PRF_CHILDREN);
    /* 伸到父窗口外面的剪掉吗 */
    MoveWindow(in, 80, 70, 60, 50, FALSE);
    df_red_at("clipped", df_top, PRF_CLIENT | PRF_ERASEBKGND | PRF_CHILDREN);
    df_red_at("clipped_kid", df_kid, PRF_CLIENT | PRF_ERASEBKGND | PRF_CHILDREN);
    DestroyWindow(in);
    printf("\n");
    UnregisterClassW(wc.lpszClassName, wc.hInstance);
}

static void probe_defproc(void)
{
    WNDCLASSEXW wc = {0};
    HBITMAP bits;
    HGDIOBJ old;
    char name[64];
    size_t i;
    HWND owned;
    wc.cbSize = sizeof(wc); wc.lpfnWndProc = df_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieDefProc";
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassExW(&wc);
    df_top = CreateWindowExW(0, wc.lpszClassName, L"P", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 50, 320, 240, NULL, NULL, wc.hInstance, NULL);
    df_kid = CreateWindowExW(0, wc.lpszClassName, L"C", WS_CHILD | WS_VISIBLE, 10, 20, 100, 80, df_top, NULL, wc.hInstance, NULL);
    SetForegroundWindow(df_top); SetFocus(df_top); df_pump();

    /* 给 0、0 */
    for (i = 0; i < sizeof(df_list) / sizeof(df_list[0]); i++) {
        LRESULT r = df_ask(df_kid, df_list[i], 0, 0);
        /* 控件颜色答的是画刷的句柄，每次不一样 */
        if (df_list[i] >= WM_CTLCOLORMSGBOX && df_list[i] <= WM_CTLCOLORSTATIC) r = r != 0;
        /* 答 0、什么都没发的合成一行，别的一题一行 */
        if (r == 0 && df_text[0] == 0) continue;
        sprintf(name, "zero_%04x", df_list[i]);
        printf("Window/defproc_%s\t%llx%s\n", name, (unsigned long long)r, df_text);
        df_text[0] = 0;
        if (GetCapture()) ReleaseCapture();
        ShowWindow(df_kid, SW_SHOW); SetFocus(df_top);
    }
    printf("Window/defproc_zero_count\t%d\n", (int)(sizeof(df_list) / sizeof(df_list[0])));

    /* WM_PRINT 的标志一个一个来 */
    df_dc = CreateCompatibleDC(NULL); bits = CreateBitmap(400, 300, 1, 32, NULL); old = SelectObject(df_dc, bits);
    df_one("print_client", df_top, WM_PRINT, (WPARAM)df_dc, PRF_CLIENT);
    df_one("print_erase", df_top, WM_PRINT, (WPARAM)df_dc, PRF_ERASEBKGND);
    df_one("print_client_erase", df_top, WM_PRINT, (WPARAM)df_dc, PRF_CLIENT | PRF_ERASEBKGND);
    df_one("print_children", df_top, WM_PRINT, (WPARAM)df_dc, PRF_CHILDREN);
    df_one("print_client_children", df_top, WM_PRINT, (WPARAM)df_dc, PRF_CLIENT | PRF_CHILDREN);
    df_one("print_client_erase_children", df_top, WM_PRINT, (WPARAM)df_dc, PRF_CLIENT | PRF_ERASEBKGND | PRF_CHILDREN);
    df_one("print_nonclient", df_top, WM_PRINT, (WPARAM)df_dc, PRF_NONCLIENT);
    df_one("print_child", df_kid, WM_PRINT, (WPARAM)df_dc, PRF_CLIENT | PRF_ERASEBKGND);
    df_one("print_owned", df_top, WM_PRINT, (WPARAM)df_dc, PRF_CLIENT | PRF_OWNED);
    ShowWindow(df_kid, SW_HIDE);
    df_one("print_hidden", df_kid, WM_PRINT, (WPARAM)df_dc, PRF_CLIENT);
    df_one("print_hidden_check", df_kid, WM_PRINT, (WPARAM)df_dc, PRF_CLIENT | PRF_CHECKVISIBLE);
    df_one("print_hidden_children", df_top, WM_PRINT, (WPARAM)df_dc, PRF_CLIENT | PRF_CHILDREN);
    ShowWindow(df_kid, SW_SHOW);
    df_one("printclient", df_top, WM_PRINTCLIENT, (WPARAM)df_dc, PRF_CLIENT | PRF_ERASEBKGND);
    df_one("print_shown_check", df_kid, WM_PRINT, (WPARAM)df_dc, PRF_CLIENT | PRF_CHECKVISIBLE);
    {
        /* 擦底真画了没有：原点在哪；子窗口画在它自己的地方；画完 DC 的原点动没动 */
        POINT p;
        RECT r;
        PatBlt(df_dc, 0, 0, 400, 300, BLACKNESS);
        SetViewportOrgEx(df_dc, 5, 6, NULL);
        DefWindowProcW(df_kid, WM_PRINT, (WPARAM)df_dc, PRF_CLIENT | PRF_ERASEBKGND);
        GetViewportOrgEx(df_dc, &p);
        GetClientRect(df_kid, &r);
        SetViewportOrgEx(df_dc, 0, 0, NULL);
        printf("Window/defproc_print_where\t%lx %lx %lx org=%ld,%ld\n", (unsigned long)GetPixel(df_dc, 4, 5), (unsigned long)GetPixel(df_dc, 5, 6),
               (unsigned long)GetPixel(df_dc, 5 + r.right, 6 + r.bottom), p.x, p.y);
        PatBlt(df_dc, 0, 0, 400, 300, BLACKNESS);
        DefWindowProcW(df_top, WM_PRINT, (WPARAM)df_dc, PRF_CLIENT | PRF_ERASEBKGND | PRF_CHILDREN);
        printf("Window/defproc_print_all\t%lx %lx\n", (unsigned long)GetPixel(df_dc, 0, 0), (unsigned long)GetPixel(df_dc, 12, 22));
    }
    df_red();
    SelectObject(df_dc, old); DeleteObject(bits);

    /* 右键、滚轮、右键菜单往上传 */
    df_one("rbuttonup", df_kid, WM_RBUTTONUP, 0, MAKELPARAM(3, 4));
    df_one("rbuttonup_top", df_top, WM_RBUTTONUP, MK_SHIFT, MAKELPARAM(3, 4));
    df_one("rbuttonup_outside", df_kid, WM_RBUTTONUP, 0, MAKELPARAM(-3, 4));
    df_one("ncrbuttonup", df_top, WM_NCRBUTTONUP, HTBORDER, MAKELPARAM(43, 60));
    df_one("ncrbuttonup_kid", df_kid, WM_NCRBUTTONUP, HTVSCROLL, MAKELPARAM(43, 60));
    df_one("contextmenu_kid", df_kid, WM_CONTEXTMENU, (WPARAM)df_kid, MAKELPARAM(300, 220));
    df_one("contextmenu_top", df_top, WM_CONTEXTMENU, (WPARAM)df_top, MAKELPARAM(150, 150));
    df_one("wheel_kid", df_kid, WM_MOUSEWHEEL, MAKEWPARAM(0, 120), MAKELPARAM(70, 100));
    df_one("wheel_top", df_top, WM_MOUSEWHEEL, MAKEWPARAM(0, 120), MAKELPARAM(70, 100));
    df_one("hwheel_kid", df_kid, WM_MOUSEHWHEEL, MAKEWPARAM(0, 120), MAKELPARAM(70, 100));
    df_one("xbuttonup_kid", df_kid, WM_XBUTTONUP, MAKEWPARAM(0, XBUTTON1), MAKELPARAM(7, 8));
    df_one("xbuttonup2_top", df_top, WM_XBUTTONUP, MAKEWPARAM(MK_CONTROL, XBUTTON2), MAKELPARAM(7, 8));
    df_one("appcommand_kid", df_kid, WM_APPCOMMAND, (WPARAM)df_kid, MAKELPARAM(0, APPCOMMAND_BROWSER_BACKWARD));
    df_one("ncxbuttonup_top", df_top, WM_NCXBUTTONUP, MAKEWPARAM(HTCAPTION, XBUTTON1), MAKELPARAM(60, 60));

    /* 键盘 */
    df_one("key_f1_down", df_kid, WM_KEYDOWN, VK_F1, 1);
    df_one("key_f1_up", df_kid, WM_KEYUP, VK_F1, 0xC0000001);
    df_one("key_f10_kid", df_kid, WM_KEYDOWN, VK_F10, 1);
    df_one("syskey_f10_kid", df_kid, WM_SYSKEYDOWN, VK_F10, 1);
    df_one("syskey_shift_f10_plain", df_kid, WM_KEYDOWN, VK_APPS, 1);
    df_one("syskey_apps_up", df_kid, WM_KEYUP, VK_APPS, 0xC0000001);
    df_one("syskey_a_down", df_kid, WM_SYSKEYDOWN, 'A', 0x20000001);
    df_one("syskey_alt_up_only", df_kid, WM_SYSKEYUP, VK_MENU, 0xC0000001);
    df_text[0] = 0;
    df_one("syschar_enter", df_top, WM_SYSCHAR, VK_RETURN, 0x20000001);

    /* 画不画、看得见吗 */
    {
        RECT r;
        int before, off, on, valid;
        DefWindowProcW(df_top, WM_SETREDRAW, FALSE, 0);
        before = IsWindowVisible(df_top); off = (GetWindowLongW(df_top, GWL_STYLE) & WS_VISIBLE) != 0;
        InvalidateRect(df_top, NULL, TRUE);
        valid = GetUpdateRect(df_top, &r, FALSE);
        DefWindowProcW(df_top, WM_SETREDRAW, TRUE, 0);
        on = (GetWindowLongW(df_top, GWL_STYLE) & WS_VISIBLE) != 0;
        printf("Window/defproc_setredraw\tvisible=%d style=%d update=%d then=%d update=%d\n", before, off, valid, on, GetUpdateRect(df_top, &r, FALSE));
        ShowWindow(df_kid, SW_HIDE);
        df_ask(df_kid, WM_SETREDRAW, TRUE, 0);
        printf("Window/defproc_setredraw_hidden\tstyle=%d%s\n", (GetWindowLongW(df_kid, GWL_STYLE) & WS_VISIBLE) != 0, df_text);
        ShowWindow(df_kid, SW_SHOW);
    }
    df_icons();
    {
        LRESULT before = DefWindowProcW(df_top, WM_GETHOTKEY, 0, 0);
        LRESULT set = DefWindowProcW(df_top, WM_SETHOTKEY, MAKEWORD('K', HOTKEYF_CONTROL | HOTKEYF_ALT), 0);
        LRESULT got = DefWindowProcW(df_top, WM_GETHOTKEY, 0, 0);
        LRESULT cleared = DefWindowProcW(df_top, WM_SETHOTKEY, 0, 0);
        printf("Window/defproc_hotkey\t%llx %llx %llx %llx\n", (long long)before, (long long)set, (long long)got, (long long)cleared);
    }

    /* 界面状态（文档「WM_CHANGEUISTATE」「WM_UPDATEUISTATE」「WM_QUERYUISTATE」） */
    df_one("ui_query", df_kid, WM_QUERYUISTATE, 0, 0);
    df_one("ui_set_focus", df_kid, WM_CHANGEUISTATE, MAKEWPARAM(UIS_SET, UISF_HIDEFOCUS), 0);
    df_one("ui_query_set", df_kid, WM_QUERYUISTATE, 0, 0);
    df_one("ui_set_top", df_top, WM_CHANGEUISTATE, MAKEWPARAM(UIS_SET, UISF_HIDEFOCUS | UISF_HIDEACCEL), 0);
    df_one("ui_query_top", df_top, WM_QUERYUISTATE, 0, 0);
    df_one("ui_set_again", df_top, WM_CHANGEUISTATE, MAKEWPARAM(UIS_SET, UISF_HIDEFOCUS | UISF_HIDEACCEL), 0);
    df_one("ui_update_clear", df_top, WM_UPDATEUISTATE, MAKEWPARAM(UIS_CLEAR, UISF_HIDEACCEL), 0);
    df_one("ui_query_kid", df_kid, WM_QUERYUISTATE, 0, 0);
    df_one("ui_init", df_top, WM_CHANGEUISTATE, MAKEWPARAM(UIS_INITIALIZE, 0), 0);
    df_one("ui_query_end", df_top, WM_QUERYUISTATE, 0, 0);
    df_one("ui_clear", df_top, WM_CHANGEUISTATE, MAKEWPARAM(UIS_CLEAR, 7), 0);
    df_one("ui_query_clear", df_top, WM_QUERYUISTATE, 0, 0);

    df_one("notifyformat", df_top, WM_NOTIFYFORMAT, (WPARAM)df_kid, NF_QUERY);
    df_one("notifyformat_requery", df_kid, WM_NOTIFYFORMAT, (WPARAM)df_top, NF_REQUERY);

    /* 系统命令 */
    df_one("sys_maximize", df_top, WM_SYSCOMMAND, SC_MAXIMIZE, 0);
    printf("Window/defproc_sys_maximized\t%d\n", IsZoomed(df_top));
    df_one("sys_restore", df_top, WM_SYSCOMMAND, SC_RESTORE, 0);
    df_one("sys_minimize", df_top, WM_SYSCOMMAND, SC_MINIMIZE, 0);
    printf("Window/defproc_sys_minimized\t%d\n", IsIconic(df_top));
    df_one("queryopen", df_top, WM_QUERYOPEN, 0, 0);
    df_one("sys_restore2", df_top, WM_SYSCOMMAND, SC_RESTORE, 0);
    df_one("sys_maximize_low", df_top, WM_SYSCOMMAND, SC_MAXIMIZE | 2, 0);
    df_one("sys_restore_low", df_top, WM_SYSCOMMAND, SC_RESTORE | 2, 0);
    df_one("nc_dblclk_caption", df_top, WM_NCLBUTTONDBLCLK, HTCAPTION, MAKELPARAM(100, 60));
    printf("Window/defproc_nc_dblclk\t%d\n", IsZoomed(df_top));
    df_one("nc_dblclk_caption_back", df_top, WM_NCLBUTTONDBLCLK, HTCAPTION, MAKELPARAM(100, 6));
    df_pump();

    /* 主人最小化时跟着藏：WM_SHOWWINDOW 的 lParam */
    owned = CreateWindowExW(0, wc.lpszClassName, L"O", WS_POPUP | WS_VISIBLE, 60, 60, 80, 60, df_top, NULL, wc.hInstance, NULL);
    DefWindowProcW(owned, WM_SHOWWINDOW, FALSE, SW_PARENTCLOSING);
    printf("Window/defproc_owner_closing\t%d", IsWindowVisible(owned));
    DefWindowProcW(owned, WM_SHOWWINDOW, TRUE, SW_PARENTOPENING);
    printf(" %d", IsWindowVisible(owned));
    ShowWindow(owned, SW_HIDE);
    DefWindowProcW(owned, WM_SHOWWINDOW, TRUE, SW_PARENTOPENING);
    printf(" %d\n", IsWindowVisible(owned));
    DestroyWindow(owned);

    /* 桌面窗口的 DC（GetDC(GetDesktopWindow())）就是整个屏幕的 */
    {
        HDC d = GetDC(GetDesktopWindow()), wd = GetWindowDC(GetDesktopWindow()), ex = GetDCEx(GetDesktopWindow(), NULL, DCX_WINDOW | DCX_CACHE);
        RECT r = {0};
        int kind = GetClipBox(d, &r);
        printf("Window/desktop_dc\tthere=%d,%d,%d type=%lu window=%d,%d clip=%d whole=%d caps=%d", d != NULL, wd != NULL, ex != NULL,
               GetObjectType(d), WindowFromDC(d) == GetDesktopWindow(), WindowFromDC(wd) == GetDesktopWindow(), kind,
               r.right - r.left == GetSystemMetrics(SM_CXSCREEN) && r.bottom - r.top == GetSystemMetrics(SM_CYSCREEN), GetDeviceCaps(d, BITSPIXEL));
        printf(" release=%d", ReleaseDC(GetDesktopWindow(), d));
        printf(",%d", ReleaseDC(GetDesktopWindow(), wd));
        printf(",%d\n", ReleaseDC(GetDesktopWindow(), ex));
        d = GetDC(NULL);
        printf("Window/screen_dc_window\t%s\n", WindowFromDC(d) == NULL ? "null" : WindowFromDC(d) == GetDesktopWindow() ? "desktop" : "x");
        ReleaseDC(NULL, d);
    }

    /* Alt+F4、WM_CLOSE 放最后 */
    df_one("alt_f4", df_kid, WM_SYSKEYDOWN, VK_F4, 0x20000001);
    df_pump();
    printf("Window/defproc_alt_f4_alive\t%d %d\n", IsWindow(df_top), IsWindow(df_kid));
    if (IsWindow(df_top)) DestroyWindow(df_top);
    DeleteDC(df_dc); df_dc = NULL;
}
