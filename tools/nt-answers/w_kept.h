/* SPDX-License-Identifier: MIT
 * 滚动条的数没变时，SetScrollInfo 还藏不藏、显不显示（文档「SetScrollInfo」只说用不着就藏）：树控件在 WM_SIZE 里先 SetScrollInfo、
 * 再 ShowScrollBar，藏了再显示、显示了再藏就没完没了。用 w_scroll.h 的 sw_*；window.c 包含在它后面，调 probe_kept()。 */
static HWND kp_win;
static void kp_set(const char *id, UINT mask, int min, int max, UINT page, int pos)
{
    char head[32];
    sw_start();
    snprintf(head, sizeof head, "ret=%d", sw_set(kp_win, SB_VERT, mask, min, max, page, pos, TRUE));
    sw_line(id, head, kp_win, SB_VERT);
}
static void kp_show(BOOL on) { ShowScrollBar(kp_win, SB_VERT, on); }

static void probe_kept(void)
{
    HWND top;
    top = CreateWindowExW(0, L"KeainieScroll", L"top", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 30, 30, 360, 280, NULL, NULL, GetModuleHandleW(NULL), NULL);
    kp_win = CreateWindowExW(0, L"KeainieScroll", L"", WS_CHILD | WS_VISIBLE, 0, 160, 200, 80, top, NULL, GetModuleHandleW(NULL), NULL);
    /* 用不着的 */
    kp_set("kept_fits", SIF_RANGE | SIF_PAGE | SIF_POS, 0, 2, 3, 0);
    kp_show(TRUE); kp_set("kept_fits_same", SIF_RANGE | SIF_PAGE | SIF_POS, 0, 2, 3, 0);
    kp_show(TRUE); kp_set("kept_fits_pos", SIF_POS, 0, 0, 0, 1);
    kp_show(TRUE); kp_set("kept_fits_page", SIF_PAGE, 0, 0, 3, 0);
    kp_show(TRUE); kp_set("kept_fits_range", SIF_RANGE, 0, 2, 0, 0);
    kp_show(TRUE); kp_set("kept_fits_page_clamped", SIF_PAGE, 0, 0, 7, 0);
    kp_show(TRUE); kp_set("kept_fits_page_small", SIF_RANGE | SIF_PAGE, 0, 1, 2, 0);
    kp_show(TRUE); sw_start(); SetScrollPos(kp_win, SB_VERT, 0, TRUE); sw_line("kept_fits_setpos", "-", kp_win, SB_VERT);
    kp_show(TRUE); sw_start(); SetScrollRange(kp_win, SB_VERT, 0, 1, TRUE); sw_line("kept_fits_setrange", "-", kp_win, SB_VERT);
    kp_show(TRUE); sw_start(); SetScrollRange(kp_win, SB_VERT, 0, 0, TRUE); sw_line("kept_setrange_zero", "-", kp_win, SB_VERT);
    kp_show(TRUE); sw_start(); SetScrollRange(kp_win, SB_VERT, 0, 0, TRUE); sw_line("kept_setrange_zero_same", "-", kp_win, SB_VERT);
    /* 用得着、被藏起来了的 */
    kp_show(FALSE); kp_set("kept_needed", SIF_RANGE | SIF_PAGE | SIF_POS, 0, 99, 10, 5);
    kp_show(FALSE); kp_set("kept_needed_same", SIF_RANGE | SIF_PAGE | SIF_POS, 0, 99, 10, 5);
    kp_show(FALSE); kp_set("kept_needed_pos", SIF_POS, 0, 0, 0, 6);
    kp_show(FALSE); kp_set("kept_needed_pos_same", SIF_POS, 0, 0, 0, 6);
    kp_show(FALSE); kp_set("kept_needed_page", SIF_PAGE, 0, 0, 10, 0);
    kp_show(FALSE); kp_set("kept_needed_page_other", SIF_PAGE, 0, 0, 11, 0);
    kp_show(FALSE); sw_start(); SetScrollPos(kp_win, SB_VERT, 7, TRUE); sw_line("kept_needed_setpos", "-", kp_win, SB_VERT);
    kp_show(FALSE); sw_start(); SetScrollRange(kp_win, SB_VERT, 0, 99, TRUE); sw_line("kept_needed_setrange", "-", kp_win, SB_VERT);
    /* 先带 SIF_DISABLENOSCROLL 变灰，再不带它、数一样 */
    kp_show(TRUE); kp_set("kept_gray", SIF_RANGE | SIF_PAGE | SIF_DISABLENOSCROLL, 0, 9, 10, 0);
    kp_set("kept_gray_same", SIF_RANGE | SIF_PAGE, 0, 9, 10, 0);
    kp_show(TRUE); kp_set("kept_gray_again", SIF_RANGE | SIF_PAGE | SIF_DISABLENOSCROLL, 0, 9, 10, 0);
    kp_show(FALSE); kp_set("kept_gray_hidden", SIF_RANGE | SIF_PAGE | SIF_DISABLENOSCROLL, 0, 9, 10, 0);
    kp_show(FALSE); kp_set("kept_gray_hidden_other", SIF_RANGE | SIF_PAGE | SIF_DISABLENOSCROLL, 0, 8, 9, 0);
    DestroyWindow(top);
    /* 只给范围的，换一个新窗口（上面 SetScrollRange 那一下只改了样式位、没重摆，后面几行带着它） */
    top = CreateWindowExW(0, L"KeainieScroll", L"top", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 30, 30, 360, 280, NULL, NULL, GetModuleHandleW(NULL), NULL);
    kp_win = CreateWindowExW(0, L"KeainieScroll", L"", WS_CHILD | WS_VISIBLE, 0, 160, 200, 80, top, NULL, GetModuleHandleW(NULL), NULL);
    kp_set("kept_b_first", SIF_RANGE | SIF_PAGE | SIF_POS, 0, 99, 10, 5);
    kp_show(FALSE); kp_set("kept_b_range", SIF_RANGE, 0, 99, 0, 0);
    kp_show(FALSE); kp_set("kept_b_range_other", SIF_RANGE, 0, 98, 0, 0);
    kp_set("kept_b_zero", SIF_RANGE, 0, 0, 0, 0);
    kp_show(TRUE); kp_set("kept_b_zero_same", SIF_RANGE, 0, 0, 0, 0);
    kp_show(TRUE); kp_set("kept_b_zero_all", SIF_RANGE | SIF_PAGE | SIF_POS, 0, 0, 1, 0);
    kp_show(TRUE); kp_set("kept_b_zero_page", SIF_PAGE, 0, 0, 1, 0);
    kp_show(TRUE); kp_set("kept_b_gray", SIF_RANGE | SIF_PAGE | SIF_DISABLENOSCROLL, 0, 9, 10, 0);
    kp_set("kept_b_gray_same", SIF_RANGE | SIF_PAGE, 0, 9, 10, 0);
    kp_show(FALSE); kp_set("kept_b_gray_needed", SIF_RANGE | SIF_PAGE | SIF_DISABLENOSCROLL, 0, 20, 10, 0);
    kp_show(FALSE); kp_set("kept_b_nothing", 0, 0, 0, 0, 0);
    kp_show(FALSE); kp_set("kept_b_flag_only", SIF_DISABLENOSCROLL, 0, 0, 0, 0);
    DestroyWindow(top);
}
