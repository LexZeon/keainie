/* SPDX-License-Identifier: MIT
 * 子窗口的边框、标题栏在屏幕上是什么颜色（文档「Window Styles」「Extended Window Styles」里的 WS_BORDER、WS_EX_CLIENTEDGE……），
 * WM_PRINT 打几个叠着的子窗口的先后，菜单键、Shift+F10、Alt+F4 真按下去时替程序发了什么（文档「WM_CONTEXTMENU」「WM_SYSKEYDOWN」）。
 * window.c 在 probe_ownmenu() 以后调 probe_frame()。 */
static HWND fr_top, fr_kid, fr_other;
static char fr_text[2048];
static int fr_on;

static LRESULT CALLBACK fr_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (fr_on) {
        const char *who = w == fr_top ? "P" : w == fr_kid ? "C" : w == fr_other ? "D" : "x";
        char one[96];
        one[0] = 0;
        if (m == WM_PRINT || m == WM_PRINTCLIENT) sprintf(one, " %s:%x", who, m);
        if (m == WM_KEYDOWN || m == WM_KEYUP || m == WM_SYSKEYDOWN || m == WM_SYSKEYUP) sprintf(one, " %s:%x:%x", who, m, (unsigned)wp);
        if (m == WM_CONTEXTMENU) sprintf(one, " %s:7b:%s:%llx", who, (HWND)wp == fr_top ? "P" : (HWND)wp == fr_kid ? "C" : "x", (unsigned long long)lp);
        if (m == WM_SYSCOMMAND) sprintf(one, " %s:112:%x:%llx", who, (unsigned)wp, (unsigned long long)lp);
        if (m == WM_CLOSE) sprintf(one, " %s:10", who);
        if (m == WM_HELP) sprintf(one, " %s:53", who);
        if (strlen(fr_text) + strlen(one) + 1 < sizeof(fr_text)) strcat(fr_text, one);
        if (m == WM_CLOSE || m == WM_SYSCOMMAND) return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static void fr_pump(DWORD ms)
{
    MSG m;
    DWORD start = GetTickCount();
    while (GetTickCount() - start < ms) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); }
        Sleep(5);
    }
}

/* 一条线上的颜色：一样的连着的合成「颜色x几个」 */
static void fr_line(HDC dc, const char *name, int x, int y, int dx, int dy, int count)
{
    int i, run = 0, runs = 0;
    COLORREF last = CLR_INVALID;
    printf(" %s", name);
    for (i = 0; i <= count; i++) {
        COLORREF c = i < count ? GetPixel(dc, x + dx * i, y + dy * i) : CLR_INVALID;
        if (i > 0 && c != last) {
            if (runs++ < 24) printf("%c%06lx*%d", runs == 1 ? '=' : ',', (unsigned long)last, run);
            run = 0;
        }
        last = c; run++;
    }
}

static void fr_look(const char *name, DWORD style, DWORD ex)
{
    HWND w = CreateWindowExW(ex, L"KeainieFrame", L"Kid", (style & WS_POPUP ? 0 : WS_CHILD) | WS_VISIBLE | style, 20, 20, 160, 90, fr_top, NULL, GetModuleHandleW(NULL), NULL);
    HDC dc, mem = CreateCompatibleDC(NULL);
    HBITMAP bits = CreateBitmap(160, 90, 1, 32, NULL);
    HGDIOBJ old = SelectObject(mem, bits);
    RECT r;
    fr_pump(60);
    dc = GetWindowDC(w);
    BitBlt(mem, 0, 0, 160, 90, dc, 0, 0, SRCCOPY);
    ReleaseDC(w, dc);
    GetClientRect(w, &r);
    printf("Window/frame_%s\tclient=%ldx%ld", name, r.right, r.bottom);
    /* 标题栏是主题画的，颜色不逐个比 */
    if ((style & WS_CAPTION) == WS_CAPTION) { printf("\n"); goto done; }
    fr_line(mem, "across", 0, 60, 1, 0, 160);
    fr_line(mem, "down", 70, 0, 0, 1, 90);
    printf("\n");
    /* 同一个窗口用 WM_PRINT 打 */
    PatBlt(mem, 0, 0, 160, 90, BLACKNESS);
    SendMessageW(w, WM_PRINT, (WPARAM)mem, PRF_NONCLIENT | PRF_CLIENT | PRF_ERASEBKGND);
    printf("Window/frame_print_%s\t", name);
    fr_line(mem, "across", 0, 60, 1, 0, 160);
    fr_line(mem, "down", 70, 0, 0, 1, 90);
    printf("\n");
done:
    SelectObject(mem, old); DeleteObject(bits); DeleteDC(mem);
    DestroyWindow(w);
}

static void fr_key(WORD vk, DWORD flags)
{
    INPUT in = {0};
    in.type = INPUT_KEYBOARD; in.ki.wVk = vk; in.ki.dwFlags = flags;
    SendInput(1, &in, sizeof in);
}

static void fr_typed(const char *name, WORD with, WORD key)
{
    fr_text[0] = 0; fr_on = 1;
    if (with) fr_key(with, 0);
    fr_key(key, 0); fr_key(key, KEYEVENTF_KEYUP);
    if (with) fr_key(with, KEYEVENTF_KEYUP);
    fr_pump(150);
    fr_on = 0;
    printf("Window/frame_typed_%s\t%s\n", name, fr_text);
}

static void fr_direct(const char *name, UINT m, WORD key, DWORD scan)
{
    int focus, code;
    for (focus = 0; focus < 2; focus++)
        for (code = 0; code < 2; code++) {
            SetFocus(focus ? fr_kid : fr_top);
            fr_pump(30);
            fr_text[0] = 0; fr_on = 1;
            DefWindowProcW(fr_kid, m, key, 1 | (code ? scan << 16 : 0) | (m == WM_KEYUP ? 0xC0000000 : 0));
            fr_pump(50);
            fr_on = 0;
            printf("Window/frame_direct_%s_%s_%s\t%s\n", name, focus ? "focus" : "away", code ? "scan" : "none", fr_text);
        }
}

static void probe_frame(void)
{
    WNDCLASSEXW wc = {0};
    HDC mem;
    HBITMAP bits;
    HGDIOBJ old;
    wc.cbSize = sizeof(wc); wc.lpfnWndProc = fr_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieFrame";
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassExW(&wc);
    fr_top = CreateWindowExW(WS_EX_TOPMOST, wc.lpszClassName, L"P", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 50, 320, 240, NULL, NULL, wc.hInstance, NULL);
    SetForegroundWindow(fr_top); SetFocus(fr_top); fr_pump(100);

    fr_look("plain", 0, 0);
    fr_look("border", WS_BORDER, 0);
    fr_look("clientedge", 0, WS_EX_CLIENTEDGE);
    fr_look("border_clientedge", WS_BORDER, WS_EX_CLIENTEDGE);
    fr_look("staticedge", 0, WS_EX_STATICEDGE);
    fr_look("dlgframe", WS_DLGFRAME, 0);
    fr_look("dlgmodalframe", 0, WS_EX_DLGMODALFRAME);
    fr_look("windowedge", WS_DLGFRAME, WS_EX_WINDOWEDGE);
    fr_look("thickframe", WS_THICKFRAME, 0);
    fr_look("thickframe_clientedge", WS_THICKFRAME, WS_EX_CLIENTEDGE);
    fr_look("caption", WS_CAPTION, 0);
    fr_look("mdi", WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX, 0);
    fr_look("tool_caption", WS_CAPTION, WS_EX_TOOLWINDOW);
    fr_look("disabled_border", WS_BORDER | WS_DISABLED, 0);
    /* 几样合起来 */
    fr_look("static_client", 0, WS_EX_STATICEDGE | WS_EX_CLIENTEDGE);
    fr_look("static_border", WS_BORDER, WS_EX_STATICEDGE);
    fr_look("static_modal", 0, WS_EX_STATICEDGE | WS_EX_DLGMODALFRAME);
    fr_look("static_thick", WS_THICKFRAME, WS_EX_STATICEDGE);
    fr_look("static_dlgframe", WS_DLGFRAME, WS_EX_STATICEDGE);
    fr_look("modal_border", WS_BORDER, WS_EX_DLGMODALFRAME);
    fr_look("modal_client", 0, WS_EX_DLGMODALFRAME | WS_EX_CLIENTEDGE);
    fr_look("windowedge_only", 0, WS_EX_WINDOWEDGE);
    /* 顶层的弹出窗口 */
    fr_look("popup_border", WS_POPUP | WS_BORDER, 0);
    fr_look("popup_dlgframe", WS_POPUP | WS_DLGFRAME, 0);
    fr_look("popup_clientedge", WS_POPUP, WS_EX_CLIENTEDGE);
    fr_look("popup_staticedge", WS_POPUP, WS_EX_STATICEDGE);

    /* 两个叠着的：谁先打，Z 序谁在上面 */
    fr_kid = CreateWindowExW(0, wc.lpszClassName, L"C", WS_CHILD | WS_VISIBLE, 10, 10, 100, 80, fr_top, NULL, wc.hInstance, NULL);
    fr_other = CreateWindowExW(0, wc.lpszClassName, L"D", WS_CHILD | WS_VISIBLE, 40, 40, 100, 80, fr_top, NULL, wc.hInstance, NULL);
    mem = CreateCompatibleDC(NULL); bits = CreateBitmap(320, 240, 1, 32, NULL); old = SelectObject(mem, bits);
    fr_text[0] = 0; fr_on = 1;
    DefWindowProcW(fr_top, WM_PRINT, (WPARAM)mem, PRF_CLIENT | PRF_CHILDREN);
    fr_on = 0;
    printf("Window/frame_print_order\ttop=%s%s\n", GetWindow(fr_top, GW_CHILD) == fr_kid ? "C" : "D", fr_text);
    SetWindowPos(fr_other, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    fr_text[0] = 0; fr_on = 1;
    DefWindowProcW(fr_top, WM_PRINT, (WPARAM)mem, PRF_CLIENT | PRF_CHILDREN);
    fr_on = 0;
    printf("Window/frame_print_order_swapped\ttop=%s%s\n", GetWindow(fr_top, GW_CHILD) == fr_kid ? "C" : "D", fr_text);
    SelectObject(mem, old); DeleteObject(bits); DeleteDC(mem);

    /* 真按键 */
    SetForegroundWindow(fr_top); SetFocus(fr_kid); fr_pump(100);
    printf("Window/frame_typed_ready\t%d %d\n", GetForegroundWindow() == fr_top, GetFocus() == fr_kid);
    fr_typed("apps", 0, VK_APPS);
    fr_typed("shift_f10", VK_SHIFT, VK_F10);
    fr_typed("alt_f4", VK_MENU, VK_F4);
    fr_typed("f10", 0, VK_F10);
    fr_typed("f1", 0, VK_F1);
    fr_typed("alt_space", VK_MENU, VK_SPACE);
    /* 直接交给 DefWindowProc 的：有没有焦点、带不带扫描码 */
    fr_direct("f1", WM_KEYDOWN, VK_F1, 0x3B);
    fr_direct("apps", WM_KEYUP, VK_APPS, 0x5D);
    fr_direct("shift_f10", WM_SYSKEYDOWN, VK_F10, 0x44);
    DestroyWindow(fr_top);
}
