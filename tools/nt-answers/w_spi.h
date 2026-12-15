/* SPDX-License-Identifier: MIT
 * 系统参数（ADR 0285；文档「SystemParametersInfoW」「NONCLIENTMETRICSW」「ICONMETRICSW」「HIGHCONTRAST」「STICKYKEYS」
 * 「TOGGLEKEYS」「FILTERKEYS」「ANIMATIONINFO」「MINIMIZEDMETRICS」「SystemParametersInfoForDpi」）：
 * 出错框（MessageBoxW）用 SPI_GETNONCLIENTMETRICS 的 lfMessageFont 排字，对话框、菜单、标题栏的字也从这里来；
 * 游戏常常读粘滞键、切换键、筛选键（关掉连按 Shift 弹出的提示）、滚轮一次几行、双击、悬停这些。
 * 只问 GET，不改系统的设置。和机器有关的（工作区）只问它和显示器的工作区是不是一样。
 * 结构先填 0xcc，看哪些字节写了。window.c 在 main 前包含这个文件，probe_text_more() 以后调 probe_spi()。
 * 第二版：直接问 NONCLIENTMETRICS 时边框 5、加宽 0，ForDpi 96 却是 1、4：看是不是跟着 exe 头里的子系统版本（这个程序 5.2），
 * 把自己拷一份改成 6.0、10.0 开出来（带 --spi-child，main 一开头就走 spi_child()）比。 */

/* LOGFONTW 全部字段 */
static void sp_font(char *at, size_t n, const LOGFONTW *lf)
{
    char face[100];
    tx_name(face, sizeof face, lf->lfFaceName);
    snprintf(at, n, "%ld/%ld/%ld/%ld/%ld/%d/%d/%d/%d/%d/%d/%d/%d/%s", lf->lfHeight, lf->lfWidth, lf->lfEscapement, lf->lfOrientation,
             lf->lfWeight, lf->lfItalic, lf->lfUnderline, lf->lfStrikeOut, lf->lfCharSet, lf->lfOutPrecision, lf->lfClipPrecision,
             lf->lfQuality, lf->lfPitchAndFamily, face);
}

/* 一个整数大小的值：答几、值、错误码（没写时打 cc） */
static void sp_int(char *at, size_t n, UINT action)
{
    DWORD v = 0xcccccccc;
    BOOL ok;
    SetLastError(0xdead);
    ok = SystemParametersInfoW(action, 0, &v, 0);
    if (v == 0xcccccccc)
        snprintf(at, n, "%x:%d:cc:%lx", action, ok, GetLastError());
    else
        snprintf(at, n, "%x:%d:%lu:%lx", action, ok, v, GetLastError());
}

static void sp_ncm(char *at, size_t n, const NONCLIENTMETRICSW *m)
{
    char f[5][200];
    sp_font(f[0], sizeof f[0], &m->lfCaptionFont);
    sp_font(f[1], sizeof f[1], &m->lfSmCaptionFont);
    sp_font(f[2], sizeof f[2], &m->lfMenuFont);
    sp_font(f[3], sizeof f[3], &m->lfStatusFont);
    sp_font(f[4], sizeof f[4], &m->lfMessageFont);
    snprintf(at, n,
             "size=%u border=%d scroll=%d,%d caption=%d,%d sm=%d,%d menu=%d,%d padded=%d | caption %s | sm %s | menu %s | status %s | "
             "message %s",
             m->cbSize, m->iBorderWidth, m->iScrollWidth, m->iScrollHeight, m->iCaptionWidth, m->iCaptionHeight, m->iSmCaptionWidth,
             m->iSmCaptionHeight, m->iMenuWidth, m->iMenuHeight, m->iPaddedBorderWidth, f[0], f[1], f[2], f[3], f[4]);
}

/* 和 exe 头里的子系统版本有关的几样打成一行（子进程也用）：NONCLIENTMETRICS 的边框和加宽、ForDpi 96 的，
 * 边框几个系统度量（5、6 SM_CXBORDER，7、8 SM_CXFIXEDFRAME，32、33 SM_CXFRAME，92 SM_CXPADDEDBORDER），AdjustWindowRectEx 两种样式 */
static void sp_subsystem_line(char *at, size_t n)
{
    typedef BOOL(WINAPI * for_dpi)(UINT, UINT, PVOID, UINT, UINT);
    /* 第三版：几种样式的 AdjustWindowRectEx（客户区 0,0,100,100），答左、上、右、下 */
    static const DWORD styles[][3] = {
        {WS_OVERLAPPEDWINDOW, 0, 0},
        {WS_POPUP | WS_CAPTION, 0, 0},
        {WS_POPUP | WS_DLGFRAME, 0, 0},
        {WS_POPUP | WS_BORDER, 0, 0},
        {WS_POPUP | WS_THICKFRAME, 0, 0},
        {WS_POPUP | WS_CAPTION | WS_THICKFRAME, 0, 0},
        {WS_POPUP, WS_EX_DLGMODALFRAME, 0},
        {WS_POPUP | WS_CAPTION, WS_EX_TOOLWINDOW, 0},
        {WS_CHILD | WS_BORDER, 0, 0},
        {WS_CHILD | WS_DLGFRAME, 0, 0},
        {WS_POPUP | WS_BORDER, WS_EX_CLIENTEDGE, 0},
        {WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_EX_DLGMODALFRAME, 0},
        {WS_POPUP, 0, 0},
        {WS_OVERLAPPEDWINDOW, 0, 1},
    };
    static const int metrics[] = {SM_CXBORDER, SM_CXFIXEDFRAME, SM_CXFRAME, SM_CYFRAME, SM_CXPADDEDBORDER, SM_CXMIN,
                                  SM_CYMIN, SM_CXMINTRACK, SM_CYMINTRACK, SM_CXEDGE, SM_CXSIZE, SM_CYCAPTION};
    RECT work = {0, 0, 0, 0};
    HMODULE user = GetModuleHandleW(L"user32.dll");
    for_dpi f = user ? (for_dpi)(void (*)(void))GetProcAddress(user, "SystemParametersInfoForDpi") : NULL;
    NONCLIENTMETRICSW m, d;
    size_t used;
    unsigned i;
    memset(&m, 0xcc, sizeof m);
    m.cbSize = sizeof m;
    SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, sizeof m, &m, 0);
    memset(&d, 0xcc, sizeof d);
    d.cbSize = sizeof d;
    if (f) f(SPI_GETNONCLIENTMETRICS, sizeof d, &d, 0, 96);
    used = (size_t)snprintf(at, n, "ncm=%d,%d dpi96=%d,%d metrics=", m.iBorderWidth, m.iPaddedBorderWidth, d.iBorderWidth,
                            d.iPaddedBorderWidth);
    for (i = 0; i < sizeof metrics / sizeof metrics[0] && used < n; i++)
        used += (size_t)snprintf(at + used, n - used, "%s%d", i ? "," : "", GetSystemMetrics(metrics[i]));
    /* 第五版：和屏幕有关的打差（换了机器也一样）：最大能拖多大减虚拟屏幕，最大化、全屏客户区减工作区 */
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &work, 0);
    if (used < n)
        used += (size_t)snprintf(at + used, n - used, " screen=%d,%d,%d,%d,%d,%d",
                                 GetSystemMetrics(SM_CXMAXTRACK) - GetSystemMetrics(SM_CXVIRTUALSCREEN),
                                 GetSystemMetrics(SM_CYMAXTRACK) - GetSystemMetrics(SM_CYVIRTUALSCREEN),
                                 GetSystemMetrics(SM_CXMAXIMIZED) - (int)(work.right - work.left),
                                 GetSystemMetrics(SM_CYMAXIMIZED) - (int)(work.bottom - work.top),
                                 GetSystemMetrics(SM_CXFULLSCREEN) - (int)(work.right - work.left),
                                 GetSystemMetrics(SM_CYFULLSCREEN) - (int)(work.bottom - work.top));
    for (i = 0; i < sizeof styles / sizeof styles[0] && used < n; i++) {
        RECT r = {0, 0, 100, 100};
        AdjustWindowRectEx(&r, styles[i][0], styles[i][2] != 0, styles[i][1]);
        used += (size_t)snprintf(at + used, n - used, "%s%ld,%ld,%ld,%ld", i ? "/" : " adjust=", r.left, r.top, r.right, r.bottom);
    }
}

/* 第二版：把自己拷一份、改 exe 头里的子系统版本、带 --spi-child 开出来，读它打的那一行 */
static void sp_child_with(char *at, size_t n, WORD major, WORD minor)
{
    WCHAR self[MAX_PATH], copy[MAX_PATH], temp[MAX_PATH], cmd[MAX_PATH * 2];
    HANDLE file, rd = NULL, wr = NULL;
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    DWORD got = 0, e_lfanew = 0, done;
    WORD version[2] = {major, minor};
    DWORD code = 0;
    char out[1000];
    snprintf(at, n, "fail");
    if (!GetModuleFileNameW(NULL, self, MAX_PATH) || !GetTempPathW(MAX_PATH, temp)) return;
    swprintf(copy, MAX_PATH, L"%lsspi%u_%lu.exe", temp, (unsigned)major, GetCurrentProcessId());
    if (!CopyFileW(self, copy, FALSE)) { snprintf(at, n, "fail:copy:%lu", GetLastError()); return; }
    file = CreateFileW(copy, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) { snprintf(at, n, "fail:open"); DeleteFileW(copy); return; }
    /* e_lfanew 在 0x3c；PE 签名 4 个字节、文件头 20 个字节以后是可选头，子系统版本在可选头第 48 个字节（PE32、PE32+ 一样） */
    SetFilePointer(file, 0x3c, NULL, FILE_BEGIN);
    ReadFile(file, &e_lfanew, 4, &done, NULL);
    SetFilePointer(file, (LONG)(e_lfanew + 24 + 48), NULL, FILE_BEGIN);
    WriteFile(file, version, 4, &done, NULL);
    /* 第三版：系统版本（可选头第 40 个字节）也改成一样的（第二版只改子系统版本，10.0 的什么也没打） */
    SetFilePointer(file, (LONG)(e_lfanew + 24 + 40), NULL, FILE_BEGIN);
    WriteFile(file, version, 4, &done, NULL);
    CloseHandle(file);
    if (!CreatePipe(&rd, &wr, &sa, 0)) { snprintf(at, n, "fail:pipe"); DeleteFileW(copy); return; }
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = wr;
    si.hStdError = wr;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    swprintf(cmd, MAX_PATH * 2, L"\"%ls\" --spi-child", copy);
    if (!CreateProcessW(copy, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        snprintf(at, n, "fail:start:%lu", GetLastError());
        CloseHandle(rd); CloseHandle(wr); DeleteFileW(copy);
        return;
    }
    CloseHandle(wr);
    while (got < sizeof out - 1 && ReadFile(rd, out + got, (DWORD)(sizeof out - 1 - got), &done, NULL) && done) got += done;
    out[got] = 0;
    while (got && (out[got - 1] == '\n' || out[got - 1] == '\r')) out[--got] = 0;
    WaitForSingleObject(pi.hProcess, 15000);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread); CloseHandle(pi.hProcess); CloseHandle(rd);
    DeleteFileW(copy);
    if (got) snprintf(at, n, "%s", out);
    else snprintf(at, n, "empty:%lx", code);
}

/* --spi-child：只打那一行就退出 */
static int spi_child(void)
{
    char line[1000];
    sp_subsystem_line(line, sizeof line);
    printf("%s\n", line);
    return 0;
}

static void probe_spi(void)
{
    char a[3000], b[400];
    int i;

    /* 出错框要的：标题栏、菜单、状态栏、消息的字和几样尺寸 */
    {
        NONCLIENTMETRICSW m;
        BOOL ok;
        memset(&m, 0xcc, sizeof m);
        m.cbSize = sizeof m;
        SetLastError(0xdead);
        ok = SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, sizeof m, &m, 0);
        sp_ncm(a, sizeof a, &m);
        printf("Window/spi_ncm\tok=%d err=%lx %s\n", ok, GetLastError(), a);
    }

    /* cbSize、uiParam 给什么时答什么：老的大小（没有 iPaddedBorderWidth）、0、大了、uiParam 是 0、指针是 NULL */
    {
        static const UINT sizes[] = {sizeof(NONCLIENTMETRICSW), FIELD_OFFSET(NONCLIENTMETRICSW, iPaddedBorderWidth), 0,
                                     sizeof(NONCLIENTMETRICSW) + 4, 100};
        static const UINT params[] = {sizeof(NONCLIENTMETRICSW), FIELD_OFFSET(NONCLIENTMETRICSW, iPaddedBorderWidth), 0, 0, 0};
        printf("Window/spi_ncm_sizes\t");
        for (i = 0; i < 5; i++) {
            NONCLIENTMETRICSW m[2];
            BOOL ok;
            memset(m, 0xcc, sizeof m);
            m[0].cbSize = sizes[i];
            SetLastError(0xdead);
            ok = SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, params[i], m, 0);
            printf("%s%u/%u:%d:%lx:size=%u padded=%08x after=%02x", i ? " " : "", sizes[i], params[i], ok, GetLastError(),
                   m[0].cbSize, (unsigned)m[0].iPaddedBorderWidth, ((unsigned char *)m)[sizeof m[0]]);
        }
        {
            BOOL ok;
            SetLastError(0xdead);
            ok = SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, sizeof(NONCLIENTMETRICSW), NULL, 0);
            printf(" null:%d:%lx", ok, GetLastError());
        }
        printf("\n");
    }

    /* 别的 DPI 下（SystemParametersInfoForDpi，Windows 10 1607 起） */
    {
        typedef BOOL(WINAPI * for_dpi)(UINT, UINT, PVOID, UINT, UINT);
        HMODULE user = GetModuleHandleW(L"user32.dll");
        for_dpi f = user ? (for_dpi)(void (*)(void))GetProcAddress(user, "SystemParametersInfoForDpi") : NULL;
        static const UINT dpis[] = {96, 120, 144, 192};
        printf("Window/spi_ncm_dpi\t");
        if (!f) {
            printf("none\n");
        } else {
            for (i = 0; i < 4; i++) {
                NONCLIENTMETRICSW m;
                BOOL ok;
                memset(&m, 0xcc, sizeof m);
                m.cbSize = sizeof m;
                ok = f(SPI_GETNONCLIENTMETRICS, sizeof m, &m, 0, dpis[i]);
                printf("%s%u:%d:border=%d scroll=%d,%d caption=%d,%d sm=%d,%d menu=%d,%d padded=%d msg=%ld caption=%ld", i ? " | " : "",
                       dpis[i], ok, m.iBorderWidth, m.iScrollWidth, m.iScrollHeight, m.iCaptionWidth, m.iCaptionHeight,
                       m.iSmCaptionWidth, m.iSmCaptionHeight, m.iMenuWidth, m.iMenuHeight, m.iPaddedBorderWidth,
                       m.lfMessageFont.lfHeight, m.lfCaptionFont.lfHeight);
            }
            printf("\n");
        }
    }

    /* 图标标题的字、图标的间距 */
    {
        LOGFONTW lf;
        ICONMETRICSW im;
        BOOL ok;
        memset(&lf, 0xcc, sizeof lf);
        SetLastError(0xdead);
        ok = SystemParametersInfoW(SPI_GETICONTITLELOGFONT, sizeof lf, &lf, 0);
        sp_font(b, sizeof b, &lf);
        printf("Window/spi_icon\ttitle=%d:%lx:%s", ok, GetLastError(), b);
        memset(&im, 0xcc, sizeof im);
        im.cbSize = sizeof im;
        ok = SystemParametersInfoW(SPI_GETICONMETRICS, sizeof im, &im, 0);
        sp_font(b, sizeof b, &im.lfFont);
        printf(" metrics=%d:size=%u h=%d v=%d wrap=%d font=%s", ok, im.cbSize, im.iHorzSpacing, im.iVertSpacing, im.iTitleWrap, b);
        memset(&lf, 0xcc, sizeof lf);
        ok = SystemParametersInfoW(SPI_GETICONTITLELOGFONT, 0, &lf, 0);
        printf(" title0=%d h=%ld\n", ok, lf.lfHeight);
    }

    /* 一个整数的：开关、速度、时间、像素 */
    {
        static const UINT ints[] = {
            SPI_GETBEEP, SPI_GETBORDER, SPI_GETKEYBOARDSPEED, SPI_GETSCREENSAVETIMEOUT, SPI_GETSCREENSAVEACTIVE,
            SPI_GETKEYBOARDDELAY, SPI_GETICONTITLEWRAP, SPI_GETMENUDROPALIGNMENT, SPI_GETDRAGFULLWINDOWS, SPI_GETSHOWSOUNDS,
            SPI_GETKEYBOARDPREF, SPI_GETSCREENREADER, SPI_GETFONTSMOOTHING, SPI_GETMOUSETRAILS, SPI_GETSNAPTODEFBUTTON,
            SPI_GETMOUSEHOVERWIDTH, SPI_GETMOUSEHOVERHEIGHT, SPI_GETMOUSEHOVERTIME, SPI_GETWHEELSCROLLLINES, SPI_GETMENUSHOWDELAY,
            SPI_GETWHEELSCROLLCHARS, SPI_GETSHOWIMEUI, SPI_GETMOUSESPEED, SPI_GETSCREENSAVERRUNNING,
        };
        printf("Window/spi_ints\t");
        for (i = 0; i < (int)(sizeof ints / sizeof ints[0]); i++) {
            sp_int(b, sizeof b, ints[i]);
            printf("%s%s", i ? " " : "", b);
        }
        printf("\n");
    }

    /* 界面效果的开关（0x1000 起，BOOL） */
    {
        printf("Window/spi_effects\t");
        for (i = 0; i <= 0x4c; i += 2) {
            sp_int(b, sizeof b, 0x1000 + i);
            printf("%s%s", i ? " " : "", b);
        }
        printf("\n");
    }

    /* DWORD 的（0x2000 起：前台锁、光标宽、字的平滑、焦点框、提示时间这些） */
    {
        printf("Window/spi_dwords\t");
        for (i = 0; i <= 0x20; i += 2) {
            sp_int(b, sizeof b, 0x2000 + i);
            printf("%s%s", i ? " " : "", b);
        }
        printf("\n");
    }

    /* 鼠标加速（三个整数）、动画、最小化、默认输入语言 */
    {
        int mouse[4] = {-1, -1, -1, -1};
        ANIMATIONINFO an;
        MINIMIZEDMETRICS mm;
        HKL hkl = (HKL)(ULONG_PTR)0xcccccccc;
        BOOL ok;
        ok = SystemParametersInfoW(SPI_GETMOUSE, 0, mouse, 0);
        printf("Window/spi_structs\tmouse=%d:%d,%d,%d,%d", ok, mouse[0], mouse[1], mouse[2], mouse[3]);
        memset(&an, 0xcc, sizeof an);
        an.cbSize = sizeof an;
        ok = SystemParametersInfoW(SPI_GETANIMATION, sizeof an, &an, 0);
        printf(" animation=%d:%u,%d", ok, an.cbSize, an.iMinAnimate);
        memset(&mm, 0xcc, sizeof mm);
        mm.cbSize = sizeof mm;
        ok = SystemParametersInfoW(SPI_GETMINIMIZEDMETRICS, sizeof mm, &mm, 0);
        printf(" minimized=%d:%u,%d,%d,%d,%d", ok, mm.cbSize, mm.iWidth, mm.iHorzGap, mm.iVertGap, mm.iArrange);
        ok = SystemParametersInfoW(SPI_GETDEFAULTINPUTLANG, 0, &hkl, 0);
        printf(" hkl=%d:%llx\n", ok, (unsigned long long)(ULONG_PTR)hkl);
    }

    /* 辅助功能：高对比、粘滞键、切换键、筛选键（游戏常读了再关掉快捷键） */
    {
        HIGHCONTRASTW hc;
        STICKYKEYS sk;
        TOGGLEKEYS tk;
        FILTERKEYS fk;
        BOOL ok;
        memset(&hc, 0xcc, sizeof hc);
        hc.cbSize = sizeof hc;
        ok = SystemParametersInfoW(SPI_GETHIGHCONTRAST, sizeof hc, &hc, 0);
        printf("Window/spi_access\thigh=%d:%u,%lx,%s", ok, hc.cbSize, hc.dwFlags, hc.lpszDefaultScheme ? "scheme" : "null");
        memset(&sk, 0xcc, sizeof sk);
        sk.cbSize = sizeof sk;
        ok = SystemParametersInfoW(SPI_GETSTICKYKEYS, sizeof sk, &sk, 0);
        printf(" sticky=%d:%u,%lx", ok, sk.cbSize, sk.dwFlags);
        memset(&tk, 0xcc, sizeof tk);
        tk.cbSize = sizeof tk;
        ok = SystemParametersInfoW(SPI_GETTOGGLEKEYS, sizeof tk, &tk, 0);
        printf(" toggle=%d:%u,%lx", ok, tk.cbSize, tk.dwFlags);
        memset(&fk, 0xcc, sizeof fk);
        fk.cbSize = sizeof fk;
        ok = SystemParametersInfoW(SPI_GETFILTERKEYS, sizeof fk, &fk, 0);
        printf(" filter=%d:%u,%lx,%lu,%lu,%lu,%lu", ok, fk.cbSize, fk.dwFlags, fk.iWaitMSec, fk.iDelayMSec, fk.iRepeatMSec,
               fk.iBounceMSec);
        memset(&sk, 0xcc, sizeof sk);
        sk.cbSize = sizeof sk - 4;
        SetLastError(0xdead);
        ok = SystemParametersInfoW(SPI_GETSTICKYKEYS, sizeof sk - 4, &sk, 0);
        printf(" sticky_small=%d:%lx\n", ok, GetLastError());
    }

    /* 工作区：和主显示器的工作区一样吗；不认识的编号 */
    {
        RECT r = {-1, -1, -1, -1};
        MONITORINFO mi;
        POINT zero = {0, 0};
        BOOL ok;
        ok = SystemParametersInfoW(SPI_GETWORKAREA, 0, &r, 0);
        memset(&mi, 0, sizeof mi);
        mi.cbSize = sizeof mi;
        GetMonitorInfoW(MonitorFromPoint(zero, MONITOR_DEFAULTTOPRIMARY), &mi);
        printf("Window/spi_misc\twork=%d:%d", ok, EqualRect(&r, &mi.rcWork));
        SetLastError(0xdead);
        ok = SystemParametersInfoW(0x9999, 0, &r, 0);
        printf(" unknown=%d:%lx", ok, GetLastError());
        SetLastError(0xdead);
        ok = SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, NULL, 0);
        printf(" null_int=%d:%lx\n", ok, GetLastError());
    }

    /* 第二版：exe 头里的子系统版本（这个程序 x64 是 5.2，x86 是 4.0）：自己、改成 6.0 的拷贝各答一行。
     * 第三版试过 10.0（系统版本也改成 10.0）：真 Windows 不让开（STATUS_INVALID_IMAGE_FORMAT），第四版去掉 */
    {
        char self[1000], six[1000];
        sp_subsystem_line(self, sizeof self);
        sp_child_with(six, sizeof six, 6, 0);
        printf("Window/spi_subsystem\t%s\n", self);
        printf("Window/spi_subsystem6\t%s\n", six);
    }

    /* 第二版：高对比的方案名指针 */
    {
        HIGHCONTRASTW hc;
        char name[100];
        memset(&hc, 0, sizeof hc);
        hc.cbSize = sizeof hc;
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, sizeof hc, &hc, 0);
        if (hc.lpszDefaultScheme) tx_name(name, sizeof name, hc.lpszDefaultScheme);
        printf("Window/spi_scheme\t%s\n", hc.lpszDefaultScheme ? name : "null");
    }
}
