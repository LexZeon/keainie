/* SPDX-License-Identifier: MIT */
/* 窗口题：全局快捷键、窗口的形状、窗口事件的钩子（文档「RegisterHotKey」「SetWindowRgn」「SetWinEventHook」）。window.c 引进来。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HWND shw_top, shw_kid, shw_other;
static char shw_log[3000];
static int shw_used, shw_on;

static const char *shw_who(HWND w)
{
    return w == shw_top ? "t" : w == shw_kid ? "k" : w == shw_other ? "o" : w ? "?" : "0";
}

static LRESULT CALLBACK shw_proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (shw_on && shw_used < 2800) {
        if (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED) {
            WINDOWPOS *p = (WINDOWPOS *)b;
            shw_used += sprintf(shw_log + shw_used, " %s%04x:%x", shw_who(w), m, p->flags);
        } else if (m == WM_NCCALCSIZE || m == WM_NCPAINT || m == WM_ERASEBKGND || m == WM_PAINT || m == WM_GETTEXT || m == WM_MOVE || m == WM_SIZE)
            shw_used += sprintf(shw_log + shw_used, " %s%04x", shw_who(w), m);
    }
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(w, &ps);
        RECT r = {0, 0, 2000, 2000};
        HBRUSH br = CreateSolidBrush(w == shw_top ? RGB(200, 10, 10) : RGB(10, 10, 200));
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
static const char *shw_err(void)
{
    static char t[4][16];
    static int i;
    DWORD e = GetLastError();
    i = (i + 1) & 3;
    if (e == 0xdead) return "dead";
    sprintf(t[i], "%lu", e);
    return t[i];
}

static void shw_pump(void)
{
    MSG m;
    int i;
    for (i = 0; i < 4; i++) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(10);
    }
}

static void shw_key(WORD vk, int up)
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
static void shw_keys(void)
{
    MSG m;
    Sleep(30);
    printf("[");
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
        if (m.message == WM_HOTKEY) printf(" %s312(%llx,%llx)", shw_who(m.hwnd), (unsigned long long)m.wParam, (unsigned long long)m.lParam);
        else if (m.message == WM_INPUT) printf(" ff");
        else if (m.message >= WM_KEYFIRST && m.message <= WM_KEYLAST) printf(" %x(%llx)", m.message, (unsigned long long)m.wParam);
        DispatchMessageW(&m);
    }
    printf(" ]");
}

static void shw_region(HRGN r)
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
static void shw_update(const char *name, HWND w)
{
    HRGN r = CreateRectRgn(0, 0, 0, 0);
    int k = GetUpdateRgn(w, r, FALSE);
    printf(" %s=%d:", name, k);
    shw_region(r);
    DeleteObject(r);
}

static DWORD WINAPI shw_thread(void *p)
{
    int a = SW_ERR(RegisterHotKey(shw_top, 60, MOD_CONTROL, VK_F6));
    (void)p;
    printf(" other=%d,%s", a, shw_err());
    return 0;
}

static void shw_hotkeys(void)
{
    int a, b;
    HWND w;
    /* 同一个窗口、同一个号登记两回：前一个还在不在 */
    a = RegisterHotKey(shw_top, 7, MOD_CONTROL | MOD_ALT, VK_F11);
    b = SW_ERR(RegisterHotKey(shw_top, 7, MOD_CONTROL | MOD_SHIFT, VK_F11));
    printf("Window/hk_twice\treg=%d,%d,%s", a, b, shw_err());
    a = SW_ERR(RegisterHotKey(shw_top, 20, MOD_CONTROL | MOD_ALT, VK_F11));
    printf(" first=%d,%s", a, shw_err());
    a = SW_ERR(RegisterHotKey(shw_top, 21, MOD_CONTROL | MOD_SHIFT, VK_F11));
    printf(" second=%d,%s", a, shw_err());
    UnregisterHotKey(shw_top, 20);
    UnregisterHotKey(shw_top, 21);
    a = SW_ERR(UnregisterHotKey(shw_top, 7));
    printf(" un=%d,%s", a, shw_err());
    a = SW_ERR(UnregisterHotKey(shw_top, 7));
    printf(" un=%d,%s", a, shw_err());
    a = SW_ERR(RegisterHotKey(shw_top, 20, MOD_CONTROL | MOD_ALT, VK_F11));
    printf(" first=%d,%s", a, shw_err());
    a = SW_ERR(RegisterHotKey(shw_top, 21, MOD_CONTROL | MOD_SHIFT, VK_F11));
    printf(" second=%d,%s\n", a, shw_err());
    UnregisterHotKey(shw_top, 20);
    UnregisterHotKey(shw_top, 21);
    UnregisterHotKey(shw_top, 7);
    /* 修饰键要正好；一直按着的；不要重复的 */
    RegisterHotKey(shw_top, 30, MOD_CONTROL, VK_F10);
    printf("Window/hk_match\t");
    shw_key(VK_CONTROL, 0);
    shw_key(VK_SHIFT, 0);
    shw_key(VK_F10, 0);
    printf("async=%d ", GetAsyncKeyState(VK_F10) < 0);
    shw_key(VK_F10, 1);
    shw_key(VK_SHIFT, 1);
    shw_keys();
    shw_key(VK_F10, 0);
    printf(" async=%d status=%x ", GetAsyncKeyState(VK_F10) < 0, (unsigned)HIWORD(GetQueueStatus(QS_ALLINPUT)));
    shw_key(VK_F10, 0);
    shw_keys();
    printf(" state=%d ", GetKeyState(VK_F10) < 0);
    shw_key(VK_F10, 1);
    shw_key(VK_CONTROL, 1);
    shw_keys();
    shw_key(VK_F10, 0);
    shw_key(VK_CONTROL, 0);
    shw_key(VK_CONTROL, 1);
    shw_key(VK_F10, 1);
    shw_keys();
    printf("\n");
    UnregisterHotKey(shw_top, 30);
    a = SW_ERR(RegisterHotKey(shw_top, 31, MOD_CONTROL | 0x4000, VK_F9));
    printf("Window/hk_norepeat\treg=%d,%s ", a, shw_err());
    shw_key(VK_CONTROL, 0);
    shw_key(VK_F9, 0);
    shw_key(VK_F9, 0);
    shw_key(VK_F9, 1);
    shw_key(VK_F9, 0);
    shw_key(VK_F9, 1);
    shw_key(VK_CONTROL, 1);
    shw_keys();
    UnregisterHotKey(shw_top, 31);
    printf("\n");
    /* 线程的、不对的 */
    a = SW_ERR(RegisterHotKey(NULL, 40, 0, VK_F8));
    printf("Window/hk_thread\treg=%d,%s ", a, shw_err());
    shw_key(VK_F8, 0);
    shw_key(VK_F8, 1);
    shw_keys();
    a = SW_ERR(UnregisterHotKey(shw_top, 40));
    printf(" un=%d,%s", a, shw_err());
    a = SW_ERR(UnregisterHotKey(NULL, 40));
    printf(" un=%d,%s", a, shw_err());
    a = SW_ERR(RegisterHotKey(shw_top, 41, 0x8000, VK_F8));
    printf(" flags=%d,%s", a, shw_err());
    a = SW_ERR(RegisterHotKey(shw_top, 42, MOD_CONTROL, 0));
    printf(" zero=%d,%s", a, shw_err());
    a = SW_ERR(RegisterHotKey(shw_top, 43, MOD_CONTROL, 0x1ff));
    printf(" big=%d,%s", a, shw_err());
    a = SW_ERR(RegisterHotKey(shw_top, 0xC123, MOD_CONTROL, VK_F6));
    printf(" id=%d,%s", a, shw_err());
    UnregisterHotKey(shw_top, 0xC123);
    a = SW_ERR(RegisterHotKey(shw_top, 44, MOD_CONTROL, VK_LBUTTON));
    printf(" mouse=%d,%s", a, shw_err());
    a = SW_ERR(UnregisterHotKey((HWND)0x1234, 1));
    printf(" badun=%d,%s", a, shw_err());
    WaitForSingleObject(CreateThread(NULL, 0, shw_thread, NULL, 0, NULL), 3000);
    printf("\n");
    for (a = 41; a < 45; a++) UnregisterHotKey(shw_top, a);
    UnregisterHotKey(shw_top, 60);
    /* 窗口没了，快捷键也没了吗；按修饰键的左右；放在子窗口上 */
    w = CreateWindowExW(0, L"KeainieShapeWin", L"x", WS_POPUP, 0, 0, 20, 20, NULL, NULL, GetModuleHandleW(NULL), NULL);
    a = RegisterHotKey(w, 50, MOD_ALT, VK_F7);
    DestroyWindow(w);
    b = SW_ERR(RegisterHotKey(shw_kid, 51, MOD_ALT, VK_F7));
    printf("Window/hk_gone\treg=%d again=%d,%s ", a, b, shw_err());
    shw_key(VK_RMENU, 0);
    shw_key(VK_F7, 0);
    shw_key(VK_F7, 1);
    shw_key(VK_RMENU, 1);
    shw_keys();
    {
        RAWINPUTDEVICE rd = {1, 6, 0, NULL};
        RegisterRawInputDevices(&rd, 1, sizeof rd);
        shw_key(VK_MENU, 0);
        shw_key(VK_F7, 0);
        shw_key(VK_F7, 1);
        shw_key(VK_MENU, 1);
        printf(" raw=");
        shw_keys();
        rd.dwFlags = RIDEV_REMOVE;
        RegisterRawInputDevices(&rd, 1, sizeof rd);
    }
    printf("\n");
    UnregisterHotKey(shw_kid, 51);
    /* 键盘的原始输入登记成「快捷键不管用」（RIDEV_NOHOTKEYS）；不要重复的那种、按着不放的也问 */
    {
        RAWINPUTDEVICE rd = {1, 6, 0x200, NULL};
        a = SW_ERR(RegisterRawInputDevices(&rd, 1, sizeof rd));
        printf("Window/hk_deaf\treg=%d,%s", a, shw_err());
        a = RegisterHotKey(shw_top, 52, 0, VK_F7);
        b = RegisterHotKey(shw_top, 53, 0x4000, VK_F6);
        printf(" key=%d,%d ", a, b);
        shw_key(VK_F7, 0);
        shw_key(VK_F7, 1);
        shw_keys();
        shw_key(VK_F6, 0);
        shw_key(VK_F6, 0);
        shw_key(VK_F6, 1);
        shw_keys();
        rd.dwFlags = RIDEV_REMOVE;
        RegisterRawInputDevices(&rd, 1, sizeof rd);
        shw_key(VK_F7, 0);
        shw_key(VK_F7, 1);
        shw_keys();
        printf("\n");
        UnregisterHotKey(shw_top, 52);
        UnregisterHotKey(shw_top, 53);
    }
    /* 键自己就是修饰键的：不带、带上它自己、带别的；左右都按 */
    {
        static const struct { UINT mod, vk; WORD first, press; } t[] = {{0, VK_CONTROL, 0, VK_CONTROL}, {MOD_CONTROL, VK_CONTROL, 0, VK_CONTROL}, {MOD_SHIFT, VK_CONTROL, VK_SHIFT, VK_CONTROL}, {MOD_CONTROL | MOD_SHIFT, VK_SHIFT, VK_CONTROL, VK_SHIFT}, {0, VK_LCONTROL, 0, VK_LCONTROL}, {0, VK_CONTROL, 0, VK_RCONTROL}};
        printf("Window/hk_modifier\t");
        for (b = 0; b < 6; b++) {
            a = RegisterHotKey(shw_top, 70, t[b].mod, t[b].vk);
            printf("%s%d", b ? " " : "", a);
            if (t[b].first) shw_key(t[b].first, 0);
            shw_key(t[b].press, 0);
            shw_key(t[b].press, 1);
            if (t[b].first) shw_key(t[b].first, 1);
            shw_keys();
            UnregisterHotKey(shw_top, 70);
        }
        printf("\n");
    }
}

static void shw_shapes(void)
{
    HRGN r, q;
    HDC dc;
    RECT box;
    POINT p;
    int a, b;
    shw_pump();
    /* 子窗口：消息、父窗口露出来的那块、点得到点不到 */
    r = CreateRectRgn(5, 5, 30, 20);
    shw_used = 0, shw_log[0] = 0, shw_on = 1;
    a = SW_ERR(SetWindowRgn(shw_kid, r, TRUE));
    shw_on = 0;
    printf("Window/wr_child\tret=%d,%s msgs:%s", a, shw_err(), shw_log);
    shw_update("parent", shw_top);
    shw_update("kid", shw_kid);
    dc = GetDC(shw_kid);
    q = CreateRectRgn(0, 0, 0, 0);
    a = GetClipBox(dc, &box);
    printf(" clip=%d:%ld,%ld,%ld,%ld", a, box.left, box.top, box.right, box.bottom);
    ReleaseDC(shw_kid, dc);
    GetWindowRect(shw_kid, &box);
    p.x = box.left + 2, p.y = box.top + 2;
    printf(" out=%s", shw_who(WindowFromPoint(p)));
    p.x = box.left + 10, p.y = box.top + 10;
    printf(" in=%s", shw_who(WindowFromPoint(p)));
    p.x = box.left + 2, p.y = box.top + 2;
    ScreenToClient(shw_top, &p);
    printf(" child=%s real=%s size=%ldx%ld", shw_who(ChildWindowFromPoint(shw_top, p)), shw_who(RealChildWindowFromPoint(shw_top, p)), box.right - box.left, box.bottom - box.top);
    a = SW_ERR(GetRgnBox(r, &box));
    printf(" mine=%d,%s", a, shw_err());
    a = SW_ERR(DeleteObject(r));
    printf(" del=%d,%s\n", a, shw_err());
    shw_pump();
    shw_used = 0, shw_log[0] = 0, shw_on = 1;
    a = SW_ERR(SetWindowRgn(shw_kid, NULL, TRUE));
    shw_on = 0;
    printf("Window/wr_child_off\tret=%d,%s msgs:%s", a, shw_err(), shw_log);
    shw_update("parent", shw_top);
    shw_update("kid", shw_kid);
    a = SW_ERR(GetWindowRgn(shw_kid, q));
    printf(" get=%d,%s\n", a, shw_err());
    shw_pump();
    /* 不要重画的、藏着的 */
    r = CreateRectRgn(0, 0, 20, 20);
    shw_used = 0, shw_log[0] = 0, shw_on = 1;
    a = SetWindowRgn(shw_kid, r, FALSE);
    printf("Window/wr_quiet\tret=%d msgs:%s", a, shw_log);
    shw_update("parent", shw_top);
    shw_update("kid", shw_kid);
    SetWindowRgn(shw_kid, NULL, TRUE);
    shw_on = 0;
    shw_pump();
    ShowWindow(shw_kid, SW_HIDE);
    shw_pump();
    shw_used = 0, shw_log[0] = 0, shw_on = 1;
    a = SetWindowRgn(shw_kid, CreateRectRgn(0, 0, 20, 20), TRUE);
    shw_on = 0;
    printf(" hidden=%d msgs:%s\n", a, shw_log);
    SetWindowRgn(shw_kid, NULL, TRUE);
    ShowWindow(shw_kid, SW_SHOW);
    shw_pump();
    /* 顶层窗口：两块；DC 的裁剪、BeginPaint 以后画在哪；挪大了形状不变 */
    r = CreateRectRgn(0, 0, 100, 60);
    q = CreateRectRgn(50, 80, 200, 150);
    CombineRgn(r, r, q, RGN_OR);
    shw_used = 0, shw_log[0] = 0, shw_on = 1;
    a = SW_ERR(SetWindowRgn(shw_top, r, TRUE));
    shw_on = 0;
    printf("Window/wr_two\tret=%d,%s msgs:%s", a, shw_err(), shw_log);
    shw_update("up", shw_top);
    shw_update("kid", shw_kid);
    dc = GetDC(shw_top);
    a = GetRandomRgn(dc, q, 4);
    p.x = p.y = 0;
    ClientToScreen(shw_top, &p);
    OffsetRgn(q, -p.x, -p.y);
    printf(" sys=%d:", a);
    shw_region(q);
    ReleaseDC(shw_top, dc);
    dc = GetWindowDC(shw_top);
    a = GetRandomRgn(dc, q, 4);
    GetWindowRect(shw_top, &box);
    OffsetRgn(q, -box.left, -box.top);
    printf(" win=%d:", a);
    shw_region(q);
    ReleaseDC(shw_top, dc);
    printf("\n");
    shw_pump();
    GetWindowRect(shw_top, &box);
    shw_used = 0, shw_log[0] = 0, shw_on = 1;
    SetWindowPos(shw_top, NULL, 0, 0, box.right - box.left + 30, box.bottom - box.top + 30, SWP_NOMOVE | SWP_NOZORDER);
    shw_on = 0;
    a = GetWindowRgn(shw_top, q);
    printf("Window/wr_size\tget=%d:", a);
    shw_region(q);
    printf(" msgs:%s", shw_log);
    shw_update("up", shw_top);
    p.x = box.left + 150, p.y = box.top + 20;
    a = WindowFromPoint(p) == shw_top;
    p.x = box.left + 60, p.y = box.top + 100;
    b = WindowFromPoint(p) == shw_top;
    printf(" hit=%d,%d", a, b);
    a = SW_ERR(GetWindowRgnBox(shw_top, &box));
    printf(" box=%d:%ld,%ld,%ld,%ld", a, box.left, box.top, box.right, box.bottom);
    /* 空的 */
    a = SetWindowRgn(shw_top, CreateRectRgn(0, 0, 0, 0), TRUE);
    b = GetWindowRgn(shw_top, q);
    printf(" empty=%d,%d vis=%d", a, b, IsWindowVisible(shw_top));
    SetWindowRgn(shw_top, NULL, TRUE);
    printf(" off=%d\n", GetWindowRgn(shw_top, q));
    DeleteObject(q);
    shw_pump();
}

static DWORD shw_tid;
static void CALLBACK shw_event(HWINEVENTHOOK h, DWORD e, HWND w, LONG obj, LONG child, DWORD tid, DWORD time)
{
    (void)h, (void)time;
    /* 光标的事件看机器上的鼠标，没写进文档的号段是系统自己用的，不比 */
    if (obj == OBJID_CURSOR || e > 0x7fff) return;
    if (shw_used < 2800) shw_used += sprintf(shw_log + shw_used, " %s:%lx:%ld:%ld%s", shw_who(w), e, obj, child, tid == shw_tid ? "" : "!");
}

/* 等事件来；一次一样 */
static void shw_step(const char *name)
{
    shw_pump();
    printf(" %s:%s", name, shw_used ? shw_log : " -");
    shw_used = 0;
    shw_log[0] = 0;
}

static void shw_events(void)
{
    HWINEVENTHOOK h, h2;
    HINSTANCE self = GetModuleHandleW(NULL);
    HWND keep = shw_kid;
    int a;
    shw_tid = GetCurrentThreadId();
    shw_pump();
    shw_used = 0, shw_log[0] = 0;
    h = SW_ERR(SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, shw_event, GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT));
    printf("Window/we_window\thook=%d,%s", h != NULL, shw_err());
    shw_other = CreateWindowExW(0, L"KeainieShapeWin", L"o", WS_OVERLAPPEDWINDOW, 420, 100, 120, 90, NULL, NULL, self, NULL);
    shw_step("create");
    ShowWindow(shw_other, SW_SHOWNA);
    shw_step("show");
    SetForegroundWindow(shw_other);
    shw_step("fore");
    MoveWindow(shw_other, 430, 110, 130, 95, TRUE);
    shw_step("move");
    SetWindowPos(shw_other, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    shw_step("top");
    SetWindowTextW(shw_other, L"oo");
    shw_step("text");
    ShowWindow(shw_other, SW_MINIMIZE);
    shw_step("min");
    ShowWindow(shw_other, SW_RESTORE);
    shw_step("restore");
    ShowWindow(shw_other, SW_MAXIMIZE);
    shw_step("max");
    ShowWindow(shw_other, SW_RESTORE);
    shw_step("restore");
    ShowWindow(shw_other, SW_HIDE);
    shw_step("hide");
    DestroyWindow(shw_other);
    shw_step("destroy");
    shw_other = NULL;
    printf("\nWindow/we_child\t");
    SetForegroundWindow(shw_top);
    shw_step("fore");
    shw_kid = CreateWindowExW(0, L"KeainieShapeWin", L"n", WS_CHILD | WS_VISIBLE, 5, 100, 30, 20, shw_top, NULL, self, NULL);
    shw_step("create");
    SetFocus(shw_kid);
    shw_step("focus");
    MoveWindow(shw_kid, 6, 101, 31, 21, TRUE);
    shw_step("move");
    BringWindowToTop(shw_kid);
    shw_step("top");
    SetParent(shw_kid, keep);
    shw_step("parent");
    SetCapture(shw_kid);
    shw_step("capture");
    ReleaseCapture();
    shw_step("release");
    EnableWindow(shw_kid, FALSE);
    shw_step("off");
    EnableWindow(shw_kid, TRUE);
    shw_step("on");
    CreateCaret(shw_kid, NULL, 1, 10);
    shw_step("caret");
    ShowCaret(shw_kid);
    shw_step("showcaret");
    SetCaretPos(3, 3);
    shw_step("caretpos");
    DestroyCaret();
    shw_step("nocaret");
    DestroyWindow(shw_kid);
    shw_step("destroy");
    shw_kid = keep;
    printf("\nWindow/we_bars\t");
    SetWindowLongW(shw_top, GWL_STYLE, GetWindowLongW(shw_top, GWL_STYLE) | WS_VSCROLL);
    shw_step("style");
    SetWindowPos(shw_top, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
    shw_step("frame");
    SetScrollRange(shw_top, SB_VERT, 0, 50, TRUE);
    shw_step("range");
    SetScrollPos(shw_top, SB_VERT, 10, TRUE);
    shw_step("pos");
    SetScrollPos(shw_top, SB_VERT, 10, TRUE);
    shw_step("same");
    SetScrollPos(shw_top, SB_VERT, 20, TRUE);
    shw_step("pos");
    SetScrollPos(shw_top, SB_VERT, 25, FALSE);
    shw_step("quiet");
    SetScrollPos(shw_top, SB_HORZ, 5, TRUE);
    shw_step("none");
    ShowScrollBar(shw_top, SB_VERT, FALSE);
    shw_step("hide");
    {
        HMENU menu = CreatePopupMenu();
        SetWindowPos(shw_kid, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_HIDEWINDOW);
        shw_step("hidekid");
        SetWindowPos(shw_kid, NULL, 41, 31, 0, 0, SWP_NOSIZE | SWP_SHOWWINDOW);
        shw_step("showkid");
        SetWindowPos(shw_kid, NULL, 41, 31, 0, 0, SWP_NOSIZE);
        shw_step("still");
        SetWindowTextW(shw_kid, L"k2");
        shw_step("kidtext");
        DestroyMenu(menu);
    }
    {
        HWND edit = CreateWindowExW(0, L"EDIT", L"e", WS_CHILD | WS_VISIBLE, 0, 60, 40, 20, shw_top, (HMENU)9, self, NULL);
        HWND was = shw_other;
        shw_other = edit;
        shw_step("edit");
        SetWindowTextW(edit, L"ab");
        shw_step("text");
        SetFocus(edit);
        shw_step("focus");
        SendMessageW(edit, WM_CHAR, 'x', 0);
        shw_step("char");
        SetFocus(shw_top);
        shw_step("away");
        DestroyWindow(edit);
        shw_step("gone");
        shw_other = was;
    }
    a = UnhookWinEvent(h);
    /* 在自己进程里直接叫的、只要一种的、跳过自己的 */
    h = SW_ERR(SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, self, shw_event, GetCurrentProcessId(), 0, WINEVENT_INCONTEXT));
    printf("\nWindow/we_kinds\tun=%d in=%d,%s", a, h != NULL, shw_err());
    SetWindowTextW(shw_top, L"in");
    printf(" at_once:%s", shw_used ? shw_log : " -");
    ShowWindow(shw_kid, SW_HIDE);
    ShowWindow(shw_kid, SW_SHOW);
    shw_step("later");
    a = SW_ERR(UnhookWinEvent(h));
    printf(" un=%d,%s", a, shw_err());
    h = SW_ERR(SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_VALUECHANGE, NULL, shw_event, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNTHREAD));
    SetWindowTextW(shw_top, L"skip");
    shw_step("skip");
    h2 = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, NULL, shw_event, 0, shw_tid, WINEVENT_OUTOFCONTEXT);
    SetWindowTextW(shw_top, L"one");
    SetWindowTextW(shw_top, L"one");
    shw_step("twice");
    a = SW_ERR(IsWinEventHookInstalled(EVENT_OBJECT_NAMECHANGE));
    printf(" there=%d,%s", a, shw_err());
    NotifyWinEvent(EVENT_OBJECT_NAMECHANGE, shw_kid, OBJID_CLIENT, 4);
    SetWindowTextW(shw_top, L"two");
    a = UnhookWinEvent(h2);
    printf(" un=%d,%d", a, UnhookWinEvent(h));
    shw_step("lost");
    a = SW_ERR(UnhookWinEvent(h));
    printf(" again=%d,%s", a, shw_err());
    a = SW_ERR(IsWinEventHookInstalled(0x7777));
    printf(" none=%d,%s", a, shw_err());
    h = SW_ERR(SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, shw_event, 0, 0x7ffffff0, WINEVENT_OUTOFCONTEXT));
    printf(" badthread=%d,%s", h != NULL, shw_err());
    h = SW_ERR(SetWinEventHook(EVENT_MIN, EVENT_MAX, NULL, shw_event, 0x7ffffff0, 0, WINEVENT_OUTOFCONTEXT));
    printf(" badprocess=%d,%s", h != NULL, shw_err());
    a = SW_ERR((NotifyWinEvent(EVENT_OBJECT_NAMECHANGE, (HWND)0x1234, 0, 0), 1));
    printf(" badwindow=%s\n", shw_err());
}

static void probe_shapewin(void)
{
    static const WCHAR name[] = L"KeainieShapeWin";
    WNDCLASSW wc;
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = shw_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = name;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&wc);
    shw_top = CreateWindowExW(0, name, L"shape", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 300, 200, NULL, NULL, wc.hInstance, NULL);
    shw_kid = CreateWindowExW(0, name, L"kid", WS_CHILD | WS_VISIBLE | WS_BORDER, 40, 30, 60, 40, shw_top, NULL, wc.hInstance, NULL);
    SetForegroundWindow(shw_top);
    SetFocus(shw_top);
    shw_pump();
    shw_hotkeys();
    shw_shapes();
    shw_events();
    DestroyWindow(shw_top);
    shw_pump();
    UnregisterClassW(name, wc.hInstance);
}
