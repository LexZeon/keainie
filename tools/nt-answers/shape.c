/* SPDX-License-Identifier: MIT
 * 窗口的形状（文档「SetWindowRgn」「GetWindowRgn」「GetWindowRgnBox」）：发什么消息、画到哪、点到谁、别的线程和别的进程问得到什么、
 * 和分层窗口、从右往左的窗口叠在一起。每行 Shape/<题>\t<答案>，跟着机器走的放 info_ 开头的行。
 * 画面从屏幕上一点点读（底下垫一扇绿的）：g 垫底的，t 顶层窗口（红），k 子窗口（蓝），o 兄弟（黄），x 顶层的子窗口露出来还没画的。
 * 参数是 child 时是子进程，--local 只跑原题的前 30 行，--edges 另问兄弟的边框和换序。库：-lgdi32 -luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static HWND back, top, kid, other, extra;
static char logs[6000];
static int used, on, looking, quiet_kid;

#define E(x) (SetLastError(777), (x))
static const char *err(void)
{
    static char t[8][16];
    static int i;
    DWORD e = GetLastError();
    i = (i + 1) & 7;
    sprintf(t[i], "%lu", e);
    return t[i];
}
static const char *who(HWND w) { return !w ? "0" : w == top ? "t" : w == kid ? "k" : w == other ? "o" : w == back ? "g" : w == extra ? "e" : "?"; }

static void put_region(char *to, HRGN r, int dx, int dy)
{
    static char buf[60000];
    RGNDATA *d = (RGNDATA *)buf;
    DWORD i, n = GetRegionData(r, sizeof buf, d);
    RECT *q = (RECT *)d->Buffer;
    if (!n) { strcpy(to, "none"); return; }
    if (!d->rdh.nCount) { strcpy(to, "empty"); return; }
    *to = 0;
    if (d->rdh.nCount > 8) to += sprintf(to, "%lu:", d->rdh.nCount);
    for (i = 0; i < d->rdh.nCount && i < 8; i++) to += sprintf(to, "%s%ld,%ld,%ld,%ld", i ? "/" : "", q[i].left + dx, q[i].top + dy, q[i].right + dx, q[i].bottom + dy);
}
static void say_region(const char *name, int kind, HRGN r, int dx, int dy)
{
    char t[600];
    put_region(t, r, dx, dy);
    printf(" %s=%d:%s", name, kind, t);
}
static HRGN box(int a, int b, int c, int d) { return CreateRectRgn(a, b, c, d); }
static HRGN two(int a, int b, int c, int d, int e, int f, int g, int h)
{
    HRGN r = box(a, b, c, d), q = box(e, f, g, h);
    CombineRgn(r, r, q, RGN_OR);
    DeleteObject(q);
    return r;
}

static COLORREF color_of(HWND w)
{
    return w == top || w == extra ? RGB(200, 0, 0) : w == kid ? RGB(0, 0, 200) : w == other ? RGB(200, 200, 0) : RGB(0, 200, 0);
}
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (on && used < 5000 && w != back) {
        if (m == WM_WINDOWPOSCHANGING || m == WM_WINDOWPOSCHANGED) used += sprintf(logs + used, " %s%04x:%x", who(w), m, ((WINDOWPOS *)b)->flags);
        else if (m == WM_NCCALCSIZE || m == WM_ERASEBKGND || m == WM_PAINT || m == WM_MOVE || m == WM_SIZE || m == WM_GETTEXT || m == WM_SYNCPAINT) used += sprintf(logs + used, " %s%04x", who(w), m);
        else if (m == WM_NCPAINT) used += sprintf(logs + used, " %s0085:%s", who(w), a == 1 ? "1" : "r");
        if (looking && (m == WM_WINDOWPOSCHANGING || m == WM_NCCALCSIZE || m == WM_NCPAINT || m == WM_ERASEBKGND || m == WM_WINDOWPOSCHANGED)) {
            HRGN r = box(0, 0, 0, 0);
            used += sprintf(logs + used, "(%d", GetWindowRgn(w, r));
            if (m == WM_NCPAINT && a != 1) {
                RECT q;
                GetWindowRect(w, &q);
                used += sprintf(logs + used, ";");
                put_region(logs + used, (HRGN)a, -q.left, -q.top);
                used += strlen(logs + used);
            }
            used += sprintf(logs + used, ")");
            DeleteObject(r);
        }
    }
    if (m == WM_ERASEBKGND) {
        RECT r = {0, 0, 3000, 3000};
        HBRUSH h = CreateSolidBrush(color_of(w));
        if (w == kid && quiet_kid) return 1;
        FillRect((HDC)a, &r, h);
        DeleteObject(h);
        return 1;
    }
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        BeginPaint(w, &ps);
        if (on && looking && used < 5000) {
            RECT c;
            int k = GetClipBox(ps.hdc, &c);
            used += sprintf(logs + used, "(%ld,%ld,%ld,%ld;%d)", ps.rcPaint.left, ps.rcPaint.top, ps.rcPaint.right, ps.rcPaint.bottom, k);
        }
        EndPaint(w, &ps);
        return 0;
    }
    if (m == WM_USER + 1) return SetWindowRgn(w, (HRGN)a, (BOOL)b);
    if (m == WM_USER + 2) { HRGN r = box(0, 0, 0, 0); LRESULT k = GetWindowRgn(w, r); RECT q; GetRgnBox(r, &q); DeleteObject(r); return k * 100000 + q.right * 300 + q.bottom; }
    return DefWindowProcW(w, m, a, b);
}

static void pump(void)
{
    MSG m;
    int i;
    for (i = 0; i < 4; i++) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(12);
    }
}
static void start(void) { used = 0; logs[0] = 0; on = 1; }
static const char *stop(void) { on = 0; return used ? logs : " -"; }

/* 屏幕上从窗口 w 的左上角起，每隔 step 点读一格，一行一段：连着一样的写成 3t */
static void picture(const char *name, HWND w, int wide, int high, int step)
{
    RECT q;
    int x, y;
    HDC screen = GetDC(NULL), dc = CreateCompatibleDC(screen);
    HBITMAP b = CreateCompatibleBitmap(screen, wide, high);
    HGDIOBJ old = SelectObject(dc, b);
    GetWindowRect(w, &q);
    GdiFlush();
    Sleep(60);
    BitBlt(dc, 0, 0, wide, high, screen, q.left, q.top, SRCCOPY);
    printf(" %s=", name);
    for (y = step / 2; y < high; y += step) {
        char last = 0;
        int n = 0;
        for (x = step / 2; x <= wide; x += step) {
            COLORREF c = x < wide ? GetPixel(dc, x, y) : 0;
            char k = x >= wide ? 0 : c == RGB(0, 200, 0) ? 'g' : c == RGB(200, 0, 0) ? 't' : c == RGB(0, 0, 200) ? 'k' : c == RGB(200, 200, 0) ? 'o' : c == RGB(100, 100, 0) ? 'm' : '?';
            if (k == last) { n++; continue; }
            if (n) printf("%d%c", n, last);
            last = k, n = 1;
        }
        if (n && last) printf("%d%c", n, last);
        printf("|");
    }
    SelectObject(dc, old);
    DeleteObject(b);
    DeleteDC(dc);
    ReleaseDC(NULL, screen);
}

/* 窗口 DC 看得见的那块（从窗口、客户区左上角算） */
static void visible(const char *name, HWND w, int whole)
{
    HRGN r = box(0, 0, 0, 0);
    HDC dc = whole ? GetWindowDC(w) : GetDC(w);
    int k = GetRandomRgn(dc, r, 4);
    POINT p = {0, 0};
    RECT q;
    if (whole) GetWindowRect(w, &q), p.x = q.left, p.y = q.top;
    else ClientToScreen(w, &p);
    say_region(name, k, r, -p.x, -p.y);
    k = GetClipBox(dc, &q);
    printf(" box=%d:%ld,%ld,%ld,%ld", k, q.left, q.top, q.right, q.bottom);
    ReleaseDC(w, dc);
    DeleteObject(r);
}
static void update(const char *name, HWND w)
{
    HRGN r = box(0, 0, 0, 0);
    int k = GetUpdateRgn(w, r, FALSE);
    say_region(name, k, r, 0, 0);
    DeleteObject(r);
}
static const char *at(HWND w, int x, int y)
{
    RECT q;
    POINT p;
    GetWindowRect(w, &q);
    p.x = q.left + x, p.y = q.top + y;
    return who(WindowFromPoint(p));
}
static void shape(const char *name, HWND w)
{
    HRGN r = box(0, 0, 0, 0);
    int k = E(GetWindowRgn(w, r));
    const char *e = err();
    say_region(name, k, r, 0, 0);
    printf(",%s", e);
    DeleteObject(r);
}

static HWND make(DWORD ex, DWORD style, int x, int y, int cx, int cy, HWND parent, const WCHAR *name)
{
    return CreateWindowExW(ex, L"KeainieShape", name, style, x, y, cx, cy, parent, NULL, GetModuleHandleW(NULL), NULL);
}

static void plain_popup(void)
{
    HRGN r;
    int a;
    top = make(0, WS_POPUP | WS_VISIBLE, 100, 100, 200, 150, NULL, L"t");
    pump();
    r = CreateEllipticRgn(0, 0, 200, 150);
    start();
    looking = 1;
    a = E(SetWindowRgn(top, r, TRUE));
    printf("Shape/popup\tret=%d,%s msgs:%s", a, err(), stop());
    start();
    pump();
    printf(" later:%s", stop());
    looking = 0;
    printf(" hit=%s,%s,%s", at(top, 2, 2), at(top, 100, 75), at(top, 198, 148));
    printf("\nShape/given\tkind=%lu", GetObjectType(r));
    printf("\nShape/popup_picture\t");
    picture("screen", top, 200, 150, 10);
    RedrawWindow(top, NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW);
    printf("\nShape/popup_painted\t");
    picture("screen", top, 200, 150, 10);
    printf("\nShape/popup_visible\t");
    visible("client", top, 0);
    visible("window", top, 1);
    printf("\n");
    /* 换一个形状：要画的、消息 */
    r = two(0, 0, 60, 150, 120, 0, 200, 40);
    start();
    looking = 1;
    a = E(SetWindowRgn(top, r, TRUE));
    printf("Shape/popup_change\tret=%d,%s msgs:%s", a, err(), stop());
    update("up", top);
    start();
    pump();
    printf(" later:%s", stop());
    looking = 0;
    printf("\nShape/popup_change_picture\t");
    picture("screen", top, 200, 150, 10);
    printf("\n");
    /* 不要重画的 */
    start();
    a = E(SetWindowRgn(top, box(20, 20, 190, 140), FALSE));
    printf("Shape/popup_quiet\tret=%d,%s msgs:%s", a, err(), stop());
    update("up", top);
    pump();
    printf("\nShape/popup_quiet_picture\t");
    picture("screen", top, 200, 150, 10);
    start();
    InvalidateRect(top, NULL, TRUE);
    printf("\nShape/popup_quiet_asked\t");
    update("asked", top);
    looking = 1;
    pump();
    looking = 0;
    printf(" later:%s", stop());
    picture("screen", top, 200, 150, 10);
    printf("\n");
    /* 去掉形状 */
    start();
    looking = 1;
    a = E(SetWindowRgn(top, NULL, TRUE));
    printf("Shape/popup_off\tret=%d,%s msgs:%s", a, err(), stop());
    update("up", top);
    start();
    pump();
    printf(" later:%s", stop());
    looking = 0;
    shape("get", top);
    start();
    a = E(SetWindowRgn(top, NULL, TRUE));
    printf(" again=%d,%s msgs:%s", a, err(), stop());
    picture("screen", top, 200, 150, 10);
    printf("\n");
}

static void sizes(void)
{
    RECT q;
    int a;
    /* 比窗口大、有负的、在外面的 */
    SetWindowRgn(top, two(-20, -20, 50, 50, 150, 100, 400, 300), TRUE);
    pump();
    printf("Shape/beyond\t");
    shape("get", top);
    a = GetWindowRgnBox(top, &q);
    printf(" box=%d:%ld,%ld,%ld,%ld", a, q.left, q.top, q.right, q.bottom);
    visible("client", top, 0);
    printf("\n");
    /* 挪、改大小：形状跟着窗口左上角，不跟着变大 */
    start();
    MoveWindow(top, 120, 110, 260, 180, TRUE);
    printf("Shape/grow\tmsgs:%s", stop());
    update("up", top);
    pump();
    shape("get", top);
    visible("client", top, 0);
    printf(" hit=%s,%s,%s", at(top, 240, 150), at(top, 10, 10), at(top, 100, 60));
    picture("screen", top, 260, 180, 20);
    printf("\n");
    MoveWindow(top, 100, 100, 200, 150, TRUE);
    pump();
    /* 藏了再显示；空的 */
    ShowWindow(top, SW_HIDE);
    pump();
    start();
    ShowWindow(top, SW_SHOWNA);
    printf("Shape/show\tmsgs:%s", stop());
    update("up", top);
    shape("get", top);
    pump();
    printf("\n");
    start();
    a = E(SetWindowRgn(top, box(0, 0, 0, 0), TRUE));
    printf("Shape/empty\tret=%d,%s msgs:%s", a, err(), stop());
    shape("get", top);
    printf(" vis=%d hit=%s", IsWindowVisible(top), at(top, 50, 50));
    visible("client", top, 0);
    InvalidateRect(top, NULL, TRUE);
    update("asked", top);
    start();
    pump();
    printf(" later:%s", stop());
    picture("screen", top, 200, 150, 50);
    printf("\n");
    ValidateRect(top, NULL);
    SetWindowRgn(top, NULL, TRUE);
    pump();
}

static void children(void)
{
    HRGN r;
    int a;
    POINT p;
    kid = make(0, WS_CHILD | WS_VISIBLE | WS_BORDER | WS_CLIPSIBLINGS, 40, 30, 80, 60, top, L"k");
    other = make(0, WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 90, 60, 80, 60, top, L"o");
    pump();
    /* 顶层有形状：子窗口露在外面的那块画不到、点不到 */
    SetWindowRgn(top, box(0, 0, 100, 70), TRUE);
    pump();
    printf("Shape/parent\t");
    visible("kid", kid, 1);
    visible("other", other, 0);
    printf(" hit=%s,%s,%s", at(top, 50, 40), at(top, 110, 40), at(top, 95, 65));
    p.x = 110, p.y = 40;
    printf(" child=%s", who(ChildWindowFromPoint(top, p)));
    picture("screen", top, 200, 150, 10);
    InvalidateRect(kid, NULL, TRUE);
    update("asked", kid);
    ValidateRect(kid, NULL);
    printf("\n");
    SetWindowRgn(top, NULL, TRUE);
    pump();
    /* 子窗口有形状：父窗口、兄弟的 */
    r = CreateEllipticRgn(0, 0, 80, 60);
    looking = 1;
    start();
    a = E(SetWindowRgn(kid, r, TRUE));
    printf("Shape/kid\tret=%d,%s msgs:%s", a, err(), stop());
    update("top", top);
    update("kid", kid);
    update("other", other);
    start();
    pump();
    printf(" later:%s", stop());
    looking = 0;
    picture("screen", top, 200, 150, 10);
    printf(" hit=%s,%s", at(kid, 2, 2), at(kid, 40, 30));
    GetWindowRect(kid, (RECT *)logs);
    p.x = 41, p.y = 31;
    printf(" child=%s", who(ChildWindowFromPoint(top, p)));
    printf("\n");
    SetWindowRgn(kid, box(10, 10, 70, 30), TRUE);
    pump();
    SetWindowLongW(top, GWL_STYLE, GetWindowLongW(top, GWL_STYLE) | WS_CLIPCHILDREN);
    printf("Shape/kid_clips\t");
    visible("top", top, 0);
    visible("other", other, 0);
    visible("kid", kid, 0);
    visible("kidwin", kid, 1);
    InvalidateRect(kid, NULL, TRUE);
    update("asked", kid);
    start();
    looking = 1;
    pump();
    looking = 0;
    printf(" later:%s", stop());
    printf("\n");
    /* 父窗口带 WS_CLIPCHILDREN 时换形状 */
    looking = 1;
    start();
    a = E(SetWindowRgn(kid, two(0, 0, 20, 60, 60, 0, 80, 60), TRUE));
    printf("Shape/kid_change\tret=%d,%s msgs:%s", a, err(), stop());
    update("top", top);
    update("kid", kid);
    update("other", other);
    start();
    pump();
    printf(" later:%s", stop());
    looking = 0;
    picture("screen", top, 200, 150, 10);
    printf("\n");
    /* 挪子窗口、藏子窗口：父窗口露出来的只有形状那块 */
    start();
    SetWindowPos(kid, NULL, 45, 35, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    printf("Shape/kid_move\tmsgs:%s", stop());
    update("top", top);
    update("kid", kid);
    update("other", other);
    pump();
    picture("screen", top, 200, 150, 10);
    printf("\n");
    SetWindowLongW(top, GWL_STYLE, GetWindowLongW(top, GWL_STYLE) & ~WS_CLIPCHILDREN);
    start();
    ShowWindow(kid, SW_HIDE);
    printf("Shape/kid_hide\tmsgs:%s", stop());
    update("top", top);
    update("other", other);
    pump();
    start();
    ShowWindow(kid, SW_SHOWNA);
    printf(" show:%s", stop());
    update("top", top);
    update("kid", kid);
    update("other", other);
    pump();
    picture("screen", top, 200, 150, 10);
    printf("\n");
    looking = 1;
    start();
    a = E(SetWindowRgn(kid, NULL, TRUE));
    printf("Shape/kid_off\tret=%d,%s msgs:%s", a, err(), stop());
    update("top", top);
    update("kid", kid);
    update("other", other);
    start();
    pump();
    printf(" later:%s", stop());
    looking = 0;
    picture("screen", top, 200, 150, 10);
    printf("\n");
    SetWindowRgn(kid, two(0, 0, 20, 60, 60, 0, 80, 60), TRUE);
    pump();
    start();
    SetWindowPos(kid, other, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE);
    SetWindowPos(other, kid, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE);
    printf("Shape/kid_order\tmsgs:%s", stop());
    update("kid", kid);
    update("other", other);
    pump();
    start();
    DestroyWindow(kid);
    printf(" gone:%s", stop());
    update("top", top);
    update("other", other);
    pump();
    picture("screen", top, 200, 150, 10);
    printf("\n");
    kid = NULL;
    DestroyWindow(other);
    other = NULL;
    pump();
}

static void wrong(void)
{
    HRGN r = box(0, 0, 10, 10), q = box(0, 0, 30, 30);
    HBRUSH b = CreateSolidBrush(1);
    RECT c;
    int a;
    HWND w;
    a = E(SetWindowRgn((HWND)0x1234, r, TRUE));
    printf("Shape/wrong\tbadwindow=%d,%s", a, err());
    printf(" still=%lu", GetObjectType(r));
    a = E(SetWindowRgn(NULL, r, TRUE));
    printf(" nowindow=%d,%s", a, err());
    a = E(SetWindowRgn(top, (HRGN)b, TRUE));
    printf(" brush=%d,%s type=%lu", a, err(), GetObjectType(b));
    shape("now", top);
    SetWindowRgn(top, r, TRUE);
    a = E(SetWindowRgn(top, (HRGN)0x12345678, TRUE));
    printf(" junk=%d,%s", a, err());
    shape("now", top);
    a = E(SetWindowRgn(top, r, TRUE));
    printf(" same=%d,%s", a, err());
    shape("now", top);
    a = E(CombineRgn(q, q, r, RGN_AND));
    printf(" combine=%d,%s", a, err());
    a = E(OffsetRgn(r, 1, 1));
    printf(" offset=%d,%s", a, err());
    a = E(DeleteObject(r));
    printf(" delete=%d,%s", a, err());
    shape("now", top);
    printf("\n");
    memset(&c, 0x55, sizeof c);
    a = E(GetWindowRgnBox((HWND)0x1234, &c));
    printf("Shape/wrong_get\tbox=%d,%s:%lx", a, err(), c.left);
    a = E(GetWindowRgnBox(top, NULL));
    printf(" null=%d,%s", a, err());
    a = E(GetWindowRgn(top, NULL));
    printf(" none=%d,%s", a, err());
    a = E(GetWindowRgn(top, (HRGN)b));
    printf(" brush=%d,%s", a, err());
    a = E(GetWindowRgn((HWND)0x1234, q));
    printf(" badwindow=%d,%s", a, err());
    a = E(GetWindowRgn(GetDesktopWindow(), q));
    printf(" desktop=%d,%s", a, err());
    a = E(SetWindowRgn(GetDesktopWindow(), box(0, 0, 10, 10), TRUE));
    printf(" set=%d,%s", a, err());
    w = CreateWindowExW(0, L"KeainieShape", L"m", 0, 0, 0, 100, 100, HWND_MESSAGE, NULL, GetModuleHandleW(NULL), NULL);
    a = E(SetWindowRgn(w, box(0, 0, 10, 10), TRUE));
    printf(" message=%d,%s", a, err());
    a = E(GetWindowRgn(w, q));
    printf(",%d", a);
    DestroyWindow(w);
    printf("\n");
    SetWindowRgn(top, NULL, TRUE);
    DeleteObject(b);
    DeleteObject(q);
    pump();
}

static void mirrored(void)
{
    RECT q;
    int a;
    extra = make(WS_EX_LAYOUTRTL, WS_POPUP | WS_VISIBLE, 350, 100, 200, 100, NULL, L"e");
    pump();
    a = E(SetWindowRgn(extra, box(0, 0, 60, 80), TRUE));
    printf("Shape/mirror\tret=%d,%s", a, err());
    pump();
    shape("get", extra);
    a = GetWindowRgnBox(extra, &q);
    printf(" box=%d:%ld,%ld,%ld,%ld", a, q.left, q.top, q.right, q.bottom);
    printf(" hit=%s,%s", at(extra, 10, 10), at(extra, 190, 10));
    visible("client", extra, 0);
    picture("screen", extra, 200, 100, 10);
    MoveWindow(extra, 350, 100, 240, 100, TRUE);
    pump();
    shape("grown", extra);
    picture("screen", extra, 240, 100, 10);
    printf("\n");
    DestroyWindow(extra);
    pump();
}

static void layered(void)
{
    HDC screen = GetDC(NULL), dc = CreateCompatibleDC(screen);
    BITMAPINFO bi;
    DWORD *bits;
    HBITMAP b;
    HGDIOBJ old;
    int i, a;
    POINT zero = {0, 0};
    SIZE size = {100, 80};
    BLENDFUNCTION blend = {AC_SRC_OVER, 0, 255, AC_SRC_ALPHA};
    extra = make(WS_EX_LAYERED, WS_POPUP, 350, 100, 100, 80, NULL, L"e");
    SetLayeredWindowAttributes(extra, 0, 128, LWA_ALPHA);
    ShowWindow(extra, SW_SHOWNA);
    pump();
    a = E(SetWindowRgn(extra, two(0, 0, 40, 80, 60, 0, 100, 30), TRUE));
    printf("Shape/layered\tret=%d,%s", a, err());
    pump();
    printf(" hit=%s,%s", at(extra, 10, 10), at(extra, 50, 10));
    picture("screen", extra, 100, 80, 10);
    SetWindowRgn(extra, NULL, TRUE);
    pump();
    picture("off", extra, 100, 80, 10);
    printf("\n");
    DestroyWindow(extra);
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = 100;
    bi.bmiHeader.biHeight = -80;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    b = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)&bits, NULL, 0);
    for (i = 0; i < 100 * 80; i++) bits[i] = i / 100 < 40 ? 0xffc80000 : 0;
    old = SelectObject(dc, b);
    extra = make(WS_EX_LAYERED, WS_POPUP | WS_VISIBLE, 350, 100, 100, 80, NULL, L"e");
    a = E(UpdateLayeredWindow(extra, screen, NULL, &size, dc, &zero, 0, &blend, ULW_ALPHA));
    printf("Shape/updated\tupdate=%d,%s", a, err());
    pump();
    picture("before", extra, 100, 80, 10);
    a = E(SetWindowRgn(extra, two(0, 0, 40, 80, 60, 0, 100, 30), TRUE));
    printf(" ret=%d,%s", a, err());
    pump();
    printf(" hit=%s,%s,%s", at(extra, 10, 10), at(extra, 50, 10), at(extra, 10, 60));
    picture("screen", extra, 100, 80, 10);
    a = E(UpdateLayeredWindow(extra, screen, NULL, &size, dc, &zero, 0, &blend, ULW_ALPHA));
    printf(" again=%d,%s", a, err());
    pump();
    picture("screen", extra, 100, 80, 10);
    printf("\n");
    DestroyWindow(extra);
    SelectObject(dc, old);
    DeleteObject(b);
    DeleteDC(dc);
    ReleaseDC(NULL, screen);
    pump();
}

/* 有标题栏的：标题栏画没画、边框是什么色（跟着主题走，只当参考） */
static void framed(void)
{
    RECT q, c;
    POINT p = {0, 0};
    int a, i;
    extra = make(0, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 350, 100, 200, 120, NULL, L"e");
    pump();
    a = E(SetWindowRgn(extra, box(0, 0, 200, 90), TRUE));
    printf("Shape/framed\tret=%d,%s", a, err());
    pump();
    GetWindowRect(extra, &q);
    GetClientRect(extra, &c);
    ClientToScreen(extra, &p);
    printf(" client=%ld,%ld,%ld,%ld", p.x - q.left, p.y - q.top, c.right, c.bottom);
    printf(" hit=%s,%s", at(extra, 100, 80), at(extra, 100, 100));
    visible("window", extra, 1);
    printf("\nShape/info_framed\t");
    {
        HDC screen = GetDC(NULL);
        Sleep(100);
        for (i = 0; i < 10; i++) printf(" %06lx", GetPixel(screen, q.left + i, q.top + 60));
        printf(" top:");
        for (i = 0; i < 32; i += 2) printf(" %06lx", GetPixel(screen, q.left + 150, q.top + i));
        printf(" right:");
        for (i = 1; i < 10; i++) printf(" %06lx", GetPixel(screen, q.right - i, q.top + 60));
        ReleaseDC(NULL, screen);
    }
    printf("\n");
    DestroyWindow(extra);
    pump();
}

static DWORD WINAPI from_thread(void *p)
{
    int a = E(SetWindowRgn(top, box(0, 0, 70, 70), TRUE));
    (void)p;
    printf(" ret=%d,%s", a, err());
    shape("get", top);
    return 0;
}

static int child_main(HWND w, HWND under)
{
    RECT q;
    POINT p;
    HRGN r;
    int a;
    top = w, back = under;
    printf("Shape/abroad\t");
    shape("get", w);
    a = E(GetWindowRgnBox(w, &q));
    printf(" box=%d:%ld,%ld,%ld,%ld,%s", a, q.left, q.top, q.right, q.bottom, err());
    GetWindowRect(w, &q);
    p.x = q.left + 50, p.y = q.top + 10;
    printf(" hit=%s", who(WindowFromPoint(p)));
    p.x = q.left + 10;
    printf(",%s", who(WindowFromPoint(p)));
    visible("dc", w, 0);
    r = box(0, 0, 33, 44);
    a = E(SetWindowRgn(w, r, TRUE));
    printf(" set=%d,%s", a, err());
    printf(" mine=%lu", GetObjectType(r));
    shape("get", w);
    a = E(SetWindowRgn(w, NULL, TRUE));
    printf(" off=%d,%s", a, err());
    shape("get", w);
    printf("\n");
    fflush(stdout);
    return 0;
}

static void elsewhere(void)
{
    HANDLE t;
    MSG m;
    WCHAR line[600], self[300];
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    start();
    printf("Shape/thread\t");
    fflush(stdout);
    t = CreateThread(NULL, 0, from_thread, NULL, 0, NULL);
    while (MsgWaitForMultipleObjects(1, &t, FALSE, 5000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1)
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    CloseHandle(t);
    printf(" msgs:%s\n", stop());
    pump();
    SetWindowRgn(top, two(0, 0, 40, 150, 60, 50, 200, 150), TRUE);
    pump();
    fflush(stdout);
    GetModuleFileNameW(NULL, self, 300);
    wsprintfW(line, L"\"%s\" child %u %u", self, (unsigned)(ULONG_PTR)top, (unsigned)(ULONG_PTR)back);
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    start();
    if (CreateProcessW(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        while (MsgWaitForMultipleObjects(1, &pi.hProcess, FALSE, 20000, QS_ALLINPUT) == WAIT_OBJECT_0 + 1)
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    printf("Shape/abroad_after\tmsgs:%s", stop());
    shape("get", top);
    printf("\n");
}

/* 原题 kid_off、kid_order 里两个孩子都裁兄弟，父窗不裁孩子。
 * 换成普通矩形、父窗裁孩子、原来已欠一块、推迟擦背景时，边框区域和擦背景的次序待真机。 */
static int edges(int clips, int pending, int shaped, int defer)
{
    DWORD style = WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS;
    UINT flags = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | (defer ? SWP_DEFERERASE : 0);
    /* 原题 kid_off 的交集只到 (35,35)。旧的一块要放在交集外面，才能认出有没有并进去。 */
    RECT outside = {60, 40, 68, 48}, corner = {1, 1, 9, 9};
    top = make(0, WS_POPUP | WS_VISIBLE | (clips ? WS_CLIPCHILDREN : 0), 100, 100, 200, 150, NULL, L"t");
    if (!top) return 1;
    kid = make(0, style | WS_BORDER, 45, 35, 80, 60, top, L"k");
    other = make(0, style, 90, 60, 80, 60, top, L"o");
    if (!kid || !other) return 2;
    pump();
    looking = 1;
    if (!shaped && !defer) {
        if (!SetWindowRgn(kid, two(0, 0, 20, 60, 60, 0, 80, 60), TRUE)) return 3;
        pump();
        if (pending && !InvalidateRect(other, &outside, TRUE)) return 7;
        start();
        if (!SetWindowRgn(kid, NULL, TRUE)) return 4;
        printf("Edge/off_%d%d\tmsgs:%s", clips, pending, stop());
        update("other", other);
        start();
        pump();
        printf(" later:%s\n", stop());
    }
    if (shaped) {
        if (!SetWindowRgn(kid, two(0, 0, 20, 60, 60, 0, 80, 60), TRUE)) return 5;
        pump();
    }
    if (pending && !InvalidateRect(top, &corner, TRUE)) return 8;
    start();
    if (!SetWindowPos(kid, other, 0, 0, 0, 0, flags) || !SetWindowPos(other, kid, 0, 0, 0, 0, flags)) return 6;
    printf("Edge/order_%d%d%d%d\tmsgs:%s", clips, pending, shaped, defer, stop());
    update("top", top);
    update("kid", kid);
    update("other", other);
    start();
    pump();
    printf(" later:%s\n", stop());
    looking = 0;
    DestroyWindow(top);
    top = kid = other = NULL;
    return 0;
}

int main(int c, char **v)
{
    WNDCLASSW wc;
    setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    if (c > 3 && !strcmp(v[1], "child")) return child_main((HWND)(ULONG_PTR)strtoul(v[2], NULL, 10), (HWND)(ULONG_PTR)strtoul(v[3], NULL, 10));
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieShape";
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassW(&wc);
    back = make(WS_EX_TOOLWINDOW, WS_POPUP | WS_VISIBLE, 80, 80, 600, 300, NULL, L"g");
    pump();
    if (c == 2 && !strcmp(v[1], "--edges")) {
        for (int i = 0; i < 16; i++) {
            int result = edges(i & 1, (i >> 1) & 1, (i >> 2) & 1, i >> 3);
            if (result) return result;
        }
        return 0;
    }
    plain_popup();
    sizes();
    children();
    wrong();
    mirrored();
    layered();
    framed();
    if (c != 2 || strcmp(v[1], "--local")) elsewhere();
    fflush(stdout);
    return 0;
}
