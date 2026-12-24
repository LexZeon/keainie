/* SPDX-License-Identifier: MIT
 * 菜单项里的图（MIIM_BITMAP、MF_BITMAP，文档「MENUITEMINFOW」的 hbmpItem）：项多大、图和字画在哪、灰的项、带 alpha 的、
 * 系统菜单上的四个小图。用 w_poplook.h 的 pl_open、pl_show，window.c 在 probe_poplook() 以后调 probe_poppic()。 */
/* 32 位的图：每个点都是 `color`（最高字节是 alpha） */
static HBITMAP pl_picture(int w, int h, DWORD color, int bits)
{
    BITMAPINFO b = {0};
    BYTE *p;
    HBITMAP made;
    int i;
    b.bmiHeader.biSize = sizeof(b.bmiHeader); b.bmiHeader.biWidth = w; b.bmiHeader.biHeight = h; b.bmiHeader.biPlanes = 1; b.bmiHeader.biBitCount = bits;
    made = CreateDIBSection(NULL, &b, DIB_RGB_COLORS, (void **)&p, NULL, 0);
    if (bits == 32) for (i = 0; i < w * h; i++) ((DWORD *)p)[i] = color;
    else memset(p, (int)(color & 0xff), (size_t)(((w * bits + 31) / 32) * 4 * h));
    return made;
}

static void pl_with(HMENU m, int at, HBITMAP p)
{
    MENUITEMINFOW i = {0};
    i.cbSize = sizeof(i); i.fMask = MIIM_BITMAP; i.hbmpItem = p; SetMenuItemInfoW(m, at, TRUE, &i);
}

/* 图摆在哪：先看多大，再看画在哪（图是蓝的，字是黑的） */
static void probe_poppic(void)
{
    static const struct { const char *name; int w, h; DWORD color; int bits; } kinds[] = {
        {"16", 16, 16, 0xff0000ff, 32}, {"24", 24, 24, 0xff0000ff, 32}, {"30x40", 30, 40, 0xff0000ff, 32}, {"8", 8, 8, 0xff0000ff, 32},
        {"alpha", 16, 16, 0x80000080, 32}, {"clear", 16, 16, 0x00000000, 32}, {"no_alpha", 16, 16, 0x000000ff, 32}, {"24bit", 16, 16, 0x40, 24}};
    MENUINFO mi = {0};
    char name[60];
    int k, step;
    pl_open(); pl_colored = 1;
    mi.cbSize = sizeof(mi); mi.fMask = MIM_STYLE;
    for (k = 0; k < 8; k++) {
        HBITMAP p = pl_picture(kinds[k].w, kinds[k].h, kinds[k].color, kinds[k].bits);
        for (step = 0; step < (k == 2 ? 6 : 1); step++) {
            HMENU m = CreatePopupMenu();
            AppendMenuW(m, MF_STRING, 1, L"HHHH"); pl_with(m, 0, p);
            if (step == 1) AppendMenuW(m, MF_STRING, 2, L"HHHH");
            if (step == 2) CheckMenuItem(m, 0, MF_BYPOSITION | MF_CHECKED);
            if (step == 3) { AppendMenuW(m, MF_STRING | MF_CHECKED, 2, L"HHHH"); }
            if (step == 4) { mi.dwStyle = MNS_CHECKORBMP; SetMenuInfo(m, &mi); AppendMenuW(m, MF_STRING | MF_CHECKED, 2, L"HHHH"); }
            if (step == 5) { mi.dwStyle = MNS_NOCHECK; SetMenuInfo(m, &mi); AppendMenuW(m, MF_STRING, 2, L"HHHH\tHH"); }
            sprintf(name, "pic_%s_%d", kinds[k].name, step); pl_ink = 0; pl_show(name, m, L"HHHH", step == 5 ? L"HH" : NULL);
            sprintf(name, "pic_%s_%d_ink", kinds[k].name, step); pl_ink = 1; pl_show(name, m, NULL, NULL);
            DestroyMenu(m);
        }
        DeleteObject(p);
    }
    /* 旧样式里的图、灰的、选中的、没有字的、菜单栏上的图 */
    {
        HBITMAP p = pl_picture(16, 16, 0xff0000ff, 32);
        HMENU m = CreatePopupMenu();
        AppendMenuW(m, MF_STRING, 1, L"HHHH"); pl_with(m, 0, p); AppendMenuW(m, MF_OWNERDRAW, 2, PL_SIZE(5, 9));
        pl_ink = 0; pl_show("pic_classic", m, L"HHHH", NULL); pl_ink = 1; pl_show("pic_classic_ink", m, NULL, NULL); DestroyMenu(m);
        m = CreatePopupMenu(); AppendMenuW(m, MF_STRING | MF_GRAYED, 1, L"HHHH"); pl_with(m, 0, p); pl_show("pic_gray_ink", m, NULL, NULL); DestroyMenu(m);
        m = CreatePopupMenu(); AppendMenuW(m, MF_BITMAP, 1, (LPCWSTR)p); pl_ink = 0; pl_show("pic_alone", m, NULL, NULL); pl_ink = 1; pl_show("pic_alone_ink", m, NULL, NULL); DestroyMenu(m);
        m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); pl_with(m, 0, HBMMENU_POPUP_CLOSE); pl_ink = 0; pl_show("pic_close", m, L"HHHH", NULL); pl_ink = 1; pl_show("pic_close_ink", m, NULL, NULL); DestroyMenu(m);
        DeleteObject(p);
    }
    /* 比左边那一栏窄的图靠哪边；没有字的图和带字的在一起；带快捷键的 */
    {
        HBITMAP small = pl_picture(8, 8, 0xff0000ff, 32), wide = pl_picture(24, 24, 0xff0000ff, 32);
        HMENU m = CreatePopupMenu();
        AppendMenuW(m, MF_STRING, 1, L"HHHH"); pl_with(m, 0, small); AppendMenuW(m, MF_STRING, 2, L"HHHH"); pl_with(m, 1, wide);
        pl_ink = 0; pl_show("pic_narrow", m, L"HHHH", NULL); pl_ink = 1; pl_show("pic_narrow_ink", m, NULL, NULL); DestroyMenu(m);
        m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); pl_with(m, 0, small); AppendMenuW(m, MF_STRING, 2, L"HHHH");
        pl_ink = 0; pl_show("pic_narrow_plain", m, L"HHHH", NULL); pl_ink = 1; pl_show("pic_narrow_plain_ink", m, NULL, NULL); DestroyMenu(m);
        m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH\tHH"); pl_with(m, 0, wide);
        pl_ink = 0; pl_show("pic_key", m, L"HHHH", L"HH"); pl_ink = 1; pl_show("pic_key_ink", m, NULL, NULL); DestroyMenu(m);
        m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); pl_with(m, 0, wide); AppendMenuW(m, MF_STRING, 2, L" \tHH"); pl_with(m, 1, small);
        pl_ink = 1; pl_show("pic_key_left_ink", m, NULL, NULL); AppendMenuW(m, MF_STRING, 3, L"H"); pl_show("pic_key_left_plain_ink", m, NULL, NULL); DestroyMenu(m);
        m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHHHHHH"); pl_with(m, 0, wide); AppendMenuW(m, MF_STRING, 2, L"H");
        pl_ink = 0; pl_show("pic_long", m, L"HHHHHHHH", NULL); DestroyMenu(m);
        m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L" "); pl_with(m, 0, HBMMENU_POPUP_CLOSE); AppendMenuW(m, MF_STRING, 2, L" ");
        pl_ink = 6; pl_show("glyph_plain", m, NULL, NULL); DestroyMenu(m);
        m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L" "); pl_with(m, 0, HBMMENU_POPUP_CLOSE); AppendMenuW(m, MF_OWNERDRAW, 2, PL_SIZE(5, 9));
        pl_ink = 0; pl_show("glyph_old_size", m, L" ", NULL); DestroyMenu(m);
        DeleteObject(small); DeleteObject(wide);
    }
    /* 系统菜单上的四个小图，亮的、灰的；灰的项的图是什么颜色 */
    for (k = 0; k < 4; k++) for (step = 0; step < 2; step++) {
        static const char *glyph[] = {"close", "restore", "max", "min"};
        HMENU m = CreatePopupMenu();
        AppendMenuW(m, step ? MF_STRING | MF_GRAYED : MF_STRING, 1, L" "); pl_with(m, 0, (HBITMAP)(ULONG_PTR)(8 + k));
        sprintf(name, "glyph_%s%s", glyph[k], step ? "_gray" : ""); pl_ink = 6; pl_show(name, m, NULL, NULL);
        DestroyMenu(m);
    }
    for (k = 0; k < 7; k++) for (step = 0; step < (k ? 1 : 2); step++) {
        static const DWORD colors[] = {0xffff0000, 0xff00ff00, 0xff0000ff, 0xffffffff, 0xff000000, 0x80000000, 0x80800000};
        HBITMAP p = pl_picture(16, 16, colors[k], 32);
        HMENU m = CreatePopupMenu();
        AppendMenuW(m, MF_STRING | MF_GRAYED, 1, L" "); pl_with(m, 0, p); if (step) AppendMenuW(m, MF_OWNERDRAW, 2, PL_SIZE(5, 9));
        sprintf(name, "pic_gray_%08lx%s", colors[k], step ? "_old" : ""); pl_ink = 7; pl_spot = step ? 27 : 14; pl_show(name, m, NULL, NULL);
        DestroyMenu(m); DeleteObject(p);
    }
    pl_ink = pl_colored = 0; DestroyWindow(pl_window);
}
