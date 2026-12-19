/* SPDX-License-Identifier: MIT
 * 窗口的滚动条（里程碑 M2；文档「SetScrollInfo」「GetScrollInfo」「SCROLLINFO」「ShowScrollBar」「SetScrollPos」「GetScrollPos」
 * 「SetScrollRange」「GetScrollRange」「EnableScrollBar」「GetScrollBarInfo」「GetSystemMetrics」「WM_NCCALCSIZE」）。
 * 7-Zip 的 7zFM 里列表控件用 SetScrollInfo、ShowScrollBar 管自己的滚动条，底座都没做，几千个文件的文件夹翻不了。
 * scroll_fresh*：新窗口带不带 WS_VSCROLL 时 GetScrollInfo 答什么；scroll_set*：SetScrollInfo 答什么、存下什么（位置夹在范围里、页大小夹住）、
 * 不带 WS_VSCROLL 的窗口范围大过一页时自己显示、范围够了自己藏起来（客户区跟着变，收到的消息）、SIF_DISABLENOSCROLL；
 * scroll_show*：ShowScrollBar 的样式位、客户区、消息；scroll_pos*：SetScrollPos、SetScrollRange 这几个旧函数；
 * scroll_bad*：窗口不在、条的号不对、结构大小不对；scroll_info*：GetScrollBarInfo；
 * scroll_extra*：父窗口看得见的子窗口显示、隐藏时 WM_WINDOWPOSCHANGED 多不多给那一位（w_layout.h 里父窗口看不见的不给）。
 * 错误码先设成 0xdead 再看。消息只记当场收到的。window.c 在 main 前包含这个文件，probe_layout() 以后调 probe_scroll()。 */
#define SW_LOG 32

static HWND sw_top, sw_win, sw_plain;
static char sw_log[SW_LOG][48];
static int sw_logged, sw_recording;

static LRESULT CALLBACK sw_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (sw_recording && sw_logged < SW_LOG) {
        const char *who = w == sw_top ? "top" : w == sw_win ? "win" : w == sw_plain ? "plain" : "x";
        char *at = sw_log[sw_logged];
        switch (m) {
        case WM_WINDOWPOSCHANGING:
        case WM_WINDOWPOSCHANGED: {
            const WINDOWPOS *p = (const WINDOWPOS *)lp;
            snprintf(at, 48, "%s:%04x(%dx%d,%x)", who, m, p->cx, p->cy, p->flags);
            break;
        }
        case WM_SIZE:
            snprintf(at, 48, "%s:0005(%ux%u)", who, LOWORD(lp), HIWORD(lp));
            break;
        case WM_NCCALCSIZE:
            snprintf(at, 48, "%s:0083(%lu)", who, (unsigned long)wp);
            break;
        case WM_STYLECHANGING:
        case WM_STYLECHANGED: {
            const STYLESTRUCT *s = (const STYLESTRUCT *)lp;
            snprintf(at, 48, "%s:%04x(%ld,%lx>%lx)", who, m, (long)wp, (unsigned long)s->styleOld, (unsigned long)s->styleNew);
            break;
        }
        default:
            snprintf(at, 48, "%s:%04x", who, m);
            break;
        }
        ++sw_logged;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static void sw_start(void)
{
    sw_logged = 0;
    sw_recording = 1;
}

/* 这条滚动条现在的样子：GetScrollInfo 拿全部、样式里的两位、客户区，和这一段的消息 */
static void sw_line(const char *id, const char *head, HWND w, int bar)
{
    SCROLLINFO si;
    RECT c = {0};
    LONG style = GetWindowLongW(w, GWL_STYLE);
    BOOL ok;
    DWORD e;
    int i;
    sw_recording = 0;
    memset(&si, 0, sizeof(si));
    si.cbSize = sizeof(si);
    si.fMask = SIF_ALL;
    SetLastError(0xdead);
    ok = GetScrollInfo(w, bar, &si);
    e = GetLastError();
    GetClientRect(w, &c);
    printf("Window/%s\t%s get=%d error=%lx min=%d max=%d page=%u pos=%d track=%d vs=%d hs=%d client=%ldx%ld msgs=", id, head, ok,
           ok ? 0ul : (unsigned long)e, si.nMin, si.nMax, si.nPage, si.nPos, si.nTrackPos, (style & WS_VSCROLL) != 0,
           (style & WS_HSCROLL) != 0, c.right, c.bottom);
    for (i = 0; i < sw_logged; i++) printf(i ? " %s" : "%s", sw_log[i]);
    if (!sw_logged) printf("-");
    printf("\n");
}

static int sw_set(HWND w, int bar, UINT mask, int min, int max, UINT page, int pos, BOOL redraw)
{
    SCROLLINFO si;
    memset(&si, 0, sizeof(si));
    si.cbSize = sizeof(si);
    si.fMask = mask;
    si.nMin = min;
    si.nMax = max;
    si.nPage = page;
    si.nPos = pos;
    return SetScrollInfo(w, bar, &si, redraw);
}

static void probe_scroll(void)
{
    WNDCLASSW wc;
    SCROLLINFO si;
    SCROLLBARINFO sbi;
    char head[96];
    int r, r2;
    BOOL ok;
    RECT before, after;

    memset(&wc, 0, sizeof(wc));
    wc.lpfnWndProc = sw_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieScroll";
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&wc);
    /* 顶层窗口看得见（子窗口的消息、多给的位要它看得见），屏幕上一小块；win 带 WS_VSCROLL，plain 不带 */
    sw_top = CreateWindowExW(0, L"KeainieScroll", L"top", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 30, 30, 360, 280, NULL, NULL,
                             wc.hInstance, NULL);
    sw_win = CreateWindowExW(0, L"KeainieScroll", L"", WS_CHILD | WS_VISIBLE | WS_VSCROLL, 0, 0, 200, 150, sw_top, NULL,
                             wc.hInstance, NULL);
    sw_plain = CreateWindowExW(0, L"KeainieScroll", L"", WS_CHILD | WS_VISIBLE, 0, 160, 200, 80, sw_top, NULL, wc.hInstance,
                               NULL);
    printf("Window/scroll_metrics\tcx_vscroll=%d cy_hscroll=%d cy_vscroll=%d cx_hscroll=%d\n", GetSystemMetrics(SM_CXVSCROLL),
           GetSystemMetrics(SM_CYHSCROLL), GetSystemMetrics(SM_CYVSCROLL), GetSystemMetrics(SM_CXHSCROLL));

    sw_start();
    sw_line("scroll_fresh", "-", sw_win, SB_VERT);
    sw_start();
    sw_line("scroll_fresh_horz", "-", sw_win, SB_HORZ);
    sw_start();
    sw_line("scroll_fresh_plain", "-", sw_plain, SB_VERT);

    /* 带 WS_VSCROLL 的：范围 0～99、一页 10、位置 50 */
    sw_start();
    r = sw_set(sw_win, SB_VERT, SIF_ALL, 0, 99, 10, 50, TRUE);
    snprintf(head, sizeof(head), "ret=%d", r);
    sw_line("scroll_set", head, sw_win, SB_VERT);
    /* 位置超出：夹到 max - page + 1 */
    sw_start();
    r = sw_set(sw_win, SB_VERT, SIF_POS, 0, 0, 0, 1000, TRUE);
    snprintf(head, sizeof(head), "ret=%d", r);
    sw_line("scroll_set_pos_high", head, sw_win, SB_VERT);
    sw_start();
    r = sw_set(sw_win, SB_VERT, SIF_POS, 0, 0, 0, -5, TRUE);
    snprintf(head, sizeof(head), "ret=%d", r);
    sw_line("scroll_set_pos_low", head, sw_win, SB_VERT);
    /* 页比范围大：夹成范围那么大 */
    sw_start();
    r = sw_set(sw_win, SB_VERT, SIF_PAGE, 0, 0, 500, 0, TRUE);
    snprintf(head, sizeof(head), "ret=%d", r);
    sw_line("scroll_set_page_big", head, sw_win, SB_VERT);
    /* max 比 min 小 */
    sw_start();
    r = sw_set(sw_win, SB_VERT, SIF_RANGE, 50, 10, 0, 0, TRUE);
    snprintf(head, sizeof(head), "ret=%d", r);
    sw_line("scroll_set_range_backwards", head, sw_win, SB_VERT);
    /* 范围放得下一页：带 WS_VSCROLL 的藏起来 */
    sw_start();
    r = sw_set(sw_win, SB_VERT, SIF_ALL, 0, 9, 10, 0, TRUE);
    snprintf(head, sizeof(head), "ret=%d", r);
    sw_line("scroll_set_fits", head, sw_win, SB_VERT);
    /* 范围又大了：自己显示出来 */
    sw_start();
    r = sw_set(sw_win, SB_VERT, SIF_ALL, 0, 199, 20, 30, TRUE);
    snprintf(head, sizeof(head), "ret=%d", r);
    sw_line("scroll_set_grows", head, sw_win, SB_VERT);
    /* 放得下但带 SIF_DISABLENOSCROLL：不藏，变灰 */
    sw_start();
    r = sw_set(sw_win, SB_VERT, SIF_ALL | SIF_DISABLENOSCROLL, 0, 9, 10, 0, TRUE);
    snprintf(head, sizeof(head), "ret=%d", r);
    sw_line("scroll_set_disable", head, sw_win, SB_VERT);
    /* 不重画 */
    sw_start();
    r = sw_set(sw_win, SB_VERT, SIF_ALL, 0, 99, 10, 20, FALSE);
    snprintf(head, sizeof(head), "ret=%d", r);
    sw_line("scroll_set_no_redraw", head, sw_win, SB_VERT);
    /* 只问一部分：fMask 只要位置 */
    memset(&si, 0x5a, sizeof(si));
    si.cbSize = sizeof(si);
    si.fMask = SIF_POS;
    ok = GetScrollInfo(sw_win, SB_VERT, &si);
    printf("Window/scroll_get_pos_only\tok=%d min=%d max=%d page=%u pos=%d track=%d\n", ok, si.nMin, si.nMax, si.nPage, si.nPos,
           si.nTrackPos);

    /* 不带 WS_VSCROLL 的窗口：范围大过一页，自己显示 */
    sw_start();
    r = sw_set(sw_plain, SB_VERT, SIF_ALL, 0, 99, 10, 5, TRUE);
    snprintf(head, sizeof(head), "ret=%d", r);
    sw_line("scroll_set_plain", head, sw_plain, SB_VERT);
    sw_start();
    r = sw_set(sw_plain, SB_HORZ, SIF_ALL, 0, 99, 300, 5, TRUE);
    snprintf(head, sizeof(head), "ret=%d", r);
    sw_line("scroll_set_plain_horz_fits", head, sw_plain, SB_HORZ);

    /* ShowScrollBar */
    sw_start();
    SetLastError(0xdead);
    ok = ShowScrollBar(sw_plain, SB_HORZ, TRUE);
    snprintf(head, sizeof(head), "ok=%d error=%lx", ok, (unsigned long)GetLastError());
    sw_line("scroll_show_horz", head, sw_plain, SB_HORZ);
    sw_start();
    ok = ShowScrollBar(sw_plain, SB_HORZ, TRUE);
    snprintf(head, sizeof(head), "ok=%d", ok);
    sw_line("scroll_show_horz_again", head, sw_plain, SB_HORZ);
    sw_start();
    ok = ShowScrollBar(sw_plain, SB_BOTH, FALSE);
    snprintf(head, sizeof(head), "ok=%d", ok);
    sw_line("scroll_show_both_off", head, sw_plain, SB_VERT);
    sw_start();
    ok = ShowScrollBar(sw_plain, SB_VERT, TRUE);
    snprintf(head, sizeof(head), "ok=%d", ok);
    sw_line("scroll_show_vert", head, sw_plain, SB_VERT);
    SetLastError(0xdead);
    ok = ShowScrollBar(sw_plain, 7, TRUE);
    printf("Window/scroll_show_bad_bar\tok=%d error=%lx\n", ok, (unsigned long)GetLastError());
    SetLastError(0xdead);
    ok = ShowScrollBar((HWND)(ULONG_PTR)0x1234, SB_VERT, TRUE);
    printf("Window/scroll_show_bad\tok=%d error=%lx\n", ok, (unsigned long)GetLastError());

    /* 旧函数 */
    sw_start();
    r = SetScrollRange(sw_win, SB_VERT, 0, 49, TRUE);
    r2 = SetScrollPos(sw_win, SB_VERT, 40, TRUE);
    snprintf(head, sizeof(head), "range=%d old=%d now=%d", r, r2, GetScrollPos(sw_win, SB_VERT));
    sw_line("scroll_pos", head, sw_win, SB_VERT);
    {
        int lo = -1, hi = -1;
        ok = GetScrollRange(sw_win, SB_VERT, &lo, &hi);
        printf("Window/scroll_range\tok=%d lo=%d hi=%d\n", ok, lo, hi);
    }

    /* 不对的 */
    SetLastError(0xdead);
    r = sw_set((HWND)(ULONG_PTR)0x1234, SB_VERT, SIF_ALL, 0, 9, 1, 0, TRUE);
    printf("Window/scroll_bad_window\tret=%d error=%lx\n", r, (unsigned long)GetLastError());
    SetLastError(0xdead);
    r = sw_set(sw_win, 7, SIF_ALL, 0, 9, 1, 0, TRUE);
    printf("Window/scroll_bad_bar\tret=%d error=%lx\n", r, (unsigned long)GetLastError());
    memset(&si, 0, sizeof(si));
    si.cbSize = sizeof(si) + 4;
    si.fMask = SIF_ALL;
    SetLastError(0xdead);
    r = SetScrollInfo(sw_win, SB_VERT, &si, TRUE);
    printf("Window/scroll_bad_size\tret=%d error=%lx\n", r, (unsigned long)GetLastError());
    memset(&si, 0, sizeof(si));
    si.cbSize = sizeof(si);
    si.fMask = 0;
    SetLastError(0xdead);
    ok = GetScrollInfo(sw_win, SB_VERT, &si);
    printf("Window/scroll_get_no_mask\tok=%d error=%lx\n", ok, ok ? 0ul : (unsigned long)GetLastError());

    /* GetScrollBarInfo：竖条的矩形（屏幕坐标，减去窗口左上角）、状态 */
    memset(&sbi, 0, sizeof(sbi));
    sbi.cbSize = sizeof(sbi);
    SetLastError(0xdead);
    ok = GetScrollBarInfo(sw_win, OBJID_VSCROLL, &sbi);
    GetWindowRect(sw_win, &before);
    printf("Window/scroll_info_vert\tok=%d error=%lx bar=%ld,%ld,%ldx%ld line=%d thumb=%d,%d state=%lx,%lx,%lx,%lx\n", ok,
           ok ? 0ul : (unsigned long)GetLastError(), sbi.rcScrollBar.left - before.left, sbi.rcScrollBar.top - before.top,
           sbi.rcScrollBar.right - sbi.rcScrollBar.left, sbi.rcScrollBar.bottom - sbi.rcScrollBar.top, sbi.dxyLineButton,
           sbi.xyThumbTop, sbi.xyThumbBottom, (unsigned long)sbi.rgstate[0], (unsigned long)sbi.rgstate[1],
           (unsigned long)sbi.rgstate[3], (unsigned long)sbi.rgstate[5]);

    /* 父窗口看得见的子窗口显示、隐藏：WM_WINDOWPOSCHANGED 的标志 */
    sw_start();
    SetWindowPos(sw_plain, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW);
    sw_line("scroll_extra_hide", "-", sw_plain, SB_VERT);
    sw_start();
    SetWindowPos(sw_plain, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    sw_line("scroll_extra_show", "-", sw_plain, SB_VERT);
    /* 看得见的顶层窗口挪了又改了大小：改大小后问不问图标（w_layout.h 里看不见的问了三次） */
    GetWindowRect(sw_top, &after);
    sw_start();
    MoveWindow(sw_top, after.left + 10, after.top + 10, 380, 300, TRUE);
    sw_line("scroll_extra_top_resize", "-", sw_top, SB_VERT);

    DestroyWindow(sw_top);
}
