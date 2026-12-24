/* SPDX-License-Identifier: MIT
 * Z 序的第二批题（v5-94，接着 w_zorder.h，用它的窗口和记法）：次序给得不对、同时又挪又改大小的，挪不挪；子窗口提上来重画谁；
 * 最大化着最小化以后用不同的命令回来；最大化以后客户区里的拖动、还原按钮（文档「SetWindowPos」「ShowWindow」「WINDOWPLACEMENT」）。
 * window.c 在 main 前包含 w_zorder.h 以后包含这个文件，调 probe_zorder2()。 */

static void zp_place(const char *name, int which, HWND after, int x, int y, int cx, int cy, UINT flags, int child)
{
    RECT r;
    POINT p;
    char full[60];
    int ok;
    zo_begin();
    SetLastError(0xdead);
    ok = SetWindowPos(zo_w[which], after, x, y, cx, cy, flags) != 0;
    zo_on = 0;
    GetWindowRect(zo_w[which], &r);
    p.x = r.left; p.y = r.top;
    if (child) ScreenToClient(GetParent(zo_w[which]), &p);
    snprintf(full, sizeof full, "%s_rect", name);
    zo_end(name, ok, child ? GetParent(zo_w[which]) : NULL);
    printf("Window/zo_%s\t%ld,%ld,%ldx%ld\n", full, p.x, p.y, r.right - r.left, r.bottom - r.top);
}

static void zp_states(const char *name, int back)
{
    WINDOWPLACEMENT p;
    memset(&p, 0, sizeof p); p.length = sizeof p;
    zo_set(-1, -1, "");
    ShowWindow(zo_w[ZO_A], SW_SHOWMAXIMIZED); ShowWindow(zo_w[ZO_A], SW_MINIMIZE); ShowWindow(zo_w[ZO_A], back);
    GetWindowPlacement(zo_w[ZO_A], &p);
    printf("Window/zo_back_%s\tzoomed=%d iconic=%d show=%u flags=%x\n", name, IsZoomed(zo_w[ZO_A]) != 0, IsIconic(zo_w[ZO_A]) != 0, p.showCmd, p.flags);
}

static void probe_zorder2(void)
{
    WNDCLASSEXW wc;
    int i, clip;
    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = zo_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieZOrder"; wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassExW(&wc);
    /* 摆到自己下面、摆到没有的窗口下面，同时挪 */
    zo_set(-1, -1, ""); zp_place("self_move", ZO_B, zo_w[ZO_B], 70, 75, 130, 95, SWP_NOACTIVATE, 0);
    zo_set(-1, -1, ""); { HWND gone = zo_w[ZO_B]; DestroyWindow(gone); zo_w[ZO_B] = NULL; zp_place("gone_move", ZO_A, gone, 70, 75, 130, 95, SWP_NOACTIVATE, 0); }
    zo_set(-1, -1, ""); zp_place("notopmost_plain", ZO_A, HWND_NOTOPMOST, 70, 75, 130, 95, SWP_NOACTIVATE, 0);
    zo_set(-1, -1, ""); zp_place("notopmost_keep", ZO_A, HWND_NOTOPMOST, 0, 0, 0, 0, ZO_KEEP, 0);
    zo_set(ZO_A, ZO_A, ""); zp_place("sibling_after", ZO_P, zo_w[ZO_O], 0, 0, 0, 0, ZO_KEEP, 0);
    zo_set(ZO_A, -1, ""); zp_place("owner_after_owned", ZO_A, zo_w[ZO_O], 0, 0, 0, 0, ZO_KEEP, 0);
    zo_set(ZO_A, ZO_A, ""); zp_place("two_owned_topmost", ZO_O, HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP, 0);
    zo_set(ZO_A, -1, ""); SetWindowPos(zo_w[ZO_A], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP); zp_place("owned_topmost_bottom", ZO_O, HWND_BOTTOM, 0, 0, 0, 0, ZO_KEEP, 0);

    /* 子窗口：次序给得不对，同时挪 */
    zo_clear();
    zo_make(ZO_A, NULL, WS_OVERLAPPEDWINDOW, 0); zo_make(ZO_B, NULL, WS_OVERLAPPEDWINDOW, 0);
    for (i = ZO_K1; i <= ZO_K3; i++) zo_make(i, zo_w[ZO_A], WS_CHILD, 0);
    zp_place("child_topmost_move", ZO_K2, HWND_TOPMOST, 21, 22, 63, 44, SWP_NOACTIVATE, 1);
    zp_place("child_notopmost_move", ZO_K2, HWND_NOTOPMOST, 23, 24, 65, 46, SWP_NOACTIVATE, 1);
    zp_place("child_other_move", ZO_K2, zo_w[ZO_B], 25, 26, 67, 48, SWP_NOACTIVATE, 1);
    zp_place("child_parent_move", ZO_K2, zo_w[ZO_A], 27, 28, 69, 50, SWP_NOACTIVATE, 1);
    zp_place("child_self_move", ZO_K2, zo_w[ZO_K2], 29, 30, 71, 52, SWP_NOACTIVATE, 1);

    /* 看得见的子窗口换次序，重画谁：兄弟带不带 WS_CLIPSIBLINGS */
    for (clip = 0; clip < 2; clip++) {
        RECT u[4];
        BOOL has[4];
        zo_clear();
        zo_make(ZO_A, NULL, WS_OVERLAPPEDWINDOW, 0);
        for (i = ZO_K1; i <= ZO_K3; i++) zo_make(i, zo_w[ZO_A], WS_CHILD | (clip ? WS_CLIPSIBLINGS : 0), 0);
        SetWindowPos(zo_w[ZO_A], HWND_TOPMOST, 100, 100, 400, 300, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        for (i = ZO_K1; i <= ZO_K3; i++) { SetWindowPos(zo_w[i], NULL, 10 + 30 * (i - ZO_K1), 10 + 20 * (i - ZO_K1), 100, 80, SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW); }
        zo_pump(50);
        RedrawWindow(zo_w[ZO_A], NULL, NULL, RDW_VALIDATE | RDW_ALLCHILDREN);
        SetWindowPos(zo_w[ZO_K3], HWND_TOP, 0, 0, 0, 0, ZO_KEEP);
        for (i = 0; i < 4; i++) { memset(&u[i], 0, sizeof u[i]); has[i] = GetUpdateRect(i ? zo_w[ZO_K1 + i - 1] : zo_w[ZO_A], &u[i], FALSE); }
        printf("Window/zo_repaint_top_%d\ta=%d k1=%d k2=%d k3=%d rect=%ld,%ld,%ld,%ld\n", clip, has[0], has[1], has[2], has[3], u[3].left, u[3].top, u[3].right, u[3].bottom);
        RedrawWindow(zo_w[ZO_A], NULL, NULL, RDW_VALIDATE | RDW_ALLCHILDREN);
        SetWindowPos(zo_w[ZO_K3], HWND_BOTTOM, 0, 0, 0, 0, ZO_KEEP);
        for (i = 0; i < 4; i++) { memset(&u[i], 0, sizeof u[i]); has[i] = GetUpdateRect(i ? zo_w[ZO_K1 + i - 1] : zo_w[ZO_A], &u[i], FALSE); }
        printf("Window/zo_repaint_bottom_%d\ta=%d k1=%d k2=%d k3=%d k1=%ld,%ld,%ld,%ld k2=%ld,%ld,%ld,%ld\n", clip, has[0], has[1], has[2], has[3], u[1].left, u[1].top, u[1].right,
               u[1].bottom, u[2].left, u[2].top, u[2].right, u[2].bottom);
    }

    zp_states("restore", SW_RESTORE); zp_states("normal", SW_SHOWNORMAL); zp_states("noactivate", SW_SHOWNOACTIVATE); zp_states("show", SW_SHOW);
    zp_states("default", SW_SHOWDEFAULT); zp_states("max", SW_SHOWMAXIMIZED);
    /* 藏着的弹窗跟着主人最小化、还原：本来藏着的不该出来 */
    zo_set(ZO_A, ZO_A, ""); ShowWindow(zo_w[ZO_A], SW_SHOW); ShowWindow(zo_w[ZO_O], SW_SHOWNA);
    zo_begin(); ShowWindow(zo_w[ZO_A], SW_MINIMIZE); zo_on = 0;
    printf("Window/zo_popups_min\to=%d p=%d\n", IsWindowVisible(zo_w[ZO_O]) != 0, IsWindowVisible(zo_w[ZO_P]) != 0);
    ShowWindow(zo_w[ZO_A], SW_RESTORE);
    printf("Window/zo_popups_restore\to=%d p=%d\n", IsWindowVisible(zo_w[ZO_O]) != 0, IsWindowVisible(zo_w[ZO_P]) != 0);
    /* 弹窗的弹窗 */
    zo_set(ZO_A, ZO_O, ""); ShowWindow(zo_w[ZO_A], SW_SHOW); ShowWindow(zo_w[ZO_O], SW_SHOWNA); ShowWindow(zo_w[ZO_P], SW_SHOWNA);
    ShowWindow(zo_w[ZO_A], SW_MINIMIZE);
    printf("Window/zo_nested_min\to=%d p=%d\n", IsWindowVisible(zo_w[ZO_O]) != 0, IsWindowVisible(zo_w[ZO_P]) != 0);
    ShowWindow(zo_w[ZO_A], SW_RESTORE);
    printf("Window/zo_nested_restore\to=%d p=%d\n", IsWindowVisible(zo_w[ZO_O]) != 0, IsWindowVisible(zo_w[ZO_P]) != 0);
    zo_clear();
    UnregisterClassW(L"KeainieZOrder", GetModuleHandleW(NULL));
}
