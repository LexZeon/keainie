/* SPDX-License-Identifier: MIT
 * 菜单里的图是普通位图（LoadBitmap、CreateCompatibleBitmap、CreateBitmap 来的，不是 DIB section）时画成什么样（文档「Visual Style Menus」：
 * 只有 32 位的 DIB section 才照 alpha 混；「SetMenuItemBitmaps」「AppendMenuW」的 MF_BITMAP）：当勾选图、hbmpItem、整项是图、菜单栏上的图，
 * 新样式、旧样式、灰的。用 w_poplook.h、w_menumark.h、w_barpic.h 的；window.c 在 probe_ended() 以后调 probe_ddbpic()。 */
static HBITMAP dd_picture(int kind)
{
    static DWORD bits[16 * 16];
    HDC screen = GetDC(NULL), mem;
    HBITMAP made = NULL, old;
    BITMAPINFO b = {0};
    int i;
    b.bmiHeader.biSize = sizeof(b.bmiHeader); b.bmiHeader.biWidth = b.bmiHeader.biHeight = 16; b.bmiHeader.biPlanes = 1; b.bmiHeader.biBitCount = 24;
    if (kind == 0) { /* 自己用 GDI 画的 */
        RECT r = {0, 0, 16, 16};
        HBRUSH blue = CreateSolidBrush(RGB(0, 0, 255));
        made = CreateCompatibleBitmap(screen, 16, 16); mem = CreateCompatibleDC(screen); old = SelectObject(mem, made);
        FillRect(mem, &r, blue); SelectObject(mem, old); DeleteDC(mem); DeleteObject(blue);
    } else if (kind == 2) { /* 24 位的 DIB section：也没有 alpha */
        BYTE *p;
        made = CreateDIBSection(NULL, &b, DIB_RGB_COLORS, (void **)&p, NULL, 0);
        for (i = 0; i < 256; i++) p[i * 3] = 255;
    } else { /* 程序自己给 32 位的点，最高字节是一半（是 0、是满的，24 位的文件用 LoadImage 载入的，答案都一样） */
        for (i = 0; i < 256; i++) bits[i] = 0x800000ff;
        made = CreateBitmap(16, 16, 1, 32, bits);
    }
    ReleaseDC(NULL, screen);
    return made;
}

static void probe_ddbpic(void)
{
    static const char *kinds[] = {"drawn", "half", "dib24"};
    HBITMAP p;
    HMENU m, bar;
    HWND w;
    char name[60];
    int k;
    for (k = 0; k < 3; k++) {
        p = dd_picture(k); pl_open(); pl_colored = 1; pl_ink = 1;
#define DD_SHOW(what) (sprintf(name, "ddb_%s_%s", kinds[k], what), pl_show(name, m, NULL, NULL))
        m = CreatePopupMenu(); AppendMenuW(m, MF_STRING | MF_CHECKED, 1, L"HHHH"); mk_marks(m, 0, NULL, p); DD_SHOW("checked"); EnableMenuItem(m, 0, MF_BYPOSITION | MF_GRAYED); DD_SHOW("checked_gray"); DestroyMenu(m);
        m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); pl_with(m, 0, p); DD_SHOW("item"); EnableMenuItem(m, 0, MF_BYPOSITION | MF_GRAYED); DD_SHOW("item_gray"); DestroyMenu(m);
        m = CreatePopupMenu(); AppendMenuW(m, MF_STRING, 1, L"HHHH"); pl_with(m, 0, p); AppendMenuW(m, MF_OWNERDRAW, 9, PL_SIZE(5, 9)); DD_SHOW("item_old"); EnableMenuItem(m, 0, MF_BYPOSITION | MF_GRAYED); DD_SHOW("item_old_gray"); DestroyMenu(m);
        m = CreatePopupMenu(); AppendMenuW(m, MF_STRING | MF_CHECKED, 1, L"HHHH"); mk_marks(m, 0, NULL, p); AppendMenuW(m, MF_OWNERDRAW, 9, PL_SIZE(5, 9)); DD_SHOW("checked_old"); EnableMenuItem(m, 0, MF_BYPOSITION | MF_GRAYED); DD_SHOW("checked_old_gray"); DestroyMenu(m);
        m = CreatePopupMenu(); AppendMenuW(m, MF_BITMAP, 1, (LPCWSTR)p); DD_SHOW("alone"); DestroyMenu(m);
        pl_colored = pl_ink = 0; DestroyWindow(pl_window); bar_pump(20);
        bp_bar = bar = CreateMenu(); AppendMenuW(bar, MF_BITMAP, 1, (LPCWSTR)p); AppendMenuW(bar, MF_STRING, 2, L"HHHH");
        mt_text[0] = 0; w = bp_open(bar); SetCursorPos(5, 5); bar_pump(50); bp_item(w, bar, 0, 0, 0); EnableMenuItem(bar, 0, MF_BYPOSITION | MF_GRAYED); DrawMenuBar(w); bar_pump(50); bp_item(w, bar, 0, 0, 0);
        printf("Window/ddbbar_%s\t%s\n", kinds[k], mt_text); mt_text[0] = 0; DestroyWindow(w); bar_pump(20); DeleteObject(p);
    }
    /* 旧样式里灰的那一项，第 11 行：图左右两边、深浅不一样的图是什么颜色 */
    for (k = 0; k < 8; k++) {
        static const DWORD colors[] = {0x0000ff, 0x0000ff, 0x0000ff, 0x0000ff, 0x0000ff, 0x808080, 0xffff00, 0xffffff};
        static const int spots[] = {18, 19, 20, 34, 35, 25, 25, 25};
        static DWORD bits[16 * 16];
        int i;
        for (i = 0; i < 256; i++) bits[i] = colors[k];
        p = CreateBitmap(16, 16, 1, 32, bits); pl_open(); m = CreatePopupMenu(); AppendMenuW(m, MF_STRING | MF_GRAYED, 1, L" "); pl_with(m, 0, p); AppendMenuW(m, MF_OWNERDRAW, 9, PL_SIZE(5, 9));
        pl_ink = 7; pl_spot = spots[k]; sprintf(name, "ddb_old_gray_%06lx_at_%d", colors[k], spots[k]); pl_show(name, m, NULL, NULL); pl_ink = 0;
        DestroyMenu(m); DestroyWindow(pl_window); DeleteObject(p); bar_pump(20);
    }
}
