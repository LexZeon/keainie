/* SPDX-License-Identifier: MIT
 * 单字节版的取菜单项（GetMenuItemInfoA、GetMenuStringA）：字换成代码页的字节，答多长、缓冲不够时怎么截；
 * 再问一种常见用法：先读类型，加上 MFT_SEPARATOR 写回去。
 * window.c 在 main 前包含这个文件，调 probe_menua()。只问公开接口。 */

static void ma_text(const char *text, int size)
{
    int i;
    for (i = 0; i < size; i++) { if ((unsigned char)text[i] == 0xcc) printf("."); else if (text[i] >= 0x20 && text[i] < 0x7f) printf("%c", text[i]); else printf("<%02x>", (unsigned char)text[i]); }
}

static void ma_info(const char *name, HMENU menu, UINT which, UINT mask, UINT cch, BOOL buffer)
{
    MENUITEMINFOA info; char text[16]; BOOL ok;
    memset(&info, 0, sizeof info); memset(text, 0xcc, sizeof text);
    info.cbSize = sizeof info; info.fMask = mask; info.cch = cch; info.dwTypeData = buffer ? text : NULL;
    SetLastError(0xdead); ok = GetMenuItemInfoA(menu, which, TRUE, &info);
    printf("Window/menua_%s\tok=%d error=%lu type=%x state=%x id=%u cch=%u data=%s text=", name, ok, ok ? 0ul : GetLastError(), info.fType, info.fState, info.wID, info.cch,
           info.dwTypeData == NULL ? "0" : info.dwTypeData == text ? "same" : "other");
    ma_text(text, sizeof text); printf("\n");
}

static void ma_wide(const char *name, HMENU menu, UINT which, UINT mask, UINT cch, BOOL buffer)
{
    MENUITEMINFOW info; WCHAR text[16]; BOOL ok; int i;
    memset(&info, 0, sizeof info); for (i = 0; i < 16; i++) text[i] = 0x2e;
    info.cbSize = sizeof info; info.fMask = mask; info.cch = cch; info.dwTypeData = buffer ? text : NULL;
    SetLastError(0xdead); ok = GetMenuItemInfoW(menu, which, TRUE, &info);
    printf("Window/menua_wide_%s\tok=%d error=%lu type=%x cch=%u data=%s text=", name, ok, ok ? 0ul : GetLastError(), info.fType, info.cch,
           info.dwTypeData == NULL ? "0" : info.dwTypeData == text ? "same" : "other");
    for (i = 0; i < 16; i++) if (text[i] >= 0x20 && text[i] < 0x7f) printf("%c", text[i]); else printf("<%x>", text[i]);
    printf("\n");
}

static void ma_string(const char *name, HMENU menu, UINT which, int count, BOOL buffer)
{
    char text[16]; int ret;
    memset(text, 0xcc, sizeof text); ret = GetMenuStringA(menu, which, buffer ? text : NULL, count, MF_BYPOSITION);
    printf("Window/menua_%s\tret=%d text=", name, ret); ma_text(text, sizeof text); printf("\n");
}

static void ma_kind(const char *name, HMENU menu, UINT which, UINT kind)
{
    MENUITEMINFOA info; WCHAR wide[16]; MENUITEMINFOW back; BOOL got, set; RECT r;
    memset(&info, 0, sizeof info); info.cbSize = sizeof info; info.fMask = MIIM_FTYPE;
    got = GetMenuItemInfoA(menu, which, TRUE, &info); info.fType |= kind; set = SetMenuItemInfoA(menu, which, TRUE, &info);
    memset(&back, 0, sizeof back); memset(wide, 0, sizeof wide);
    back.cbSize = sizeof back; back.fMask = MIIM_FTYPE | MIIM_STRING | MIIM_STATE; back.dwTypeData = wide; back.cch = 16;
    GetMenuItemInfoW(menu, which, TRUE, &back); r.top = r.bottom = 0; GetMenuItemRect(NULL, menu, which, &r);
    printf("Window/menua_%s\tgot=%d set=%d type=%x state=%x cch=%u first=%x state=%x\n", name, got, set, back.fType, back.fState, back.cch, wide[0], GetMenuState(menu, which, MF_BYPOSITION));
}

/* 用 InsertMenuItem 插的分隔条是什么状态，再单独改状态、改回普通的项 */
static void ma_line_state(HMENU menu)
{
    MENUITEMINFOW info; int i;
    memset(&info, 0, sizeof info); info.cbSize = sizeof info;
    printf("Window/menua_line_state\t");
    for (i = 0; i < 6; i++) {
        info.fType = i == 5 ? MFT_STRING : MFT_SEPARATOR; info.fState = i == 1 ? MFS_CHECKED : 0; info.wID = 300 + i;
        info.fMask = i == 0 ? MIIM_FTYPE | MIIM_ID : i == 1 ? MIIM_FTYPE | MIIM_ID | MIIM_STATE : i == 2 ? MIIM_TYPE | MIIM_STATE : i == 3 ? MIIM_STATE : MIIM_FTYPE;
        if (i < 3) InsertMenuItemW(menu, 0, TRUE, &info); else SetMenuItemInfoW(menu, 0, TRUE, &info);
        printf("%d=%x ", i, GetMenuState(menu, 0, MF_BYPOSITION));
    }
    EnableMenuItem(menu, 1, MF_BYPOSITION | MF_ENABLED); printf("enabled=%x\n", GetMenuState(menu, 1, MF_BYPOSITION));
}

static void probe_menua(void)
{
    HMENU menu = CreatePopupMenu(), sub = CreatePopupMenu();
    AppendMenuW(sub, MF_STRING, 7, L"x");
    AppendMenuW(menu, MF_STRING, 100, L"Open\tCtrl+O");
    AppendMenuW(menu, MF_STRING | MF_CHECKED, 101, L"a\x4e2d\x00e9z");
    AppendMenuW(menu, MF_SEPARATOR, 0, NULL);
    AppendMenuW(menu, MF_POPUP, (UINT_PTR)sub, L"More");
    AppendMenuW(menu, MF_OWNERDRAW, 102, (LPCWSTR)0x1234);
    AppendMenuW(menu, MF_STRING | MF_GRAYED, 103, L"-");
    AppendMenuW(menu, MF_STRING, 104, L"");
    ma_info("full", menu, 0, MIIM_STRING | MIIM_FTYPE | MIIM_ID | MIIM_STATE, 16, TRUE);
    ma_info("type", menu, 0, MIIM_TYPE, 16, TRUE);
    ma_info("exact", menu, 0, MIIM_STRING, 11, TRUE);
    ma_info("cut", menu, 0, MIIM_STRING, 5, TRUE);
    ma_info("one", menu, 0, MIIM_STRING, 1, TRUE);
    ma_info("none", menu, 0, MIIM_STRING, 0, TRUE);
    ma_info("ask", menu, 0, MIIM_STRING, 0, FALSE);
    ma_info("ask_room", menu, 0, MIIM_STRING, 16, FALSE);
    ma_info("other_letters", menu, 1, MIIM_STRING | MIIM_STATE, 16, TRUE);
    ma_info("other_letters_cut", menu, 1, MIIM_STRING, 3, TRUE);
    ma_info("other_letters_ask", menu, 1, MIIM_STRING, 0, FALSE);
    ma_info("line", menu, 2, MIIM_STRING | MIIM_FTYPE | MIIM_ID | MIIM_STATE, 16, TRUE);
    ma_info("line_type", menu, 2, MIIM_TYPE, 16, TRUE);
    ma_info("popup", menu, 3, MIIM_STRING | MIIM_FTYPE | MIIM_STATE, 16, TRUE);
    ma_info("drawn", menu, 4, MIIM_FTYPE | MIIM_STRING | MIIM_ID, 16, TRUE);
    ma_info("empty", menu, 6, MIIM_STRING, 16, TRUE);
    ma_info("kind_only", menu, 0, MIIM_FTYPE | MIIM_ID, 16, TRUE);
    ma_info("missing", menu, 40, MIIM_STRING, 16, TRUE);
    ma_info("no_menu", (HMENU)0x1234, 0, MIIM_STRING, 16, TRUE);
    ma_string("str", menu, 0, 16, TRUE); ma_string("str_cut", menu, 0, 5, TRUE); ma_string("str_zero", menu, 0, 0, TRUE);
    ma_string("str_ask", menu, 0, 0, FALSE); ma_string("str_other", menu, 1, 16, TRUE); ma_string("str_other_cut", menu, 1, 3, TRUE);
    ma_string("str_line", menu, 2, 16, TRUE); ma_string("str_missing", menu, 40, 16, TRUE);
    ma_kind("to_line", menu, 5, MFT_SEPARATOR); ma_kind("text_to_line", menu, 0, MFT_SEPARATOR); ma_kind("to_radio", menu, 1, MFT_RADIOCHECK);
    ma_info("after_line", menu, 5, MIIM_STRING | MIIM_FTYPE | MIIM_STATE, 16, TRUE);
    ModifyMenuW(menu, 0, MF_BYPOSITION | MF_STRING, 100, L"Open\tCtrl+O");
    ma_wide("full", menu, 0, MIIM_STRING, 16, TRUE); ma_wide("type", menu, 0, MIIM_TYPE, 16, TRUE); ma_wide("exact", menu, 0, MIIM_STRING, 11, TRUE);
    ma_wide("cut", menu, 0, MIIM_STRING, 5, TRUE); ma_wide("one", menu, 0, MIIM_STRING, 1, TRUE); ma_wide("none", menu, 0, MIIM_STRING, 0, TRUE);
    ma_wide("ask", menu, 0, MIIM_STRING, 0, FALSE); ma_wide("ask_room", menu, 0, MIIM_STRING, 16, FALSE);
    ma_wide("line", menu, 2, MIIM_STRING | MIIM_FTYPE, 16, TRUE); ma_wide("line_type", menu, 2, MIIM_TYPE, 16, TRUE); ma_wide("line_type_ask", menu, 2, MIIM_TYPE, 0, FALSE);
    ma_wide("drawn_type", menu, 4, MIIM_TYPE, 16, TRUE); ma_wide("popup_type", menu, 3, MIIM_TYPE, 16, TRUE); ma_wide("missing", menu, 40, MIIM_STRING, 16, TRUE);
    ma_wide("no_menu", (HMENU)0x1234, 0, MIIM_STRING, 16, TRUE);
    ma_line_state(menu);
    DestroyMenu(menu);
}
