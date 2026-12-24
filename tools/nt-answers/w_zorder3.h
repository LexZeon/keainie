/* SPDX-License-Identifier: MIT
 * Z 序、最大化最小化的第三批题（v5-94，接着 w_zorder.h，用它的窗口和记法）：一条条消息到的时候窗口已经是什么样子；主人动的时候置顶的弹窗动不动；
 * 窗口过程在 WM_WINDOWPOSCHANGING 里改了次序（文档「WM_WINDOWPOSCHANGING」：可以改 WINDOWPOS）。
 * window.c 在 main 前包含 w_zorder.h 以后包含这个文件，调 probe_zorder3()。 */

static char zq_log[1500];
static size_t zq_used;
static HWND zq_after;
static UINT zq_add;

/* 每条消息：号[看得见 最大化 最小化 宽] */
static LRESULT CALLBACK zq_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    static const UINT wanted[] = {WM_GETMINMAXINFO, WM_WINDOWPOSCHANGING, WM_NCCALCSIZE, WM_WINDOWPOSCHANGED, WM_SIZE, WM_KILLFOCUS, WM_QUERYOPEN, WM_SHOWWINDOW, WM_NCACTIVATE};
    size_t i;
    RECT r;
    if (zo_on) {
        for (i = 0; i < sizeof wanted / sizeof wanted[0]; i++) {
            if (wanted[i] != m || zq_used + 48 >= sizeof zq_log) continue;
            GetWindowRect(w, &r);
            zq_used += (size_t)snprintf(zq_log + zq_used, sizeof zq_log - zq_used, " %02x[%s%s%s %ld]", m, IsWindowVisible(w) ? "V" : "", IsZoomed(w) ? "X" : "",
                                        IsIconic(w) ? "N" : "", r.right - r.left);
        }
    }
    if (m == WM_WINDOWPOSCHANGING && zq_after) {
        ((WINDOWPOS *)lp)->hwndInsertAfter = zq_after == (HWND)8 ? HWND_TOP : zq_after;
        ((WINDOWPOS *)lp)->flags |= zq_add;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static void zq_show(const char *name, int command)
{
    zq_used = 0; zq_log[0] = 0; zo_on = 1;
    ShowWindow(zo_w[ZO_A], command);
    zo_on = 0;
    printf("Window/zo_state_%s\t%s\n", name, zq_used ? zq_log + 1 : "-");
}

static void zq_change(const char *name, HWND change, UINT add)
{
    char order[200];
    zo_set(-1, -1, "");
    SetWindowLongPtrW(zo_w[ZO_A], GWLP_WNDPROC, (LONG_PTR)zq_proc);
    zq_after = change; zq_add = add;
    SetWindowPos(zo_w[ZO_A], HWND_TOP, 0, 0, 0, 0, ZO_KEEP);
    zq_after = NULL; zq_add = 0;
    zo_order(order, sizeof order, NULL);
    printf("Window/zo_change_%s\t%s\n", name, order);
}

static void probe_zorder3(void)
{
    WNDCLASSEXW wc;
    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = zo_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieZOrder"; wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassExW(&wc);

    zo_set(-1, -1, ""); SetWindowLongPtrW(zo_w[ZO_A], GWLP_WNDPROC, (LONG_PTR)zq_proc);
    zq_show("max_hidden", SW_SHOWMAXIMIZED); zq_show("restore", SW_RESTORE); zq_show("max", SW_SHOWMAXIMIZED); zq_show("min", SW_MINIMIZE); zq_show("min_restore", SW_RESTORE);
    zq_show("max_normal", SW_SHOWNORMAL); zq_show("showmin", SW_SHOWMINIMIZED); zq_show("showmin_restore", SW_RESTORE); zq_show("hide", SW_HIDE); zq_show("show", SW_SHOW);

    /* 置顶的弹窗（提示、下拉框都是这样），主人动 */
    zo_set(ZO_A, -1, ""); SetWindowPos(zo_w[ZO_O], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP | SWP_NOOWNERZORDER); zo_place("popup_topmost_owner_top", ZO_A, HWND_TOP, 0);
    zo_set(ZO_A, -1, ""); SetWindowPos(zo_w[ZO_O], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP | SWP_NOOWNERZORDER); zo_place("popup_topmost_owner_bottom", ZO_A, HWND_BOTTOM, 0);
    zo_set(ZO_A, -1, ""); SetWindowPos(zo_w[ZO_O], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP | SWP_NOOWNERZORDER); zo_place("popup_topmost_owner_after", ZO_A, zo_w[ZO_C], 0);
    zo_set(ZO_A, -1, ""); SetWindowPos(zo_w[ZO_O], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP | SWP_NOOWNERZORDER); zo_place("popup_topmost_owner_notopmost", ZO_A, HWND_NOTOPMOST, 0);
    zo_set(ZO_A, ZO_A, ""); SetWindowPos(zo_w[ZO_O], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP | SWP_NOOWNERZORDER); zo_place("popup_topmost_sibling_top", ZO_P, HWND_TOP, 0);
    zo_set(ZO_A, -1, ""); SetWindowPos(zo_w[ZO_O], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP | SWP_NOOWNERZORDER); zo_place("popup_topmost_again", ZO_O, HWND_TOPMOST, 0);
    zo_set(ZO_A, -1, ""); SetWindowPos(zo_w[ZO_O], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP | SWP_NOOWNERZORDER); zo_place("popup_topmost_top", ZO_O, HWND_TOP, 0);
    zo_set(ZO_A, ZO_B, "op"); zo_place("popup_after_other_popup", ZO_O, zo_w[ZO_P], 0);
    zo_set(ZO_A, -1, ""); ShowWindow(zo_w[ZO_A], SW_SHOWNA); ShowWindow(zo_w[ZO_O], SW_SHOWNA); ShowWindow(zo_w[ZO_B], SW_SHOW);
    SetWindowPos(zo_w[ZO_O], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP | SWP_NOOWNERZORDER); zo_pump(30);
    zo_begin(); SetForegroundWindow(zo_w[ZO_A]); zo_end("popup_topmost_owner_activate", 1, NULL);

    /* 窗口过程改了次序：a 本来要到最上面 */
    zq_change("same", (HWND)8, 0); zq_change("bottom", HWND_BOTTOM, 0); zq_change("topmost", HWND_TOPMOST, 0); zq_change("notopmost", HWND_NOTOPMOST, 0);
    zq_change("nozorder", (HWND)8, SWP_NOZORDER);
    zo_set(-1, -1, "");
    {
        char order[200];
        SetWindowLongPtrW(zo_w[ZO_A], GWLP_WNDPROC, (LONG_PTR)zq_proc);
        zq_after = zo_w[ZO_C]; SetWindowPos(zo_w[ZO_A], HWND_TOP, 0, 0, 0, 0, ZO_KEEP); zq_after = NULL;
        zo_order(order, sizeof order, NULL); printf("Window/zo_change_after\t%s\n", order);
    }
    zo_clear();
    UnregisterClassW(L"KeainieZOrder", GetModuleHandleW(NULL));
}
