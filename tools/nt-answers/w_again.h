/* SPDX-License-Identifier: MIT
 * 前几批（w_async.h、w_sysmenu.h、w_outline.h）写完请人审，挑出来原来没问到的：一直睡、同步地等登记项、手动重置的事件、登记的线程没了、
 * 换着关句柄、纤程上排队的调用、三行高的图案、变灰的默认项、点阵字体的 ABC、比 2048 大的字。window.c 在 probe_outline() 以后调。 */
static HANDLE ag_go;
static HKEY ag_key;
static DWORD ag_result;

static DWORD CALLBACK ag_sleep(void *arg)
{
    (void)arg;
    SetEvent(ag_go);
    return SleepEx(INFINITE, TRUE);
}

static DWORD CALLBACK ag_notify(void *arg)
{
    SetEvent(ag_go);
    ag_result = RegNotifyChangeKeyValue(ag_key, FALSE, REG_NOTIFY_CHANGE_LAST_SET, arg, FALSE);
    return 0;
}

static DWORD CALLBACK ag_arm(void *arg)
{
    return RegNotifyChangeKeyValue(ag_key, FALSE, REG_NOTIFY_CHANGE_LAST_SET, arg, TRUE);
}

static DWORD CALLBACK ag_arm_free(void *arg)
{
    return RegNotifyChangeKeyValue(ag_key, FALSE, REG_NOTIFY_CHANGE_LAST_SET | 0x10000000, arg, TRUE);
}

static void *ag_main_fiber;
static VOID CALLBACK ag_on_fiber(void *arg)
{
    (void)arg;
    as_reset();
    QueueUserAPC(as_call, GetCurrentThread(), 'f');
    ag_result = SleepEx(0, TRUE);
    SwitchToFiber(ag_main_fiber);
}

static void probe_again(void)
{
    HANDLE t, e, manual;
    DWORD r, id, v = 1;
    int i, x, y;
    ag_go = CreateEventW(NULL, FALSE, FALSE, NULL);

    t = CreateThread(NULL, 0, ag_sleep, NULL, 0, &id);
    WaitForSingleObject(ag_go, 5000);
    printf("Window/apc_infinite\tasleep=%lx", WaitForSingleObject(t, 100));
    as_reset();
    QueueUserAPC(as_call, t, 'i');
    WaitForSingleObject(t, 5000);
    GetExitCodeThread(t, &r);
    printf(" code=%lx ran=%ld\n", r, as_ran);
    if (r == STILL_ACTIVE) TerminateThread(t, 1);
    CloseHandle(t);

    ag_main_fiber = ConvertThreadToFiber(NULL);
    {
        void *other = CreateFiber(0, ag_on_fiber, NULL);
        SwitchToFiber(other);
        printf("Window/apc_fiber\tex=%lx order=%s\n", ag_result, as_order);
        DeleteFiber(other);
    }
    ConvertFiberToThread();

    RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\KeainieAgain", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &ag_key, NULL);
    /* 同步地等：给的事件看不看 */
    manual = CreateEventW(NULL, TRUE, TRUE, NULL);
    ag_result = 99;
    t = CreateThread(NULL, 0, ag_notify, manual, 0, &id);
    WaitForSingleObject(ag_go, 5000);
    printf("Window/notify_sync\twaiting=%lx event=%lx", WaitForSingleObject(t, 100), WaitForSingleObject(manual, 0));
    RegSetValueExW(ag_key, L"v", 0, REG_DWORD, (BYTE *)&v, 4);
    r = WaitForSingleObject(t, 2000);
    printf(" done=%lx answer=%lu event=%lx\n", r, ag_result, WaitForSingleObject(manual, 0));
    CloseHandle(t);
    /* 手动重置、已经响着的拿来登记 */
    SetEvent(manual);
    r = RegNotifyChangeKeyValue(ag_key, FALSE, REG_NOTIFY_CHANGE_LAST_SET, manual, TRUE);
    printf("Window/notify_manual\tarm=%lu now=%lx", r, WaitForSingleObject(manual, 100));
    ResetEvent(manual);
    RegNotifyChangeKeyValue(ag_key, FALSE, REG_NOTIFY_CHANGE_LAST_SET, manual, TRUE);
    RegSetValueExW(ag_key, L"v", 0, REG_DWORD, (BYTE *)&v, 4);
    printf(" changed=%lx", WaitForSingleObject(manual, 200));
    RegNotifyChangeKeyValue(ag_key, FALSE, REG_NOTIFY_CHANGE_LAST_SET, manual, TRUE);
    printf(" again=%lx\n", WaitForSingleObject(manual, 100));
    /* 登记的线程结束了 */
    e = CreateEventW(NULL, FALSE, FALSE, NULL);
    t = CreateThread(NULL, 0, ag_arm, e, 0, &id);
    WaitForSingleObject(t, 5000);
    printf("Window/notify_thread\tgone=%lx", WaitForSingleObject(e, 300));
    CloseHandle(t);
    t = CreateThread(NULL, 0, ag_arm_free, e, 0, &id);
    WaitForSingleObject(t, 5000);
    GetExitCodeThread(t, &r);
    printf(" agnostic=%lu,%lx\n", r, WaitForSingleObject(e, 300));
    CloseHandle(t);
    /* 复制时把原来的关掉 */
    {
        HKEY mine;
        RegOpenKeyExW(HKEY_CURRENT_USER, L"Software\\KeainieAgain", 0, KEY_ALL_ACCESS, &mine);
        CloseHandle(e);
        e = CreateEventW(NULL, FALSE, FALSE, NULL);
        r = RegNotifyChangeKeyValue(mine, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE);
        printf("Window/notify_duplicate\tarm=%lu before=%lx", r, WaitForSingleObject(e, 50));
        x = DuplicateHandle(GetCurrentProcess(), mine, NULL, NULL, 0, FALSE, DUPLICATE_CLOSE_SOURCE);
        printf(" closed=%d,%lx\n", x != 0, WaitForSingleObject(e, 200));
    }
    RegCloseKey(ag_key);
    RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\KeainieAgain");
    CloseHandle(e);
    CloseHandle(manual);
    CloseHandle(ag_go);

    /* 3 高、5 高的图案，原点挪到 (1, 1)、(2, 4) */
    for (i = 0; i < 2; i++) {
        static const WORD three[] = {0x4000, 0x8000, 0xc000}, five[] = {0x4000, 0x8000, 0xc000, 0x0000, 0x4000};
        HDC dc = CreateCompatibleDC(NULL), screen = GetDC(NULL);
        HBITMAP to = CreateCompatibleBitmap(screen, 5, 12), from = CreateBitmap(2, i ? 5 : 3, 1, 1, i ? five : three);
        HBRUSH brush = CreatePatternBrush(from);
        RECT all = {0, 0, 5, 12};
        SelectObject(dc, to);
        SetTextColor(dc, 0);
        SetBkColor(dc, 0xffffff);
        SetBrushOrgEx(dc, i ? 2 : 1, i ? 4 : 1, NULL);
        FillRect(dc, &all, brush);
        printf("Window/pattern_tall%d\t", i);
        for (y = 0; y < 12; y++) {
            for (x = 0; x < 5; x++) putchar(GetPixel(dc, x, y) ? 'w' : '.');
            putchar(y < 11 ? '|' : '\n');
        }
        DeleteDC(dc);
        DeleteObject(brush);
        DeleteObject(from);
        DeleteObject(to);
        ReleaseDC(NULL, screen);
    }

    {
        EXECUTION_STATE a = SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_USER_PRESENT), b, c;
        b = SetThreadExecutionState(ES_USER_PRESENT);
        c = SetThreadExecutionState(ES_CONTINUOUS);
        printf("Window/execution_present\t%lx alone=%lx after=%lx\n", a, b, c);
    }
    {
        HMENU m = CreatePopupMenu();
        AppendMenuW(m, MF_STRING, 11, L"a");
        AppendMenuW(m, MF_STRING, 12, L"b");
        SetMenuDefaultItem(m, 12, FALSE);
        EnableMenuItem(m, 12, MF_BYCOMMAND | MF_GRAYED);
        printf("Window/menu_default_gray\tgray=%d use=%d", (int)GetMenuDefaultItem(m, FALSE, 0),
               (int)GetMenuDefaultItem(m, FALSE, GMDI_USEDISABLED));
        EnableMenuItem(m, 12, MF_BYCOMMAND | MF_DISABLED);
        printf(" disabled=%d\n", (int)GetMenuDefaultItem(m, FALSE, 0));
        DestroyMenu(m);
    }

    /* 点阵字体问得到 ABC 吗 */
    for (i = 0; i < 6; i++) {
        static const WCHAR *const names[] = {L"System", L"MS Sans Serif", L"Fixedsys", L"Courier", L"Helv", L"Arial"};
        HDC dc = CreateCompatibleDC(NULL);
        HFONT font = CreateFontW(-13, 0, 0, 0, 0, 0, 0, 0, ANSI_CHARSET, 0, 0, 0, 0, names[i]);
        ABC abc[2];
        ABCFLOAT f[2];
        WORD glyph = 0;
        TEXTMETRICW tm;
        MAT2 same = {{0, 1}, {0, 0}, {0, 0}, {0, 1}};
        GLYPHMETRICS gm;
        int w, n, c;
        DWORD g;
        SelectObject(dc, font);
        GetTextMetricsW(dc, &tm);
        SetLastError(0xbeef);
        w = GetCharABCWidthsW(dc, 'A', 'A', abc);
        r = GetLastError();
        GetGlyphIndicesW(dc, L"A", 1, &glyph, 0);
        n = GetCharABCWidthsI(dc, 0, 1, &glyph, abc);
        c = GetCharABCWidthsFloatW(dc, 'A', 'A', f);
        g = GetGlyphOutlineW(dc, 'A', GGO_METRICS, &gm, 0, NULL, &same);
        printf("Window/abc_kind%d\tw=%d,e%lx i=%d float=%d outline=%d pitch=%x\n", i, w, r, n, c, g != GDI_ERROR,
               tm.tmPitchAndFamily & 0xf);
        DeleteDC(dc);
        DeleteObject(font);
    }
    /* 按每 em 单位数那么大建的字体，更大的也照给 */
    {
        HDC dc = CreateCompatibleDC(NULL);
        HFONT font = CreateFontW(-4096, 0, 0, 0, 400, 0, 0, 0, ANSI_CHARSET, 0, 0, 0, 0, L"Arial");
        MAT2 same = {{0, 1}, {0, 0}, {0, 0}, {0, 1}};
        GLYPHMETRICS gm;
        TEXTMETRICW tm;
        SelectObject(dc, font);
        GetTextMetricsW(dc, &tm);
        GetGlyphOutlineW(dc, 'H', GGO_METRICS, &gm, 0, NULL, &same);
        printf("Window/outline_huge\tbox=%u,%u inc=%d ppem=%ld\n", gm.gmBlackBoxX, gm.gmBlackBoxY, gm.gmCellIncX,
               tm.tmHeight - tm.tmInternalLeading);
        DeleteDC(dc);
        DeleteObject(font);
    }
}
