/* SPDX-License-Identifier: MIT
 * 菜单栏（里程碑 M2：7zFM 的菜单栏画出来能点；文档「GetMenuBarInfo」「GetMenuItemRect」「WM_NCHITTEST」「WM_INITMENU」
 * 「WM_INITMENUPOPUP」「WM_MENUSELECT」「WM_ENTERMENULOOP」「WM_EXITMENULOOP」「WM_UNINITMENUPOPUP」「WM_ENTERIDLE」「WM_COMMAND」
 * 「WM_SYSCOMMAND」的 SC_MOUSEMENU、SC_KEYMENU）。
 * 一个顶层窗口挂菜单：File（Open 101、分隔线、Exit 102 变灰）、Edit（Copy 201、Paste 202 勾上）、Help（直接是命令 301）。
 * 先问菜单栏摆在哪、各项多宽、点中测试、画没画字；再让另一条线程 SendInput 点、按键，主线程照常取消息、派发
 * （菜单打开时 DefWindowProc 里转自己的循环），窗口过程记菜单的消息，连着一样的只记一次。每题最后补一条 WM_CANCELMODE，
 * 菜单没关上也不会卡住后面的题。window.c 在 main 前包含这个文件，字形几问以后调 probe_menubar()。 */
static HWND bar_top;
static HMENU bar_bar, bar_file, bar_edit;
static RECT bar_items[3];
static char bar_text[1024];

static const char *bar_menu_name(HMENU m)
{
    if (m == NULL) return "none";
    if (m == bar_bar) return "bar";
    if (m == bar_file) return "file";
    if (m == bar_edit) return "edit";
    return "other";
}

static void bar_log(const char *entry)
{
    const char *last = strrchr(bar_text, ' ');
    if (last && !strcmp(last + 1, entry)) return;
    if (strlen(bar_text) + strlen(entry) + 2 > sizeof bar_text) return;
    strcat(bar_text, " ");
    strcat(bar_text, entry);
}

static LRESULT CALLBACK bar_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char e[96];
    e[0] = 0;
    switch (m) {
    case WM_NCLBUTTONDOWN: sprintf(e, "ncdown:%lu", (unsigned long)wp); break;
    case WM_SYSCOMMAND: sprintf(e, "sys:%04lx:%d", (unsigned long)(wp & 0xfff0), (wp & 0xfff0) == SC_KEYMENU ? (int)LOWORD(lp) : 0); break;
    case WM_ENTERMENULOOP: sprintf(e, "enter:%lu", (unsigned long)wp); break;
    case WM_EXITMENULOOP: sprintf(e, "exit:%lu", (unsigned long)wp); break;
    case WM_INITMENU: sprintf(e, "init:%s", bar_menu_name((HMENU)wp)); break;
    case WM_INITMENUPOPUP: sprintf(e, "popup:%s:%d:%d", bar_menu_name((HMENU)wp), (int)LOWORD(lp), (int)HIWORD(lp)); break;
    case WM_UNINITMENUPOPUP: sprintf(e, "unpopup:%s", bar_menu_name((HMENU)wp)); break;
    case WM_MENUSELECT:
        sprintf(e, "sel:%x:%04x:%s", (unsigned)LOWORD(wp), (unsigned)HIWORD(wp), bar_menu_name((HMENU)lp));
        break;
    case WM_ENTERIDLE: strcpy(e, "idle"); break;
    case WM_COMMAND: sprintf(e, "cmd:%u:%u", (unsigned)LOWORD(wp), (unsigned)HIWORD(wp)); break;
    }
    if (w == bar_top && e[0]) bar_log(e);
    return DefWindowProcW(w, m, wp, lp);
}

static void bar_pump(DWORD ms)
{
    DWORD start = GetTickCount();
    MSG m;
    do {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        Sleep(5);
    } while (GetTickCount() - start < ms);
}

static POINT bar_mid(RECT r)
{
    POINT p;
    p.x = (r.left + r.right) / 2;
    p.y = (r.top + r.bottom) / 2;
    return p;
}

/* 下面几个在点、按键的那条线程上跑 */
static void bar_click(POINT at)
{
    INPUT in[2];
    SetCursorPos(at.x, at.y);
    Sleep(60);
    memset(in, 0, sizeof in);
    in[0].type = in[1].type = INPUT_MOUSE;
    in[0].mi.dwFlags = MOUSEEVENTF_LEFTDOWN;
    in[1].mi.dwFlags = MOUSEEVENTF_LEFTUP;
    SendInput(2, in, sizeof in[0]);
}

static void bar_key(WORD vk, DWORD up)
{
    INPUT in;
    memset(&in, 0, sizeof in);
    in.type = INPUT_KEYBOARD;
    in.ki.wVk = vk;
    in.ki.dwFlags = up;
    SendInput(1, &in, sizeof in);
    Sleep(30);
}

static void bar_tap(WORD vk)
{
    bar_key(vk, 0);
    bar_key(vk, KEYEVENTF_KEYUP);
}

/* 弹出来的菜单里第 i 项点一下（问不到位置就按两下 Esc） */
static void bar_click_popup(HMENU popup, int i)
{
    RECT r;
    if (GetMenuItemRect(NULL, popup, i, &r)) {
        bar_click(bar_mid(r));
    } else {
        bar_tap(VK_ESCAPE);
        bar_tap(VK_ESCAPE);
    }
}

static DWORD WINAPI bar_act(void *arg)
{
    Sleep(150);
    switch ((int)(INT_PTR)arg) {
    case 0: /* 点 File，Esc 关弹出的、再 Esc 退出菜单栏 */
        bar_click(bar_mid(bar_items[0]));
        Sleep(400); bar_tap(VK_ESCAPE);
        Sleep(200); bar_tap(VK_ESCAPE);
        break;
    case 1: /* 点 File，再点 Open */
        bar_click(bar_mid(bar_items[0]));
        Sleep(400); bar_click_popup(bar_file, 0);
        break;
    case 2: /* 点 Help（直接是命令） */
        bar_click(bar_mid(bar_items[2]));
        break;
    case 3: /* 点 File，再点变灰的 Exit，再 Esc、Esc */
        bar_click(bar_mid(bar_items[0]));
        Sleep(400); bar_click_popup(bar_file, 2);
        Sleep(300); bar_tap(VK_ESCAPE);
        Sleep(200); bar_tap(VK_ESCAPE);
        break;
    case 4: /* Alt+F 打开 File，回车选头一项 */
        bar_key(VK_MENU, 0); bar_key('F', 0); bar_key('F', KEYEVENTF_KEYUP); bar_key(VK_MENU, KEYEVENTF_KEYUP);
        Sleep(400); bar_tap(VK_RETURN);
        break;
    case 5: /* 单按一下 Alt，再 Esc */
        bar_tap(VK_MENU);
        Sleep(300); bar_tap(VK_ESCAPE);
        break;
    case 6: /* 点 File 两下：第二下关上 */
        bar_click(bar_mid(bar_items[0]));
        Sleep(400); bar_click(bar_mid(bar_items[0]));
        break;
    case 7: /* 点 File，挪到 Edit 上（Edit 弹出来），Esc、Esc */
        bar_click(bar_mid(bar_items[0]));
        Sleep(400);
        SetCursorPos(bar_mid(bar_items[1]).x, bar_mid(bar_items[1]).y);
        Sleep(400); bar_tap(VK_ESCAPE);
        Sleep(200); bar_tap(VK_ESCAPE);
        break;
    }
    Sleep(500);
    PostMessageW(bar_top, WM_CANCELMODE, 0, 0);
    return 0;
}

static void bar_run(const char *name, int which)
{
    RECT c;
    POINT away;
    HANDLE t;
    /* 前一题的那下不和这一题的连成双击；光标先放回客户区中间 */
    GetClientRect(bar_top, &c);
    away = bar_mid(c);
    ClientToScreen(bar_top, &away);
    SetCursorPos(away.x, away.y);
    bar_pump(GetDoubleClickTime() + 100);
    bar_text[0] = 0;
    t = CreateThread(NULL, 0, bar_act, (void *)(INT_PTR)which, 0, NULL);
    bar_pump(1600);
    if (t) {
        WaitForSingleObject(t, 3000);
        CloseHandle(t);
    }
    bar_pump(150);
    printf("Window/menubar_%s\t%s\n", name, bar_text[0] ? bar_text + 1 : "none");
}

/* 菜单栏那一条里不是底色的像素有几个（底色取最右边的那一点：最后一项右边是空的） */
static int bar_ink(RECT bar)
{
    RECT wr;
    BITMAPINFO bi;
    DWORD *bits = NULL;
    HDC wdc, mem;
    HBITMAP map;
    int w = bar.right - bar.left, h = bar.bottom - bar.top, i, ink = 0;
    if (w <= 2 || h <= 2) return -1;
    GetWindowRect(bar_top, &wr);
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = w; bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1; bi.bmiHeader.biBitCount = 32;
    wdc = GetWindowDC(bar_top);
    mem = CreateCompatibleDC(wdc);
    map = CreateDIBSection(wdc, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    if (!map || !bits) return -1;
    SelectObject(mem, map);
    BitBlt(mem, 0, 0, w, h, wdc, bar.left - wr.left, bar.top - wr.top, SRCCOPY);
    GdiFlush();
    for (i = 0; i < w * h; i++) ink += (bits[i] & 0xffffff) != (bits[(h / 2) * w + w - 2] & 0xffffff);
    DeleteDC(mem); DeleteObject(map);
    ReleaseDC(bar_top, wdc);
    return ink;
}

static void probe_menubar(void)
{
    WNDCLASSEXW wc;
    HINSTANCE self = GetModuleHandleW(NULL);
    MENUBARINFO info;
    RECT wr, item;
    POINT origin = {0, 0}, p;
    int i, got_info;
    char text[256];

    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = bar_proc; wc.hInstance = self;
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    wc.lpszClassName = L"KeainieMenuBar";
    RegisterClassExW(&wc);

    bar_bar = CreateMenu();
    bar_file = CreatePopupMenu();
    bar_edit = CreatePopupMenu();
    AppendMenuW(bar_file, MF_STRING, 101, L"&Open");
    AppendMenuW(bar_file, MF_SEPARATOR, 0, NULL);
    AppendMenuW(bar_file, MF_STRING | MF_GRAYED, 102, L"E&xit");
    AppendMenuW(bar_edit, MF_STRING, 201, L"&Copy");
    AppendMenuW(bar_edit, MF_STRING | MF_CHECKED, 202, L"&Paste");
    AppendMenuW(bar_bar, MF_POPUP, (UINT_PTR)bar_file, L"&File");
    AppendMenuW(bar_bar, MF_POPUP, (UINT_PTR)bar_edit, L"&Edit");
    AppendMenuW(bar_bar, MF_STRING, 301, L"&Help");
    bar_top = CreateWindowExW(0, L"KeainieMenuBar", L"menubar", WS_OVERLAPPEDWINDOW, 120, 120, 400, 240, NULL, bar_bar, self, NULL);
    if (!bar_top) {
        printf("Window/menubar_window\tfailed\n");
        return;
    }
    ShowWindow(bar_top, SW_SHOWNORMAL);
    SetForegroundWindow(bar_top);
    bar_pump(300);

    /* 菜单栏在窗口里的位置（相对窗口左上角）、多高，客户区从菜单栏下面哪一行开始 */
    memset(&info, 0, sizeof info);
    info.cbSize = sizeof info;
    got_info = GetMenuBarInfo(bar_top, OBJID_MENU, 0, &info);
    GetWindowRect(bar_top, &wr);
    ClientToScreen(bar_top, &origin);
    printf("Window/menubar_bar\tok=%d cymenu=%d at=%ld,%ld,%ldx%ld client_below=%ld menu_is_bar=%d foreground=%d\n", got_info,
           GetSystemMetrics(SM_CYMENU), info.rcBar.left - wr.left, info.rcBar.top - wr.top, info.rcBar.right - info.rcBar.left,
           info.rcBar.bottom - info.rcBar.top, origin.y - info.rcBar.bottom, info.hMenu == bar_bar, GetForegroundWindow() == bar_top);

    /* 每一项的矩形：左右相对菜单栏左边，上下相对菜单栏上边 */
    text[0] = 0;
    for (i = 0; i < 3; i++) {
        int ok = GetMenuItemRect(bar_top, bar_bar, i, &bar_items[i]);
        sprintf(text + strlen(text), " %d:%ld-%ld,%ld-%ld", ok, bar_items[i].left - info.rcBar.left, bar_items[i].right - info.rcBar.left,
                bar_items[i].top - info.rcBar.top, bar_items[i].bottom - info.rcBar.top);
    }
    printf("Window/menubar_items\t%s\n", text + 1);
    /* GetMenuBarInfo 问第 1 项（从 1 数）的矩形和 GetMenuItemRect 一样不一样 */
    memset(&info, 0, sizeof info);
    info.cbSize = sizeof info;
    i = GetMenuBarInfo(bar_top, OBJID_MENU, 1, &info);
    printf("Window/menubar_item_info\tok=%d same=%d\n", i, i && EqualRect(&info.rcBar, &bar_items[0]));

    /* 点中测试：第一项中间、最后一项右边空着的地方 */
    p = bar_mid(bar_items[0]);
    item = bar_items[2];
    printf("Window/menubar_hit\titem=%ld empty=%ld\n", (long)SendMessageW(bar_top, WM_NCHITTEST, 0, MAKELPARAM(p.x, p.y)),
           (long)SendMessageW(bar_top, WM_NCHITTEST, 0, MAKELPARAM(item.right + 20, (item.top + item.bottom) / 2)));

    /* 画没画字 */
    memset(&info, 0, sizeof info);
    info.cbSize = sizeof info;
    GetMenuBarInfo(bar_top, OBJID_MENU, 0, &info);
    RedrawWindow(bar_top, NULL, NULL, RDW_FRAME | RDW_INVALIDATE | RDW_UPDATENOW);
    bar_pump(100);
    i = bar_ink(info.rcBar);
    printf("Window/menubar_ink\tink=%d\n", i > 30);

    bar_run("click_escape", 0);
    bar_run("click_item", 1);
    bar_run("click_command", 2);
    bar_run("click_grayed", 3);
    bar_run("alt_f_enter", 4);
    bar_run("alt_tap", 5);
    bar_run("click_twice", 6);
    bar_run("move_across", 7);
    DestroyWindow(bar_top);
    bar_pump(50);
}
