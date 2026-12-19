/* SPDX-License-Identifier: MIT
 * 菜单和快捷键表（ADR 0310；文档「CreateMenu」「CreatePopupMenu」「InsertMenuItemW」「AppendMenuW」「GetMenuItemCount」
 * 「GetMenuItemID」「GetSubMenu」「GetMenuItemInfoW」「GetMenuState」「CheckMenuItem」「EnableMenuItem」「RemoveMenu」「DeleteMenu」
 * 「DestroyMenu」「IsMenu」「SetMenu」「GetMenu」「DestroyWindow」「CreateAcceleratorTableW」「CopyAcceleratorTableW」「DestroyAcceleratorTable」）。
 * 7-Zip 的 7zFM、SumatraPDF 在底座上都卡在建菜单、快捷键表上（ADR 0305、0308）。
 * menu_create*：建出来是不是菜单、几项；menu_build*：插四项（字、字、分隔线、子菜单）以后每项的 ID、子菜单；
 * menu_info*：GetMenuItemInfoW 按位置、按命令问回来的；menu_state*：勾上、变灰前后 GetMenuState、两个调用答的旧状态；
 * menu_remove*：RemoveMenu、DeleteMenu 以后剩几项、子菜单还在不在；menu_window*：挂到窗口上，客户区少多高、GetMenu、毁窗口以后菜单还在不在；
 * menu_destroy*：毁两次；accel_*：快捷键表建、复制、毁。错误码先设成 0xdead 再看。
 * window.c 在 main 前包含这个文件，probe_default() 以后调 probe_menu()。 */

static LRESULT CALLBACK menu_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    return DefWindowProcW(w, m, wp, lp);
}

static void menu_item_line(const char *name, HMENU menu, UINT which, BOOL by_position)
{
    MENUITEMINFOW info;
    WCHAR text[32];
    char ascii[32], id[16];
    int i;
    BOOL ok;
    memset(&info, 0, sizeof(info));
    memset(text, 0, sizeof(text));
    info.cbSize = sizeof(info);
    info.fMask = MIIM_STRING | MIIM_ID | MIIM_STATE | MIIM_FTYPE | MIIM_SUBMENU;
    info.dwTypeData = text;
    info.cch = 32;
    SetLastError(0xdead);
    ok = GetMenuItemInfoW(menu, which, by_position, &info);
    for (i = 0; i < 31 && text[i]; i++)
        ascii[i] = text[i] < 128 ? (char)text[i] : '?';
    ascii[i] = 0;
    /* 带子菜单的那一项，ID 是子菜单的句柄（第二遍：每次运行不一样），只记是不是 */
    if (info.hSubMenu && info.wID == (UINT)(UINT_PTR)info.hSubMenu)
        snprintf(id, sizeof(id), "sub");
    else
        snprintf(id, sizeof(id), "%u", info.wID);
    printf("Window/%s\tok=%d error=%lx id=%s type=%x state=%x sub=%d cch=%u text=%s\n", name, ok,
           ok ? 0ul : (unsigned long)GetLastError(), id, info.fType, info.fState, info.hSubMenu != NULL, info.cch, ascii);
}

static void probe_menu(void)
{
    HMENU bar, popup, sub, other;
    MENUITEMINFOW info;
    WNDCLASSW wc;
    HWND w;
    RECT before, after;
    ACCEL keys[3] = {{FVIRTKEY | FCONTROL, 'O', 101}, {FVIRTKEY, VK_F5, 102}, {FALT, 'x', 103}}, copy[3];
    HACCEL accel;
    int n, k, v[8];
    WCHAR name[] = L"&File";

    /* 有副作用的调用不放进 printf 的参数里：参数按什么次序求值没有规定（第一遍就是从右往左，计数在插项以前取的） */
    SetLastError(0xdead);
    bar = CreateMenu();
    popup = CreatePopupMenu();
    v[0] = IsMenu(bar);
    v[1] = IsMenu(popup);
    v[2] = GetMenuItemCount(bar);
    v[3] = GetMenuItemCount(popup);
    v[4] = (int)GetLastError();
    printf("Window/menu_create\tbar=%d popup=%d is=%d,%d count=%d,%d same=%d error=%lx\n", bar != NULL, popup != NULL, v[0], v[1],
           v[2], v[3], bar == popup, (unsigned long)(DWORD)v[4]);
    SetLastError(0xdead);
    n = GetMenuItemCount((HMENU)(ULONG_PTR)0x1234);
    v[0] = (int)GetLastError();
    printf("Window/menu_create_bad\tis=%d,%d count=%d error=%lx\n", IsMenu(NULL), IsMenu((HMENU)(ULONG_PTR)0x1234), n,
           (unsigned long)(DWORD)v[0]);

    sub = CreatePopupMenu();
    AppendMenuW(sub, MF_STRING, 201, L"Inner");
    AppendMenuW(sub, MF_STRING, 202, L"Second");
    memset(&info, 0, sizeof(info));
    info.cbSize = sizeof(info);
    info.fMask = MIIM_STRING | MIIM_ID | MIIM_FTYPE;
    info.fType = MFT_STRING;
    info.wID = 100;
    info.dwTypeData = name;
    k = InsertMenuItemW(popup, 0, TRUE, &info);
    v[0] = AppendMenuW(popup, MF_STRING, 101, L"Open");
    v[1] = AppendMenuW(popup, MF_SEPARATOR, 0, NULL);
    v[2] = AppendMenuW(popup, MF_POPUP, (UINT_PTR)sub, L"Sub");
    printf("Window/menu_build\tinsert=%d append=%d,%d,%d count=%d ids=%d,%d,%d,%d sub=%d,%d,%d\n", k, v[0], v[1], v[2],
           GetMenuItemCount(popup), (int)GetMenuItemID(popup, 0), (int)GetMenuItemID(popup, 1), (int)GetMenuItemID(popup, 2),
           (int)GetMenuItemID(popup, 3), GetSubMenu(popup, 0) != NULL, GetSubMenu(popup, 3) == sub,
           GetMenuItemCount(GetSubMenu(popup, 3)));
    printf("Window/menu_build_far\tid=%d sub=%d\n", (int)GetMenuItemID(popup, 9), GetSubMenu(popup, 9) != NULL);
    /* 插在中间：位置 1 前面插一项，原来的往后挪 */
    AppendMenuW(bar, MF_POPUP, (UINT_PTR)popup, L"&File");
    k = InsertMenuW(popup, 1, MF_BYPOSITION | MF_STRING, 150, L"Middle");
    printf("Window/menu_build_middle\tinsert=%d count=%d ids=%d,%d,%d\n", k, GetMenuItemCount(popup), (int)GetMenuItemID(popup, 0),
           (int)GetMenuItemID(popup, 1), (int)GetMenuItemID(popup, 2));

    menu_item_line("menu_info_first", popup, 0, TRUE);
    menu_item_line("menu_info_command", popup, 101, FALSE);
    menu_item_line("menu_info_separator", popup, 3, TRUE);
    menu_item_line("menu_info_popup", popup, 4, TRUE);
    menu_item_line("menu_info_inner", popup, 202, FALSE);
    menu_item_line("menu_info_missing", popup, 999, FALSE);
    /* 只问要多长：dwTypeData 不给 */
    memset(&info, 0, sizeof(info));
    info.cbSize = sizeof(info);
    info.fMask = MIIM_STRING;
    k = GetMenuItemInfoW(popup, 0, TRUE, &info);
    printf("Window/menu_info_length\tok=%d cch=%u\n", k, info.cch);

    v[0] = (int)GetMenuState(popup, 101, MF_BYCOMMAND);
    v[1] = (int)CheckMenuItem(popup, 101, MF_BYCOMMAND | MF_CHECKED);
    v[2] = (int)CheckMenuItem(popup, 101, MF_BYCOMMAND | MF_CHECKED);
    v[3] = EnableMenuItem(popup, 101, MF_BYCOMMAND | MF_GRAYED);
    v[4] = EnableMenuItem(popup, 101, MF_BYCOMMAND | MF_GRAYED);
    v[5] = (int)GetMenuState(popup, 101, MF_BYCOMMAND);
    v[6] = (int)GetMenuState(popup, 4, MF_BYPOSITION);
    v[7] = (int)GetMenuState(popup, 999, MF_BYCOMMAND);
    printf("Window/menu_state\tbefore=%x check=%x again=%x gray=%x again=%x after=%x popup=%x missing=%x\n", v[0], v[1], v[2], v[3],
           v[4], v[5], v[6], v[7]);
    v[0] = (int)CheckMenuItem(popup, 101, MF_BYCOMMAND | MF_UNCHECKED);
    v[1] = EnableMenuItem(popup, 101, MF_BYCOMMAND | MF_ENABLED);
    v[2] = (int)GetMenuState(popup, 101, MF_BYCOMMAND);
    printf("Window/menu_state_uncheck\tcheck=%x enable=%x after=%x\n", v[0], v[1], v[2]);

    SetLastError(0xdead);
    k = RemoveMenu(popup, 1, MF_BYPOSITION);
    printf("Window/menu_remove\tremove=%d count=%d first_ids=%d,%d\n", k, GetMenuItemCount(popup), (int)GetMenuItemID(popup, 0),
           (int)GetMenuItemID(popup, 1));
    SetLastError(0xdead);
    k = DeleteMenu(popup, 999, MF_BYCOMMAND);
    v[0] = (int)GetLastError();
    printf("Window/menu_remove_missing\tdelete=%d error=%lx count=%d\n", k, (unsigned long)(DWORD)v[0], GetMenuItemCount(popup));
    other = CreatePopupMenu();
    AppendMenuW(other, MF_STRING, 301, L"Kept");
    AppendMenuW(popup, MF_POPUP, (UINT_PTR)other, L"Other");
    k = RemoveMenu(popup, GetMenuItemCount(popup) - 1, MF_BYPOSITION);
    n = DeleteMenu(popup, 3, MF_BYPOSITION); /* 子菜单那一项 */
    printf("Window/menu_remove_popup\tremove=%d kept=%d delete=%d destroyed=%d count=%d\n", k, IsMenu(other), n, !IsMenu(sub),
           GetMenuItemCount(popup));
    SetLastError(0xdead);
    k = DestroyMenu(other);
    n = DestroyMenu(other);
    v[0] = (int)GetLastError();
    printf("Window/menu_destroy\tfirst=%d second=%d error=%lx is=%d\n", k, n, (unsigned long)(DWORD)v[0], IsMenu(other));

    memset(&wc, 0, sizeof(wc));
    wc.lpfnWndProc = menu_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"keainie_menu";
    RegisterClassW(&wc);
    w = CreateWindowExW(0, L"keainie_menu", L"menu", WS_OVERLAPPEDWINDOW, 40, 40, 400, 300, NULL, NULL, wc.hInstance, NULL);
    GetClientRect(w, &before);
    k = SetMenu(w, bar);
    GetClientRect(w, &after);
    printf("Window/menu_window\tset=%d get=%d client_dh_is_cymenu=%d width_same=%d\n", k, GetMenu(w) == bar,
           (before.bottom - after.bottom) == GetSystemMetrics(SM_CYMENU), before.right == after.right);
    k = SetMenu(w, NULL);
    GetClientRect(w, &after);
    printf("Window/menu_window_off\tset=%d get=%d client_back=%d bar_kept=%d\n", k, GetMenu(w) != NULL, after.bottom == before.bottom,
           IsMenu(bar));
    SetMenu(w, bar);
    DestroyWindow(w);
    printf("Window/menu_window_destroyed\tbar=%d popup=%d\n", IsMenu(bar), IsMenu(popup));

    SetLastError(0xdead);
    accel = CreateAcceleratorTableW(keys, 3);
    n = CopyAcceleratorTableW(accel, NULL, 0);
    memset(copy, 0, sizeof(copy));
    k = CopyAcceleratorTableW(accel, copy, 2);
    v[0] = (int)GetLastError();
    printf("Window/accel_create\tmade=%d count=%d copied=%d first=%x,%x,%u second=%x,%x,%u error=%lx\n", accel != NULL, n, k,
           copy[0].fVirt, copy[0].key, copy[0].cmd, copy[1].fVirt, copy[1].key, copy[1].cmd, (unsigned long)(DWORD)v[0]);
    memset(copy, 0, sizeof(copy));
    k = CopyAcceleratorTableW(accel, copy, 3);
    printf("Window/accel_copy_all\tcopied=%d third=%x,%x,%u\n", k, copy[2].fVirt, copy[2].key, copy[2].cmd);
    SetLastError(0xdead);
    k = DestroyAcceleratorTable(accel);
    n = DestroyAcceleratorTable(accel);
    v[0] = (int)GetLastError();
    printf("Window/accel_destroy\tfirst=%d second=%d error=%lx\n", k, n, (unsigned long)(DWORD)v[0]);
    SetLastError(0xdead);
    accel = CreateAcceleratorTableW(keys, 0);
    v[0] = (int)GetLastError();
    printf("Window/accel_empty\tmade=%d error=%lx\n", accel != NULL, (unsigned long)(DWORD)v[0]);
}
