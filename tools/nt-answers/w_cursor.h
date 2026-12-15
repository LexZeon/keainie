/* SPDX-License-Identifier: MIT */
/* 光标和图标（ADR 0287）：自带的类、出错框的图标、程序换光标都先 LoadCursor、LoadIcon；游戏一开局常藏光标（ShowCursor、SetCursor(NULL)）、
 * 把光标关在窗口里（ClipCursor），靠相对移动转视角，切走时要放开。依据：文档「LoadCursorW」「LoadImageW」「GetIconInfo」「GetIconInfoExW」
 * 「CreateIconIndirect」「CreateCursor」「CopyIcon」「DestroyIcon」「DestroyCursor」「DrawIconEx」「ShowCursor」「SetCursor」「GetCursor」
 * 「GetCursorInfo」「CURSORINFO」「ClipCursor」「GetClipCursor」「WM_SETCURSOR」。不打句柄的值。
 * - Window/cursor_sys_<名字>：18 个系统光标：有没有、和前面哪个是同一个、再要一次、A 版、LoadImage 带不带 LR_SHARED、要大号的。
 * - Window/cursor_shape_<名字>：GetIconInfo 读回来的热点、掩码和彩色位图多大几位（和光标方案、DPI 有关）。
 * - Window/icon_*：自己建的光标、图标读回来什么，删两次、删了以后、给错的句柄。
 * - Window/draw_*：在 32 位 DIB 上画 4×2 的图标，每个点打出来：只有掩码、只有彩色、两样都有、带 alpha 的、拉大、给画刷。
 * - Window/cursor_show*、cursor_set*、cursor_info：计数、换光标、另一条线程看到什么。
 * - Window/cursor_clip*：关在一块里、超出屏幕、空的、反的、放开；窗口没了、换前台、别的进程关住以后换前台和退出。和屏幕一样大的打 screen。
 * - Window/cursor_wm_setcursor：DefWindowProc 收到 WM_SETCURSOR 时按命中哪里换成什么光标。 */

#include <wchar.h>

static const struct {
    const char *name;
    int id;
} cu_system[] = {
    {"arrow", 32512},    {"ibeam", 32513},       {"wait", 32514},     {"cross", 32515},    {"uparrow", 32516},
    {"size", 32640},     {"icon", 32641},        {"sizenwse", 32642}, {"sizenesw", 32643}, {"sizewe", 32644},
    {"sizens", 32645},   {"sizeall", 32646},     {"no", 32648},       {"hand", 32649},     {"appstarting", 32650},
    {"help", 32651},     {"pin", 32671},         {"person", 32672},
};
#define CU_N ((int)(sizeof cu_system / sizeof cu_system[0]))
static HCURSOR cu_handles[CU_N];

static const char *cu_which(HCURSOR c)
{
    int i;
    if (!c) return "0";
    for (i = 0; i < CU_N; i++)
        if (cu_handles[i] == c) return cu_system[i].name;
    return "other";
}

static void cu_bitmap(char *at, size_t room, HBITMAP b)
{
    BITMAP bm;
    if (!b) {
        snprintf(at, room, "none");
        return;
    }
    if (GetObjectW(b, sizeof bm, &bm) != (int)sizeof bm) {
        snprintf(at, room, "bad");
        return;
    }
    snprintf(at, room, "%ldx%ld/%u", (long)bm.bmWidth, (long)bm.bmHeight, (unsigned)bm.bmBitsPixel);
}

/* GetIconInfo 读回来的；给的位图是拷贝，读完删掉 */
static void cu_info(const char *key, HICON h)
{
    ICONINFO ii;
    char mask[32], color[32];
    BOOL ok;
    ZeroMemory(&ii, sizeof ii);
    SetLastError(0xdead);
    ok = GetIconInfo(h, &ii);
    if (!ok) {
        DWORD err = GetLastError();
        printf("Window/%s\tok=0 err=%lu\n", key, err);
        return;
    }
    cu_bitmap(mask, sizeof mask, ii.hbmMask);
    cu_bitmap(color, sizeof color, ii.hbmColor);
    printf("Window/%s\tok=1 icon=%d hot=%lu,%lu mask=%s color=%s\n", key, ii.fIcon, ii.xHotspot, ii.yHotspot, mask, color);
    if (ii.hbmMask) DeleteObject(ii.hbmMask);
    if (ii.hbmColor) DeleteObject(ii.hbmColor);
}

static HICON cu_make(BOOL icon, DWORD hotx, DWORD hoty, const BYTE *mask_bits, int w, int h, const DWORD *color)
{
    ICONINFO ii;
    HICON r;
    ii.fIcon = icon;
    ii.xHotspot = hotx;
    ii.yHotspot = hoty;
    ii.hbmMask = CreateBitmap(w, color ? h : h * 2, 1, 1, mask_bits);
    ii.hbmColor = color ? CreateBitmap(w, h, 1, 32, color) : NULL;
    r = CreateIconIndirect(&ii);
    DeleteObject(ii.hbmMask);
    if (ii.hbmColor) DeleteObject(ii.hbmColor);
    return r;
}

/* 自上而下的 32 位 DIB，选进一个内存 DC，涂满 fill */
static DWORD *cu_dib(HDC *dc, HBITMAP *bmp, int w, int h, DWORD fill)
{
    BITMAPINFO bi;
    void *bits = NULL;
    int i;
    ZeroMemory(&bi, sizeof bi);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    *dc = CreateCompatibleDC(NULL);
    *bmp = CreateDIBSection(*dc, &bi, DIB_RGB_COLORS, &bits, NULL, 0);
    if (!*bmp || !bits) return NULL;
    SelectObject(*dc, *bmp);
    for (i = 0; i < w * h; i++) ((DWORD *)bits)[i] = fill;
    return (DWORD *)bits;
}

/* 在 w×h 的 DIB 上 (x, y) 处用 DrawIconEx 画，打每个点（带最高的一个字节） */
static void cu_draw(const char *key, HICON icon, int w, int h, int x, int y, int cx, int cy, HBRUSH brush, UINT flags)
{
    HDC dc;
    HBITMAP bmp;
    DWORD *px = cu_dib(&dc, &bmp, w, h, 0x00336699);
    BOOL ok;
    DWORD err;
    int i;
    if (!px) {
        printf("Window/%s\tno_dib\n", key);
        return;
    }
    SetLastError(0xdead);
    ok = DrawIconEx(dc, x, y, icon, cx, cy, 0, brush, flags);
    err = GetLastError();
    GdiFlush();
    printf("Window/%s\tok=%d", key, ok);
    if (!ok) printf(" err=%lu", err);
    for (i = 0; i < w * h; i++) printf("%s%08lx", i % w ? "," : " ", (unsigned long)px[i]);
    printf("\n");
    DeleteDC(dc);
    DeleteObject(bmp);
}

static HCURSOR cu_info_cursor(void)
{
    CURSORINFO ci;
    ZeroMemory(&ci, sizeof ci);
    ci.cbSize = sizeof ci;
    if (!GetCursorInfo(&ci)) return (HCURSOR)(ULONG_PTR)1;
    return ci.hCursor;
}

static void cu_rect(const char *what, const RECT *r)
{
    RECT v;
    v.left = GetSystemMetrics(SM_XVIRTUALSCREEN);
    v.top = GetSystemMetrics(SM_YVIRTUALSCREEN);
    v.right = v.left + GetSystemMetrics(SM_CXVIRTUALSCREEN);
    v.bottom = v.top + GetSystemMetrics(SM_CYVIRTUALSCREEN);
    if (EqualRect(r, &v))
        printf(" %s=screen", what);
    else
        printf(" %s=%ld,%ld,%ld,%ld", what, r->left, r->top, r->right, r->bottom);
}

static void cu_clip(const char *what)
{
    RECT r;
    SetRectEmpty(&r);
    if (!GetClipCursor(&r))
        printf(" %s=fail", what);
    else
        cu_rect(what, &r);
}

static void cu_set_clip(const char *what, LONG l, LONG t, LONG r, LONG b)
{
    RECT want;
    BOOL ok;
    DWORD err;
    SetRect(&want, l, t, r, b);
    SetLastError(0xdead);
    ok = ClipCursor(&want);
    err = GetLastError();
    printf(" %s:%d", what, ok);
    if (!ok) printf("/%lu", err);
    cu_clip("got");
}

static void cu_pos_at(int x, int y)
{
    POINT p;
    SetCursorPos(x, y);
    GetCursorPos(&p);
    printf(" %d,%d>%ld,%ld", x, y, p.x, p.y);
}

/* 另一条线程看到的显示计数、光标 */
typedef struct {
    int hide, show, left_hidden;
    HCURSOR seen, seen_info, before_set;
    HCURSOR set_to;
} cu_thread_box;

static DWORD WINAPI cu_thread_count(void *p)
{
    cu_thread_box *b = (cu_thread_box *)p;
    b->hide = ShowCursor(FALSE);
    b->show = ShowCursor(TRUE);
    b->left_hidden = ShowCursor(FALSE); /* 走的时候不还 */
    return 0;
}

static DWORD WINAPI cu_thread_cursor(void *p)
{
    cu_thread_box *b = (cu_thread_box *)p;
    b->seen = GetCursor();
    b->seen_info = cu_info_cursor();
    b->before_set = SetCursor(b->set_to);
    return 0;
}

static void cu_run_thread(LPTHREAD_START_ROUTINE f, cu_thread_box *b)
{
    HANDLE t = CreateThread(NULL, 0, f, b, 0, NULL);
    if (t) {
        WaitForSingleObject(t, 2000);
        CloseHandle(t);
    }
}

static HWND cu_popup(const WCHAR *cls, int x, int y)
{
    return CreateWindowExW(WS_EX_TOOLWINDOW, cls, L"cursor", WS_POPUP | WS_VISIBLE, x, y, 120, 80, NULL, NULL,
                           GetModuleHandleW(NULL), NULL);
}

/* 子进程：自己的窗口拿到前台、把光标关在 (30,40)-(130,140)、告诉父进程，等父进程说完了就退（不放开） */
static int cursor_child(void)
{
    const WCHAR *line = wcsstr(GetCommandLineW(), L"--cursor-child");
    unsigned long parent = 0;
    WCHAR name[64];
    HANDLE clipped, done;
    HWND w;
    WNDCLASSEXW wc;
    RECT r;
    MSG m;
    DWORD start;
    if (line) parent = wcstoul(line + 15, NULL, 10);
    ZeroMemory(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = DefWindowProcW;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"kcurchild";
    RegisterClassExW(&wc);
    w = cu_popup(L"kcurchild", 420, 100);
    SetForegroundWindow(w);
    AllowSetForegroundWindow(ASFW_ANY);
    SetRect(&r, 30, 40, 130, 140);
    ClipCursor(&r);
    wsprintfW(name, L"keainie-cursor-clipped-%lu", parent);
    clipped = OpenEventW(EVENT_MODIFY_STATE, FALSE, name);
    wsprintfW(name, L"keainie-cursor-done-%lu", parent);
    done = OpenEventW(SYNCHRONIZE, FALSE, name);
    if (clipped) SetEvent(clipped);
    start = GetTickCount();
    while (done && WaitForSingleObject(done, 0) != WAIT_OBJECT_0 && GetTickCount() - start < 3000) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(10);
    }
    ExitProcess(0); /* 不放开、不销毁窗口就退 */
}

static void cu_child_run(const char *key, HWND mine)
{
    WCHAR self[MAX_PATH], cmd[MAX_PATH + 64], name[64];
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    HANDLE clipped, done;
    DWORD pid = GetCurrentProcessId(), fg_pid = 0;
    printf("Window/%s\t", key);
    wsprintfW(name, L"keainie-cursor-clipped-%lu", (unsigned long)pid);
    clipped = CreateEventW(NULL, TRUE, FALSE, name);
    wsprintfW(name, L"keainie-cursor-done-%lu", (unsigned long)pid);
    done = CreateEventW(NULL, TRUE, FALSE, name);
    ZeroMemory(&si, sizeof si);
    si.cb = sizeof si;
    if (!clipped || !done || !GetModuleFileNameW(NULL, self, MAX_PATH)) {
        printf("fail:setup\n");
        return;
    }
    wsprintfW(cmd, L"\"%s\" --cursor-child %lu", self, (unsigned long)pid);
    if (!CreateProcessW(self, cmd, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        printf("fail:start:%lu\n", GetLastError());
        CloseHandle(clipped);
        CloseHandle(done);
        return;
    }
    if (WaitForSingleObject(clipped, 3000) != WAIT_OBJECT_0) {
        printf("child_timeout");
    } else {
        cu_clip("clipped");
        GetWindowThreadProcessId(GetForegroundWindow(), &fg_pid);
        printf(" fg_child=%d", fg_pid == pi.dwProcessId);
        if (mine) {
            BOOL took = SetForegroundWindow(mine);
            printf(" take=%d fg_mine=%d", took, GetForegroundWindow() == mine);
            cu_clip("after_take");
        }
        SetEvent(done);
        WaitForSingleObject(pi.hProcess, 3000);
        cu_clip("after_exit");
    }
    printf("\n");
    ClipCursor(NULL);
    SetEvent(done);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    CloseHandle(clipped);
    CloseHandle(done);
}

static void probe_cursor(void)
{
    /* 4×2 的图标：掩码一行占两个字节（WORD 对齐）。第一行 0 0 1 1，第二行 0 1 0 1 */
    static const BYTE mask2[] = {0x30, 0, 0x50, 0};
    static const BYTE mask_clear[] = {0, 0, 0, 0};
    static const DWORD color2[] = {0x00FF0000, 0x00000000, 0x00000000, 0x0000FF00,
                                   0x000000FF, 0x00FFFFFF, 0x00123456, 0x00808080};
    static const DWORD alpha2[] = {0x80FF0000, 0xFF00FF00, 0x00000000, 0x400000FF,
                                   0xFFFFFFFF, 0x01000000, 0x80808080, 0x00FFFFFF};
    /* 只有掩码的 4×4：上两行是 AND，下两行是 XOR */
    static const BYTE mono4[] = {0x30, 0, 0x50, 0, 0xA0, 0, 0xF0, 0};
    static const BYTE and32[128] = {0};
    static BYTE xor32[128];
    HCURSOR again, image, image_new, big;
    HICON made, copy;
    int i, j, k;
    DWORD err;
    BOOL ok;
    WNDCLASSEXW wc;
    HWND w1, w2, plain;
    cu_thread_box box;

    for (i = 0; i < CU_N; i++) cu_handles[i] = LoadCursorW(NULL, MAKEINTRESOURCEW(cu_system[i].id));
    for (i = 0; i < CU_N; i++) {
        const char *same = "-";
        for (j = 0; j < i; j++)
            if (cu_handles[j] && cu_handles[j] == cu_handles[i]) {
                same = cu_system[j].name;
                break;
            }
        again = LoadCursorW(NULL, MAKEINTRESOURCEW(cu_system[i].id));
        image = (HCURSOR)LoadImageW(NULL, MAKEINTRESOURCEW(cu_system[i].id), IMAGE_CURSOR, 0, 0, LR_SHARED | LR_DEFAULTSIZE);
        image_new = (HCURSOR)LoadImageW(NULL, MAKEINTRESOURCEW(cu_system[i].id), IMAGE_CURSOR, 0, 0, LR_DEFAULTSIZE);
        big = (HCURSOR)LoadImageW(NULL, MAKEINTRESOURCEW(cu_system[i].id), IMAGE_CURSOR, 64, 64, LR_SHARED);
        printf("Window/cursor_sys_%s\tok=%d same_as=%s again=%d ansi=%d shared=%d unshared=%s big_shared=%d\n", cu_system[i].name,
               cu_handles[i] != NULL, same, again == cu_handles[i],
               LoadCursorA(NULL, MAKEINTRESOURCEA(cu_system[i].id)) == cu_handles[i], image == cu_handles[i],
               !image_new ? "0" : image_new == cu_handles[i] ? "same" : "new", big == cu_handles[i]);
        if (image_new && image_new != cu_handles[i]) DestroyCursor(image_new);
    }
    for (i = 0; i < CU_N; i++) {
        char key[64];
        snprintf(key, sizeof key, "cursor_shape_%s", cu_system[i].name);
        cu_info(key, cu_handles[i]);
    }
    {
        ICONINFOEXW ix;
        const WCHAR *base;
        ZeroMemory(&ix, sizeof ix);
        ix.cbSize = sizeof ix;
        ok = GetIconInfoExW(cu_handles[0], &ix);
        base = wcsrchr(ix.szModName, L'\\');
        base = base ? base + 1 : ix.szModName;
        printf("Window/cursor_infoex\tok=%d icon=%d res=%u module=", ok, ix.fIcon, (unsigned)ix.wResID);
        for (; *base; base++) putchar(*base >= 'A' && *base <= 'Z' ? *base + 32 : *base < 128 ? *base : '?');
        printf(" name=%d full=", ix.szResName[0] != 0);
        for (base = ix.szModName; *base; base++) putchar(*base >= 'A' && *base <= 'Z' ? *base + 32 : *base < 128 ? *base : '?');
        printf(" user32_same=%d\n", LoadImageW(GetModuleHandleW(L"user32.dll"), MAKEINTRESOURCEW(32512), IMAGE_CURSOR, 0, 0,
                                                 LR_SHARED | LR_DEFAULTSIZE) == cu_handles[0]);
        if (ix.hbmMask) DeleteObject(ix.hbmMask);
        if (ix.hbmColor) DeleteObject(ix.hbmColor);
    }
    /* 系统光标删不删得掉 */
    {
        ICONINFO ii;
        BOOL still;
        SetLastError(0xdead);
        ok = DestroyCursor(cu_handles[0]);
        err = GetLastError();
        ZeroMemory(&ii, sizeof ii);
        still = GetIconInfo(cu_handles[0], &ii);
        if (ii.hbmMask) DeleteObject(ii.hbmMask);
        if (ii.hbmColor) DeleteObject(ii.hbmColor);
        printf("Window/cursor_destroy_system\tret=%d err=%lu still=%d again=%d\n", ok, err, still,
               LoadCursorW(NULL, MAKEINTRESOURCEW(32512)) == cu_handles[0]);
    }

    /* 自己建的 */
    made = cu_make(FALSE, 3, 1, mask2, 4, 2, color2);
    cu_info("icon_indirect_cursor", made);
    copy = CopyIcon(made);
    printf("Window/icon_copy\tnew=%d\n", copy && copy != made);
    cu_info("icon_copy_info", copy);
    SetLastError(0xdead);
    ok = DestroyIcon(made);
    err = GetLastError();
    printf("Window/icon_destroy\tfirst=%d err=%lu", ok, err);
    SetLastError(0xdead);
    ok = DestroyIcon(made);
    err = GetLastError();
    printf(" second=%d err=%lu", ok, err);
    printf(" copy=%d\n", DestroyIcon(copy));
    cu_info("icon_after_destroy", made);
    made = cu_make(TRUE, 3, 1, mask2, 4, 2, color2);
    cu_info("icon_indirect_icon", made);
    DestroyIcon(made);
    made = cu_make(TRUE, 3, 1, mono4, 4, 2, NULL);
    cu_info("icon_indirect_mono", made);
    DestroyIcon(made);
    made = cu_make(FALSE, 1, 1, mono4, 4, 2, NULL);
    cu_info("icon_indirect_mono_cursor", made);
    DestroyIcon(made);
    {
        ICONINFO ii;
        ZeroMemory(&ii, sizeof ii);
        ii.fIcon = TRUE;
        SetLastError(0xdead);
        made = CreateIconIndirect(&ii);
        err = GetLastError();
        printf("Window/icon_indirect_nomask\tret=%d err=%lu\n", made != NULL, err);
        if (made) DestroyIcon(made);
    }
    for (k = 0; k < 128; k++) xor32[k] = (BYTE)(k * 37);
    made = CreateCursor(GetModuleHandleW(NULL), 2, 3, 32, 32, and32, xor32);
    cu_info("icon_create_cursor", made);
    DestroyCursor(made);
    cu_info("icon_invalid", (HICON)(ULONG_PTR)0x1234);
    SetLastError(0xdead);
    ok = DestroyIcon((HICON)(ULONG_PTR)0x1234);
    err = GetLastError();
    printf("Window/icon_destroy_invalid\tret=%d err=%lu\n", ok, err);

    /* 画 */
    made = cu_make(TRUE, 0, 0, mask2, 4, 2, color2);
    cu_draw("draw_normal", made, 6, 4, 1, 1, 0, 0, NULL, DI_NORMAL);
    cu_draw("draw_mask", made, 6, 4, 1, 1, 0, 0, NULL, DI_MASK);
    cu_draw("draw_image", made, 6, 4, 1, 1, 0, 0, NULL, DI_IMAGE);
    cu_draw("draw_stretch", made, 8, 4, 0, 0, 8, 4, NULL, DI_NORMAL);
    cu_draw("draw_brush", made, 6, 4, 1, 1, 0, 0, (HBRUSH)GetStockObject(WHITE_BRUSH), DI_NORMAL);
    cu_draw("draw_clipped", made, 4, 2, -1, -1, 0, 0, NULL, DI_NORMAL);
    {
        HDC dc;
        HBITMAP bmp;
        DWORD *px = cu_dib(&dc, &bmp, 40, 40, 0x00336699);
        if (px) {
            ok = DrawIcon(dc, 2, 2, made);
            GdiFlush();
            printf("Window/draw_icon_default\tok=%d", ok);
            for (i = 0; i < 40; i += 3) printf(" %08lx", (unsigned long)px[(2 + i) * 40 + 2 + i]);
            printf(" right=%08lx below=%08lx\n", (unsigned long)px[3 * 40 + 34], (unsigned long)px[34 * 40 + 3]);
            DeleteDC(dc);
            DeleteObject(bmp);
        }
    }
    DestroyIcon(made);
    made = cu_make(TRUE, 0, 0, mask_clear, 4, 2, alpha2);
    cu_draw("draw_alpha", made, 6, 4, 1, 1, 0, 0, NULL, DI_NORMAL);
    cu_draw("draw_alpha_image", made, 6, 4, 1, 1, 0, 0, NULL, DI_IMAGE);
    cu_draw("draw_alpha_mask", made, 6, 4, 1, 1, 0, 0, NULL, DI_MASK);
    cu_info("icon_alpha_info", made);
    DestroyIcon(made);
    made = cu_make(TRUE, 0, 0, mono4, 4, 2, NULL);
    cu_draw("draw_mono", made, 6, 4, 1, 1, 0, 0, NULL, DI_NORMAL);
    DestroyIcon(made);
    cu_draw("draw_invalid", (HICON)(ULONG_PTR)0x1234, 2, 1, 0, 0, 0, 0, NULL, DI_NORMAL);

    /* 显示计数 */
    /* CURSORINFO 的标志不打：跑题的机器上一直是 CURSOR_SUPPRESSED（2），和有鼠标的桌面不一样 */
    printf("Window/cursor_show\tmouse=%d", GetSystemMetrics(SM_MOUSEPRESENT));
    {
        static const int seq[] = {0, 0, 1, 1, 1, 0, 0, 1};
        for (i = 0; i < (int)(sizeof seq / sizeof seq[0]); i++) {
            int r = ShowCursor(seq[i]);
            printf(" %c%d", seq[i] ? '+' : '-', r);
        }
    }
    printf("\n");
    ZeroMemory(&box, sizeof box);
    cu_run_thread(cu_thread_count, &box);
    {
        int mine = ShowCursor(TRUE);
        printf("Window/cursor_show_thread\thide=%d show=%d left=%d main_show=%d\n", box.hide, box.show, box.left_hidden, mine);
        while (mine > 0) mine = ShowCursor(FALSE);
        while (mine < 0) mine = ShowCursor(TRUE);
    }

    /* 换光标 */
    {
        HCURSOR prev = SetCursor(cu_handles[3]);
        printf("Window/cursor_set\tfirst_prev=%s get=%s info=%s", cu_which(prev), cu_which(GetCursor()), cu_which(cu_info_cursor()));
        prev = SetCursor(NULL);
        printf(" null_prev=%s get=%s info=%s", cu_which(prev), cu_which(GetCursor()), cu_which(cu_info_cursor()));
        SetLastError(0xdead);
        prev = SetCursor((HCURSOR)(ULONG_PTR)0x1234);
        err = GetLastError();
        printf(" bad_prev=%s err=%lu get=%s", cu_which(prev), err, cu_which(GetCursor()));
        prev = SetCursor(cu_handles[0]);
        printf(" back_prev=%s get=%s\n", cu_which(prev), cu_which(GetCursor()));
    }
    ZeroMemory(&box, sizeof box);
    SetCursor(cu_handles[3]);
    box.set_to = cu_handles[1];
    cu_run_thread(cu_thread_cursor, &box);
    printf("Window/cursor_set_thread\tseen=%s info=%s before=%s main_get=%s main_info=%s\n", cu_which(box.seen), cu_which(box.seen_info),
           cu_which(box.before_set), cu_which(GetCursor()), cu_which(cu_info_cursor()));
    SetCursor(cu_handles[0]);
    {
        CURSORINFO ci;
        POINT p;
        ZeroMemory(&ci, sizeof ci);
        ci.cbSize = sizeof ci;
        ok = GetCursorInfo(&ci);
        GetCursorPos(&p);
        printf("Window/cursor_info\tok=%d size=%u same_pos=%d", ok, (unsigned)sizeof ci, ci.ptScreenPos.x == p.x && ci.ptScreenPos.y == p.y);
        ci.cbSize = 0;
        SetLastError(0xdead);
        ok = GetCursorInfo(&ci);
        err = GetLastError();
        printf(" zero=%d/%lu", ok, err);
        ci.cbSize = sizeof ci + 4;
        SetLastError(0xdead);
        ok = GetCursorInfo(&ci);
        err = GetLastError();
        printf(" bigger=%d/%lu\n", ok, err);
    }

    /* 关在一块里 */
    printf("Window/cursor_clip\t");
    cu_clip("start");
    cu_set_clip("set", 10, 20, 110, 220);
    cu_pos_at(0, 0);
    cu_pos_at(500, 500);
    cu_pos_at(50, 60);
    cu_pos_at(110, 220);
    cu_pos_at(109, 219);
    printf("\n");
    printf("Window/cursor_clip_edges\t");
    cu_set_clip("offscreen", -100, -100, 50, 60);
    cu_set_clip("empty", 100, 100, 100, 100);
    cu_pos_at(0, 0);
    cu_set_clip("reversed", 200, 200, 100, 100);
    cu_set_clip("outside", 5000, 5000, 6000, 6000);
    {
        SetLastError(0xdead);
        ok = ClipCursor(NULL);
        err = GetLastError();
        printf(" null:%d", ok);
        cu_clip("got");
        SetLastError(0xdead);
        ok = GetClipCursor(NULL);
        err = GetLastError();
        printf(" get_null=%d/%lu\n", ok, err);
    }

    ZeroMemory(&wc, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = DefWindowProcW;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.hCursor = cu_handles[3];
    wc.lpszClassName = L"kcur";
    RegisterClassExW(&wc);
    wc.hCursor = NULL;
    wc.lpszClassName = L"kcur0";
    RegisterClassExW(&wc);

    w1 = cu_popup(L"kcur", 300, 300);
    printf("Window/cursor_clip_destroy\tfg=%d", SetForegroundWindow(w1));
    cu_set_clip("set", 10, 20, 110, 220);
    DestroyWindow(w1);
    cu_clip("after_destroy");
    printf("\n");
    ClipCursor(NULL);
    w1 = cu_popup(L"kcur", 300, 300);
    w2 = cu_popup(L"kcur", 450, 300);
    printf("Window/cursor_clip_foreground\tfg=%d", SetForegroundWindow(w1));
    cu_set_clip("set", 10, 20, 110, 220);
    printf(" fg2=%d now2=%d", SetForegroundWindow(w2), GetForegroundWindow() == w2);
    cu_clip("after_switch");
    ShowWindow(w2, SW_MINIMIZE);
    cu_clip("after_minimize");
    printf("\n");
    ClipCursor(NULL);
    DestroyWindow(w2);
    SetForegroundWindow(w1);
    cu_child_run("cursor_clip_child_take", w1);
    cu_child_run("cursor_clip_child_exit", NULL);
    DestroyWindow(w1);
    ClipCursor(NULL);

    /* WM_SETCURSOR 交给 DefWindowProc */
    w1 = CreateWindowExW(0, L"kcur", L"c", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, GetModuleHandleW(NULL), NULL);
    plain = CreateWindowExW(0, L"kcur0", L"c", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, GetModuleHandleW(NULL), NULL);
    {
        static const int hits[] = {HTCLIENT, HTCAPTION, HTLEFT, HTRIGHT, HTTOP, HTBOTTOM, HTTOPLEFT, HTTOPRIGHT, HTBOTTOMLEFT,
                                   HTBOTTOMRIGHT, HTNOWHERE, HTVSCROLL, HTSYSMENU, HTGROWBOX, HTBORDER};
        printf("Window/cursor_wm_setcursor\t");
        for (i = 0; i < (int)(sizeof hits / sizeof hits[0]); i++) {
            LRESULT r;
            SetCursor(cu_handles[1]);
            r = SendMessageW(w1, WM_SETCURSOR, (WPARAM)w1, MAKELPARAM(hits[i], WM_MOUSEMOVE));
            printf("%s%d:%ld:%s", i ? " " : "", hits[i], (long)r, cu_which(GetCursor()));
        }
        SetCursor(cu_handles[1]);
        printf(" plain:%ld:%s", (long)SendMessageW(plain, WM_SETCURSOR, (WPARAM)plain, MAKELPARAM(HTCLIENT, WM_MOUSEMOVE)),
               cu_which(GetCursor()));
        SetCursor(cu_handles[1]);
        printf(" other_hwnd:%ld:%s\n", (long)SendMessageW(w1, WM_SETCURSOR, (WPARAM)plain, MAKELPARAM(HTCLIENT, WM_MOUSEMOVE)),
               cu_which(GetCursor()));
    }
    DestroyWindow(w1);
    DestroyWindow(plain);
    SetCursor(cu_handles[0]);
    printf("Window/cursor_done\t1\n");
}
