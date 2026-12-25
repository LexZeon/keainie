/* SPDX-License-Identifier: MIT
 * 几样事凑到一起以后画面对不对（文档「DeferWindowPos」「SetWindowPos」「WM_PAINT」「Window Styles」的 WS_CLIPSIBLINGS、WS_CLIPCHILDREN）。
 *
 * Batch/<父窗口带不带 WS_CLIPCHILDREN>_<怎么动>：一次 DeferWindowPos 里换次序又挪（split 的是分两次 SetWindowPos）。该是谁的颜色拿窗口的
 *   矩形和次序算：pumped 取完消息以后错几点，redrawn 整个重画以后错几点。random 是随便凑的四百串，几串错、一共错几点。
 * Seed/<种子>：九个窗口（一个顶层、五个子、三个孙），照种子随便做几步——摆、换样式、换父窗口、藏、最大化、滚、SetWindowRgn、菜单条——
 *   取完消息以后的画面和整个重画以后的差几点。这些种子都是出过错的。1000 以下五步，4000 以下六步，10000 以下四步，再往上八步、不换样式。
 *   mixpaint.exe <种子> [跳过哪几步，16 进制]：只做这一个，窗口怎么摆、做了什么都打出来，找最少几步会错时用。
 *
 * 库：-lgdi32 -luser32 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

static DWORD *bits, *keep;
static HDC memory;
enum { WIDE = 1400, TALL = 1000 };

static void pump(void)
{
    MSG m;
    for (int i = 0; i < 3; i++) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(0);
    }
}

static RECT grab(HWND h)
{
    RECT r;
    HDC dc = GetDC(h);
    GetClientRect(h, &r);
    if (r.right > WIDE) r.right = WIDE;
    if (r.bottom > TALL) r.bottom = TALL;
    BitBlt(memory, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
    GdiFlush();
    ReleaseDC(h, dc);
    return r;
}

/* ---- Batch ---- */
enum { MOST = 6 };
static HWND top, kid[MOST];
static int kids;

static COLORREF ink(int i) { return i < 0 ? RGB(9, 9, 9) : RGB(60 + i * 30, 250 - i * 40, i * 20 + 5); }

static LRESULT CALLBACK flat(HWND h, UINT m, WPARAM w, LPARAM l)
{
    PAINTSTRUCT ps;
    if (m == WM_ERASEBKGND) {
        RECT r;
        GetClientRect(h, &r);
        HBRUSH b = CreateSolidBrush(ink((int)GetWindowLongPtrW(h, GWLP_USERDATA) - 1));
        FillRect((HDC)w, &r, b);
        DeleteObject(b);
        return 1;
    }
    if (m == WM_PAINT) return BeginPaint(h, &ps), EndPaint(h, &ps), 0;
    return DefWindowProcW(h, m, w, l);
}

static int wrong(void)
{
    RECT r[MOST];
    COLORREF want[MOST];
    int n = 0, bad = 0;
    POINT o = {0, 0};
    ClientToScreen(top, &o);
    for (HWND h = GetWindow(top, GW_CHILD); h; h = GetWindow(h, GW_HWNDNEXT)) {
        if (!IsWindowVisible(h)) continue;
        want[n] = ink((int)GetWindowLongPtrW(h, GWLP_USERDATA) - 1);
        GetWindowRect(h, &r[n]);
        OffsetRect(&r[n++], -o.x, -o.y);
    }
    RECT c = grab(top);
    for (int y = 0; y < c.bottom; y++)
        for (int x = 0; x < c.right; x++) {
            POINT p = {x, y};
            int i = 0;
            while (i < n && !PtInRect(&r[i], p)) i++;
            DWORD got = bits[y * WIDE + x];
            bad += RGB(got >> 16 & 255, got >> 8 & 255, got & 255) != (i < n ? want[i] : ink(-1));
        }
    return bad;
}

static void open_kids(int n, const int (*at)[4], DWORD clip)
{
    HINSTANCE me = GetModuleHandleW(NULL);
    kids = n;
    top = CreateWindowExW(0, L"Flat", L"", WS_POPUP | clip, 20, 20, 400, 300, NULL, NULL, me, NULL);
    for (int i = 0; i < n; i++) {
        kid[i] = CreateWindowExW(0, L"Flat", L"", WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, at[i][0], at[i][1], at[i][2], at[i][3], top, NULL, me, NULL);
        SetWindowLongPtrW(kid[i], GWLP_USERDATA, i + 1);
    }
    ShowWindow(top, SW_SHOWNA);
    RedrawWindow(top, NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
    pump();
}

typedef struct { int who; HWND after; int x, y, w, h; UINT flags; } Step;
#define STAY (SWP_NOMOVE | SWP_NOSIZE)

static void batch(const char *name, int n, const int (*at)[4], DWORD clip, int split, int steps, const Step *s)
{
    open_kids(n, at, clip);
    HDWP d = split ? NULL : BeginDeferWindowPos(steps);
    for (int i = 0; i < steps; i++) {
        UINT f = s[i].flags | SWP_NOACTIVATE;
        if (split) SetWindowPos(kid[s[i].who], s[i].after, s[i].x, s[i].y, s[i].w, s[i].h, f);
        else d = DeferWindowPos(d, kid[s[i].who], s[i].after, s[i].x, s[i].y, s[i].w, s[i].h, f);
    }
    if (d) EndDeferWindowPos(d);
    pump();
    printf("Batch/%s_%s\tpumped %d", clip ? "clip" : "plain", name, wrong());
    RedrawWindow(top, NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
    pump();
    printf(" redrawn %d\n", wrong());
    DestroyWindow(top);
    pump();
}

static unsigned seed;
static int roll(int n) { return seed = seed * 1103515245u + 12345u, (int)(seed >> 16 & 0x7fff) % n; }

static void batches(void)
{
    /* 先建的在上：0 盖着 1，1 盖着 2 */
    static const int two[2][4] = {{50, 40, 120, 90}, {100, 80, 140, 110}}, three[3][4] = {{50, 40, 120, 90}, {80, 60, 120, 90}, {100, 80, 140, 110}};
    static const struct { const char *name; int n, split, steps; Step s[3]; } all[] = {
        {"low_top__high_top_move", 2, 0, 2, {{1, HWND_TOP, 0, 0, 0, 0, STAY}, {0, HWND_TOP, 260, 10, 0, 0, SWP_NOSIZE}}},
        {"low_top__high_bottom_move", 2, 0, 2, {{1, HWND_TOP, 0, 0, 0, 0, STAY}, {0, HWND_BOTTOM, 260, 10, 0, 0, SWP_NOSIZE}}},
        {"low_top__high_move", 2, 0, 2, {{1, HWND_TOP, 0, 0, 0, 0, STAY}, {0, NULL, 260, 10, 0, 0, SWP_NOSIZE | SWP_NOZORDER}}},
        {"high_bottom_move__low_top", 2, 0, 2, {{0, HWND_BOTTOM, 260, 10, 0, 0, SWP_NOSIZE}, {1, HWND_TOP, 0, 0, 0, 0, STAY}}},
        {"low_top__high_shrink", 2, 0, 2, {{1, HWND_TOP, 0, 0, 0, 0, STAY}, {0, HWND_TOP, 0, 0, 60, 45, SWP_NOMOVE}}},
        {"low_top_move__high_top_move", 2, 0, 2, {{1, HWND_TOP, 110, 90, 0, 0, SWP_NOSIZE}, {0, HWND_TOP, 260, 10, 0, 0, SWP_NOSIZE}}},
        {"low_top_move__high_bottom_move", 2, 0, 2, {{1, HWND_TOP, 110, 90, 0, 0, SWP_NOSIZE}, {0, HWND_BOTTOM, 260, 10, 0, 0, SWP_NOSIZE}}},
        /* 0 挪到 1 以前占的地方、又放到最底下，1 只挪不换次序：1 露出来的地方不能当成以前就有 0 盖着 */
        {"high_bottom_into_low__low_move", 2, 0, 2, {{0, HWND_BOTTOM, 120, 100, 0, 0, SWP_NOSIZE}, {1, NULL, 250, 20, 0, 0, SWP_NOSIZE | SWP_NOZORDER}}},
        {"three_rotate", 3, 0, 3, {{2, HWND_TOP, 0, 0, 0, 0, STAY}, {1, HWND_TOP, 0, 0, 0, 0, STAY}, {0, HWND_TOP, 240, 180, 0, 0, SWP_NOSIZE}}},
        {"three_bottom_into_middle__middle_move", 3, 0, 2, {{0, HWND_BOTTOM, 100, 70, 0, 0, SWP_NOSIZE}, {1, NULL, 250, 10, 0, 0, SWP_NOSIZE | SWP_NOZORDER}}},
        {"split_low_top__high_top_move", 2, 1, 2, {{1, HWND_TOP, 0, 0, 0, 0, STAY}, {0, HWND_TOP, 260, 10, 0, 0, SWP_NOSIZE}}},
        {"split_low_top__high_bottom_move", 2, 1, 2, {{1, HWND_TOP, 0, 0, 0, 0, STAY}, {0, HWND_BOTTOM, 260, 10, 0, 0, SWP_NOSIZE}}},
    };
    for (int clip = 0; clip < 2; clip++)
        for (int i = 0; i < (int)(sizeof all / sizeof *all); i++)
            batch(all[i].name, all[i].n, all[i].n == 2 ? two : three, clip ? WS_CLIPCHILDREN : 0, all[i].split, all[i].steps, all[i].s);
    int off = 0, points = 0;
    for (int run = 0; run < 400; run++) {
        int at[MOST][4], order[MOST], n;
        seed = 77000 + run;
        n = 4 + roll(2);
        for (int i = 0; i < n; i++) {
            at[i][0] = roll(250), at[i][1] = roll(180), at[i][2] = 40 + roll(140), at[i][3] = 30 + roll(110);
            order[i] = i;
        }
        for (int i = n - 1; i > 0; i--) {
            int j = roll(i + 1), w = order[i];
            order[i] = order[j], order[j] = w;
        }
        open_kids(n, at, roll(2) ? WS_CLIPCHILDREN : 0);
        int steps = 2 + roll(3);
        if (steps > n) steps = n;
        HDWP d = BeginDeferWindowPos(steps);
        for (int i = 0; i < steps; i++) {
            UINT f = SWP_NOACTIVATE;
            HWND after = NULL;
            int which = roll(4), x, y, w;
            if (which == 0) f |= SWP_NOZORDER;
            else after = which == 1 ? HWND_BOTTOM : HWND_TOP;
            if (roll(2)) f |= SWP_NOMOVE;
            if (roll(3)) f |= SWP_NOSIZE;
            x = roll(300), y = roll(220), w = 40 + roll(140);
            d = DeferWindowPos(d, kid[order[i]], after, x, y, w, 30 + roll(110), f);
        }
        EndDeferWindowPos(d);
        pump();
        int bad = wrong();
        off += bad != 0, points += bad;
        DestroyWindow(top);
        pump();
    }
    printf("Batch/random\t400 runs, %d wrong, %d points\n", off, points);
    fflush(stdout);
}

/* ---- Seed ---- */
enum { N = 9 };
static HWND k[N];
static int bare, trace, dry;
static unsigned skip, mask;
static HMENU menu;

static int number(HWND h)
{
    for (int i = 0; i < N; i++)
        if (k[i] == h) return i;
    return -1;
}

static void color(HWND h, HDC dc)
{
    RECT c, r;
    int who = number(h);
    GetClientRect(h, &c);
    for (int y = 0; y < c.bottom && who >= 0; y += 16)
        for (int x = 0; x < c.right; x += 16) {
            SetRect(&r, x, y, x + 16, y + 16);
            SetBkColor(dc, RGB(20 + who * 25, x / 16 * 37 & 255, y / 16 * 59 & 255));
            ExtTextOutW(dc, 0, 0, ETO_OPAQUE, &r, NULL, 0, NULL);
        }
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    PAINTSTRUCT ps;
    if (m == WM_PAINT) return BeginPaint(h, &ps), color(h, ps.hdc), EndPaint(h, &ps), 0;
    if (m == WM_ERASEBKGND && (number(h) & 1)) return 1;
    if (m == WM_NCCALCSIZE && w && bare && h == k[0]) return 0;
    return DefWindowProcW(h, m, w, l);
}

#define SAY(...) do { if (trace && !dry) printf(__VA_ARGS__); } while (0)

static void place(int a, const char *after, HWND o, int x, int y, int w, int t, UINT f)
{
    SAY(" swp(%d,%s,%d,%d,%d,%d,%x)", a, after, x, y, w, t, f);
    if (!dry) SetWindowPos(k[a], o, x, y, w, t, f);
}

static void restyle(int a, int which, DWORD flip, int x, int y, int w, int t)
{
    UINT f = SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED;
    SAY(" %s(%d,%lx)", which == GWL_STYLE ? "style" : "ex", a, flip);
    if (!dry) SetWindowLongW(k[a], which, GetWindowLongW(k[a], which) ^ flip);
    if (roll(3) == 0) {
        SAY(" pump");
        if (!dry) pump();
    }
    if (roll(2)) f |= STAY;
    place(a, "", NULL, x, y, w, t, f);
}

static void step(void)
{
    static const DWORD styles[] = {WS_BORDER, WS_THICKFRAME, WS_CAPTION, WS_VSCROLL, WS_HSCROLL, WS_DLGFRAME, WS_CLIPCHILDREN, WS_VSCROLL | WS_HSCROLL};
    static const DWORD exes[] = {WS_EX_CLIENTEDGE, WS_EX_STATICEDGE, WS_EX_WINDOWEDGE, WS_EX_TOOLWINDOW, WS_EX_DLGMODALFRAME};
    int which = roll(16), a = roll(N), b = roll(N), x = roll(260) - 20, y = roll(200) - 20, w = 20 + roll(200), t = 20 + roll(160), p = roll(100);
    HWND h = k[a], o = k[b];
    UINT f = SWP_NOACTIVATE;
    DWORD s;
    if (!(mask >> which & 1)) return;
    if (a == 0) x = 40 + roll(60), y = 40 + roll(60), w = 300 + roll(200), t = 250 + roll(150);
    switch (which) {
    case 0: case 1: case 2: case 3:
        if (roll(3)) f |= SWP_NOZORDER;
        if (roll(4) == 0) f |= SWP_NOMOVE;
        if (roll(2)) f |= SWP_NOSIZE;
        if (roll(9) == 0) f |= SWP_NOCOPYBITS;
        if (roll(9) == 0) f |= SWP_FRAMECHANGED;
        if (roll(12) == 0) f |= SWP_HIDEWINDOW;
        else if (roll(8) == 0) f |= SWP_SHOWWINDOW;
        if (roll(9) == 0) f |= SWP_DEFERERASE;
        if (a == 0) f = (f & ~SWP_HIDEWINDOW) | SWP_NOZORDER;
        if (p < 40) o = HWND_TOP;
        else if (p < 80) o = HWND_BOTTOM;
        else if (!a || !b || a == b || GetParent(o) != GetParent(h)) o = HWND_TOP;
        place(a, o == HWND_TOP ? "top" : o == HWND_BOTTOM ? "bottom" : "sibling", o, x, y, w, t, f);
        break;
    case 4: case 5:
        s = styles[roll(8)];
        if (a == 0 && s == WS_CAPTION && roll(2)) s = WS_CAPTION | WS_THICKFRAME;
        restyle(a, GWL_STYLE, s, x, y, w, t);
        break;
    case 6:
        restyle(a, GWL_EXSTYLE, exes[roll(5)], x, y, w, t);
        break;
    case 7:
        s = roll(3), p = roll(2);
        SAY(" bar(%d,%ld,%d)", a, s, p);
        if (!dry) ShowScrollBar(h, s == 2 ? SB_BOTH : (int)s, p);
        break;
    case 8:
        if (!a || h == o || IsChild(h, o)) break;
        SAY(" parent(%d,%d)", a, b);
        if (!dry) SetParent(h, o);
        break;
    case 9:
        p = roll(a ? 2 : 3);
        SAY(a ? " show(%d,%d)" : " zoom(%d,%d)", a, p);
        if (dry) break;
        if (a) ShowWindow(h, p ? SW_SHOWNA : SW_HIDE);
        else ShowWindow(h, p == 0 ? SW_MAXIMIZE : p == 1 ? SW_RESTORE : SW_MINIMIZE);
        if (!a && p == 2) ShowWindow(h, SW_RESTORE);
        break;
    case 10: case 11: {
        HDWP d = BeginDeferWindowPos(4);
        int n = 2 + roll(3), used = 0;
        SAY(" defer[");
        for (int i = 0; i < n && d; i++) {
            a = 1 + roll(N - 1);
            if (used >> a & 1 || (used && GetParent(k[a]) != GetParent(k[b]))) continue;
            used |= 1 << a, b = a, f = SWP_NOACTIVATE;
            if (roll(2)) f |= SWP_NOZORDER;
            if (roll(4) == 0) f |= SWP_NOMOVE;
            if (roll(2)) f |= SWP_NOSIZE;
            if (roll(9) == 0) f |= SWP_NOCOPYBITS;
            if (roll(9) == 0) f |= SWP_FRAMECHANGED;
            x = roll(260) - 20, y = roll(200) - 20, w = 20 + roll(200), t = 20 + roll(160), p = roll(2);
            SAY(" (%d,%s,%d,%d,%d,%d,%x)", a, p ? "top" : "bottom", x, y, w, t, f);
            d = DeferWindowPos(d, k[a], p ? HWND_TOP : HWND_BOTTOM, x, y, w, t, f);
        }
        SAY(" ]");
        if (d && !dry) EndDeferWindowPos(d);
        break;
    }
    case 12: {
        HRGN g = NULL;
        if (roll(3)) {
            int bottom = 60 + roll(100), right = 60 + roll(150), up = roll(30), left = roll(30);
            g = CreateRectRgn(left, up, right, bottom);
        }
        if (!a) {
            if (g) DeleteObject(g);
            break;
        }
        SAY(" rgn(%d,%d)", a, g != NULL);
        if (!dry) SetWindowRgn(h, g, TRUE);
        break;
    }
    case 13:
        x = roll(60) - 30, y = roll(60) - 30;
        SAY(" scroll(%d,%d,%d)", a, x, y);
        if (dry) break;
        ScrollWindowEx(h, x, y, NULL, NULL, NULL, NULL, SW_SCROLLCHILDREN | SW_INVALIDATE | SW_ERASE);
        InvalidateRect(h, NULL, FALSE);
        break;
    case 14:
        if (dry || !(GetWindowLongW(k[0], GWL_STYLE) & WS_CAPTION)) break;
        bare ^= 1;
        SAY(" bare(%d)", bare);
        SetWindowPos(k[0], NULL, 0, 0, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE | STAY | SWP_FRAMECHANGED);
        break;
    case 15:
        if (!menu) {
            menu = CreateMenu();
            AppendMenuW(menu, MF_STRING, 1, L"File");
        }
        p = roll(2);
        SAY(" menu(%d)", p);
        if (!dry) SetMenu(k[0], p ? menu : NULL);
        break;
    }
}

static void one(int which)
{
    HINSTANCE me = GetModuleHandleW(NULL);
    int steps = which < 1000 ? 5 : which < 4000 ? 6 : which < 10000 ? 4 : 8, bad = 0;
    RECT r, box = {0};
    mask = which < 10000 ? ~0u : 0xfcf, seed = which * 7919u + 17, bare = 0, menu = NULL;
    memset(k, 0, sizeof k);
    DWORD style = roll(3) ? WS_OVERLAPPEDWINDOW : WS_POPUP;
    style |= roll(2) ? WS_CLIPCHILDREN : 0;
    const WCHAR *class = roll(4) ? L"Plain" : L"Redraw";
    k[0] = CreateWindowExW(0, class, L"", style, 40, 40, 460, 360, NULL, NULL, me, NULL);
    for (int i = 1; i < N; i++) {
        int by = i < 6 ? 1 : 4, half = i < 6 ? 1 : 2, x, y, w, t;
        style = WS_CHILD | WS_CLIPSIBLINGS;
        style |= roll(8) ? WS_VISIBLE : 0;
        style |= roll(2) ? WS_CLIPCHILDREN : 0;
        style |= roll(4) ? 0 : WS_BORDER;
        x = roll(300) - 20, y = roll(220) - 20, w = 30 + roll(160), t = 30 + roll(120);
        k[i] = CreateWindowExW(0, roll(4) ? L"Plain" : L"Redraw", L"", style, x / by, y / by, w / half, t / half, k[i < 6 ? 0 : i - 5], NULL, me, NULL);
    }
    ShowWindow(k[0], SW_SHOWNA);
    pump();
    for (int i = 0; i < N && trace; i++) {
        GetWindowRect(k[i], &r);
        if (i) MapWindowPoints(NULL, GetParent(k[i]), (POINT *)&r, 2);
        printf("  k%d in %d class %d style %08lx at %ld,%ld,%ld,%ld\n", i, number(GetParent(k[i])), (int)GetClassLongW(k[i], GCL_STYLE), GetWindowLongW(k[i], GWL_STYLE), r.left, r.top, r.right, r.bottom);
    }
    for (int i = 0; i < steps; i++) {
        dry = skip >> i & 1;
        step();
        dry = 0;
        if (roll(3) == 0 && !(skip >> (i + 8) & 1)) {
            SAY(" pump");
            pump();
        }
    }
    SAY("\n");
    pump();
    r = grab(k[0]);
    memcpy(keep, bits, WIDE * TALL * 4);
    RedrawWindow(k[0], NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
    pump();
    grab(k[0]);
    for (int y = 0; y < r.bottom; y++)
        for (int x = 0; x < r.right; x++)
            if ((keep[y * WIDE + x] ^ bits[y * WIDE + x]) & 0xffffff) {
                RECT dot = {x, y, x + 1, y + 1};
                UnionRect(&box, &box, &dot);
                bad++;
            }
    printf("Seed/%d\twrong %d", which, bad);
    if (bad && trace) printf(" [%ld,%ld,%ld,%ld]", box.left, box.top, box.right, box.bottom);
    printf("\n");
    fflush(stdout);
    DestroyWindow(k[0]);
    if (menu) DestroyMenu(menu);
    pump();
}

int main(int argc, char **argv)
{
    static const int seeds[] = {
        7, 36, 114, 170, 228, 321, 346, 374, 391, 521, 565, 688, 830, 851, 1073, 1245, 1273, 1408, 1497, 1654,
        1706, 1726, 1882, 1891, 2158, 2183, 2262, 2433, 2599, 2854, 3058, 3211, 3349, 3376, 3422, 4000, 4048,
        4106, 4110, 4113, 4162, 4248, 4255, 4341, 4524, 4632, 4743, 4744, 4750, 4917, 5021, 5084, 5172, 5184,
        5193, 5226, 5249, 5301, 5309, 5385, 5394, 5527, 5631, 5688, 5944, 5953, 6021, 6107, 6125, 6344, 6354,
        6409, 6471, 6622, 6781, 6902, 6931, 6947, 6955, 6981, 8117, 8155, 8181, 8226, 8245, 8402, 8439, 10481,
        10694, 10947, 10963, 10996, 11058, 11271, 11364, 11405, 11509, 11520, 11634, 11778, 12140, 12225,
        20056, 20215, 20436, 20572, 20578, 20597, 20638, 20688, 20813, 21023, 21035, 21157, 21622, 21637,
        21677, 21695, 21862, 21894, 21933, 22079, 22085, 22113, 22247,
    };
    BITMAPINFO info = {{sizeof info.bmiHeader, WIDE, -TALL, 1, 32}};
    WNDCLASSW c = {0};
    c.hInstance = GetModuleHandleW(NULL);
    c.lpfnWndProc = flat;
    c.lpszClassName = L"Flat";
    RegisterClassW(&c);
    c.lpfnWndProc = proc;
    c.lpszClassName = L"Plain";
    c.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&c);
    c.lpszClassName = L"Redraw";
    c.style = CS_HREDRAW | CS_VREDRAW;
    RegisterClassW(&c);
    memory = CreateCompatibleDC(NULL);
    SelectObject(memory, CreateDIBSection(memory, &info, DIB_RGB_COLORS, (void **)&bits, NULL, 0));
    keep = malloc(WIDE * TALL * 4);
    if (argc > 1 && *argv[1] >= '0' && *argv[1] <= '9') {
        trace = 1, skip = argc > 2 ? strtoul(argv[2], NULL, 16) : 0;
        one(atoi(argv[1]));
        return 0;
    }
    batches();
    for (int i = 0; i < (int)(sizeof seeds / sizeof *seeds); i++) one(seeds[i]);
    return 0;
}
