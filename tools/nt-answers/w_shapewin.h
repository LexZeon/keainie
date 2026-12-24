/* SPDX-License-Identifier: MIT */
/* 窗口题：全局快捷键、窗口的形状、窗口事件的钩子（文档「RegisterHotKey」「SetWindowRgn」「SetWinEventHook」）。window.c 引进来。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND sw_top, sw_kid, sw_other;
static char sw_log[3000];
static int sw_used, sw_on;

static const char *sw_who(HWND w)
{
    return w == sw_top ? "t" : w == sw_kid ? "k" : w == sw_other ? "o" : w ? "?" : "0";
}

static LRESULT CALLBACK sw_proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (sw_on && sw_used < 2800) {
        if (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED) {
            WINDOWPOS *p = (WINDOWPOS *)b;
            sw_used += sprintf(sw_log + sw_used, " %s%04x:%x", sw_who(w), m, p->flags);
        } else if (m == WM_NCCALCSIZE || m == WM_NCPAINT || m == WM_ERASEBKGND || m == WM_PAINT || m == WM_GETTEXT || m == WM_MOVE || m == WM_SIZE)
            sw_used += sprintf(sw_log + sw_used, " %s%04x", sw_who(w), m);
    }
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(w, &ps);
        RECT r = {0, 0, 2000, 2000};
        HBRUSH br = CreateSolidBrush(w == sw_top ? RGB(200, 10, 10) : RGB(10, 10, 200));
        FillRect(dc, &r, br);
        DeleteObject(br);
        EndPaint(w, &ps);
        return 0;
    }
    /* F10、Alt 松开会开菜单，等人点 */
    if (m >= WM_KEYFIRST && m <= WM_KEYLAST) return 0;
    return DefWindowProcW(w, m, a, b);
}

#define SW_ERR(x) (SetLastError(0xdead), (x))
static const char *sw_err(void)
{
    static char t[4][16];
    static int i;
    DWORD e = GetLastError();
    i = (i + 1) & 3;
    if (e == 0xdead) return "dead";
    sprintf(t[i], "%lu", e);
    return t[i];
}

static void sw_pump(void)
{
    MSG m;
    int i;
    for (i = 0; i < 4; i++) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(10);
    }
}

static void sw_key(WORD vk, int up)
{
    INPUT in;
    memset(&in, 0, sizeof in);
    in.type = INPUT_KEYBOARD;
    in.ki.wVk = vk;
    in.ki.wScan = (WORD)MapVirtualKeyW(vk, 0);
    in.ki.dwFlags = up ? KEYEVENTF_KEYUP : 0;
    SendInput(1, &in, sizeof in);
}

/* 取走来的键和快捷键：谁、哪条、wParam、快捷键的 lParam */
static void sw_keys(void)
{
    MSG m;
    Sleep(30);
    printf("[");
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
        if (m.message == WM_HOTKEY) printf(" %s312(%llx,%llx)", sw_who(m.hwnd), (unsigned long long)m.wParam, (unsigned long long)m.lParam);
        else if (m.message == WM_INPUT) printf(" ff");
        else if (m.message >= WM_KEYFIRST && m.message <= WM_KEYLAST) printf(" %x(%llx)", m.message, (unsigned long long)m.wParam);
        DispatchMessageW(&m);
    }
    printf(" ]");
}

static void sw_region(HRGN r)
{
    char buf[2000];
    RGNDATA *d = (RGNDATA *)buf;
    DWORD i, n = GetRegionData(r, sizeof buf, d);
    if (!n) {
        printf("none");
        return;
    }
    for (i = 0; i < d->rdh.nCount && i < 12; i++) {
        RECT *q = (RECT *)d->Buffer + i;
        printf("%s%ld,%ld,%ld,%ld", i ? "/" : "", q->left, q->top, q->right, q->bottom);
    }
    if (!d->rdh.nCount) printf("empty");
}

/* 窗口里要画的那块 */
static void sw_update(const char *name, HWND w)
{
    HRGN r = CreateRectRgn(0, 0, 0, 0);
    int k = GetUpdateRgn(w, r, FALSE);
    printf(" %s=%d:", name, k);
    sw_region(r);
    DeleteObject(r);
}

static DWORD WINAPI sw_thread(void *p)
{
    int a = SW_ERR(RegisterHotKey(sw_top, 60, MOD_CONTROL, VK_F6));
    (void)p;
    printf(" other=%d,%s", a, sw_err());
    return 0;
}

static void sw_hotkeys(void)
{
    int a, b;
    HWND w;
    /* 同一个窗口、同一个号登记两回：前一个还在不在 */
    a = RegisterHotKey(sw_top, 7, MOD_CONTROL | MOD_ALT, VK_F11);
    b = SW_ERR(RegisterHotKey(sw_top, 7, MOD_CONTROL | MOD_SHIFT, VK_F11));
    printf("Window/hk_twice\treg=%d,%d,%s", a, b, sw_err());
    a = SW_ERR(RegisterHotKey(sw_top, 20, MOD_CONTROL | MOD_ALT, VK_F11));
    printf(" first=%d,%s", a, sw_err());
    a = SW_ERR(RegisterHotKey(sw_top, 21, MOD_CONTROL | MOD_SHIFT, VK_F11));
    printf(" second=%d,%s", a, sw_err());
    UnregisterHotKey(sw_top, 20);
    UnregisterHotKey(sw_top, 21);
    a = SW_ERR(UnregisterHotKey(sw_top, 7));
    printf(" un=%d,%s", a, sw_err());
    a = SW_ERR(UnregisterHotKey(sw_top, 7));
    printf(" un=%d,%s", a, sw_err());
    a = SW_ERR(RegisterHotKey(sw_top, 20, MOD_CONTROL | MOD_ALT, VK_F11));
    printf(" first=%d,%s", a, sw_err());
    a = SW_ERR(RegisterHotKey(sw_top, 21, MOD_CONTROL | MOD_SHIFT, VK_F11));
    printf(" second=%d,%s\n", a, sw_err());
    UnregisterHotKey(sw_top, 20);
    UnregisterHotKey(sw_top, 21);
    UnregisterHotKey(sw_top, 7);
    /* 修饰键要正好；一直按着的；不要重复的 */
    RegisterHotKey(sw_top, 30, MOD_CONTROL, VK_F10);
    printf("Window/hk_match\t");
    sw_key(VK_CONTROL, 0);
    sw_key(VK_SHIFT, 0);
    sw_key(VK_F10, 0);
    printf("async=%d ", GetAsyncKeyState(VK_F10) < 0);
    sw_key(VK_F10, 1);
    sw_key(VK_SHIFT, 1);
    sw_keys();
    sw_key(VK_F10, 0);
    printf(" async=%d status=%x ", GetAsyncKeyState(VK_F10) < 0, (unsigned)HIWORD(GetQueueStatus(QS_ALLINPUT)));
    sw_key(VK_F10, 0);
    sw_keys();
    printf(" state=%d ", GetKeyState(VK_F10) < 0);
    sw_key(VK_F10, 1);
    sw_key(VK_CONTROL, 1);
    sw_keys();
    sw_key(VK_F10, 0);
    sw_key(VK_CONTROL, 0);
    sw_key(VK_CONTROL, 1);
    sw_key(VK_F10, 1);
    sw_keys();
    printf("\n");
    UnregisterHotKey(sw_top, 30);
    a = SW_ERR(RegisterHotKey(sw_top, 31, MOD_CONTROL | 0x4000, VK_F9));
    printf("Window/hk_norepeat\treg=%d,%s ", a, sw_err());
    sw_key(VK_CONTROL, 0);
    sw_key(VK_F9, 0);
    sw_key(VK_F9, 0);
    sw_key(VK_F9, 1);
    sw_key(VK_F9, 0);
    sw_key(VK_F9, 1);
    sw_key(VK_CONTROL, 1);
    sw_keys();
    UnregisterHotKey(sw_top, 31);
    printf("\n");
    /* 线程的、不对的 */
    a = SW_ERR(RegisterHotKey(NULL, 40, 0, VK_F8));
    printf("Window/hk_thread\treg=%d,%s ", a, sw_err());
    sw_key(VK_F8, 0);
    sw_key(VK_F8, 1);
    sw_keys();
    a = SW_ERR(UnregisterHotKey(sw_top, 40));
    printf(" un=%d,%s", a, sw_err());
    a = SW_ERR(UnregisterHotKey(NULL, 40));
    printf(" un=%d,%s", a, sw_err());
    a = SW_ERR(RegisterHotKey(sw_top, 41, 0x8000, VK_F8));
    printf(" flags=%d,%s", a, sw_err());
    a = SW_ERR(RegisterHotKey(sw_top, 42, MOD_CONTROL, 0));
    printf(" zero=%d,%s", a, sw_err());
    a = SW_ERR(RegisterHotKey(sw_top, 43, MOD_CONTROL, 0x1ff));
    printf(" big=%d,%s", a, sw_err());
    a = SW_ERR(RegisterHotKey(sw_top, 0xC123, MOD_CONTROL, VK_F6));
    printf(" id=%d,%s", a, sw_err());
    UnregisterHotKey(sw_top, 0xC123);
    a = SW_ERR(RegisterHotKey(sw_top, 44, MOD_CONTROL, VK_LBUTTON));
    printf(" mouse=%d,%s", a, sw_err());
    a = SW_ERR(UnregisterHotKey((HWND)0x1234, 1));
    printf(" badun=%d,%s", a, sw_err());
    WaitForSingleObject(CreateThread(NULL, 0, sw_thread, NULL, 0, NULL), 3000);
    printf("\n");
    for (a = 41; a < 45; a++) UnregisterHotKey(sw_top, a);
    UnregisterHotKey(sw_top, 60);
    /* 窗口没了，快捷键也没了吗；按修饰键的左右；放在子窗口上 */
    w = CreateWindowExW(0, L"KeainieShapeWin", L"x", WS_POPUP, 0, 0, 20, 20, NULL, NULL, GetModuleHandleW(NULL), NULL);
    a = RegisterHotKey(w, 50, MOD_ALT, VK_F7);
    DestroyWindow(w);
    b = SW_ERR(RegisterHotKey(sw_kid, 51, MOD_ALT, VK_F7));
    printf("Window/hk_gone\treg=%d again=%d,%s ", a, b, sw_err());
    sw_key(VK_RMENU, 0);
    sw_key(VK_F7, 0);
    sw_key(VK_F7, 1);
    sw_key(VK_RMENU, 1);
    sw_keys();
    {
        RAWINPUTDEVICE rd = {1, 6, 0, NULL};
        RegisterRawInputDevices(&rd, 1, sizeof rd);
        sw_key(VK_MENU, 0);
        sw_key(VK_F7, 0);
        sw_key(VK_F7, 1);
        sw_key(VK_MENU, 1);
        printf(" raw=");
        sw_keys();
        rd.dwFlags = RIDEV_REMOVE;
        RegisterRawInputDevices(&rd, 1, sizeof rd);
    }
    printf("\n");
    UnregisterHotKey(sw_kid, 51);
    /* 键盘的原始输入登记成「快捷键不管用」（RIDEV_NOHOTKEYS）；不要重复的那种、按着不放的也问 */
    {
        RAWINPUTDEVICE rd = {1, 6, 0x200, NULL};
        a = SW_ERR(RegisterRawInputDevices(&rd, 1, sizeof rd));
        printf("Window/hk_deaf\treg=%d,%s", a, sw_err());
        a = RegisterHotKey(sw_top, 52, 0, VK_F7);
        b = RegisterHotKey(sw_top, 53, 0x4000, VK_F6);
        printf(" key=%d,%d ", a, b);
        sw_key(VK_F7, 0);
        sw_key(VK_F7, 1);
        sw_keys();
        sw_key(VK_F6, 0);
        sw_key(VK_F6, 0);
        sw_key(VK_F6, 1);
        sw_keys();
        rd.dwFlags = RIDEV_REMOVE;
        RegisterRawInputDevices(&rd, 1, sizeof rd);
        sw_key(VK_F7, 0);
        sw_key(VK_F7, 1);
        sw_keys();
        printf("\n");
        UnregisterHotKey(sw_top, 52);
        UnregisterHotKey(sw_top, 53);
    }
    /* 键自己就是修饰键的：不带、带上它自己、带别的；左右都按 */
    {
        static const struct { UINT mod, vk; WORD first, press; } t[] = {{0, VK_CONTROL, 0, VK_CONTROL}, {MOD_CONTROL, VK_CONTROL, 0, VK_CONTROL}, {MOD_SHIFT, VK_CONTROL, VK_SHIFT, VK_CONTROL}, {MOD_CONTROL | MOD_SHIFT, VK_SHIFT, VK_CONTROL, VK_SHIFT}, {0, VK_LCONTROL, 0, VK_LCONTROL}, {0, VK_CONTROL, 0, VK_RCONTROL}};
        printf("Window/hk_modifier\t");
        for (b = 0; b < 6; b++) {
            a = RegisterHotKey(sw_top, 70, t[b].mod, t[b].vk);
            printf("%s%d", b ? " " : "", a);
            if (t[b].first) sw_key(t[b].first, 0);
            sw_key(t[b].press, 0);
            sw_key(t[b].press, 1);
            if (t[b].first) sw_key(t[b].first, 1);
            sw_keys();
            UnregisterHotKey(sw_top, 70);
        }
        printf("\n");
    }
}

static void sw_shapes(void)
{
    HRGN r, q;
    HDC dc;
    RECT box;
    POINT p;
    int a, b;
    sw_pump();
    /* 子窗口：消息、父窗口露出来的那块、点得到点不到 */
    r = CreateRectRgn(5, 5, 30, 20);
    sw_used = 0, sw_log[0] = 0, sw_on = 1;
    a = SW_ERR(SetWindowRgn(sw_kid, r, TRUE));
    sw_on = 0;
    printf("Window/wr_child\tret=%d,%s msgs:%s", a, sw_err(), sw_log);
    sw_update("parent", sw_top);
    sw_update("kid", sw_kid);
    dc = GetDC(sw_kid);
    q = CreateRectRgn(0, 0, 0, 0);
    a = GetClipBox(dc, &box);
    printf(" clip=%d:%ld,%ld,%ld,%ld", a, box.left, box.top, box.right, box.bottom);
    ReleaseDC(sw_kid, dc);
    GetWindowRect(sw_kid, &box);
    p.x = box.left + 2, p.y = box.top + 2;
    printf(" out=%s", sw_who(WindowFromPoint(p)));
    p.x = box.left + 10, p.y = box.top + 10;
    printf(" in=%s", sw_who(WindowFromPoint(p)));
    p.x = box.left + 2, p.y = box.top + 2;
    ScreenToClient(sw_top, &p);
    printf(" child=%s real=%s size=%ldx%ld", sw_who(ChildWindowFromPoint(sw_top, p)), sw_who(RealChildWindowFromPoint(sw_top, p)), box.right - box.left, box.bottom - box.top);
    a = SW_ERR(GetRgnBox(r, &box));
    printf(" mine=%d,%s", a, sw_err());
    a = SW_ERR(DeleteObject(r));
    printf(" del=%d,%s\n", a, sw_err());
    sw_pump();
    sw_used = 0, sw_log[0] = 0, sw_on = 1;
    a = SW_ERR(SetWindowRgn(sw_kid, NULL, TRUE));
    sw_on = 0;
    printf("Window/wr_child_off\tret=%d,%s msgs:%s", a, sw_err(), sw_log);
    sw_update("parent", sw_top);
    sw_update("kid", sw_kid);
    a = SW_ERR(GetWindowRgn(sw_kid, q));
    printf(" get=%d,%s\n", a, sw_err());
    sw_pump();
    /* 不要重画的、藏着的 */
    r = CreateRectRgn(0, 0, 20, 20);
    sw_used = 0, sw_log[0] = 0, sw_on = 1;
    a = SetWindowRgn(sw_kid, r, FALSE);
    printf("Window/wr_quiet\tret=%d msgs:%s", a, sw_log);
    sw_update("parent", sw_top);
    sw_update("kid", sw_kid);
    SetWindowRgn(sw_kid, NULL, TRUE);
    sw_on = 0;
    sw_pump();
    ShowWindow(sw_kid, SW_HIDE);
    sw_pump();
    sw_used = 0, sw_log[0] = 0, sw_on = 1;
    a = SetWindowRgn(sw_kid, CreateRectRgn(0, 0, 20, 20), TRUE);
    sw_on = 0;
    printf(" hidden=%d msgs:%s\n", a, sw_log);
    SetWindowRgn(sw_kid, NULL, TRUE);
    ShowWindow(sw_kid, SW_SHOW);
    sw_pump();
    /* 顶层窗口：两块；DC 的裁剪、BeginPaint 以后画在哪；挪大了形状不变 */
    r = CreateRectRgn(0, 0, 100, 60);
    q = CreateRectRgn(50, 80, 200, 150);
    CombineRgn(r, r, q, RGN_OR);
    sw_used = 0, sw_log[0] = 0, sw_on = 1;
    a = SW_ERR(SetWindowRgn(sw_top, r, TRUE));
    sw_on = 0;
    printf("Window/wr_two\tret=%d,%s msgs:%s", a, sw_err(), sw_log);
    sw_update("up", sw_top);
    sw_update("kid", sw_kid);
    dc = GetDC(sw_top);
    a = GetRandomRgn(dc, q, 4);
    p.x = p.y = 0;
    ClientToScreen(sw_top, &p);
    OffsetRgn(q, -p.x, -p.y);
    printf(" sys=%d:", a);
    sw_region(q);
    ReleaseDC(sw_top, dc);
    dc = GetWindowDC(sw_top);
    a = GetRandomRgn(dc, q, 4);
    GetWindowRect(sw_top, &box);
    OffsetRgn(q, -box.left, -box.top);
    printf(" win=%d:", a);
    sw_region(q);
    ReleaseDC(sw_top, dc);
    printf("\n");
    sw_pump();
    GetWindowRect(sw_top, &box);
    sw_used = 0, sw_log[0] = 0, sw_on = 1;
    SetWindowPos(sw_top, NULL, 0, 0, box.right - box.left + 30, box.bottom - box.top + 30, SWP_NOMOVE | SWP_NOZORDER);
    sw_on = 0;
    a = GetWindowRgn(sw_top, q);
    printf("Window/wr_size\tget=%d:", a);
    sw_region(q);
    printf(" msgs:%s", sw_log);
    sw_update("up", sw_top);
    p.x = box.left + 150, p.y = box.top + 20;
    a = WindowFromPoint(p) == sw_top;
    p.x = box.left + 60, p.y = box.top + 100;
    b = WindowFromPoint(p) == sw_top;
    printf(" hit=%d,%d", a, b);
    a = SW_ERR(GetWindowRgnBox(sw_top, &box));
    printf(" box=%d:%ld,%ld,%ld,%ld", a, box.left, box.top, box.right, box.bottom);
    /* 空的 */
    a = SetWindowRgn(sw_top, CreateRectRgn(0, 0, 0, 0), TRUE);
    b = GetWindowRgn(sw_top, q);
    printf(" empty=%d,%d vis=%d", a, b, IsWindowVisible(sw_top));
    SetWindowRgn(sw_top, NULL, TRUE);
    printf(" off=%d\n", GetWindowRgn(sw_top, q));
    DeleteObject(q);
    sw_pump();
}

static DWORD sw_tid;
static void CALLBACK sw_event(HWINEVENTHOOK h, DWORD e, HWND w, LONG obj, LONG child, DWORD tid, DWORD time)
{
    (void)h, (void)time;
    /* 光标的事件看机器上的鼠标，没写进文档的号段是系统自己用的，不比 */
    if (obj == OBJID_CURSOR || e > 0x7fff) return;
    if (sw_used < 2800) sw_used += sprintf(sw_log + sw_used, " %s:%lx:%ld:%ld%s", sw_who(w), e, obj, child, tid == sw_tid ? "" : "!");
}

/* 等事件来；一次一样 */
static void sw_step(const char *name)
{
    sw_pump();
    printf(" %s:%s", name, sw_used ? sw_log : " -");
    sw_used = 0;
    sw_log[0] = 0;
}

static void sw_events(void)
{
    HWINEVENTHOOK h, h2;
    HINSTANCE self = GetModuleHandleW(NULL);
    HWND keep = sw_kid;
    int a;
    sw_tid = GetCurrentThreadId();
    sw_pump();
    sw_used = 0, sw_log[0] = 0;
    h = SW_ERR(SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, sw_event, GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT));
    printf("Window/we_window\thook=%d,%s", h != NULL, sw_err());
    sw_other = CreateWindowExW(0, L"KeainieShapeWin", L"o", WS_OVERLAPPEDWINDOW, 420, 100, 120, 90, NULL, NULL, self, NULL);
    sw_step("create");
    ShowWindow(sw_other, SW_SHOWNA);
    sw_step("show");
    SetForegroundWindow(sw_other);
    sw_step("fore");
    MoveWindow(sw_other, 430, 110, 130, 95, TRUE);
    sw_step("move");
    SetWindowPos(sw_other, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    sw_step("top");
    SetWindowTextW(sw_other, L"oo");
    sw_step("text");
    ShowWindow(sw_other, SW_MINIMIZE);
    sw_step("min");
    ShowWindow(sw_other, SW_RESTORE);
    sw_step("restore");
    ShowWindow(sw_other, SW_MAXIMIZE);
    sw_step("max");
    ShowWindow(sw_other, SW_RESTORE);
    sw_step("restore");
    ShowWindow(sw_other, SW_HIDE);
    sw_step("hide");
    DestroyWindow(sw_other);
    sw_step("destroy");
    sw_other = NULL;
    printf("\nWindow/we_child\t");
    SetForegroundWindow(sw_top);
    sw_step("fore");
    sw_kid = CreateWindowExW(0, L"KeainieShapeWin", L"n", WS_CHILD | WS_VISIBLE, 5, 100, 30, 20, sw_top, NULL, self, NULL);
    sw_step("create");
    SetFocus(sw_kid);
    sw_step("focus");
    MoveWindow(sw_kid, 6, 101, 31, 21, TRUE);
    sw_step("move");
    BringWindowToTop(sw_kid);
    sw_step("top");
    SetParent(sw_kid, keep);
    sw_step("parent");
    SetCapture(sw_kid);
    sw_step("capture");
    ReleaseCapture();
    sw_step("release");
    EnableWindow(sw_kid, FALSE);
    sw_step("off");
    EnableWindow(sw_kid, TRUE);
    sw_step("on");
    CreateCaret(sw_kid, NULL, 1, 10);
    sw_step("caret");
    ShowCaret(sw_kid);
    sw_step("showcaret");
    SetCaretPos(3, 3);
    sw_step("caretpos");
    DestroyCaret();
    sw_step("nocaret");
    DestroyWindow(sw_kid);
    sw_step("destroy");
    sw_kid = keep;
    printf("\nWindow/we_bars\t");
    SetWindowLongW(sw_top, GWL_STYLE, GetWindowLongW(sw_top, GWL_STYLE) | WS_VSCROLL);
    sw_step("style");
    SetWindowPos(sw_top, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
    sw_step("frame");
    SetScrollRange(sw_top, SB_VERT, 0, 50, TRUE);
    sw_step("range");
    SetScrollPos(sw_top, SB_VERT, 10, TRUE);
    sw_step("pos");
    SetScrollPos(sw_top, SB_VERT, 10, TRUE);
    sw_step("same");
    SetScrollPos(sw_top, SB_VERT, 20, TRUE);
    sw_step("pos");
    SetScrollPos(sw_top, SB_VERT, 25, FALSE);
    sw_step("quiet");
    SetScrollPos(sw_top, SB_HORZ, 5, TRUE);
    sw_step("none");
    ShowScrollBar(sw_top, SB_VERT, FALSE);
    sw_step("hide");
    {
        HMENU menu = CreatePopupMenu();
        SetWindowPos(sw_kid, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_HIDEWINDOW);
        sw_step("hidekid");
        SetWindowPos(sw_kid, NULL, 41, 31, 0, 0, SWP_NOSIZE | SWP_SHOWWINDOW);
        sw_step("showkid");
        SetWindowPos(sw_kid, NULL, 41, 31, 0, 0, SWP_NOSIZE);
        sw_step("still");
        SetWindowTextW(sw_kid, L"k2");
        sw_step("kidtext");
        DestroyMenu(menu);
    }
    {
        HWND edit = CreateWindowExW(0, L"EDIT", L"e", WS_CHILD | WS_VISIBLE, 0, 60, 40, 20, sw_top, (HMENU)9, self, NULL);
        HWND was = sw_other;
        sw_other = edit;
        sw_step("edit");
        SetWindowTextW(edit, L"ab");
        sw_step("text");
        SetFocus(edit);
        sw_step("focus");
        SendMessageW(edit, WM_CHAR, 'x', 0);
        sw_step("char");
        SetFocus(sw_top);
        sw_step("away");
        DestroyWindow(edit);
        sw_step("gone");
        sw_other = was;
    }
    a = UnhookWinEvent(h);
    /* 在自己进程里直接叫的、只要一种的、跳过自己的 */
    h = SW_ERR(SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, self, sw_event, GetCurrentProcessId(), 0, WINEVENT_INCONTEXT));
    printf("\nWindow/we_kinds\tun=%d in=%d,%s", a, h != NULL, sw_err());
    SetWindowTextW(sw_top, L"in");
    printf(" at_once:%s", sw_used ? sw_log : " -");
    ShowWindow(sw_kid, SW_HIDE);
    ShowWindow(sw_kid, SW_SHOW);
    sw_step("later");
    a = SW_ERR(UnhookWinEvent(h));
    printf(" un=%d,%s", a, sw_err());
    h = SW_ERR(SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_VALUECHANGE, NULL, sw_event, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNTHREAD));
    SetWindowTextW(sw_top, L"skip");
    sw_step("skip");
    h2 = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, NULL, sw_event, 0, sw_tid, WINEVENT_OUTOFCONTEXT);
    SetWindowTextW(sw_top, L"one");
    SetWindowTextW(sw_top, L"one");
    sw_step("twice");
    a = SW_ERR(IsWinEventHookInstalled(EVENT_OBJECT_NAMECHANGE));
    printf(" there=%d,%s", a, sw_err());
    NotifyWinEvent(EVENT_OBJECT_NAMECHANGE, sw_kid, OBJID_CLIENT, 4);
    SetWindowTextW(sw_top, L"two");
    a = UnhookWinEvent(h2);
    printf(" un=%d,%d", a, UnhookWinEvent(h));
    sw_step("lost");
    a = SW_ERR(UnhookWinEvent(h));
    printf(" again=%d,%s", a, sw_err());
    a = SW_ERR(IsWinEventHookInstalled(0x7777));
    printf(" none=%d,%s", a, sw_err());
    h = SW_ERR(SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, sw_event, 0, 0x7ffffff0, WINEVENT_OUTOFCONTEXT));
    printf(" badthread=%d,%s", h != NULL, sw_err());
    h = SW_ERR(SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, sw_event, 0x7ffffff0, 0, WINEVENT_OUTOFCONTEXT));
    printf(" badprocess=%d,%s", h != NULL, sw_err());
    a = SW_ERR((NotifyWinEvent(EVENT_OBJECT_NAMECHANGE, (HWND)0x1234, 0, 0), 1));
    printf(" badwindow=%s\n", sw_err());
}

static void probe_shapewin(void)
{
    static const WCHAR name[] = L"KeainieShapeWin";
    WNDCLASSW wc;
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = sw_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = name;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&wc);
    sw_top = CreateWindowExW(0, name, L"shape", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 300, 200, NULL, NULL, wc.hInstance, NULL);
    sw_kid = CreateWindowExW(0, name, L"kid", WS_CHILD | WS_VISIBLE | WS_BORDER, 40, 30, 60, 40, sw_top, NULL, wc.hInstance, NULL);
    SetForegroundWindow(sw_top);
    SetFocus(sw_top);
    sw_pump();
    sw_hotkeys();
    sw_shapes();
    sw_events();
    DestroyWindow(sw_top);
    sw_pump();
    UnregisterClassW(name, wc.hInstance);
}
