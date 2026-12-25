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
 * 窗口类（ADR 0227，文档「RegisterClassExW」「GetClassInfoExW」「UnregisterClassW」「WNDCLASSEXW」「About Window Classes」、系统错误码）：
 * 原子在不在 0xC000～0xFFFF、重名和大小写、GetClassInfoExW 读回来的字段（只打「是不是同一个」，不打句柄、地址、原子的号）、
 * 换一个实例、全局类、名字多长、拿原子查、注销以后。错误码在调用后单独一句读，不和别的调用放在同一个 printf 的参数里。
 * 类的原子和别的表（ADR 0228，顾问提醒）：和全局原子表（「GlobalAddAtomW」「GlobalFindAtomW」「GlobalGetAtomNameW」）、
 * 注册的窗口消息（「RegisterWindowMessageW」）、注册的剪贴板格式（「RegisterClipboardFormatW」「GetClipboardFormatNameW」）是不是同一张表、同名是不是同一个号。
 * 每一段另打一行细节（`Window/<段>_detail`，ADR 0233）：几种消息收到时的参数，照文档「WINDOWPOS」「WM_WINDOWPOSCHANGING」「WM_GETICON」
 * 「WM_IME_SETCONTEXT」「WM_IME_NOTIFY」「WM_NCPAINT」「WM_ERASEBKGND」「WM_MOVE」「WM_ACTIVATE」「WM_NCACTIVATE」「WM_ACTIVATEAPP」「WM_SETFOCUS」
 * 「WM_KILLFOCUS」「WM_SHOWWINDOW」：别的窗口只打有没有（w）、线程号只打是不是 0，DC 打是哪一类；原来那一行不变。
 * 依据：文档「CreateWindowExW」「ShowWindow」「UpdateWindow」「DestroyWindow」「Window Messages」；
 * 环境（会话、窗口站、桌面）：「ProcessIdToSessionId」「GetUserObjectInformationW」「Window Stations」。
 * 原始输入（w_raw.h，ADR 0261）：注册、再注册、去掉、给错，读回来的表。
 * 光标和图标（w_cursor.h，ADR 0287）：系统光标、自己建的、画出来的点、显示计数、换光标、关在一块里。
 * 区域、裁剪、画笔、鼠标捕获（w_region.h，ADR 0289）：区域对象怎么合、DC 只画在哪块里、SaveDC、视口原点、ExtCreatePen、DrawEdge、SetCapture。
 * 禁用窗口（w_enable.h，ADR 0290）：EnableWindow 的答案和消息、焦点、点禁用的窗口谁收到、出错框开着时主人禁用。
 * 显示器和屏幕的格式（w_monitor.h，ADR 0291）：EnumDisplayMonitors、GetDpiForMonitor、EnumDisplaySettingsW、双击时间、
 *   GetDIBits 的掩码、BI_BITFIELDS 的 DIB section、SetProcessDpiAwarenessContext（真游戏 SDL3 一开头要的）。
 * 键盘布局（w_keyboard.h，ADR 0293）：GetKeyboardLayout、MapVirtualKeyExW 五种换法、ToUnicodeEx、GetKeyNameTextW、VkKeyScanExW。
 * 显示设备和显示配置（w_display.h，ADR 0296）：EnumDisplayDevicesW、GetDisplayConfigBufferSizes、QueryDisplayConfig、
 *   DisplayConfigGetDeviceInfo、D3DKMTOpenAdapterFromLuid、D3DKMTOpenAdapterFromGdiDisplayName。
 * 剪贴板（w_clipboard.h）：谁能打开、自动有的格式、说好要了才给的、主人没了、盯着的、别的程序放的；会先清空剪贴板。
 * 200 秒还没完就自己退出（卡在等别的进程答消息时，不拖住整个工作流）。
 * 编译：answers.sh build-window <输出.exe> */
#include <windows.h>
#include <stdio.h>
#include <limits.h>

#define MOST 512
static UINT seen[MOST];
static WPARAM seen_w[MOST];
static LPARAM seen_l[MOST];
/* 收到时就记下的细节（WINDOWPOS 这类指针过后就不在了）；空的是这种消息不打细节 */
static char seen_d[MOST][72];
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

static LRESULT CALLBACK class_proc(HWND w, UINT msg, WPARAM wp, LPARAM lp) { return DefWindowProcW(w, msg, wp, lp); }

/* 原子在哪一段：0 是没有，0xC000 以上是字符串原子那一段，别的打 low */
static const char *atom_range(ATOM a) { return a == 0 ? "none" : a >= 0xC000 ? "c000" : "low"; }

/* 注册一次：成功没有、原子在哪一段、失败时的错误码 */
static ATOM class_register(const char *id, const WNDCLASSEXW *wc)
{
    ATOM a; DWORD e;
    SetLastError(0);
    a = RegisterClassExW(wc);
    e = GetLastError();
    printf("Window/class_%s\tok=%d range=%s err=%lu\n", id, a != 0, atom_range(a), a ? 0UL : (unsigned long)e);
    return a;
}

/* 查一次：成功没有（文档说答 BOOL，按整个值判）、失败时的错误码；给了原子（不是 0）的再打答的低 16 位是不是这个原子
 * （Codex T-256：以前拿 0 比，恒假） */
static void class_find(const char *id, HINSTANCE instance, LPCWSTR name, ATOM atom)
{
    WNDCLASSEXW got; BOOL r; DWORD e;
    ZeroMemory(&got, sizeof(got)); got.cbSize = sizeof(got);
    SetLastError(0);
    r = GetClassInfoExW(instance, name, &got);
    e = GetLastError();
    printf("Window/class_%s\tok=%d", id, r != 0);
    if (atom) printf(" same_atom=%d", r != 0 && LOWORD(r) == atom);
    printf(" err=%lu\n", r ? 0UL : (unsigned long)e);
}

/* 注销一次：答什么、失败时的错误码 */
static void class_drop(const char *id, LPCWSTR name, HINSTANCE instance)
{
    BOOL ok; DWORD e;
    SetLastError(0);
    ok = UnregisterClassW(name, instance);
    e = GetLastError();
    printf("Window/class_%s\tok=%d err=%lu\n", id, ok != 0, ok ? 0UL : (unsigned long)e);
}

static void classes(void)
{
    HINSTANCE self = GetModuleHandleW(NULL), other = GetModuleHandleW(L"kernel32.dll");
    WNDCLASSEXW wc, got; ATOM a, b, g; WCHAR name[300]; int i; BOOL ok, r; DWORD e;
    ZeroMemory(&wc, sizeof(wc));
    wc.cbSize = sizeof(wc); wc.style = CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS; wc.lpfnWndProc = class_proc; wc.cbClsExtra = 8; wc.cbWndExtra = 16;
    wc.hInstance = self; wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW); wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    wc.lpszClassName = L"KeainieClassA";
    a = class_register("first", &wc);
    class_register("again", &wc);
    wc.lpszClassName = L"keainieclassa";
    class_register("other_case", &wc);
    wc.lpszClassName = L"KeainieClassA";

    /* 读回来：样式、额外字节、窗口过程、实例、光标、背景是不是注册时给的，菜单、小图标是不是空的 */
    ZeroMemory(&got, sizeof(got)); got.cbSize = sizeof(got);
    SetLastError(0);
    r = GetClassInfoExW(self, L"KeainieClassA", &got);
    e = GetLastError();
    b = r ? LOWORD(r) : 0;
    printf("Window/class_info\tok=%d same_atom=%d err=%lu style=%X cls=%d wnd=%d proc=%d instance=%d cursor=%d brush=%d menu=%d icon=%d small=%d name=%d\n",
           r != 0, r != 0 && b == a, r ? 0UL : (unsigned long)e, got.style, got.cbClsExtra, got.cbWndExtra, got.lpfnWndProc == class_proc,
           got.hInstance == self, got.hCursor == wc.hCursor, got.hbrBackground == wc.hbrBackground, got.lpszMenuName == NULL,
           got.hIcon == NULL, got.hIconSm == NULL, got.lpszClassName == wc.lpszClassName);
    class_find("info_case", self, L"KEAINIECLASSA", a);
    class_find("info_atom", self, (LPCWSTR)MAKEINTATOM(a), a);
    class_find("info_missing", self, L"KeainieNoSuchClass", 0);
    class_find("info_null_instance", NULL, L"KeainieClassA", a);
    class_find("info_other_instance", other, L"KeainieClassA", a);
    {
        /* 系统的类：拿空实例查按钮 */
        ZeroMemory(&got, sizeof(got)); got.cbSize = sizeof(got);
        SetLastError(0);
        r = GetClassInfoExW(NULL, L"Button", &got);
        e = GetLastError();
        b = r ? LOWORD(r) : 0;
        printf("Window/class_system_button\tok=%d range=%s err=%lu style=%X\n", r != 0, atom_range(b), r ? 0UL : (unsigned long)e, got.style);
    }

    /* 换一个实例注册同一个名字：不是全局类，各管各的 */
    wc.hInstance = other;
    b = class_register("other_instance", &wc);
    printf("Window/class_other_instance_atom\tsame=%d\n", b != 0 && b == a);
    class_drop("drop_other_instance", L"KeainieClassA", other);
    wc.hInstance = self;

    /* 全局类：别的实例再注册同名的 */
    wc.style = CS_GLOBALCLASS; wc.lpszClassName = L"KeainieGlobal";
    g = class_register("global", &wc);
    wc.hInstance = other;
    class_register("global_other_instance", &wc);
    wc.hInstance = self;
    class_find("global_info_null_instance", NULL, L"KeainieGlobal", g);
    class_drop("global_drop", L"KeainieGlobal", self);
    wc.style = 0;

    /* 名字多长：255 个字、256 个字，空名字 */
    for (i = 0; i < 256; i++) name[i] = L'a' + i % 26;
    name[255] = 0; wc.lpszClassName = name;
    if (class_register("name_255", &wc)) class_drop("name_255_drop", name, self);
    name[255] = L'z'; name[256] = 0;
    if (class_register("name_256", &wc)) class_drop("name_256_drop", name, self);
    wc.lpszClassName = L"";
    if (class_register("name_empty", &wc)) class_drop("name_empty_drop", L"", self);

    /* 不对的结构：cbSize 不对、额外字节是负的、没有窗口过程 */
    wc.lpszClassName = L"KeainieBad";
    wc.cbSize = 0;
    if (class_register("bad_size", &wc)) class_drop("bad_size_drop", L"KeainieBad", self);
    wc.cbSize = sizeof(wc); wc.cbClsExtra = -1;
    if (class_register("bad_extra", &wc)) class_drop("bad_extra_drop", L"KeainieBad", self);
    wc.cbClsExtra = 0; wc.lpfnWndProc = NULL;
    if (class_register("no_proc", &wc)) class_drop("no_proc_drop", L"KeainieBad", self);
    wc.lpfnWndProc = class_proc;

    /* 注销：答什么、再注销、注销后查、再注册的原子还是不是那个 */
    class_drop("drop", L"KeainieClassA", self);
    class_drop("drop_again", L"KeainieClassA", self);
    class_find("info_after_drop", self, L"KeainieClassA", 0);
    wc.lpszClassName = L"KeainieClassA";
    b = class_register("after_drop", &wc);
    printf("Window/class_after_drop_atom\tsame=%d\n", b != 0 && b == a);
    SetLastError(0);
    ok = UnregisterClassW((LPCWSTR)MAKEINTATOM(b), self);
    e = GetLastError();
    printf("Window/class_drop_by_atom\tok=%d err=%lu\n", ok != 0, ok ? 0UL : (unsigned long)e);
}

/* 类的原子从哪张表来：拿同一个名字问几张表，只打「有没有」「是不是同一个号」 */
static void class_atoms(void)
{
    HINSTANCE self = GetModuleHandleW(NULL);
    WNDCLASSW wc; ATOM klass, global, again; UINT message, format; WCHAR text[64]; int got;
    ZeroMemory(&wc, sizeof(wc));
    wc.lpfnWndProc = class_proc; wc.hInstance = self; wc.lpszClassName = L"KeainieAtomX";
    klass = RegisterClassW(&wc);
    global = GlobalFindAtomW(L"KeainieAtomX");
    printf("Window/class_atom_global_find\tclass=%d found=%d same=%d\n", klass != 0, global != 0, global != 0 && global == klass);
    got = klass ? (int)GlobalGetAtomNameW(klass, text, 64) : 0;
    printf("Window/class_atom_global_name\tgot=%d same=%d\n", got > 0, got > 0 && lstrcmpW(text, L"KeainieAtomX") == 0);
    message = RegisterWindowMessageW(L"KeainieAtomX");
    printf("Window/class_atom_message\tmessage=%d range=%s same=%d\n", message != 0, message >= 0xC000 && message <= 0xFFFF ? "c000" : "other",
           message != 0 && message == klass);
    format = RegisterClipboardFormatW(L"KeainieAtomX");
    printf("Window/class_atom_format\tformat=%d same_class=%d same_message=%d\n", format != 0, format != 0 && format == klass, format != 0 && format == message);
    got = klass ? GetClipboardFormatNameW(klass, text, 64) : 0;
    printf("Window/class_atom_format_name\tgot=%d same=%d\n", got > 0, got > 0 && lstrcmpW(text, L"KeainieAtomX") == 0);
    global = GlobalAddAtomW(L"KeainieAtomY");
    wc.lpszClassName = L"KeainieAtomY";
    again = RegisterClassW(&wc);
    printf("Window/class_atom_after_global\tglobal=%d class=%d same=%d\n", global != 0, again != 0, again != 0 && again == global);
    message = RegisterWindowMessageW(L"KeainieAtomY");
    printf("Window/class_atom_after_global_message\tsame_class=%d same_global=%d\n", message != 0 && message == again, message != 0 && message == global);
    if (again) UnregisterClassW(L"KeainieAtomY", self);
    if (global) GlobalDeleteAtom(global);
    if (klass) UnregisterClassW(L"KeainieAtomX", self);
}

/* 别的窗口：没有（0）、HWND_TOP 这几个特别的值原样，真的窗口打 w */
static const char *other(HWND h)
{
    static char text[4][16]; static int next;
    char *t = text[next++ % 4];
    if (h == NULL) return "0";
    if (h == HWND_BOTTOM) return "bottom";
    if (h == HWND_TOPMOST) return "topmost";
    if (h == HWND_NOTOPMOST) return "notopmost";
    if (h == main_window) return "self";
    snprintf(t, 16, "w");
    return t;
}

static void detail(char *d, UINT msg, WPARAM wp, LPARAM lp)
{
    d[0] = 0;
    switch (msg) {
    case WM_WINDOWPOSCHANGING: case WM_WINDOWPOSCHANGED: {
        const WINDOWPOS *p = (const WINDOWPOS *)lp;
        snprintf(d, 72, "after=%s %d,%d %dx%d flags=%04X", other(p->hwndInsertAfter), p->x, p->y, p->cx, p->cy, p->flags);
        break;
    }
    case WM_GETICON: snprintf(d, 72, "%lu dpi=%ld", (unsigned long)wp, (long)lp); break;
    case WM_IME_SETCONTEXT: snprintf(d, 72, "%lu %08lX", (unsigned long)wp, (unsigned long)lp); break;
    case WM_IME_NOTIFY: snprintf(d, 72, "%lu %ld", (unsigned long)wp, (long)lp); break;
    case WM_NCPAINT: snprintf(d, 72, "%s", wp == 1 ? "1" : wp ? (GetObjectType((HGDIOBJ)wp) == OBJ_REGION ? "region" : "other") : "0"); break;
    case WM_ERASEBKGND: snprintf(d, 72, "dc=%lu", wp ? (unsigned long)GetObjectType((HGDIOBJ)wp) : 0UL); break;
    case WM_MOVE: snprintf(d, 72, "%d,%d", (short)LOWORD(lp), (short)HIWORD(lp)); break;
    case WM_ACTIVATE: snprintf(d, 72, "%lu other=%s", (unsigned long)LOWORD(wp), other((HWND)lp)); break;
    case WM_NCACTIVATE: snprintf(d, 72, "%lu %s", (unsigned long)wp, lp == 0 ? "0" : lp == -1 ? "-1" : "h"); break;
    case WM_ACTIVATEAPP: snprintf(d, 72, "%lu thread=%d", (unsigned long)wp, lp != 0); break;
    case WM_SETFOCUS: case WM_KILLFOCUS: snprintf(d, 72, "%s", other((HWND)wp)); break;
    case WM_SHOWWINDOW: snprintf(d, 72, "%lu %ld", (unsigned long)wp, (long)lp); break;
    default: break;
    }
}

static LRESULT CALLBACK record(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (count < MOST) { seen[count] = msg; seen_w[count] = wp; seen_l[count] = lp; detail(seen_d[count], msg, wp, lp); count++; }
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
    /* 细节：同样一个接一个，有细节的消息带上 [ ] */
    printf("Window/%s_detail\t", name);
    for (i = 0; i < count && i < MOST; i++) {
        if (seen[i] >= 0xC000) printf(i ? " reg" : "reg");
        else printf(i ? " %04x" : "%04x", seen[i]);
        if (seen_d[i][0]) printf("[%s]", seen_d[i]);
    }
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

#include "w_queue.h"
#include "w_raw.h"
#include "w_input.h"
#include "w_focus.h"
#include "w_destroy.h"
#include "w_close.h"
#include "w_paint.h"
#include "w_endsession.h"
#include "w_fullscreen.h"
#include "w_memdc.h"
#include "w_stretch.h"
#include "w_line.h"
#include "w_text.h"
#include "w_spi.h"
#include "w_enum.h"
#include "w_msgbox.h"
#include "w_cursor.h"
#include "w_region.h"
#include "w_enable.h"
#include "w_monitor.h"
#include "w_keyboard.h"
#include "w_display.h"
#include "w_default.h"
#include "w_menu.h"
#include "w_layout.h"
#include "w_scroll.h"
#include "w_dblclk.h"
#include "w_glyph.h"
#include "w_menubar.h"
#include "w_popup.h"
#include "w_dibsec.h"
#include "w_accel.h"
#include "w_rawin.h"
#include "w_hook.h"
#include "w_nearest.h"
#include "w_numfmt.h"
#include "w_fontlist.h"
#include "w_sysmenu.h"
#include "w_async.h"
#include "w_outline.h"
#include "w_again.h"
#include "w_send.h"
#include "w_owner.h"
#include "w_blend.h"
#include "w_more.h"
#include "w_bars.h"
#include "w_notify.h"
#include "w_side.h"
#include "w_outside.h"
#include "w_state.h"
#include "w_drives.h"
#include "w_dibpal.h"
#include "w_watch.h"
#include "w_clipboard.h"
#include "w_zorder.h"
#include "w_zorder2.h"
#include "w_zorder3.h"
#include "w_zoom.h"
#include "w_zoom2.h"
#include "w_classver.h"
#include "w_edges.h"
#include "w_memfont.h"
#include "w_shapes.h"
#include "w_lowmem.h"
#include "w_cbt.h"
#include "w_defproc.h"
#include "w_bits.h"
#include "w_frame.h"
#include "w_hidden.h"
#include "w_ownmenu.h"
#include "w_poplook.h"
#include "w_poppic.h"
#include "w_alpha.h"
#include "w_under.h"
#include "w_dibdraw.h"
#include "w_while.h"
#include "w_seams.h"
#include "w_scrollwin.h"
#include "w_redraw.h"
#include "w_tables.h"
#include "w_masked.h"
#include "w_marlett.h"
#include "w_nofont.h"
#include "w_through.h"
#include "w_menua.h"
#include "w_ansiwin.h"
#include "w_path.h"
#include "w_ask.h"
#include "w_dcs.h"
#include "w_locked.h"
#include "w_odds.h"
#include "w_rops.h"
#include "w_scale.h"
#include "w_shapewin.h"
#include "w_turned.h"
#include "w_kept.h"
#include "w_menutall.h"
#include "w_barchar.h"
#include "w_barpic.h"
#include "w_menumark.h"
#include "w_seethru.h"
#include "w_paintlast.h"
#include "w_ended.h"
#include "w_ddbpic.h"
#include "w_threads.h"

static DWORD WINAPI watchdog(void *p)
{
    (void)p; Sleep(240000);
    printf("Window/watchdog\tgave_up\n"); fflush(stdout);
    ExitProcess(0xEE);
}

int main(void)
{
    WNDCLASSEXW wc = {0}; DWORD session = 0; WCHAR text[64]; DWORD need; USEROBJECTFLAGS flags = {0};
    HWINSTA station = GetProcessWindowStation(); HDESK desk = GetThreadDesktop(GetCurrentThreadId()); MSG m; DWORD start;
    /* 整卷太长，分成三份，能同时跑：first、rest、last，一份一两分钟；不给就都答 */
    int only_first = wcsstr(GetCommandLineW(), L" first") != NULL, only_rest = wcsstr(GetCommandLineW(), L" rest") != NULL;
    int only_last = wcsstr(GetCommandLineW(), L" last") != NULL;
    setvbuf(stdout, NULL, _IONBF, 0);
    if (wcsstr(GetCommandLineW(), L"--spi-child")) return spi_child(); /* w_spi.h 第二版开的子进程 */
    if (wcsstr(GetCommandLineW(), L"--msgbox-child")) return msgbox_child(); /* w_msgbox.h 开的子进程 */
    if (wcsstr(GetCommandLineW(), L"--cursor-child")) return cursor_child(); /* w_cursor.h 开的子进程 */
    if (wcsstr(GetCommandLineW(), L"--clip-child")) return clip_child(); /* w_clipboard.h 开的子进程 */
    if (wcsstr(GetCommandLineW(), L"--while-child")) return while_child(); /* w_while.h 开的子进程 */
    if (wcsstr(GetCommandLineW(), L"--seams-child")) return seams_child(); /* w_seams.h 开的子进程 */
    CloseHandle(CreateThread(NULL, 0, watchdog, NULL, 0, NULL));
    if (only_rest) goto rest;
    if (only_last) goto last;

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
    classes();
    class_atoms();
    wc.cbSize = sizeof(wc); wc.lpfnWndProc = record; wc.hInstance = GetModuleHandleW(NULL);
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW); wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1); wc.lpszClassName = L"KeainieWindowProbe";
    printf("Window/register\t%d\n", RegisterClassExW(&wc) != 0);

    main_window = CreateWindowExW(0, wc.lpszClassName, L"Keainie", WS_OVERLAPPEDWINDOW, 100, 100, 320, 240, NULL, NULL, wc.hInstance, NULL);
    printf("Window/created\t%d error=%lu\n", main_window != NULL, main_window ? 0 : (unsigned long)GetLastError());
    if (!main_window) return 0;
    phase("create");
    where("after_create");
    {
        /* 文档「GetWindowThreadProcessId」：答建窗口的线程号，进程号放进第二个参数（可以不给） */
        DWORD process = 0x5a5a5a5a, thread = GetWindowThreadProcessId(main_window, &process);
        printf("Window/owner\tthread=%d process=%d without=%d\n", thread == GetCurrentThreadId(), process == GetCurrentProcessId(),
               GetWindowThreadProcessId(main_window, NULL) == thread);
    }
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
    /* 大小没变（ADR 0259）：还问不问最大最小、算不算客户区、标志里多不多 SWP_NOSIZE */
    SetWindowPos(main_window, NULL, 0, 0, 400, 300, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    phase("same_size");
    /* 只挪不改大小（ADR 0259）：问不问最大最小、算不算客户区，WM_MOVE 带什么 */
    SetWindowPos(main_window, NULL, 150, 120, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    phase("move");
    where("after_move");
    DestroyWindow(main_window);
    phase("destroy");
    printf("Window/after_destroy\talive=%d\n", IsWindow(main_window) != 0);
    {
        /* 窗口已经不在了：答几、错误码、进程号那一格动没动 */
        DWORD process = 0x5a5a5a5a, thread;
        SetLastError(0);
        thread = GetWindowThreadProcessId(main_window, &process);
        printf("Window/owner_after_destroy\t%lu error=%lu process=%s\n", (unsigned long)thread, (unsigned long)GetLastError(),
               process == 0x5a5a5a5a ? "untouched" : process == 0 ? "zero" : "other");
    }
    /* 消息队列八题（w_queue.h）：答错了也照样走到 END，END 只说程序走完了 */
    probe_queue();
    /* 原始输入二十来题（w_raw.h，ADR 0261） */
    probe_raw();
    /* 键盘、鼠标输入（w_input.h，ADR 0271） */
    probe_input();
    /* 前台、焦点、计时器（w_focus.h，ADR 0273） */
    probe_focus();
    /* 销毁、隐藏窗口（w_destroy.h，ADR 0275） */
    probe_destroy();
    /* 关窗口、点后台窗口的第一下（w_close.h，ADR 0276） */
    probe_close();
    /* 要画的地方和 WM_PAINT（w_paint.h，ADR 0277） */
    probe_paint();
    /* 结束会话那两条消息交给 DefWindowProc（w_endsession.h，ADR 0279） */
    probe_endsession();
    /* 无边框全屏要用的几样（w_fullscreen.h，ADR 0280） */
    probe_fullscreen();
    /* 内存 DC、位图、BitBlt（w_memdc.h，ADR 0281） */
    probe_memdc();
    /* 缩放拷贝、程序内存的像素直接画、读回像素（ADR 0282） */
    probe_stretch();
    probe_line();
    probe_text();
    probe_text_more();
    probe_spi();
    probe_builtin_classes();
    probe_enum();
    probe_msgbox();
    probe_cursor();
    probe_region();
    probe_enable();
    /* 换父窗口带不带 SWP_FRAMECHANGED 看 DPI 感知，声明以前问一遍（w_outside.h） */
    probe_outside_plain();
    probe_seams_plain();
    probe_monitor();
    probe_keyboard();
    probe_display();
    probe_default();
    probe_menu();
    probe_layout();
    probe_scroll();
    probe_dblclk();
    probe_glyph();
    probe_menubar();
    probe_popup();
    probe_dibsec();
    probe_accel();
    probe_restyle_resize();
    probe_rawin();
    probe_hook();
    probe_nearest();
    probe_numfmt();
    probe_fontlist();
    probe_sysmenu();
    probe_async();
    probe_outline();
    probe_again();
    probe_send();
    probe_owner();
    probe_threads();
    probe_seams();
    probe_kept();
    probe_menutall(); probe_menupress(); probe_menusub(); probe_menuroll(); probe_menumax();
    if (only_first) { printf("END\tok\n"); return 0; }
rest:
    probe_blend();
    probe_more();
    probe_bars();
    probe_notify();
    /* 别的线程摆的窗口、后台线程的激活、两条线程连在一起的输入（w_outside.h） */
    probe_outside();
    probe_side();
    probe_state(-1);
    probe_drives();
    probe_dibpal();
    probe_watch();
    probe_clipboard();
    probe_zorder();
    probe_zorder2();
    probe_zorder3();
    probe_zoom();
    probe_zoom2();
    probe_class_version();
    probe_edges();
    probe_lowmem();
    probe_memfont();
    probe_shapes();
    probe_cbt();
    probe_defproc();
    probe_bits();
    probe_frame();
    probe_marlett();
    probe_hidden();
    if (only_rest) { printf("END_rest\tok\n"); return 0; }
last:
    say_per_monitor(); /* 自己一份跑时，前面声明过的这里没有 */
    probe_ownmenu();
    probe_poplook();
    probe_poppic();
    probe_barchar(); probe_barpic(); probe_barlook(); probe_barlate(); probe_barmdi(); probe_menumark(); probe_seethru(); probe_paintlast(); probe_ended(); probe_ddbpic(); probe_hugepath(); probe_hugepoly(); probe_hugescroll();
    probe_alpha();
    probe_under();
    probe_dibdraw();
    probe_while();
    probe_scrollwin();
    probe_redraw();
    probe_tables();
    probe_masked();
    probe_nofont();
    probe_through();
    probe_ansiwin();
    probe_menua();
    probe_path(); probe_path_more(); probe_path_left();
    /* 问的时候都是单独一个程序跑的（真 Windows 2025），排在最后 */
    probe_ask();
    probe_dcs();
    probe_locked();
    probe_odds();
    probe_rops();
    probe_scale();
    probe_shapewin();
    probe_scrollkids();
    probe_turned_text();
    probe_turned_flip();
    probe_turned_source();
    probe_turned_more();
    printf("%s\tok\n", only_last ? "END_last" : "END");
    return 0;
}
