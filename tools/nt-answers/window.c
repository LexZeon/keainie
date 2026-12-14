/* SPDX-License-Identifier: MIT
 * 探路（ADR 0214）：GitHub 上的真 Windows 能不能开窗口、窗口过程收到哪些消息、次序稳不稳。不算分，答案在 window/。
 * 开一个普通的顶层窗口，分段记下窗口过程收到的消息号：建窗口、显示、画一次、收 200 毫秒的消息、销毁。
 * 只打和机器无关的：消息号的次序、几个稳定的参数（客户区多大、显示的标志），不打句柄和屏幕上的位置；
 * 注册的窗口消息（0xC000 以上，号是动态分的，同一台机器两次都可能不一样）打成 reg。
 * 系统指标（GetSystemMetrics 0～99，文档「GetSystemMetrics」）原样打：底座照这个答和机器无关的那些，和屏幕有关的照 Mac 的显示器。
 * 系统颜色（文档「GetSysColor」「GetSysColorBrush」「GetObject」「LOGBRUSH」）：0～30 号加几个超范围的，颜色原样打；
 * 画刷只打有没有、是不是纯色、颜色和 GetSysColor 的一不一样（不打句柄）。题单照 Codex T-249 的题稿。
 * GDI 的前一半（游戏窗口要的那些，ADR 0222，顾问划的范围）：库存对象（文档「GetStockObject」，0～19 号加几个超范围的）是哪一类、
 * GetObject 要几个字节、画刷画笔的样式颜色；删库存对象、系统颜色画刷答什么、删了还在不在；屏幕的 DC（「GetDC」「GetDeviceCaps」）；
 * 窗口的 DC、WM_PAINT 里 BeginPaint 给的（「BeginPaint」「PAINTSTRUCT」）、FillRect 用系统颜色加 1 和库存画刷答什么（「FillRect」）。不打句柄。
 * 依据：文档「CreateWindowExW」「ShowWindow」「UpdateWindow」「DestroyWindow」「Window Messages」；
 * 环境（会话、窗口站、桌面）：「ProcessIdToSessionId」「GetUserObjectInformationW」「Window Stations」。
 * 20 秒还没完就自己退出（卡在等别的进程答消息时，不拖住整个工作流）。
 * 编译：answers.sh build-window <输出.exe> */
#include <windows.h>
#include <stdio.h>
#include <limits.h>

#define MOST 512
static UINT seen[MOST];
static WPARAM seen_w[MOST];
static LPARAM seen_l[MOST];
static int count;
static HWND main_window;
/* 第一次 WM_PAINT 里看到的：DC 是哪一类、要不要擦背景、要画的地方是不是整个客户区、两次 FillRect、EndPaint 答什么 */
static int paints;
static DWORD paint_type;
static int paint_erase, paint_whole, paint_fill_color, paint_fill_stock, paint_end;

static void first_paint(HWND w)
{
    PAINTSTRUCT ps; RECT c = {0};
    HDC dc = BeginPaint(w, &ps);
    if (paints++ == 0) {
        GetClientRect(w, &c);
        paint_type = dc ? GetObjectType(dc) : 0;
        paint_erase = ps.fErase != 0;
        paint_whole = EqualRect(&ps.rcPaint, &c) != 0;
        paint_fill_color = FillRect(dc, &ps.rcPaint, (HBRUSH)(COLOR_WINDOW + 1));
        paint_fill_stock = FillRect(dc, &ps.rcPaint, (HBRUSH)GetStockObject(WHITE_BRUSH));
        paint_end = EndPaint(w, &ps);
    } else {
        EndPaint(w, &ps);
    }
}

/* 一个 GDI 对象：哪一类、GetObject 不给地方要几个字节；画刷打样式、颜色，画笔打样式、宽、颜色，调色板打几项 */
static void gdi_object(const char *id, HGDIOBJ h)
{
    DWORD type = h ? GetObjectType(h) : 0;
    printf("Window/%s\tthere=%d type=%lu size=%d", id, h != NULL, (unsigned long)type, h ? GetObjectW(h, 0, NULL) : 0);
    if (type == OBJ_BRUSH) {
        union { LOGBRUSH b; ULONGLONG align; } u;
        int got = GetObjectW(h, sizeof(u.b), &u.b);
        printf(" got=%d style=%u color=%06lX", got, u.b.lbStyle, (unsigned long)u.b.lbColor);
    } else if (type == OBJ_PEN) {
        union { LOGPEN p; ULONGLONG align; } u;
        int got = GetObjectW(h, sizeof(u.p), &u.p);
        printf(" got=%d style=%u width=%ld color=%06lX", got, u.p.lopnStyle, u.p.lopnWidth.x, (unsigned long)u.p.lopnColor);
    } else if (type == OBJ_PAL) {
        WORD entries = 0;
        int got = GetObjectW(h, sizeof(entries), &entries);
        printf(" got=%d entries=%u", got, entries);
    }
    printf("\n");
}

/* GDI 的前一半里不用窗口的：库存对象、删库存对象、系统颜色画刷、屏幕的 DC */
static void gdi_first_half(void)
{
    static const int beyond[] = {-1, 9, 20, 21, 255};
    char id[64]; int i; HGDIOBJ h; HBRUSH brush; HDC dc;
    for (i = 0; i < 20 + (int)(sizeof(beyond) / sizeof(beyond[0])); i++) {
        int index = i < 20 ? i : beyond[i - 20];
        if (index == 9) continue;
        snprintf(id, sizeof id, "stock_%d", index);
        h = GetStockObject(index);
        gdi_object(id, h);
    }
    printf("Window/stock_9\tthere=%d\n", GetStockObject(9) != NULL);
    printf("Window/stock_same\t%d\n", GetStockObject(BLACK_BRUSH) == GetStockObject(BLACK_BRUSH));
    h = GetStockObject(BLACK_BRUSH);
    SetLastError(0);
    printf("Window/stock_delete\tdeleted=%d err=%lu", DeleteObject(h), (unsigned long)GetLastError());
    printf(" type_after=%lu same_after=%d\n", (unsigned long)GetObjectType(h), GetStockObject(BLACK_BRUSH) == h);
    brush = GetSysColorBrush(COLOR_WINDOW);
    gdi_object("syscolor_window", brush);
    SetLastError(0);
    printf("Window/syscolor_delete\tdeleted=%d err=%lu", DeleteObject(brush), (unsigned long)GetLastError());
    printf(" type_after=%lu same_after=%d\n", (unsigned long)GetObjectType(brush), GetSysColorBrush(COLOR_WINDOW) == brush);
    dc = GetDC(NULL);
    printf("Window/screen_dc\tthere=%d type=%lu", dc != NULL, dc ? (unsigned long)GetObjectType(dc) : 0UL);
    if (dc) {
        printf(" dpi=%dx%d planes=%d bits_32=%d width_same=%d height_same=%d brush=%s",
               GetDeviceCaps(dc, LOGPIXELSX), GetDeviceCaps(dc, LOGPIXELSY), GetDeviceCaps(dc, PLANES), GetDeviceCaps(dc, BITSPIXEL) == 32,
               GetDeviceCaps(dc, HORZRES) == GetSystemMetrics(SM_CXSCREEN), GetDeviceCaps(dc, VERTRES) == GetSystemMetrics(SM_CYSCREEN),
               GetCurrentObject(dc, OBJ_BRUSH) == GetStockObject(WHITE_BRUSH) ? "white" : "other");
        printf(" released=%d", ReleaseDC(NULL, dc));
        printf(" type_after=%lu", (unsigned long)GetObjectType(dc));
    }
    printf("\n");
}

static LRESULT CALLBACK record(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (count < MOST) { seen[count] = msg; seen_w[count] = wp; seen_l[count] = lp; count++; }
    if (msg == WM_PAINT) { first_paint(w); return 0; }
    return DefWindowProcW(w, msg, wp, lp);
}

/* 这一段收到的消息号，一个接一个；WM_SIZE 带上客户区大小，WM_SHOWWINDOW、WM_ACTIVATE、WM_ACTIVATEAPP 带上第一个参数 */
static void phase(const char *name)
{
    int i;
    printf("Window/%s\t", name);
    for (i = 0; i < count; i++) {
        if (seen[i] >= 0xC000) printf(i ? " reg" : "reg");
        else printf(i ? " %04x" : "%04x", seen[i]);
        if (seen[i] == WM_SIZE) printf("(%lu:%ux%u)", (unsigned long)seen_w[i], LOWORD(seen_l[i]), HIWORD(seen_l[i]));
        if (seen[i] == WM_SHOWWINDOW || seen[i] == WM_ACTIVATE || seen[i] == WM_ACTIVATEAPP || seen[i] == WM_NCACTIVATE)
            printf("(%lu)", (unsigned long)(seen_w[i] & 0xffff));
    }
    if (count >= MOST) printf(" …");
    printf("\n");
    count = 0;
}

static void where(const char *name)
{
    RECT c = {0}, r = {0};
    GetClientRect(main_window, &c); GetWindowRect(main_window, &r);
    printf("Window/%s\tclient=%ldx%ld window=%ldx%ld visible=%d foreground=%d focus=%d active=%d\n", name, c.right - c.left,
           c.bottom - c.top, r.right - r.left, r.bottom - r.top, IsWindowVisible(main_window) != 0,
           GetForegroundWindow() == main_window, GetFocus() == main_window, GetActiveWindow() == main_window);
}

static DWORD WINAPI watchdog(void *p)
{
    (void)p; Sleep(20000);
    printf("Window/watchdog\tgave_up\n"); fflush(stdout);
    ExitProcess(0xEE);
}

int main(void)
{
    WNDCLASSEXW wc = {0}; DWORD session = 0; WCHAR text[64]; DWORD need; USEROBJECTFLAGS flags = {0};
    HWINSTA station = GetProcessWindowStation(); HDESK desk = GetThreadDesktop(GetCurrentThreadId()); MSG m; DWORD start;
    setvbuf(stdout, NULL, _IONBF, 0);
    CloseHandle(CreateThread(NULL, 0, watchdog, NULL, 0, NULL));

    /* 在哪个会话、窗口站、桌面上；窗口站看不看得见（WSF_VISIBLE）；屏幕多大、几个显示器 */
    ProcessIdToSessionId(GetCurrentProcessId(), &session);
    printf("Window/session\t%lu\n", (unsigned long)session);
    text[0] = 0; GetUserObjectInformationW(station, UOI_NAME, text, sizeof(text), &need);
    printf("Window/station\t%ls\n", text);
    GetUserObjectInformationW(station, UOI_FLAGS, &flags, sizeof(flags), &need);
    printf("Window/station_visible\t%d\n", (flags.dwFlags & WSF_VISIBLE) != 0);
    text[0] = 0; GetUserObjectInformationW(desk, UOI_NAME, text, sizeof(text), &need);
    printf("Window/desktop\t%ls\n", text);
    printf("Window/screen\t%dx%d monitors=%d\n", GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), GetSystemMetrics(SM_CMONITORS));
    { int i; for (i = 0; i < 100; i++) printf("Window/metric_%02d\t%d\n", i, GetSystemMetrics(i)); }
    {
        static const int beyond[] = {-1, 31, 32, 255, 65536, INT_MAX, INT_MIN};
        int i;
        for (i = 0; i < 31 + (int)(sizeof(beyond) / sizeof(beyond[0])); i++) {
            int index = i < 31 ? i : beyond[i - 31];
            union { LOGBRUSH b; ULONGLONG align; } u;
            DWORD color = GetSysColor(index);
            HBRUSH brush = GetSysColorBrush(index);
            int got = brush ? GetObjectW(brush, sizeof(u.b), &u.b) : 0;
            printf("Window/color_%d\t%06lX brush=%d", index, (unsigned long)color, brush != NULL);
            if (got == (int)sizeof(u.b))
                printf(" solid=%d same=%d\n", u.b.lbStyle == BS_SOLID, u.b.lbStyle == BS_SOLID && u.b.lbColor == color);
            else
                printf(" object=%d\n", got);
        }
    }

    gdi_first_half();
    wc.cbSize = sizeof(wc); wc.lpfnWndProc = record; wc.hInstance = GetModuleHandleW(NULL);
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW); wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.lpszClassName = L"KeainieWindowProbe";
    printf("Window/register\t%d\n", RegisterClassExW(&wc) != 0);

    main_window = CreateWindowExW(0, wc.lpszClassName, L"Keainie", WS_OVERLAPPEDWINDOW, 100, 100, 320, 240, NULL, NULL, wc.hInstance, NULL);
    printf("Window/created\t%d error=%lu\n", main_window != NULL, main_window ? 0 : (unsigned long)GetLastError());
    if (!main_window) return 0;
    phase("create");
    where("after_create");
    ShowWindow(main_window, SW_SHOWNORMAL);
    phase("show");
    UpdateWindow(main_window);
    phase("update");
    where("after_show");
    for (start = GetTickCount(); GetTickCount() - start < 200;) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); }
        Sleep(10);
    }
    phase("pump");
    printf("Window/paint\tseen=%d type=%lu erase=%d whole=%d fill_color=%d fill_stock=%d end=%d\n", paints > 0, (unsigned long)paint_type,
           paint_erase, paint_whole, paint_fill_color, paint_fill_stock, paint_end);
    {
        /* 先查再还，分开写（参数谁先算没定，第一次交卷就是先还了再查的） */
        PAINTSTRUCT ps; HDC dc = BeginPaint(main_window, &ps);
        DWORD type = dc ? GetObjectType(dc) : 0; int empty = IsRectEmpty(&ps.rcPaint) != 0, erase = ps.fErase != 0, done = EndPaint(main_window, &ps);
        printf("Window/paint_valid\ttype=%lu empty=%d erase=%d end=%d type_after=%lu\n", (unsigned long)type, empty, erase, done,
               dc ? (unsigned long)GetObjectType(dc) : 0UL);
        dc = GetDC(main_window);
        type = dc ? GetObjectType(dc) : 0;
        done = dc ? ReleaseDC(main_window, dc) : 0;
        printf("Window/window_dc\tthere=%d type=%lu released=%d type_after=%lu\n", dc != NULL, (unsigned long)type, done, dc ? (unsigned long)GetObjectType(dc) : 0UL);
    }
    SetWindowPos(main_window, NULL, 0, 0, 400, 300, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    phase("resize");
    where("after_resize");
    DestroyWindow(main_window);
    phase("destroy");
    printf("Window/after_destroy\talive=%d\n", IsWindow(main_window) != 0);
    printf("END\tok\n");
    return 0;
}
