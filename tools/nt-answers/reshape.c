/* SPDX-License-Identifier: MIT
 * 客户区悄悄换了地方、外面几层还没画的时候，里头的画面对不对（文档「SetWindowRgn」「SetWindowLongW」「WM_NCPAINT」「WM_PAINT」「Window Styles」的
 * WS_CLIPCHILDREN）。
 *
 * Reshape/<怎么改样式>_<给什么形状>：改了样式还没 SWP_FRAMECHANGED 就 SetWindowRgn（0 小一块、1 和窗口一样大、2 圆角、3 不要形状、4 不换形状只
 *   SWP_FRAMECHANGED），画的是每一点都不一样的图案，数错了几点（斜线后面是它的子窗口的）：start 改以前，then 以后（host 是它的父窗口露出来的），again 再 SWP_FRAMECHANGED，
 *   size 再改大小。名字带 pump 的改完样式先取一遍消息。
 * Outer/<孙子的样式><g 爷爷、p 父亲带 WS_CLIPCHILDREN>_<怎么动>：三层窗口，外层欠着没画的时候动里层，取完消息以后里头有几点是爷爷的颜色：
 *   kid 孙子的客户区，frame 孙子的边框，parent 父亲的客户区。
 * Order/<g、p 同上>_<怎么动>：那时候的消息先后，双竖线以前是当场的，以后是取消息时的。
 * 分段跑原卷：shape0 到 shape4、outer0 到 outer4、order。detail 另问边框区域和推迟擦背景。
 *
 * 库：-lgdi32 -luser32 */
#include <stdio.h>
#include <string.h>
#include <windows.h>

enum { WIDE = 700, TALL = 600 };
static DWORD *bits, *pattern[3];
static HDC memory, picture[3];

static void pump(void)
{
    MSG m;
    for (int i = 0; i < 4; i++) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(1);
    }
}

static HWND make(const WCHAR *class, HWND parent, int x, int y, int w, int h, DWORD style, DWORD ex, LONG_PTR mark)
{
    HWND made = CreateWindowExW(ex, class, L"t", style, x, y, w, h, parent, NULL, GetModuleHandleW(NULL), NULL);
    SetWindowLongPtrW(made, GWLP_USERDATA, mark);
    return made;
}

static HDC page(DWORD **into)
{
    BITMAPINFO info = {.bmiHeader = {.biSize = sizeof info.bmiHeader, .biWidth = WIDE,
                                   .biHeight = -TALL, .biPlanes = 1, .biBitCount = 32}};
    HDC dc = CreateCompatibleDC(NULL);
    SelectObject(dc, CreateDIBSection(dc, &info, DIB_RGB_COLORS, (void **)into, NULL, 0));
    return dc;
}

/* ---- Reshape ---- */
static LRESULT CALLBACK patterned(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_ERASEBKGND) return 1;
    if (m != WM_PAINT) return DefWindowProcW(h, m, w, l);
    PAINTSTRUCT ps;
    RECT c;
    BeginPaint(h, &ps);
    GetClientRect(h, &c);
    BitBlt(ps.hdc, 0, 0, c.right, c.bottom, picture[GetWindowLongPtrW(h, GWLP_USERDATA)], 0, 0, SRCCOPY);
    EndPaint(h, &ps);
    return 0;
}

/* 客户区里不在子窗口、不在形状外头的点，和图案不一样的有几个 */
static int wrong(HWND h, HWND child)
{
    HDC dc = GetDCEx(h, NULL, DCX_CACHE | DCX_CLIPSIBLINGS);
    HRGN shape = CreateRectRgn(0, 0, 0, 0);
    int shaped = GetWindowRgn(h, shape) != ERROR, n = 0;
    DWORD *want = pattern[GetWindowLongPtrW(h, GWLP_USERDATA)];
    HRGN over = CreateRectRgn(0, 0, 0, 0);
    RECT client, window, inner;
    POINT o = {0, 0};
    GetClientRect(h, &client);
    GetWindowRect(h, &window);
    ClientToScreen(h, &o);
    if (child) {
        /* 子窗口占的：没有形状的是整个窗口 */
        GetWindowRect(child, &inner);
        if (GetWindowRgn(child, over) == ERROR) SetRectRgn(over, 0, 0, inner.right - inner.left, inner.bottom - inner.top);
        OffsetRgn(over, inner.left - o.x, inner.top - o.y);
    }
    BitBlt(memory, 0, 0, client.right, client.bottom, dc, 0, 0, SRCCOPY);
    GdiFlush();
    ReleaseDC(h, dc);
    for (int y = 0; y < client.bottom; y++)
        for (int x = 0; x < client.right; x++) {
            POINT p = {x, y};
            if (child && PtInRegion(over, p.x, p.y)) continue;
            if (shaped && !PtInRegion(shape, x + o.x - window.left, y + o.y - window.top)) continue;
            n += ((bits[y * WIDE + x] ^ want[y * WIDE + x]) & 0xffffff) != 0;
        }
    DeleteObject(shape);
    DeleteObject(over);
    return n;
}

#define KEEP (SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE)
static void reshape(const char *name, DWORD from, DWORD to, DWORD ex, int how, int between)
{
    HWND host = from & WS_CHILD ? make(L"Patterned", NULL, 10, 10, 600, 500, WS_POPUP, 0, 2) : NULL;
    HWND h = make(L"Patterned", host, 40, 30, 420, 330, from, ex, 0), k = make(L"Patterned", h, 30, 40, 150, 100, WS_CHILD | WS_VISIBLE, 0, 1);
    if (host) ShowWindow(host, SW_SHOWNA);
    ShowWindow(h, SW_SHOWNA);
    pump();
    printf("Reshape/%s_%d%s\tstart %d/%d", name, how, between ? "_pump" : "", wrong(h, k), wrong(k, NULL));
    if (from != to) SetWindowLongW(h, GWL_STYLE, to | WS_VISIBLE);
    if (ex) SetWindowLongW(h, GWL_EXSTYLE, 0);
    if (between) pump();
    if (how == 0) SetWindowRgn(h, CreateRectRgn(0, 0, 300, 250), TRUE);
    if (how == 1) SetWindowRgn(h, CreateRectRgn(0, 0, 420, 330), TRUE);
    if (how == 2) SetWindowRgn(h, CreateRoundRectRgn(0, 0, 421, 331, 30, 30), TRUE);
    if (how == 3) SetWindowRgn(h, NULL, TRUE);
    if (how == 4) SetWindowPos(h, NULL, 0, 0, 0, 0, KEEP | SWP_NOSIZE | SWP_FRAMECHANGED);
    pump();
    printf(" then %d/%d", wrong(h, k), wrong(k, NULL));
    if (host) printf(" host %d", wrong(host, h));
    SetWindowPos(h, NULL, 0, 0, 0, 0, KEEP | SWP_NOSIZE | SWP_FRAMECHANGED);
    pump();
    printf(" again %d/%d", wrong(h, k), wrong(k, NULL));
    SetWindowPos(h, NULL, 0, 0, 460, 370, KEEP);
    pump();
    printf(" size %d/%d\n", wrong(h, k), wrong(k, NULL));
    fflush(stdout);
    DestroyWindow(h);
    if (host) DestroyWindow(host);
    pump();
}

/* ---- Outer、Order ---- */
static HWND g, p, c;
static int follows, logs, detail;
static char said[900];

static void say(HWND h, const char *what, const RECT *r)
{
    if (!logs) return;
    size_t n = strlen(said);
    const char *prefix = !h ? "" : h == g ? "g." : h == p ? "p." : "c.";
    snprintf(said + n, sizeof said - n, " %s%s", prefix, what);
    n = strlen(said);
    if (r) snprintf(said + n, sizeof said - n, "[%ld,%ld,%ld,%ld]", r->left, r->top, r->right, r->bottom);
}

static LRESULT CALLBACK nested(HWND h, UINT m, WPARAM w, LPARAM l)
{
    PAINTSTRUCT ps;
    RECT r;
    HWND inner = h == g ? p : h == p ? c : NULL;
    if (m == WM_NCPAINT && w > 1) {
        GetRgnBox((HRGN)w, &r);
        OffsetRect(&r, -20, -20);
        say(h, "nc", &r);
        /* 原卷只问外框。再看是实心、窄边还是分成几块，点都相对最外层的左上角。 */
        if (detail && logs) {
            char points[80];
            HRGN region = (HRGN)w;
            snprintf(points, sizeof points, "r%lu:%d%d%d%d%d",
                     (unsigned long)GetRegionData(region, 0, NULL),
                     !!PtInRegion(region, 25, 25), !!PtInRegion(region, 35, 35),
                     !!PtInRegion(region, 40, 180), !!PtInRegion(region, 200, 180),
                     !!PtInRegion(region, 399, 180));
            say(NULL, points, NULL);
        }
    } else if (m == WM_NCPAINT) {
        say(h, "nc1", NULL);
    }
    if (m == WM_ERASEBKGND) return say(h, "erase", NULL), 1;
    if (m == WM_PAINT) {
        BeginPaint(h, &ps);
        say(h, "paint", &ps.rcPaint);
        GetClientRect(h, &r);
        HBRUSH b = CreateSolidBrush((COLORREF)GetWindowLongPtrW(h, GWLP_USERDATA));
        FillRect(ps.hdc, &r, b);
        DeleteObject(b);
        EndPaint(h, &ps);
        return 0;
    }
    if (m == WM_SIZE && follows && inner) return MoveWindow(inner, 10, 10, LOWORD(l) - 20, HIWORD(l) - 20, TRUE), 0;
    return DefWindowProcW(h, m, w, l);
}

static void nest(DWORD outer, DWORD parent, DWORD style)
{
    RECT r;
    follows = logs = 0, said[0] = 0, p = c = NULL;
    g = make(L"Nested", NULL, 20, 20, 400, 300, WS_POPUP | outer, 0, RGB(1, 2, 3));
    p = make(L"Nested", g, 10, 10, 380, 280, WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | parent, 0, RGB(200, 0, 0));
    GetClientRect(p, &r);
    c = make(L"Nested", p, 10, 10, r.right - 20, r.bottom - 20, WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | style, 0, RGB(0, 200, 0));
    ShowWindow(g, SW_SHOWNA);
    pump();
}

static void size(HWND h, int w, int t) { SetWindowPos(h, NULL, 0, 0, w, t, KEEP); }
static void reframe(HWND h) { SetWindowPos(h, NULL, 0, 0, 0, 0, KEEP | SWP_NOSIZE | SWP_FRAMECHANGED); }

static void outer(const char *name, DWORD over, DWORD parent, DWORD style, int how)
{
    nest(over, parent, style);
    follows = how < 5;
    switch (how) {
    case 0: size(g, 500, 380); break; /* 一层套一层跟着变大 */
    case 1: size(g, 330, 240); break;
    case 2: size(g, 500, 380), size(g, 450, 340); break;
    case 3: size(g, 450, 340), size(g, 560, 440); break;
    case 4: InvalidateRect(g, NULL, TRUE), size(g, 500, 380); break;
    case 5: InvalidateRect(g, NULL, FALSE), reframe(c); break;
    case 6: InvalidateRect(g, NULL, FALSE), ShowScrollBar(c, SB_HORZ, TRUE); break;
    case 7:
        SetWindowPos(p, NULL, 20, 20, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOCOPYBITS | SWP_DEFERERASE);
        reframe(c);
        break;
    case 8: size(p, 200, 150), size(c, 150, 100), pump(), size(p, 360, 260), size(c, 320, 220); break;
    case 9: InvalidateRect(g, NULL, FALSE); break;
    }
    pump();
    RECT rp, inside, window;
    POINT o = {0, 0};
    int kid = 0, frame = 0, in_parent = 0;
    ClientToScreen(g, &o);
    GetClientRect(p, &rp);
    MapWindowPoints(p, g, (POINT *)&rp, 2);
    GetClientRect(c, &inside);
    MapWindowPoints(c, g, (POINT *)&inside, 2);
    GetWindowRect(c, &window);
    OffsetRect(&window, -o.x, -o.y);
    HDC dc = GetDC(g);
    BitBlt(memory, 0, 0, WIDE, TALL, dc, 0, 0, SRCCOPY);
    GdiFlush();
    ReleaseDC(g, dc);
    for (int y = 0; y < TALL; y++)
        for (int x = 0; x < WIDE; x++) {
            POINT q = {x, y};
            if ((bits[y * WIDE + x] & 0xffffff) != 0x010203 || !PtInRect(&rp, q)) continue;
            if (PtInRect(&inside, q)) kid++;
            else if (PtInRect(&window, q)) frame++;
            else in_parent++;
        }
    printf("Outer/%s%s%s_%d\tkid %d frame %d parent %d\n", name, over ? "_g" : "", parent ? "_p" : "", how, kid, frame, in_parent);
    fflush(stdout);
    follows = 0;
    DestroyWindow(g);
    pump();
}

static void order(DWORD over, DWORD parent, int how)
{
    RECT corner = {0, 0, 100, 100};
    nest(over, parent, WS_BORDER);
    logs = 1;
    switch (how) {
    case 0: follows = 1, size(g, 500, 380); break;
    case 1: InvalidateRect(g, NULL, FALSE), reframe(c); break;
    case 2: reframe(c); break;
    case 3: InvalidateRect(g, NULL, FALSE), size(c, 330, 240); break;
    case 4: InvalidateRect(g, &corner, FALSE), reframe(c); break; /* 欠的角碰到内层的左边和上边 */
    case 5: case 6: case 7: case 8:
        SetWindowPos(p, NULL, 20, 20, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOCOPYBITS | SWP_DEFERERASE);
        if (how == 6) size(c, 330, 240);
        else if (how == 7) SetWindowPos(c, NULL, 0, 0, 0, 0, KEEP | SWP_NOSIZE | SWP_FRAMECHANGED | SWP_DEFERERASE);
        else if (how == 8) ShowWindow(c, SW_HIDE);
        else reframe(c);
        break;
    case 9: case 10: case 11:
        if (how == 9) OffsetRect(&corner, 150, 100);
        if (how == 10) SetRect(&corner, 0, 0, 15, 15);
        InvalidateRect(g, &corner, FALSE);
        reframe(c);
        if (how == 11) reframe(c);
        break;
    }
    say(NULL, "||", NULL);
    pump();
    follows = logs = 0;
    printf("%s/%s%s_%d\t%s\n", detail ? "Detail" : "Order", over ? "g" : "", parent ? "p" : "", how, said + 1);
    fflush(stdout);
    DestroyWindow(g);
    pump();
}

int main(int argc, char **argv)
{
    const char *part = argc == 2 ? argv[1] : "";
    int all = argc == 1;
    detail = !strcmp(part, "detail");
    if (!all && !detail && strcmp(part, "order") &&
        (strlen(part) != 6 || (strncmp(part, "shape", 5) && strncmp(part, "outer", 5)) ||
         part[5] < '0' || part[5] > '4')) return 2;
    WNDCLASSW k = {0};
    k.hInstance = GetModuleHandleW(NULL);
    k.lpfnWndProc = patterned;
    k.lpszClassName = L"Patterned";
    RegisterClassW(&k);
    k.lpfnWndProc = nested;
    k.lpszClassName = L"Nested";
    RegisterClassW(&k);
    memory = page(&bits);
    for (int i = 0; i < 3; i++) {
        picture[i] = page(&pattern[i]);
        for (int y = 0; y < TALL; y++)
            for (int x = 0; x < WIDE; x++) pattern[i][y * WIDE + x] = (x * 5 & 255) << 16 | (y * 3 & 255) << 8 | (i * 70 + (x >> 6) * 4 + (y >> 6));
    }
    static const DWORD own = WS_CHILD | WS_CLIPSIBLINGS;
    for (int i = 0; i < 5; i++) {
        if (!all && (strncmp(part, "shape", 5) || part[5] != '0' + i)) continue;
        reshape("over_popup", WS_OVERLAPPEDWINDOW, WS_POPUP, 0, i, 0);
        reshape("popup_over", WS_POPUP, WS_OVERLAPPEDWINDOW, 0, i, 0);
        reshape("dlg_popup", WS_POPUP | WS_DLGFRAME, WS_POPUP, 0, i, 0);
        reshape("caption_popup", WS_POPUP | WS_CAPTION, WS_POPUP, 0, i, 0);
        reshape("border_popup", WS_POPUP | WS_BORDER, WS_POPUP, 0, i, 0);
        reshape("kid_caption_none", own | WS_CAPTION, own, 0, i, 0);
        reshape("kid_none_caption", own, own | WS_CAPTION, 0, i, 0);
        reshape("kid_edge_none", own, own, WS_EX_CLIENTEDGE, i, 0);
    }
    if (all || !strcmp(part, "shape4")) {
        reshape("over_popup", WS_OVERLAPPEDWINDOW, WS_POPUP, 0, 0, 1);
        reshape("over_popup", WS_OVERLAPPEDWINDOW, WS_POPUP, 0, 2, 1);
    }
    for (int how = 0; how < 10; how++) {
        if (!all && (strncmp(part, "outer", 5) || part[5] != '0' + how / 2)) continue;
        for (int i = 0; i < 4; i++) {
            DWORD over = i & 1 ? WS_CLIPCHILDREN : 0, parent = i & 2 ? WS_CLIPCHILDREN : 0;
            outer("plain", over, parent, 0, how);
            outer("border", over, parent, WS_BORDER | WS_VSCROLL, how);
            outer("caption", over, parent, WS_CAPTION, how);
        }
    }
    if (all || detail || !strcmp(part, "order")) {
        for (int i = 0; i < 4; i++)
            for (int how = detail ? 4 : 0; how < (detail ? 12 : 6); how++)
                order(i & 1 ? WS_CLIPCHILDREN : 0, i & 2 ? WS_CLIPCHILDREN : 0, how);
    }
    return 0;
}
