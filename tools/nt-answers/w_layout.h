/* SPDX-License-Identifier: MIT
 * 摆窗口（里程碑 M2，手册轮次账 v5-5；文档「MoveWindow」「BeginDeferWindowPos」「DeferWindowPos」「EndDeferWindowPos」「SetParent」
 * 「GetParent」「GetAncestor」「IsChild」「MapWindowPoints」「WM_WINDOWPOSCHANGING」「WM_WINDOWPOSCHANGED」「WM_MOVE」「WM_SIZE」）。
 * 7-Zip 的 7zFM 在 WM_SIZE 里用 MoveWindow、DeferWindowPos 摆地址栏、列表，用 SetParent 换工具栏的父窗口，底座都没做，子窗口挤在左上角。
 * layout_move*：MoveWindow 答什么、子窗口摆到哪（父窗口客户区坐标）、它当场收到哪些消息（带位置、标志）；不重画、原地不动、窗口不在、顶层窗口；
 * layout_defer*：BeginDeferWindowPos 0 个、负数；攒两个一起摆，答回来的句柄是不是同一个、谁先收到消息；攒的比说的多；
 * 窗口不在时答什么、之后还能不能 End；坏句柄；End 两次；带 SWP_NOMOVE、SWP_NOSIZE、SWP_HIDEWINDOW、SWP_SHOWWINDOW；
 * layout_parent*：SetParent 答旧的父窗口、换了以后在新父窗口里的位置、GetParent、IsChild、收到的消息；换成桌面（NULL）；换给自己、
 * 换给自己的子窗口、窗口不在；layout_parent_moved：父窗口挪了子窗口在哪、收到什么。错误码先设成 0xdead 再看。消息只记子窗口自己当场收到的（不取消息，WM_PAINT 不会来）。
 * window.c 在 main 前包含这个文件，probe_menu() 以后调 probe_layout()。 */
#define LW_LOG 40

static HWND lw_p1, lw_p2, lw_a, lw_b, lw_c, lw_top;
static char lw_log[LW_LOG][48];
static int lw_logged, lw_recording;

static const char *lw_name(HWND h)
{
    if (!h) return "0";
    if (h == HWND_TOP) return "top0";
    if (h == lw_p1) return "p1";
    if (h == lw_p2) return "p2";
    if (h == lw_a) return "a";
    if (h == lw_b) return "b";
    if (h == lw_c) return "c";
    if (h == lw_top) return "t";
    if (h == GetDesktopWindow()) return "desk";
    return "x";
}

static LRESULT CALLBACK lw_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (lw_recording && lw_logged < LW_LOG) {
        char *at = lw_log[lw_logged];
        switch (m) {
        case WM_WINDOWPOSCHANGING:
        case WM_WINDOWPOSCHANGED: {
            const WINDOWPOS *p = (const WINDOWPOS *)lp;
            snprintf(at, 48, "%s:%04x(%d,%d,%dx%d,%04x)", lw_name(w), m, p->x, p->y, p->cx, p->cy, p->flags);
            break;
        }
        case WM_MOVE:
            snprintf(at, 48, "%s:0003(%d,%d)", lw_name(w), (short)LOWORD(lp), (short)HIWORD(lp));
            break;
        case WM_SIZE:
            snprintf(at, 48, "%s:0005(%lu,%ux%u)", lw_name(w), (unsigned long)wp, LOWORD(lp), HIWORD(lp));
            break;
        case WM_NCCALCSIZE:
            snprintf(at, 48, "%s:0083(%lu)", lw_name(w), (unsigned long)wp);
            break;
        case WM_SHOWWINDOW:
            snprintf(at, 48, "%s:0018(%lu)", lw_name(w), (unsigned long)wp);
            break;
        case WM_PARENTNOTIFY:
            snprintf(at, 48, "%s:0210(%04lx)", lw_name(w), (unsigned long)LOWORD(wp));
            break;
        /* 别的消息只记号（WM_GETMINMAXINFO、WM_NCPAINT、WM_ERASEBKGND、WM_CHILDACTIVATE 这些） */
        default:
            snprintf(at, 48, "%s:%04x", lw_name(w), m);
            break;
        }
        ++lw_logged;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static void lw_start(void)
{
    lw_logged = 0;
    lw_recording = 1;
}

/* 窗口在父窗口客户区里的位置（顶层的是屏幕坐标），和这一段记下的消息 */
static void lw_line(const char *id, const char *head, HWND w)
{
    RECT r = {0};
    int i;
    lw_recording = 0;
    GetWindowRect(w, &r);
    if (GetParent(w)) MapWindowPoints(NULL, GetParent(w), (POINT *)&r, 2);
    printf("Window/%s\t%s at=%ld,%ld,%ldx%ld visible=%d msgs=", id, head, r.left, r.top, r.right - r.left,
           r.bottom - r.top, IsWindowVisible(w) != 0);
    for (i = 0; i < lw_logged; i++) printf(i ? " %s" : "%s", lw_log[i]);
    if (!lw_logged) printf("-");
    printf("\n");
}

static HWND lw_child(HWND parent, int x, int y)
{
    return CreateWindowExW(0, L"KeainieLayout", L"", WS_CHILD | WS_VISIBLE, x, y, 10, 10, parent, NULL, NULL, NULL);
}

static void probe_layout(void)
{
    WNDCLASSW wc;
    HDWP d, d1, d2;
    HWND old;
    BOOL ok, ok2;
    char head[96];
    DWORD e;
    int other_first;

    memset(&wc, 0, sizeof(wc));
    wc.lpfnWndProc = lw_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieLayout";
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&wc);
    lw_p1 = CreateWindowExW(0, L"KeainieLayout", L"p1", WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, 40, 40, 400, 300, NULL, NULL,
                            NULL, NULL);
    lw_p2 = CreateWindowExW(0, L"KeainieLayout", L"p2", WS_OVERLAPPEDWINDOW, 80, 80, 300, 200, NULL, NULL, NULL, NULL);
    lw_a = lw_child(lw_p1, 0, 0);
    lw_b = lw_child(lw_p1, 20, 0);
    lw_c = lw_child(lw_a, 1, 1);
    lw_top = CreateWindowExW(0, L"KeainieLayout", L"t", WS_POPUP, 100, 100, 50, 50, NULL, NULL, NULL, NULL);

    /* MoveWindow */
    lw_start();
    SetLastError(0xdead);
    ok = MoveWindow(lw_a, 5, 6, 30, 40, TRUE);
    snprintf(head, sizeof(head), "ok=%d error=%lx", ok, (unsigned long)GetLastError());
    lw_line("layout_move", head, lw_a);
    lw_start();
    ok = MoveWindow(lw_a, 7, 8, 30, 40, FALSE);
    snprintf(head, sizeof(head), "ok=%d", ok);
    lw_line("layout_move_no_repaint", head, lw_a);
    lw_start();
    ok = MoveWindow(lw_a, 7, 8, 30, 40, TRUE);
    snprintf(head, sizeof(head), "ok=%d", ok);
    lw_line("layout_move_same", head, lw_a);
    lw_start();
    ok = MoveWindow(lw_a, 7, 8, 0, 0, TRUE);
    snprintf(head, sizeof(head), "ok=%d", ok);
    lw_line("layout_move_empty", head, lw_a);
    lw_start();
    ok = MoveWindow(lw_a, -5, -6, 25, 35, TRUE);
    snprintf(head, sizeof(head), "ok=%d", ok);
    lw_line("layout_move_negative", head, lw_a);
    SetLastError(0xdead);
    ok = MoveWindow((HWND)(ULONG_PTR)0x1234, 1, 2, 3, 4, TRUE);
    e = GetLastError();
    printf("Window/layout_move_bad\tok=%d error=%lx\n", ok, (unsigned long)e);
    lw_start();
    ok = MoveWindow(lw_top, 120, 130, 60, 70, TRUE);
    snprintf(head, sizeof(head), "ok=%d", ok);
    lw_line("layout_move_top", head, lw_top);

    /* DeferWindowPos */
    SetLastError(0xdead);
    d = BeginDeferWindowPos(0);
    e = GetLastError();
    ok = d ? EndDeferWindowPos(d) : -1;
    printf("Window/layout_defer_zero\thandle=%d error=%lx end=%d\n", d != NULL, (unsigned long)e, ok);
    SetLastError(0xdead);
    d = BeginDeferWindowPos(-1);
    e = GetLastError();
    printf("Window/layout_defer_negative\thandle=%d error=%lx\n", d != NULL, (unsigned long)e);
    if (d) EndDeferWindowPos(d);

    d = BeginDeferWindowPos(2);
    lw_start();
    d1 = DeferWindowPos(d, lw_a, NULL, 2, 3, 40, 50, SWP_NOZORDER);
    d2 = DeferWindowPos(d1, lw_b, NULL, 50, 3, 60, 50, SWP_NOZORDER);
    other_first = lw_logged;
    SetLastError(0xdead);
    ok = EndDeferWindowPos(d2);
    e = GetLastError();
    snprintf(head, sizeof(head), "same=%d,%d before_end=%d ok=%d error=%lx", d1 == d, d2 == d, other_first, ok,
             (unsigned long)e);
    lw_line("layout_defer_two", head, lw_a);
    lw_start();
    lw_line("layout_defer_two_b", "-", lw_b);

    d = BeginDeferWindowPos(1);
    lw_start();
    d = DeferWindowPos(d, lw_a, NULL, 3, 4, 41, 51, SWP_NOZORDER);
    d = DeferWindowPos(d, lw_b, NULL, 51, 4, 61, 51, SWP_NOZORDER);
    d = DeferWindowPos(d, lw_top, NULL, 110, 110, 40, 40, SWP_NOZORDER | SWP_NOACTIVATE);
    ok = d ? EndDeferWindowPos(d) : -1;
    snprintf(head, sizeof(head), "handle=%d ok=%d", d != NULL, ok);
    lw_line("layout_defer_more", head, lw_b);

    d = BeginDeferWindowPos(2);
    lw_start();
    d1 = DeferWindowPos(d, lw_a, NULL, 4, 5, 42, 52, SWP_NOZORDER);
    SetLastError(0xdead);
    d2 = DeferWindowPos(d1, (HWND)(ULONG_PTR)0x1234, NULL, 1, 1, 1, 1, SWP_NOZORDER);
    e = GetLastError();
    SetLastError(0xdead);
    ok = EndDeferWindowPos(d1);
    snprintf(head, sizeof(head), "handle=%d error=%lx end=%d end_error=%lx", d2 != NULL, (unsigned long)e, ok,
             (unsigned long)GetLastError());
    lw_line("layout_defer_bad_window", head, lw_a);

    SetLastError(0xdead);
    d = DeferWindowPos((HDWP)(ULONG_PTR)0x1234, lw_a, NULL, 1, 1, 1, 1, SWP_NOZORDER);
    e = GetLastError();
    SetLastError(0xdead);
    ok = EndDeferWindowPos((HDWP)(ULONG_PTR)0x1234);
    printf("Window/layout_defer_bad_handle\thandle=%d error=%lx end=%d end_error=%lx\n", d != NULL, (unsigned long)e, ok,
           (unsigned long)GetLastError());

    d = BeginDeferWindowPos(1);
    d = DeferWindowPos(d, lw_a, NULL, 6, 7, 43, 53, SWP_NOZORDER);
    ok = EndDeferWindowPos(d);
    SetLastError(0xdead);
    ok2 = EndDeferWindowPos(d);
    printf("Window/layout_defer_end_twice\tfirst=%d second=%d error=%lx\n", ok, ok2, (unsigned long)GetLastError());

    d = BeginDeferWindowPos(1);
    lw_start();
    d = DeferWindowPos(d, lw_a, NULL, 99, 99, 44, 54, SWP_NOZORDER | SWP_NOMOVE);
    ok = EndDeferWindowPos(d);
    snprintf(head, sizeof(head), "ok=%d", ok);
    lw_line("layout_defer_no_move", head, lw_a);
    d = BeginDeferWindowPos(1);
    lw_start();
    d = DeferWindowPos(d, lw_a, NULL, 8, 9, 99, 99, SWP_NOZORDER | SWP_NOSIZE);
    ok = EndDeferWindowPos(d);
    snprintf(head, sizeof(head), "ok=%d", ok);
    lw_line("layout_defer_no_size", head, lw_a);
    d = BeginDeferWindowPos(1);
    lw_start();
    d = DeferWindowPos(d, lw_b, NULL, 0, 0, 0, 0, SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_HIDEWINDOW);
    ok = EndDeferWindowPos(d);
    snprintf(head, sizeof(head), "ok=%d", ok);
    lw_line("layout_defer_hide", head, lw_b);
    d = BeginDeferWindowPos(1);
    lw_start();
    d = DeferWindowPos(d, lw_b, NULL, 0, 0, 0, 0, SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
    ok = EndDeferWindowPos(d);
    snprintf(head, sizeof(head), "ok=%d", ok);
    lw_line("layout_defer_show", head, lw_b);

    /* SetParent：a 在 p1 的 (8,9)，换到 p2 */
    lw_start();
    SetLastError(0xdead);
    old = SetParent(lw_a, lw_p2);
    snprintf(head, sizeof(head), "old=%s error=%lx parent=%s p1_has=%d p2_has=%d c_parent=%s", lw_name(old),
             (unsigned long)GetLastError(), lw_name(GetParent(lw_a)), IsChild(lw_p1, lw_a) != 0,
             IsChild(lw_p2, lw_a) != 0, lw_name(GetParent(lw_c)));
    lw_line("layout_parent", head, lw_a);
    lw_start();
    old = SetParent(lw_a, NULL);
    snprintf(head, sizeof(head), "old=%s parent=%s ancestor=%s p2_has=%d style_child=%d", lw_name(old),
             lw_name(GetParent(lw_a)), lw_name(GetAncestor(lw_a, GA_PARENT)), IsChild(lw_p2, lw_a) != 0,
             (GetWindowLongW(lw_a, GWL_STYLE) & WS_CHILD) != 0);
    lw_line("layout_parent_desktop", head, lw_a);
    old = SetParent(lw_a, lw_p1);
    printf("Window/layout_parent_back\told=%s parent=%s\n", lw_name(old), lw_name(GetParent(lw_a)));
    SetLastError(0xdead);
    old = SetParent(lw_a, lw_a);
    printf("Window/layout_parent_self\told=%s error=%lx parent=%s\n", lw_name(old), (unsigned long)GetLastError(),
           lw_name(GetParent(lw_a)));
    SetLastError(0xdead);
    old = SetParent(lw_a, lw_c);
    printf("Window/layout_parent_own_child\told=%s error=%lx parent=%s\n", lw_name(old), (unsigned long)GetLastError(),
           lw_name(GetParent(lw_a)));
    SetLastError(0xdead);
    old = SetParent((HWND)(ULONG_PTR)0x1234, lw_p1);
    printf("Window/layout_parent_bad\told=%s error=%lx\n", lw_name(old), (unsigned long)GetLastError());
    SetLastError(0xdead);
    old = SetParent(lw_b, (HWND)(ULONG_PTR)0x1234);
    printf("Window/layout_parent_bad_parent\told=%s error=%lx parent=%s\n", lw_name(old), (unsigned long)GetLastError(),
           lw_name(GetParent(lw_b)));
    /* 顶层的弹出窗口换成 p1 的子窗口：样式不变（还是 WS_POPUP），位置换成 p1 客户区里的 */
    lw_start();
    old = SetParent(lw_top, lw_p1);
    snprintf(head, sizeof(head), "old=%s parent=%s owner=%s", lw_name(old), lw_name(GetParent(lw_top)),
             lw_name(GetWindow(lw_top, GW_OWNER)));
    lw_line("layout_parent_popup", head, lw_top);

    /* 父窗口挪了、改了大小：子窗口在父窗口客户区里的位置不变，屏幕上跟着走；子窗口自己收到什么 */
    {
        RECT before = {0}, after = {0};
        GetWindowRect(lw_b, &before);
        lw_start();
        ok = MoveWindow(lw_p1, 140, 150, 420, 310, TRUE);
        GetWindowRect(lw_b, &after);
        snprintf(head, sizeof(head), "ok=%d screen_dx=%ld screen_dy=%ld", ok, after.left - before.left,
                 after.top - before.top);
        lw_line("layout_parent_moved", head, lw_b);
    }

    DestroyWindow(lw_top);
    DestroyWindow(lw_p1);
    DestroyWindow(lw_p2);
}
