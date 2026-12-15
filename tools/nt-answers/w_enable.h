/* SPDX-License-Identifier: MIT
 * 禁用窗口（ADR 0290；文档「EnableWindow」「IsWindowEnabled」「WM_ENABLE」「WM_CANCELMODE」「WindowFromPoint」「MessageBoxW」）。
 * enable_child*、enable_top*：EnableWindow 答什么、两次禁用、再打开，各发哪些消息（WM_CANCELMODE、WM_ENABLE、焦点）、样式、焦点和活动窗口；
 * enable_bad：窗口不在；enable_click_*：禁用的子窗口、禁用的顶层窗口上用 SendInput 点一下，谁收到什么；
 * enable_msgbox：MessageBoxW 开着时主人禁用没有、谁是活动窗口，计时器点确定以后主人收到的 WM_ENABLE、答几。
 * 出错框要画出来还靠这两样（文档「WM_CTLCOLORDLG」「WM_CTLCOLORSTATIC」「ShowWindow」「WM_PAINT」）：
 * enable_ctlcolor_*：DefWindowProc 收到 WM_CTLCOLORMSGBOX……WM_CTLCOLORSTATIC 答哪个系统颜色的画刷、把 DC 的字色、底色、底的模式改成什么；
 * enable_show_*：父窗口建的时候不可见、子窗口带 WS_VISIBLE，ShowWindow 父窗口当场发什么、要画的有没有，之后取消息时谁按什么次序画。
 * window.c 在 main 前包含这个文件，probe_region() 以后调 probe_enable()。 */
#define EW_LOG 48

static HWND ew_top, ew_child, ew_other, ew_box, ew_sp, ew_sc1, ew_sc2;
static int ew_paint_log;
static char ew_log[EW_LOG][24];
static int ew_logged, ew_recording, ew_only_enable;
static char ew_box_text[96];

static const char *ew_name(HWND h)
{
    if (!h) return "0";
    if (h == ew_top) return "top";
    if (h == ew_child) return "child";
    if (h == ew_other) return "other";
    if (h == ew_box) return "box";
    if (h == ew_sp) return "sp";
    if (h == ew_sc1) return "sc1";
    if (h == ew_sc2) return "sc2";
    if (ew_box && IsChild(ew_box, h)) return "boxchild";
    return "x";
}

static void ew_note(HWND w, UINT m, WPARAM wp)
{
    char *at;
    if (!ew_recording || ew_logged >= EW_LOG) return;
    if (ew_only_enable && m != WM_ENABLE && m != WM_CANCELMODE) return;
    at = ew_log[ew_logged];
    switch (m) {
    case WM_ENABLE:
        snprintf(at, 24, "%s:0a(%u)", ew_name(w), (unsigned)wp);
        break;
    case WM_CANCELMODE:
        snprintf(at, 24, "%s:1f", ew_name(w));
        break;
    case WM_SETFOCUS:
    case WM_KILLFOCUS:
        snprintf(at, 24, "%s:%02x(%s)", ew_name(w), m, ew_name((HWND)wp));
        break;
    case WM_ACTIVATE:
        snprintf(at, 24, "%s:06(%u)", ew_name(w), (unsigned)LOWORD(wp));
        break;
    case WM_LBUTTONDOWN:
    case WM_LBUTTONUP:
    case WM_NCLBUTTONDOWN:
    case WM_NCLBUTTONUP:
        snprintf(at, 24, "%s:%03x", ew_name(w), m);
        break;
    case WM_PAINT:
    case WM_NCPAINT:
    case WM_ERASEBKGND:
    case WM_SHOWWINDOW:
        if (!ew_paint_log) return;
        snprintf(at, 24, "%s:%02x", ew_name(w), m);
        break;
    default:
        return;
    }
    ++ew_logged;
}

static LRESULT CALLBACK ew_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    ew_note(w, m, wp);
    return DefWindowProcW(w, m, wp, lp);
}

static void ew_pump(DWORD ms)
{
    DWORD start = GetTickCount();
    MSG msg;
    do {
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
        Sleep(5);
    } while (GetTickCount() - start < ms);
}

static void ew_start(void)
{
    ew_pump(30);
    ew_logged = 0;
    ew_recording = 1;
}

static void ew_print(const char *name, const char *tail)
{
    int i;
    ew_recording = 0;
    printf("Window/%s\t", name);
    for (i = 0; i < ew_logged; i++) printf("%s%s", i ? " " : "", ew_log[i]);
    printf("%s%s\n", ew_logged ? " " : "", tail);
}

/* 禁用、打开一个窗口：答的、消息、之后自己禁用没有、样式里有没有 WS_DISABLED、焦点、活动窗口 */
static void ew_case(const char *name, HWND target, BOOL enable)
{
    char tail[128];
    BOOL answer;
    ew_start();
    answer = EnableWindow(target, enable);
    ew_pump(30);
    snprintf(tail, sizeof tail, "| answer=%d enabled=%d style=%d focus=%s active=%s", answer != 0, IsWindowEnabled(target) != 0,
             (GetWindowLongW(target, GWL_STYLE) & WS_DISABLED) != 0, ew_name(GetFocus()), ew_name(GetActiveWindow()));
    ew_print(name, tail);
}

/* 光标挪到 target 的客户区正中，等挪那一下的 WM_MOUSEMOVE 派发完，再用 SendInput 点一下左键 */
static void ew_click(const char *name, HWND target)
{
    RECT r;
    POINT at;
    char tail[128];
    INPUT in[2];
    DWORD start;
    MSG msg;
    GetClientRect(target, &r);
    at.x = (r.left + r.right) / 2;
    at.y = (r.top + r.bottom) / 2;
    ClientToScreen(target, &at);
    SetCursorPos(at.x, at.y);
    start = GetTickCount();
    while (GetTickCount() - start < 300) {
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
        Sleep(5);
    }
    ew_start();
    memset(in, 0, sizeof in);
    in[0].type = in[1].type = INPUT_MOUSE;
    in[0].mi.dwFlags = MOUSEEVENTF_LEFTDOWN;
    in[1].mi.dwFlags = MOUSEEVENTF_LEFTUP;
    SendInput(2, in, sizeof in[0]);
    ew_pump(150);
    snprintf(tail, sizeof tail, "| point=%s foreground=%s focus=%s", ew_name(WindowFromPoint(at)),
             ew_name(GetForegroundWindow()), ew_name(GetFocus()));
    ew_print(name, tail);
}

/* 出错框开着时计时器到点：看主人、活动窗口、焦点，再点确定（BM_CLICK 发给框里的按钮，同一条线程） */
static void CALLBACK ew_timer(HWND w, UINT m, UINT_PTR id, DWORD now)
{
    HWND button;
    (void)m;
    (void)now;
    KillTimer(w, id);
    ew_box = FindWindowW(L"#32770", L"Keainie enable");
    button = ew_box ? FindWindowExW(ew_box, NULL, L"Button", NULL) : NULL;
    snprintf(ew_box_text, sizeof ew_box_text, "box=%d owner=%s owner_enabled=%d active=%s focus=%s", ew_box != NULL,
             ew_name(GetWindow(ew_box, GW_OWNER)), IsWindowEnabled(ew_top) != 0, ew_name(GetActiveWindow()),
             ew_name(GetFocus()));
    if (button) SendMessageW(button, BM_CLICK, 0, 0);
    else if (ew_box) EndDialog(ew_box, 99);
}

/* 颜色是第几号系统颜色（同一个颜色有几号的打头一个），都不是打 RRGGBB */
static void ew_color(char *out, size_t n, COLORREF c)
{
    int i;
    for (i = 0; i <= 30; i++)
        if (GetSysColor(i) == c) {
            snprintf(out, n, "%d", i);
            return;
        }
    snprintf(out, n, "%06lx", (unsigned long)c);
}

/* DefWindowProc 收到 WM_CTLCOLOR* 答的画刷是第几号系统颜色的（GetSysColorBrush 给的），DC 的字色、底色、底的模式 */
static void ew_ctlcolor(UINT m)
{
    HDC dc = CreateCompatibleDC(NULL);
    HBRUSH brush;
    int i, which = -1, mode;
    char text[16], back[16];
    SetTextColor(dc, RGB(0x12, 0x34, 0x56));
    SetBkColor(dc, RGB(0x65, 0x43, 0x21));
    SetBkMode(dc, TRANSPARENT);
    brush = (HBRUSH)DefWindowProcW(ew_top, m, (WPARAM)dc, (LPARAM)ew_child);
    for (i = 0; i <= 30 && which < 0; i++)
        if (brush && brush == GetSysColorBrush(i)) which = i;
    ew_color(text, sizeof text, GetTextColor(dc));
    ew_color(back, sizeof back, GetBkColor(dc));
    mode = GetBkMode(dc);
    printf("Window/enable_ctlcolor_%x\tbrush=%s%d text=%s back=%s mode=%d\n", m, brush ? "" : "null", which, text, back, mode);
    DeleteDC(dc);
}

/* 父窗口不可见、两个子窗口带 WS_VISIBLE：ShowWindow 父窗口当场的消息、之后有没有要画的，再取消息时的 */
static void ew_show(void)
{
    char tail[96];
    RECT r;
    ew_sp = CreateWindowExW(0, L"KeainieEnable", L"sp", WS_OVERLAPPEDWINDOW, 200, 160, 260, 180, NULL, NULL,
                            GetModuleHandleW(NULL), NULL);
    ew_sc1 = CreateWindowExW(0, L"KeainieEnable", L"sc1", WS_CHILD | WS_VISIBLE, 10, 10, 80, 40, ew_sp, NULL,
                             GetModuleHandleW(NULL), NULL);
    ew_sc2 = CreateWindowExW(0, L"KeainieEnable", L"sc2", WS_CHILD | WS_VISIBLE, 100, 10, 80, 40, ew_sp, NULL,
                             GetModuleHandleW(NULL), NULL);
    ew_paint_log = 1;
    ew_start();
    snprintf(tail, sizeof tail, "| before sp=%d sc1=%d", GetUpdateRect(ew_sp, &r, FALSE) != 0,
             GetUpdateRect(ew_sc1, &r, FALSE) != 0);
    ShowWindow(ew_sp, SW_SHOW);
    {
        size_t used = strlen(tail);
        int sp = GetUpdateRect(ew_sp, &r, FALSE) != 0;
        int sc1 = GetUpdateRect(ew_sc1, &r, FALSE) != 0;
        snprintf(tail + used, sizeof tail - used, " after sp=%d sc1=%d sc1_rect=%ld,%ld,%ld,%ld", sp, sc1, r.left, r.top,
                 r.right, r.bottom);
    }
    ew_recording = 0;
    printf("Window/enable_show_now\t");
    {
        int i;
        for (i = 0; i < ew_logged; i++) printf("%s%s", i ? " " : "", ew_log[i]);
        printf("%s%s\n", ew_logged ? " " : "", tail);
    }
    ew_logged = 0;
    ew_recording = 1;
    ew_pump(100);
    snprintf(tail, sizeof tail, "| later sp=%d sc1=%d sc2=%d", GetUpdateRect(ew_sp, &r, FALSE) != 0,
             GetUpdateRect(ew_sc1, &r, FALSE) != 0, GetUpdateRect(ew_sc2, &r, FALSE) != 0);
    ew_print("enable_show_pump", tail);
    ew_paint_log = 0;
    DestroyWindow(ew_sp);
    ew_sp = ew_sc1 = ew_sc2 = NULL;
}

static void probe_enable(void)
{
    WNDCLASSW wc;
    char tail[160];
    int answer;
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = ew_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieEnable";
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    wc.hbrBackground = (HBRUSH)GetStockObject(WHITE_BRUSH);
    RegisterClassW(&wc);
    ew_other = CreateWindowExW(0, L"KeainieEnable", L"other", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 520, 120, 240, 160, NULL, NULL,
                               wc.hInstance, NULL);
    ew_top = CreateWindowExW(0, L"KeainieEnable", L"top", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 160, 120, 300, 200, NULL, NULL,
                             wc.hInstance, NULL);
    ew_child = CreateWindowExW(0, L"KeainieEnable", L"child", WS_CHILD | WS_VISIBLE, 20, 20, 120, 80, ew_top, NULL,
                               wc.hInstance, NULL);
    SetForegroundWindow(ew_top);
    SetFocus(ew_child);
    ew_pump(50);

    /* 子窗口：拿着焦点时禁用、再禁用一次、打开、再打开一次 */
    ew_case("enable_child_off", ew_child, FALSE);
    ew_case("enable_child_off_again", ew_child, FALSE);
    ew_case("enable_child_on", ew_child, TRUE);
    ew_case("enable_child_on_again", ew_child, TRUE);

    /* 顶层窗口：前台、焦点在它的子窗口上时禁用，再打开；子窗口自己算不算禁用 */
    SetFocus(ew_child);
    ew_case("enable_top_off", ew_top, FALSE);
    printf("Window/enable_top_child\tchild_enabled=%d foreground=%s\n", IsWindowEnabled(ew_child) != 0,
           ew_name(GetForegroundWindow()));
    ew_case("enable_top_on", ew_top, TRUE);

    /* 窗口不在 */
    {
        DWORD error;
        int enabled;
        SetLastError(0);
        answer = EnableWindow((HWND)(UINT_PTR)0x12345, FALSE);
        error = GetLastError();
        SetLastError(0);
        enabled = IsWindowEnabled((HWND)(UINT_PTR)0x12345);
        printf("Window/enable_bad\tanswer=%d error=%lu enabled=%d enabled_error=%lu\n", answer, (unsigned long)error, enabled,
               (unsigned long)GetLastError());
    }

    /* 点禁用的子窗口、禁用的顶层窗口 */
    SetForegroundWindow(ew_top);
    SetFocus(ew_top);
    EnableWindow(ew_child, FALSE);
    ew_click("enable_click_child", ew_child);
    EnableWindow(ew_child, TRUE);
    SetForegroundWindow(ew_other);
    ew_pump(50);
    EnableWindow(ew_top, FALSE);
    ew_click("enable_click_top", ew_top);
    EnableWindow(ew_top, TRUE);

    /* 出错框开着时主人禁用没有；关了以后 */
    SetForegroundWindow(ew_top);
    SetFocus(ew_top);
    ew_pump(50);
    strcpy(ew_box_text, "timer=none");
    SetTimer(ew_top, 7, 150, ew_timer);
    ew_only_enable = 1;
    ew_start();
    answer = MessageBoxW(ew_top, L"enable probe", L"Keainie enable", MB_OK);
    ew_pump(30);
    snprintf(tail, sizeof tail, "| answer=%d %s after=%d active=%s focus=%s", answer, ew_box_text, IsWindowEnabled(ew_top) != 0,
             ew_name(GetActiveWindow()), ew_name(GetFocus()));
    ew_print("enable_msgbox", tail);
    ew_only_enable = 0;
    ew_box = NULL;

    {
        static const UINT kinds[] = {WM_CTLCOLORMSGBOX, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORBTN,
                                     WM_CTLCOLORDLG, WM_CTLCOLORSCROLLBAR, WM_CTLCOLORSTATIC};
        size_t i;
        for (i = 0; i < sizeof kinds / sizeof kinds[0]; i++) ew_ctlcolor(kinds[i]);
    }
    ew_show();

    DestroyWindow(ew_top);
    DestroyWindow(ew_other);
    ew_pump(30);
}
