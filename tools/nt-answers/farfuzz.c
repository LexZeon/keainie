/* SPDX-License-Identifier: MIT
 * 坐标、大小、长度给到 32 位的边上，窗口、菜单、滚动条、区域、画图的调用随便调：程序不许没掉，也不许卡住。
 * 固定种子，一段一个子进程，走得完的报「好」。答案是我们自己的要求，不是真答案：真 Windows 2025 问过一回，头 11 段里
 * 第 1 段卡住（一亿行的多边形，那一步后来改小了）、第 9、10 段没掉，往后没等到。
 * 只用自己建的窗口。链接 -lgdi32 -luser32 -limm32 -lmsimg32。带一个数字只跑那一段，把每一步打到标准错误。 */
#include <windows.h>
#include <imm.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>

#define SEEDS 16
#define STEPS 700

static unsigned long long state;
static HWND windows[8], owner;
static HMENU menus[3];
static int loud;

static unsigned any(unsigned below)
{
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    return (unsigned)(state >> 20) % below;
}

/* 挑一种操作；单跑一段时把挑了哪种打出来 */
static unsigned choose(unsigned below)
{
    unsigned chosen = any(below);
    if (loud) fprintf(stderr, " %u", chosen);
    return chosen;
}

/* 平常的数、每条边附近的数、随便一个数 */
static int far_off(void)
{
    static const int edge[] = {INT_MIN, INT_MAX, -32768, 32767, 0x7ffffff, -0x8000000, 0x40000000, -0x40000000, 65535, 0};
    unsigned how = any(10);
    if (how < 3) return (int)any(400) - 60;
    if (how < 9) return (int)((unsigned)edge[any(ARRAYSIZE(edge))] + any(41) - 20u);
    return (int)(any(65536) << 16 | any(65536));
}
#define V far_off()

static RECT area(void)
{
    RECT r = {V, V, V, V};
    return r;
}

static HWND pick(void) { return windows[any(ARRAYSIZE(windows))]; }

static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    LRESULT result;
    switch (msg) {
    case WM_NCCALCSIZE:
        result = DefWindowProcW(w, msg, wp, lp);
        if (any(6) == 0) *(RECT *)lp = area();
        return result;
    case WM_WINDOWPOSCHANGING:
        result = DefWindowProcW(w, msg, wp, lp);
        if (any(5) == 0) {
            WINDOWPOS *p = (WINDOWPOS *)lp;
            p->x = V, p->y = V, p->cx = V, p->cy = V;
        }
        return result;
    case WM_GETMINMAXINFO: {
        MINMAXINFO *m = (MINMAXINFO *)lp;
        if (any(4) == 0) m->ptMaxPosition.x = V, m->ptMaxPosition.y = V, m->ptMaxSize.x = V, m->ptMaxSize.y = V;
        if (any(4) == 0) m->ptMinTrackSize.x = V, m->ptMinTrackSize.y = V, m->ptMaxTrackSize.x = V, m->ptMaxTrackSize.y = V;
        return 0;
    }
    case WM_MEASUREITEM:
        ((MEASUREITEMSTRUCT *)lp)->itemWidth = V;
        ((MEASUREITEMSTRUCT *)lp)->itemHeight = V;
        return TRUE;
    case WM_TIMER:
        EndMenu();
        return 0;
    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(w, &ps);
        RECT r = area();
        FillRect(dc, &r, (HBRUSH)(COLOR_WINDOW + 1));
        EndPaint(w, &ps);
        return 0;
    }
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static void renew(int i)
{
    static const DWORD style[] = {WS_POPUP, WS_OVERLAPPEDWINDOW, WS_CHILD, WS_CHILD | WS_BORDER | WS_VSCROLL | WS_HSCROLL,
        WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_OVERLAPPEDWINDOW | WS_VSCROLL | WS_HSCROLL, WS_CHILD | WS_CAPTION, WS_POPUP | WS_DLGFRAME};
    static const DWORD extra[] = {0, WS_EX_CLIENTEDGE, WS_EX_STATICEDGE, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_DLGMODALFRAME, WS_EX_LAYOUTRTL};
    DWORD s = style[any(ARRAYSIZE(style))] | (any(3) ? WS_VISIBLE : 0);
    if (windows[i]) DestroyWindow(windows[i]);
    windows[i] = NULL;
    HWND parent = s & WS_CHILD ? pick() : NULL;
    if (s & WS_CHILD && !parent) parent = owner;
    windows[i] = CreateWindowExW(extra[any(ARRAYSIZE(extra))], L"FarFuzz", L"far", s, V, V, V, V, parent, NULL,
                                 GetModuleHandleW(NULL), NULL);
    if (windows[i] && any(2)) SetLayeredWindowAttributes(windows[i], 0, 200, LWA_ALPHA);
}

static void window_step(HWND w)
{
    RECT r = area(), q = area();
    POINT p = {V, V};
    switch (choose(38)) {
    case 0: renew((int)any(ARRAYSIZE(windows))); break;
    case 1: SetWindowPos(w, NULL, V, V, V, V, (any(2) ? SWP_NOZORDER : 0) | (any(4) ? 0 : SWP_FRAMECHANGED) | SWP_NOACTIVATE); break;
    case 2: MoveWindow(w, V, V, V, V, any(2)); break;
    case 3: {
        WINDOWPLACEMENT place = {.length = sizeof place};
        GetWindowPlacement(w, &place);
        place.rcNormalPosition = r;
        place.ptMaxPosition = p;
        place.showCmd = any(4) == 0 ? SW_SHOWMINNOACTIVE : SW_SHOWNOACTIVATE;
        SetWindowPlacement(w, &place);
        break;
    }
    case 4: { HDWP d = BeginDeferWindowPos(2);
        d = DeferWindowPos(d, w, NULL, V, V, V, V, SWP_NOZORDER | SWP_NOACTIVATE);
        if (d) EndDeferWindowPos(d);
        break; }
    case 5: ShowWindow(w, any(2) ? SW_SHOWNOACTIVATE : any(2) ? SW_MAXIMIZE : SW_SHOWMINNOACTIVE); break;
    case 6: ClientToScreen(w, &p); ScreenToClient(w, &p); break;
    case 7: { POINT more[3] = {{V, V}, {V, V}, {V, V}}; MapWindowPoints(any(3) ? w : NULL, any(3) ? pick() : NULL, more, any(2) ? 3 : 2); break; }
    case 8: GetWindowRect(w, &r); GetClientRect(w, &q); break;
    case 9: ChildWindowFromPointEx(w, p, any(8)); RealChildWindowFromPoint(w, p); break;
    case 10: WindowFromPoint(p); MonitorFromPoint(p, any(3)); MonitorFromRect(&r, any(3)); MonitorFromWindow(w, any(3)); break;
    case 11: InvalidateRect(w, &r, any(2)); if (any(2)) UpdateWindow(w); break;
    case 12: ValidateRect(w, &r); GetUpdateRect(w, &q, any(2)); break;
    case 13: RedrawWindow(w, &r, NULL, RDW_INVALIDATE | (any(2) ? RDW_FRAME : 0) | (any(2) ? RDW_ALLCHILDREN : 0) | (any(2) ? RDW_UPDATENOW : 0) | (any(2) ? RDW_ERASE : 0)); break;
    case 14: ScrollWindowEx(w, V, V, any(2) ? &r : NULL, any(2) ? &q : NULL, NULL, &r, any(16)); break;
    case 15: SetWindowRgn(w, any(4) ? CreateRectRgnIndirect(&r) : NULL, any(2)); break;
    case 16: {
        SCROLLINFO s = {sizeof s, SIF_ALL, V, V, (UINT)V, V, 0};
        SCROLLBARINFO b = {.cbSize = sizeof b};
        SetScrollInfo(w, any(2), &s, any(2));
        GetScrollBarInfo(w, any(2) ? OBJID_VSCROLL : OBJID_HSCROLL, &b);
        break;
    }
    case 17: ScrollWindow(w, V, V, any(2) ? &r : NULL, any(2) ? &q : NULL); break;
    case 18: SendMessageW(w, WM_NCHITTEST, 0, MAKELPARAM(V, V)); break;
    case 19: SendMessageW(w, any(2) ? WM_PRINT : WM_NCPAINT, 1, PRF_CLIENT | PRF_NONCLIENT); break;
    case 20: { WINDOWINFO i = {.cbSize = sizeof i}; GetWindowInfo(w, &i); TITLEBARINFO t = {.cbSize = sizeof t}; GetTitleBarInfo(w, &t); break; }
    case 21: AdjustWindowRectEx(&r, any(2) ? WS_OVERLAPPEDWINDOW : WS_POPUP | WS_BORDER, any(2), any(2) ? WS_EX_CLIENTEDGE : 0); break;
    case 22: AdjustWindowRectExForDpi(&r, WS_OVERLAPPEDWINDOW, any(2), 0, 96 + 48 * any(5)); break;
    case 23: CreateCaret(w, NULL, V, V); SetCaretPos(V, V); ShowCaret(w); SetCaretPos(V, V); GetCaretPos(&p); DestroyCaret(); break;
    case 24: SetCursorPos(V, V); GetCursorPos(&p); break;
    case 25: ClipCursor(&r); GetClipCursor(&q); ClipCursor(NULL); break;
    case 26: { INPUT in = {.type = INPUT_MOUSE};
        in.mi.dx = V; in.mi.dy = V; in.mi.dwFlags = MOUSEEVENTF_MOVE | (any(2) ? MOUSEEVENTF_ABSOLUTE : 0) | (any(2) ? MOUSEEVENTF_VIRTUALDESK : 0);
        SendInput(1, &in, sizeof in);
        break; }
    case 27: { HDC mem = CreateCompatibleDC(NULL); HBITMAP bits = CreateBitmap(30, 20, 1, 32, NULL); HGDIOBJ old = SelectObject(mem, bits);
        SIZE size = {any(2) ? 30 : V, any(2) ? 20 : V}; POINT from = {any(2) ? 0 : V, any(2) ? 0 : V}; BLENDFUNCTION b = {AC_SRC_OVER, 0, 200, AC_SRC_ALPHA};
        SetWindowLongW(w, GWL_EXSTYLE, GetWindowLongW(w, GWL_EXSTYLE) | WS_EX_LAYERED);
        UpdateLayeredWindow(w, NULL, &p, &size, mem, &from, 0, &b, any(2) ? ULW_ALPHA : ULW_OPAQUE);
        SelectObject(mem, old); DeleteObject(bits); DeleteDC(mem);
        break; }
    case 28: SetParent(w, any(2) ? NULL : pick()); break;
    case 29: { COMPOSITIONFORM c = {.dwStyle = CFS_RECT, .ptCurrentPos = p, .rcArea = r}; CANDIDATEFORM d = {0, CFS_EXCLUDE, p, q};
        HIMC imc = ImmGetContext(w); if (imc) { ImmSetCompositionWindow(imc, &c); ImmSetCandidateWindow(imc, &d); ImmReleaseContext(w, imc); }
        break; }
    case 30: { TRACKMOUSEEVENT t = {sizeof t, TME_HOVER | TME_LEAVE, w, any(3)}; TrackMouseEvent(&t); break; }
    case 31: CascadeWindows(NULL, 0, &r, 2, windows); break;
    case 32: TileWindows(NULL, any(2), &r, 2, windows); break;
    case 33: SetMenu(w, any(2) ? menus[0] : NULL); DrawMenuBar(w); break;
    case 34: LogicalToPhysicalPointForPerMonitorDPI(w, &p); PhysicalToLogicalPointForPerMonitorDPI(w, &p); break;
    case 35: SendMessageW(w, any(2) ? WM_SIZE : WM_MOVE, any(5), MAKELPARAM(V, V)); break;
    case 36: { RECT s = r; SendMessageW(w, WM_SIZING, 1 + any(8), (LPARAM)&s); NCCALCSIZE_PARAMS n = {{area(), area(), area()}, NULL}; DefWindowProcW(w, WM_NCCALCSIZE, any(2), (LPARAM)&n); break; }
    default: { HDC dc = GetWindowDC(w); DrawCaption(w, dc, &r, DC_ACTIVE | DC_TEXT | DC_ICON); ReleaseDC(w, dc); break; }
    }
}

static void menu_step(HWND w)
{
    RECT r = area();
    HMENU m = menus[any(ARRAYSIZE(menus))];
    switch (choose(6)) {
    case 0: if (GetMenuItemCount(m) < 40) AppendMenuW(m, any(3) ? MF_STRING : any(2) ? MF_OWNERDRAW : MF_SEPARATOR | (any(3) ? 0 : MF_MENUBARBREAK), 1 + any(90), L"far\tCtrl+F"); break;
    case 1: DeleteMenu(m, any(40), MF_BYPOSITION); break;
    case 2: { MENUINFO i = {.cbSize = sizeof i, .fMask = MIM_MAXHEIGHT, .cyMax = (UINT)V}; SetMenuInfo(m, &i); break; }
    case 3: GetMenuItemRect(w, m, any(20), &r); MenuItemFromPoint(w, m, (POINT){V, V}); break;
    case 4: { MENUBARINFO b = {.cbSize = sizeof b}; GetMenuBarInfo(w, any(2) ? OBJID_MENU : OBJID_CLIENT, any(4), &b); HiliteMenuItem(w, m, any(4), MF_BYPOSITION | MF_HILITE); break; }
    default: {
        TPMPARAMS t = {sizeof t, r};
        SetTimer(owner, 1, 10, NULL);
        TrackPopupMenuEx(m, (any(2) ? TPM_RIGHTALIGN : 0) | (any(2) ? TPM_BOTTOMALIGN : 0) | (any(2) ? TPM_VERTICAL : 0) | TPM_RETURNCMD | TPM_NONOTIFY,
                         V, V, owner, any(2) ? &t : NULL);
        KillTimer(owner, 1);
    }
    }
}

static void region_step(void)
{
    HRGN a = CreateRectRgn(V, V, V, V), b = any(2) ? CreateRectRgn(V, V, V, V) : any(2) ? CreateEllipticRgn(V, V, V, V) : CreateRoundRectRgn(V, V, V, V, V, V), c = CreateRectRgn(0, 0, 1, 1);
    RECT r = area();
    switch (choose(8)) {
    case 0: CombineRgn(c, a, b, 1 + (int)any(5)); break;
    case 1: OffsetRgn(a, V, V); OffsetRgn(b, V, V); CombineRgn(c, a, b, RGN_XOR); break;
    case 2: SetRectRgn(c, V, V, V, V); PtInRegion(c, V, V); RectInRegion(c, &r); break;
    case 3: { /* 要么矮、要么高得不肯：一亿行的真机也要几秒、一个多 GB（hugepoly 问过） */
        POINT p[5]; for (int i = 0; i < 5; ++i) p[i].x = V, p[i].y = any(4) ? (int)any(500) : 0x7fffff0 - (int)any(9);
        HRGN g = CreatePolygonRgn(p, 5, 1 + (int)any(2)); if (g) { CombineRgn(c, g, a, RGN_AND); DeleteObject(g); } break; }
    case 4: { union { RGNDATA d; BYTE room[256]; } u; XFORM x = {1, 0, 0, 1, (FLOAT)V, (FLOAT)V}; DWORD n = GetRegionData(a, sizeof u, &u.d); HRGN g = n ? ExtCreateRegion(any(2) ? &x : NULL, n, &u.d) : NULL; if (g) DeleteObject(g); break; }
    case 5: EqualRgn(a, b); GetRgnBox(b, &r); break;
    case 6: { HRGN g = CreateRectRgn(0, 0, 0, 0); GetWindowRgn(pick(), g); GetUpdateRgn(pick(), g, FALSE); InvalidateRgn(pick(), a, TRUE); ValidateRgn(pick(), b); DeleteObject(g); break; }
    default: CombineRgn(c, a, NULL, RGN_COPY); OffsetRgn(c, V, V);
    }
    DeleteObject(a);
    DeleteObject(b);
    DeleteObject(c);
}

static void draw_step(HWND w)
{
    HDC mem = CreateCompatibleDC(NULL), dc = any(3) ? any(2) ? GetDC(w) : GetWindowDC(w) : NULL, to;
    HBITMAP bits = CreateBitmap(64, 48, 1, any(3) ? 32 : 1, NULL);
    HGDIOBJ old = SelectObject(mem, bits), pen = NULL;
    RECT r = area();
    POINT p[7];
    for (int i = 0; i < 7; ++i) p[i].x = V, p[i].y = V;
    to = dc ? dc : mem;
    int kept = SaveDC(to);
    if (any(3) == 0) { SetMapMode(to, 1 + (int)any(8)); SetWindowExtEx(to, V, V, NULL); SetViewportExtEx(to, V, V, NULL); }
    if (any(3) == 0) { SetViewportOrgEx(to, V, V, NULL); SetWindowOrgEx(to, V, V, NULL); }
    if (any(6) == 0) { XFORM x = {(FLOAT)V, 0, any(2) ? 0.5f : 0, 1.5f, (FLOAT)V, (FLOAT)V}; SetGraphicsMode(to, GM_ADVANCED); SetWorldTransform(to, &x); }
    if (any(3) == 0) { IntersectClipRect(to, V, V, V, V); if (any(2)) OffsetClipRgn(to, V, V); }
    if (any(3) == 0) SetBrushOrgEx(to, V, V, NULL);
    if (any(3) == 0) { pen = any(2) ? CreatePen((int)any(6), (int)any(9), 255) : CreatePen(PS_SOLID, V, 255); if (pen) SelectObject(to, pen); }
    if (any(3) == 0) SelectObject(to, GetStockObject(any(2) ? NULL_BRUSH : GRAY_BRUSH));
    switch (choose(36)) {
    case 0: Rectangle(to, V, V, V, V); break;
    case 1: Ellipse(to, V, V, V, V); break;
    case 2: RoundRect(to, V, V, V, V, V, V); break;
    case 3: MoveToEx(to, V, V, NULL); LineTo(to, V, V); break;
    case 4: Polyline(to, p, 7); break;
    case 5: Polygon(to, p, 7); break;
    case 6: PolyBezier(to, p, 7); break;
    case 7: PatBlt(to, V, V, V, V, any(2) ? PATCOPY : DSTINVERT); break;
    case 8: BitBlt(to, V, V, V, V, any(2) ? mem : to, V, V, SRCCOPY); break;
    case 9: SetStretchBltMode(to, 1 + (int)any(4)); StretchBlt(to, V, V, V, V, mem, V, V, V, V, SRCCOPY); break;
    case 10: SetPixel(to, V, V, 255); GetPixel(to, V, V); break;
    case 11: TextOutW(to, V, V, L"far off", 7); break;
    case 12: { INT gap[3] = {V, V, V}; ExtTextOutW(to, V, V, any(4), &r, L"far", 3, any(2) ? gap : NULL); break; }
    case 13: DrawTextW(to, L"far off\r\nmore", -1, &r, any(65536)); break;
    case 14: FillRect(to, &r, GetStockObject(BLACK_BRUSH)); FrameRect(to, &r, GetStockObject(BLACK_BRUSH)); break;
    case 15: InvertRect(to, &r); DrawFocusRect(to, &r); break;
    case 16: DrawEdge(to, &r, any(16), any(65536)); break;
    case 17: DrawFrameControl(to, &r, 1 + any(5), any(32)); break;
    case 18: DrawIconEx(to, V, V, LoadIconW(NULL, (LPCWSTR)IDI_APPLICATION), V, V, 0, NULL, DI_NORMAL); break;
    case 19: { BLENDFUNCTION b = {AC_SRC_OVER, 0, 99, 0}; AlphaBlend(to, V, V, V, V, mem, any(20), any(20), any(20), any(20), b); break; }
    case 20: TransparentBlt(to, V, V, V, V, mem, V, V, V, V, 0); break;
    case 21: { TRIVERTEX v[3] = {{V, V, 0, 0, 0, 0}, {V, V, 0xff00, 0, 0, 0}, {V, V, 0, 0xff00, 0, 0}}; GRADIENT_TRIANGLE g = {0, 1, 2}; GdiGradientFill(to, v, 3, &g, 1, any(3)); break; }
    case 22: MaskBlt(to, V, V, V, V, mem, V, V, NULL, 0, 0, MAKEROP4(SRCCOPY, 0xaa0029)); break;
    case 23: PlgBlt(to, p, mem, V, V, V, V, NULL, 0, 0); break;
    case 24: { BITMAPINFO i = {{sizeof i.bmiHeader, any(2) ? 16 : V, any(2) ? -16 : V, 1, 32, BI_RGB, 0, 0, 0, 0, 0}, {{0}}}; static DWORD data[4096];
        if (abs(i.bmiHeader.biWidth) == 16 && abs(i.bmiHeader.biHeight) == 16) { StretchDIBits(to, V, V, V, V, V, V, V, V, data, &i, 0, SRCCOPY); SetDIBitsToDevice(to, V, V, (DWORD)V, (DWORD)V, V, V, any(20), any(20), data, &i, 0); }
        break; }
    case 25: Arc(to, V, V, V, V, V, V, V, V); Pie(to, V, V, V, V, V, V, V, V); Chord(to, V, V, V, V, V, V, V, V); break;
    case 26: BeginPath(to); Rectangle(to, V, V, V, V); LineTo(to, V, V); AngleArc(to, V, V, (DWORD)V, 30, 200); EndPath(to); if (any(2)) WidenPath(to); if (any(2)) StrokeAndFillPath(to); else SelectClipPath(to, RGN_AND); break;
    case 27: { HRGN g = CreateRectRgnIndirect(&r); FillRgn(to, g, GetStockObject(BLACK_BRUSH)); FrameRgn(to, g, GetStockObject(BLACK_BRUSH), V, V); InvertRgn(to, g); ExtSelectClipRgn(to, g, 1 + (int)any(5)); DeleteObject(g); break; }
    case 28: ExcludeClipRect(to, V, V, V, V); GetClipBox(to, &r); RectVisible(to, &r); PtVisible(to, V, V); break;
    case 29: ScrollDC(to, V, V, any(2) ? &r : NULL, NULL, NULL, &r); break;
    case 30: LPtoDP(to, p, 7); DPtoLP(to, p, 7); break;
    case 31: ExtFloodFill(to, V, V, 0, any(2)); break;
    case 32: GrayStringW(to, NULL, NULL, (LPARAM)L"far", 3, V, V, V, V); break;
    case 33: DrawStateW(to, NULL, NULL, (LPARAM)L"far", 3, V, V, V, V, DST_TEXT | DSS_DISABLED); TabbedTextOutW(to, V, V, L"a\tb", 3, 1, (INT[]){V}, V); break;
    case 34: { HBITMAP b = CreateBitmap(V, V, 1, 1, NULL); if (b) DeleteObject(b); b = CreateCompatibleBitmap(to, V, V); if (b) DeleteObject(b); break; }
    default: { LOGFONTW f = {.lfHeight = V, .lfWidth = any(3) ? 0 : V, .lfEscapement = any(3) ? 0 : V, .lfFaceName = L"Arial"}; HFONT h = CreateFontIndirectW(&f); HGDIOBJ was = SelectObject(to, h); SIZE s; TEXTMETRICW t;
        GetTextExtentPoint32W(to, L"far", 3, &s); GetTextMetricsW(to, &t); TextOutW(to, V, V, L"f", 1); SelectObject(to, was); DeleteObject(h); }
    }
    RestoreDC(to, kept);
    if (pen) DeleteObject(pen);
    if (dc) ReleaseDC(w, dc);
    SelectObject(mem, old);
    DeleteObject(bits);
    DeleteDC(mem);
}

static int one(int seed)
{
    WNDCLASSW wc = {0};
    state = 0x9e3779b97f4a7c15ull * (unsigned)(seed + 1);
    if (seed % 3) SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"FarFuzz";
    wc.lpfnWndProc = proc;
    if (!RegisterClassW(&wc)) return 2;
    owner = CreateWindowW(L"FarFuzz", L"", WS_POPUP, 10, 10, 50, 50, NULL, NULL, wc.hInstance, NULL);
    for (int i = 0; i < (int)ARRAYSIZE(menus); ++i) { menus[i] = CreatePopupMenu(); AppendMenuW(menus[i], MF_STRING, 5, L"one"); }
    for (int i = 0; i < (int)ARRAYSIZE(windows); ++i) renew(i);
    for (int i = 0; i < STEPS; ++i) {
        unsigned long long was = state;
        unsigned kind = any(20);
        HWND w = pick();
        if (loud) fprintf(stderr, "\n%d %u %llx", i, kind, was);
        if (kind < 9) window_step(w);
        else if (kind < 10) menu_step(w);
        else if (kind < 12) region_step();
        else draw_step(w);
        MSG m;
        for (int k = 0; k < 20 && PeekMessageW(&m, NULL, 0, 0, PM_REMOVE); ++k) DispatchMessageW(&m);
    }
    return 0;
}

int main(int argc, char **argv)
{
    char path[MAX_PATH], line[MAX_PATH + 40];
    if (argc == 3) return one(atoi(argv[2]));
    if (argc == 2) { loud = 1; return one(atoi(argv[1])); }
    GetModuleFileNameA(NULL, path, sizeof path);
    // 自己没了，跑着的几段也跟着没：不留下占着管道的
    HANDLE job = CreateJobObjectW(NULL, NULL);
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION limit = {.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE};
    SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limit, sizeof limit);
    for (int from = 0; from < SEEDS; from += 4) {
        PROCESS_INFORMATION p[4];
        for (int i = 0; i < 4; ++i) {
            STARTUPINFOA s = {.cb = sizeof s};
            snprintf(line, sizeof line, "\"%s\" run %d", path, from + i);
            if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &s, &p[i])) return 1;
            AssignProcessToJobObject(job, p[i].hProcess);
        }
        for (int i = 0; i < 4; ++i) {
            DWORD code = 0;
            const char *how = "好";
            if (WaitForSingleObject(p[i].hProcess, 20000)) { TerminateProcess(p[i].hProcess, 9); how = "卡住"; }
            else if (!GetExitCodeProcess(p[i].hProcess, &code) || code) how = "没掉";
            printf("第 %d 段\t%s\n", from + i, how);
            fflush(stdout);
            CloseHandle(p[i].hProcess);
            CloseHandle(p[i].hThread);
        }
    }
    return 0;
}
