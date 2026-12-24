/* SPDX-License-Identifier: MIT
 * 窗口谁在上面（v5-94；文档「SetWindowPos」「BringWindowToTop」「Window Features」里的 Z-Order、Owned Windows、「GetTopWindow」「GetWindow」）。
 * a、b、c 是顶层窗口，o、p 是有主人的（主人写在题里），kN 是子窗口。每一题把窗口重新建一遍，做一件事，打从上往下的次序：
 * 只列自己的，带 T 的是 WS_EX_TOPMOST。msgs 是各窗口收到的 WM_WINDOWPOSCHANGING（46）、WM_WINDOWPOSCHANGED（47）：
 * 收的人[摆到谁下面 标志]。窗口都在屏幕上不显示（zo_show_* 才显示），不看前台归谁。
 * window.c 在 main 前包含这个文件，调 probe_zorder()。 */

enum { ZO_A, ZO_B, ZO_C, ZO_O, ZO_P, ZO_K1, ZO_K2, ZO_K3, ZO_ALL };
static HWND zo_w[ZO_ALL];
static const char *const zo_names[ZO_ALL] = {"a", "b", "c", "o", "p", "k1", "k2", "k3"};
static char zo_log[1500];
static size_t zo_used;
static int zo_on;

/* 自己的窗口叫什么，不是自己的答 NULL */
static const char *zo_own(HWND h)
{
    int i;
    for (i = 0; i < ZO_ALL; i++) if (h && zo_w[i] == h) return zo_names[i];
    return NULL;
}

/* w 收到的 hwndInsertAfter 是谁：别的程序、输入法的窗口（每台机器不一样）往上找到自己的一个（w 自己不算），没有就是最上面 */
static const char *zo_name(HWND h, HWND w)
{
    if (h == HWND_BOTTOM) return "bottom";
    if (h == HWND_TOPMOST) return "topmost";
    if (h == HWND_NOTOPMOST) return "notopmost";
    for (; h; h = GetWindow(h, GW_HWNDPREV)) if (h != w && zo_own(h)) return zo_own(h);
    return "top";
}

static LRESULT CALLBACK zo_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (zo_on && (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED) && zo_used + 64 < sizeof zo_log) {
        const WINDOWPOS *p = (const WINDOWPOS *)lp;
        zo_used += (size_t)snprintf(zo_log + zo_used, sizeof zo_log - zo_used, " %s:%02x[%s %x]", zo_own(w) ? zo_own(w) : "w", m, zo_name(p->hwndInsertAfter, w), p->flags);
    }
    return DefWindowProcW(w, m, wp, lp);
}

static HWND zo_make(int which, HWND parent, DWORD style, DWORD ex)
{
    return zo_w[which] = CreateWindowExW(ex, L"KeainieZOrder", L"", style, 40 + 10 * which, 40 + 10 * which, 120, 90, parent, NULL,
                                         GetModuleHandleW(NULL), NULL);
}

/* 从上往下的次序；child 给了就列它的子窗口 */
static void zo_order(char *out, size_t room, HWND child)
{
    HWND h = child ? GetWindow(child, GW_CHILD) : GetTopWindow(NULL);
    size_t used = 0;
    out[0] = 0;
    for (; h && used + 12 < room; h = GetWindow(h, GW_HWNDNEXT)) {
        const char *name = zo_own(h);
        if (!name) continue;
        used += (size_t)snprintf(out + used, room - used, "%s%s%s", used ? " " : "", name, GetWindowLongW(h, GWL_EXSTYLE) & WS_EX_TOPMOST ? "T" : "");
    }
}

static void zo_begin(void) { zo_used = 0; zo_log[0] = 0; zo_on = 1; }

static void zo_end(const char *name, int ok, HWND child)
{
    DWORD error = GetLastError();
    char order[200];
    zo_on = 0;
    zo_order(order, sizeof order, child);
    if (ok) printf("Window/zo_%s\tok=1 %s | msgs%s\n", name, order, zo_used ? zo_log : " -");
    else printf("Window/zo_%s\tok=0 error=%lu %s | msgs%s\n", name, (unsigned long)error, order, zo_used ? zo_log : " -");
}

static void zo_clear(void)
{
    int i;
    for (i = ZO_ALL; i-- > 0;) {
        if (zo_w[i] && IsWindow(zo_w[i])) DestroyWindow(zo_w[i]);
        zo_w[i] = NULL;
    }
}

/* 一题的窗口：a、b、c 照这个次序建（c 在最上面）；owner_o、owner_p 不是 -1 的再建 o、p；最后照 lift 把几个窗口提到最上面 */
static void zo_set(int owner_o, int owner_p, const char *lift)
{
    zo_clear();
    zo_make(ZO_A, NULL, WS_OVERLAPPEDWINDOW, 0);
    zo_make(ZO_B, NULL, WS_OVERLAPPEDWINDOW, 0);
    zo_make(ZO_C, NULL, WS_OVERLAPPEDWINDOW, 0);
    if (owner_o >= 0) zo_make(ZO_O, zo_w[owner_o], WS_OVERLAPPEDWINDOW, 0);
    if (owner_p >= 0) zo_make(ZO_P, zo_w[owner_p], WS_OVERLAPPEDWINDOW, 0);
    for (; *lift; lift++) {
        int which = *lift == 'a' ? ZO_A : *lift == 'b' ? ZO_B : *lift == 'c' ? ZO_C : *lift == 'o' ? ZO_O : ZO_P;
        SetWindowPos(zo_w[which], HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}

#define ZO_KEEP (SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)

static void zo_place(const char *name, int which, HWND after, UINT more)
{
    int ok;
    zo_begin();
    SetLastError(0xdead);
    ok = SetWindowPos(zo_w[which], after, 0, 0, 0, 0, ZO_KEEP | more) != 0;
    zo_end(name, ok, NULL);
}

static void zo_pump(int ms)
{
    DWORD until = GetTickCount() + (DWORD)ms;
    MSG m;
    do {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    } while ((int)(until - GetTickCount()) > 0);
}

static void probe_zorder(void)
{
    static const struct { const char *name; int command; } shows[] = {
        {"na", SW_SHOWNA}, {"noactivate", SW_SHOWNOACTIVATE}, {"show", SW_SHOW}, {"normal", SW_SHOWNORMAL}};
    WNDCLASSEXW wc;
    HWND gone;
    HDWP defer;
    int i, ok;

    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc; wc.lpfnWndProc = zo_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieZOrder";
    RegisterClassExW(&wc);

    /* 建的次序；有主人的 */
    zo_set(-1, -1, ""); zo_begin(); zo_end("create", 1, NULL);
    zo_set(ZO_A, -1, ""); zo_begin(); zo_end("create_owned", 1, NULL);
    zo_set(ZO_A, -1, "ba"); zo_begin(); zo_end("lift_owner_noowner", 1, NULL);

    /* 没有主人的几个：摆到谁下面 */
    zo_set(-1, -1, ""); zo_place("top", ZO_A, HWND_TOP, 0);
    zo_set(-1, -1, ""); zo_place("top_already", ZO_C, HWND_TOP, 0);
    zo_set(-1, -1, ""); zo_place("bottom", ZO_C, HWND_BOTTOM, 0);
    zo_set(-1, -1, ""); zo_place("bottom_already", ZO_A, HWND_BOTTOM, 0);
    zo_set(-1, -1, ""); zo_place("after", ZO_C, zo_w[ZO_B], 0);
    zo_set(-1, -1, ""); zo_place("after_up", ZO_A, zo_w[ZO_C], 0);
    zo_set(-1, -1, ""); zo_place("after_already", ZO_B, zo_w[ZO_C], 0);
    zo_set(-1, -1, ""); zo_place("after_self", ZO_B, zo_w[ZO_B], 0);
    zo_set(-1, -1, ""); zo_place("nozorder", ZO_A, HWND_TOP, SWP_NOZORDER);
    zo_set(-1, -1, ""); gone = zo_w[ZO_B]; DestroyWindow(gone); zo_w[ZO_B] = NULL;
    zo_begin(); SetLastError(0xdead); ok = SetWindowPos(zo_w[ZO_A], gone, 0, 0, 0, 0, ZO_KEEP) != 0; zo_end("after_gone", ok, NULL);
    zo_set(-1, -1, ""); zo_begin(); SetLastError(0xdead); ok = BringWindowToTop(zo_w[ZO_A]) != 0; zo_end("bring", ok, NULL);

    /* 置顶的和不置顶的 */
    zo_set(-1, -1, ""); SetWindowPos(zo_w[ZO_B], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP); zo_place("top_under_topmost", ZO_A, HWND_TOP, 0);
    zo_set(-1, -1, ""); SetWindowPos(zo_w[ZO_B], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP); zo_place("after_topmost", ZO_A, zo_w[ZO_B], 0);
    zo_set(-1, -1, ""); SetWindowPos(zo_w[ZO_B], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP); zo_place("topmost_bottom", ZO_B, HWND_BOTTOM, 0);
    zo_set(-1, -1, ""); SetWindowPos(zo_w[ZO_B], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP); zo_place("topmost_after_plain", ZO_B, zo_w[ZO_C], 0);
    zo_set(-1, -1, ""); SetWindowPos(zo_w[ZO_B], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP); SetWindowPos(zo_w[ZO_C], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP);
    zo_place("topmost_after_topmost", ZO_A, zo_w[ZO_C], 0);

    /* 主人和它的弹窗 */
    zo_set(ZO_A, -1, "ob"); zo_place("owner_top", ZO_A, HWND_TOP, 0);
    zo_set(ZO_A, -1, "ob"); zo_place("owner_top_noowner", ZO_A, HWND_TOP, SWP_NOOWNERZORDER);
    zo_set(ZO_A, -1, ""); zo_place("owner_bottom", ZO_A, HWND_BOTTOM, 0);
    zo_set(ZO_C, -1, ""); zo_place("owner_bottom_far", ZO_C, HWND_BOTTOM, 0);
    zo_set(ZO_C, -1, ""); zo_place("owner_after_a", ZO_C, zo_w[ZO_A], 0);
    zo_set(ZO_C, -1, ""); zo_place("owned_bottom", ZO_O, HWND_BOTTOM, 0);
    zo_set(ZO_C, -1, ""); zo_place("owned_bottom_noowner", ZO_O, HWND_BOTTOM, SWP_NOOWNERZORDER);
    zo_set(ZO_C, -1, ""); zo_place("owned_after_owner", ZO_O, zo_w[ZO_C], 0);
    zo_set(ZO_C, -1, ""); zo_place("owned_after_b", ZO_O, zo_w[ZO_B], 0);
    zo_set(ZO_A, -1, "ob"); zo_place("owned_top", ZO_O, HWND_TOP, 0);
    zo_set(ZO_A, -1, "ob"); zo_place("owned_top_noowner", ZO_O, HWND_TOP, SWP_NOOWNERZORDER);
    zo_set(ZO_A, ZO_A, "opb"); zo_place("two_owned_top", ZO_A, HWND_TOP, 0);
    zo_set(ZO_A, ZO_A, "opb"); zo_place("two_owned_one_top", ZO_O, HWND_TOP, 0);
    zo_set(ZO_A, ZO_O, "opb"); zo_place("nested_top", ZO_A, HWND_TOP, 0);
    zo_set(ZO_A, ZO_O, "opb"); zo_place("nested_middle_top", ZO_O, HWND_TOP, 0);
    zo_set(ZO_A, ZO_O, "opb"); zo_place("nested_last_top", ZO_P, HWND_TOP, 0);
    zo_set(ZO_A, -1, "ob"); zo_begin(); SetLastError(0xdead); ok = BringWindowToTop(zo_w[ZO_A]) != 0; zo_end("owner_bring", ok, NULL);

    /* 置顶带不带着主人、弹窗 */
    zo_set(ZO_A, -1, "ob"); zo_place("owner_topmost", ZO_A, HWND_TOPMOST, 0);
    zo_set(ZO_A, -1, "ob"); zo_place("owner_topmost_noowner", ZO_A, HWND_TOPMOST, SWP_NOOWNERZORDER);
    zo_set(ZO_A, -1, "ob"); zo_place("owned_topmost", ZO_O, HWND_TOPMOST, 0);
    zo_set(ZO_A, -1, "ob"); SetWindowPos(zo_w[ZO_A], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP); zo_place("owner_notopmost", ZO_A, HWND_NOTOPMOST, 0);
    zo_set(ZO_A, -1, "ob"); SetWindowPos(zo_w[ZO_A], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP); zo_place("owned_notopmost", ZO_O, HWND_NOTOPMOST, 0);
    zo_set(-1, -1, ""); SetWindowPos(zo_w[ZO_A], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP); zo_begin();
    zo_make(ZO_O, zo_w[ZO_A], WS_OVERLAPPEDWINDOW, 0); zo_end("create_owned_by_topmost", 1, NULL);

    /* 建好以后才换主人（GWLP_HWNDPARENT） */
    zo_set(-1, -1, "b"); zo_begin(); SetWindowLongPtrW(zo_w[ZO_A], GWLP_HWNDPARENT, (LONG_PTR)zo_w[ZO_C]); zo_end("set_owner", 1, NULL);
    zo_set(-1, -1, "b"); SetWindowLongPtrW(zo_w[ZO_A], GWLP_HWNDPARENT, (LONG_PTR)zo_w[ZO_C]); zo_place("set_owner_then_top", ZO_C, HWND_TOP, 0);
    zo_set(-1, -1, "b"); SetWindowLongPtrW(zo_w[ZO_A], GWLP_HWNDPARENT, (LONG_PTR)zo_w[ZO_C]);
    SetWindowPos(zo_w[ZO_C], HWND_TOPMOST, 0, 0, 0, 0, ZO_KEEP); zo_begin(); zo_end("set_owner_then_topmost", 1, NULL);

    /* 显示、激活带不带着动（主人 a、弹窗 o，b 在它们中间或上面） */
    for (i = 0; i < 4; i++) {
        char name[32];
        zo_set(ZO_A, -1, "ob"); snprintf(name, sizeof name, "show_owned_%s", shows[i].name);
        zo_begin(); ShowWindow(zo_w[ZO_O], shows[i].command); zo_end(name, 1, NULL);
        zo_set(ZO_A, -1, "ob"); snprintf(name, sizeof name, "show_owner_%s", shows[i].name);
        zo_begin(); ShowWindow(zo_w[ZO_A], shows[i].command); zo_end(name, 1, NULL);
    }
    zo_set(ZO_A, -1, "aob");
    ShowWindow(zo_w[ZO_A], SW_SHOWNA); ShowWindow(zo_w[ZO_O], SW_SHOWNA); ShowWindow(zo_w[ZO_B], SW_SHOW); zo_pump(50);
    zo_begin(); SetForegroundWindow(zo_w[ZO_A]); zo_end("activate_owner", 1, NULL);
    SetWindowPos(zo_w[ZO_B], HWND_TOP, 0, 0, 0, 0, ZO_KEEP); SetForegroundWindow(zo_w[ZO_B]); zo_pump(50);
    zo_begin(); SetForegroundWindow(zo_w[ZO_O]); zo_end("activate_owned", 1, NULL);
    SetForegroundWindow(zo_w[ZO_B]); zo_pump(50);
    zo_begin(); SetActiveWindow(zo_w[ZO_A]); zo_end("setactive_owner", 1, NULL);
    /* 建好就看得见的弹窗，主人不在最上面 */
    zo_set(-1, -1, "b"); ShowWindow(zo_w[ZO_A], SW_SHOWNA); ShowWindow(zo_w[ZO_B], SW_SHOWNA);
    zo_make(ZO_O, zo_w[ZO_A], WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0); zo_begin(); zo_end("create_owned_visible", 1, NULL);

    /* 子窗口：先建的在上面 */
    zo_clear();
    zo_make(ZO_A, NULL, WS_OVERLAPPEDWINDOW, 0); zo_make(ZO_B, NULL, WS_OVERLAPPEDWINDOW, 0);
    for (i = ZO_K1; i <= ZO_K3; i++) zo_make(i, zo_w[ZO_A], WS_CHILD, 0);
    zo_begin(); zo_end("child_create", 1, zo_w[ZO_A]);
#define ZO_CHILD(name, which, after) do { zo_begin(); SetLastError(0xdead); ok = SetWindowPos(zo_w[which], after, 0, 0, 0, 0, ZO_KEEP) != 0; zo_end(name, ok, zo_w[ZO_A]); } while (0)
    ZO_CHILD("child_top", ZO_K3, HWND_TOP);
    ZO_CHILD("child_bottom", ZO_K3, HWND_BOTTOM);
    ZO_CHILD("child_after", ZO_K1, zo_w[ZO_K2]);
    ZO_CHILD("child_after_last", ZO_K2, zo_w[ZO_K3]);
    ZO_CHILD("child_topmost", ZO_K2, HWND_TOPMOST);
    ZO_CHILD("child_notopmost", ZO_K3, HWND_NOTOPMOST);
    ZO_CHILD("child_after_other", ZO_K1, zo_w[ZO_B]);
    ZO_CHILD("child_after_parent", ZO_K1, zo_w[ZO_A]);
    zo_begin(); SetLastError(0xdead); ok = BringWindowToTop(zo_w[ZO_K3]) != 0; zo_end("child_bring", ok, zo_w[ZO_A]);
    /* 一批：两个各摆一个地方 */
    zo_begin();
    defer = BeginDeferWindowPos(2);
    if (defer) defer = DeferWindowPos(defer, zo_w[ZO_K1], HWND_TOP, 0, 0, 0, 0, ZO_KEEP);
    if (defer) defer = DeferWindowPos(defer, zo_w[ZO_K2], zo_w[ZO_K1], 0, 0, 0, 0, ZO_KEEP);
    ok = defer && EndDeferWindowPos(defer);
    zo_end("child_defer", ok, zo_w[ZO_A]);
    /* 看得见的子窗口提上来：要不要重画（打更新区域有没有） */
    ShowWindow(zo_w[ZO_A], SW_SHOWNOACTIVATE);
    for (i = ZO_K1; i <= ZO_K3; i++) ShowWindow(zo_w[i], SW_SHOWNA);
    zo_pump(50);
    for (i = ZO_K1; i <= ZO_K3; i++) ValidateRect(zo_w[i], NULL);
    ValidateRect(zo_w[ZO_A], NULL);
    SetWindowPos(zo_w[ZO_K3], HWND_BOTTOM, 0, 0, 0, 0, ZO_KEEP);
    for (i = ZO_K1; i <= ZO_K3; i++) ValidateRect(zo_w[i], NULL);
    SetWindowPos(zo_w[ZO_K3], HWND_TOP, 0, 0, 0, 0, ZO_KEEP);
    {
        RECT u[4]; BOOL has[4];
        for (i = 0; i < 4; i++) has[i] = GetUpdateRect(i ? zo_w[ZO_K1 + i - 1] : zo_w[ZO_A], &u[i], FALSE);
        printf("Window/zo_child_repaint\ta=%d k1=%d k2=%d k3=%d rect=%ld,%ld,%ld,%ld\n", has[0], has[1], has[2], has[3], u[3].left, u[3].top, u[3].right, u[3].bottom);
    }
    zo_clear();
    UnregisterClassW(L"KeainieZOrder", GetModuleHandleW(NULL));
}
