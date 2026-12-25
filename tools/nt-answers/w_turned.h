/* SPDX-License-Identifier: MIT
 * 转过、斜过的 DC 上的字和很大的裁剪（文档「SetWorldTransform」「TextOut」「ExtTextOut」「SetTextAlign」「IntersectClipRect」），
 * 字体自己斜着写的（文档「LOGFONT」的 lfEscapement），消息是哪来的（文档「GetCurrentInputMessageSource」），鼠标走过的点照消息的位置、
 * 时间去问（文档「GetMouseMovePointsEx」）。window.c 在 main 前、w_scale.h 后包含这个文件（用 sc_box）。 */

/* 0 是 30 度，1 是 45 度，2 是 90 度，3 是 -90 度，4 是 180 度，5 是往右斜，6 是 90 度再放大一倍，7 是 0.6、0.8 那个 */
static void tn_mode(HDC d, int i)
{
    static const float m[][4] = {{0.8660254f, 0.5f, -0.5f, 0.8660254f}, {0.70710678f, 0.70710678f, -0.70710678f, 0.70710678f}, {0, 1, -1, 0},
                                 {0, -1, 1, 0}, {-1, 0.00000008f, -0.00000008f, -1}, {1, 0, 0.5f, 1}, {0, 2, -2, 0}, {0.8f, 0.6f, -0.6f, 0.8f}};
    XFORM x = {1, 0, 0, 1, 0, 0};
    SetGraphicsMode(d, GM_ADVANCED);
    if (i >= 0) x.eM11 = m[i][0], x.eM12 = m[i][1], x.eM21 = m[i][2], x.eM22 = m[i][3], x.eDx = 60, x.eDy = 60;
    SetWorldTransform(d, &x);
    if (i < 0) SetGraphicsMode(d, GM_COMPATIBLE);
}

static const char *const tn_names[] = {"30", "45", "90", "270", "180", "skew", "90x2", "fifths"};

/* 60×60 起往右下 `w`×`h` 那块，一行行：黄的 y（背景色），黑的 #，白的 .，别的 ? */
static void tn_rows(const DWORD *px, int all, int x0, int y0, int w, int h)
{
    int x, y;
    GdiFlush();
    for (y = y0; y < y0 + h; y++) {
        if (y > y0) printf("/");
        for (x = x0; x < x0 + w; x++) {
            DWORD c = px[y * all + x] & 0xffffff;
            printf("%c", c == 0xffffff ? '.' : c == 0 ? '#' : c == 0xffff00 ? 'y' : c == 0xff00 ? 'g' : '?');
        }
    }
}

static void probe_turned_text(void)
{
    enum { W = 160, H = 160 };
    static const int heights[] = {-10, -16, -20, -32, -64, -100, -200, 24, 50};
    static const WCHAR *const faces[] = {L"Arial", L"Times New Roman", L"Courier New"};
    BITMAPINFO bi;
    DWORD *px = NULL;
    HDC d = CreateCompatibleDC(NULL);
    HBITMAP bm;
    HGDIOBJ was;
    int i, k, f;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = W;
    bi.bmiHeader.biHeight = -H;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bm = CreateDIBSection(d, &bi, DIB_RGB_COLORS, (void **)&px, NULL, 0);
    if (!bm) return;
    was = SelectObject(d, bm);
    SetBkColor(d, RGB(255, 255, 0));
    /* 度量、多宽 */
    for (f = 0; f < 3; f++)
        for (i = 0; i < 8; i++) {
            if (f && i != 0 && i != 2) continue;
            printf("Window/tn_metrics_%d_%s\t", f, tn_names[i]);
            for (k = 0; k < 9; k++) {
                HFONT font = CreateFontW(heights[k], 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, NONANTIALIASED_QUALITY, 0, faces[f]);
                HGDIOBJ old;
                TEXTMETRICW tm;
                SIZE s;
                INT dx[12], one[2];
                tn_mode(d, i);
                old = SelectObject(d, font);
                GetTextMetricsW(d, &tm);
                GetTextExtentExPointW(d, L"Hello, World", 12, 0, NULL, dx, &s);
                GetCharWidth32W(d, 'A', 'B', one);
                printf("%sh%d=%ld,%ld,%ld,%ld,%ld,%ld,%ld:%ld,%ld:%d,%d,%d:%d,%d", k ? " " : "", heights[k], tm.tmHeight, tm.tmAscent, tm.tmDescent,
                       tm.tmInternalLeading, tm.tmExternalLeading, tm.tmAveCharWidth, tm.tmMaxCharWidth, s.cx, s.cy, dx[0], dx[1], dx[6], one[0], one[1]);
                SelectObject(d, old);
                DeleteObject(font);
            }
            printf("\n");
        }
    /* 画在哪：对齐、当前位置、背景、下划线、涂底的矩形、裁到矩形里 */
    for (i = 0; i < 8; i++) {
        HFONT font = CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial");
        HFONT lined = CreateFontW(-20, 0, 0, 0, 400, 0, 1, 1, 0, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial");
        HGDIOBJ old = SelectObject(d, font);
        RECT r = {4, 3, 24, 13};
        POINT p;
        int a;
        static const UINT aligns[] = {TA_LEFT, TA_RIGHT, TA_CENTER, TA_BASELINE, TA_BOTTOM, TA_RIGHT | TA_BASELINE | TA_UPDATECP, TA_LEFT | TA_UPDATECP};
        printf("Window/tn_place_%s\t", tn_names[i]);
        for (a = 0; a < 7; a++) {
            int bk;
            tn_mode(d, i);
            SetTextAlign(d, aligns[a]);
            printf("%sa%x=", a ? " " : "", aligns[a]);
            for (bk = 0; bk < 2; bk++) {
                tn_mode(d, -1);
                PatBlt(d, 0, 0, W, H, WHITENESS);
                tn_mode(d, i);
                SetBkMode(d, bk ? TRANSPARENT : OPAQUE);
                MoveToEx(d, 5, 2, NULL);
                TextOutW(d, 5, 2, L"Hill", 4);
                GetCurrentPositionEx(d, &p);
                if (bk) printf(">");
                sc_box(d, px, W, H);
            }
            printf("@%ld,%ld", p.x, p.y);
        }
        SetTextAlign(d, 0);
        for (a = 0; a < 5; a++) {
            INT dx[4] = {10, 7, 9, 8};
            static const char *const names[] = {"opaque", "clip", "both", "dx", "lined"};
            tn_mode(d, -1);
            PatBlt(d, 0, 0, W, H, WHITENESS);
            tn_mode(d, i);
            SetBkMode(d, a == 3 ? OPAQUE : TRANSPARENT);
            SelectObject(d, a == 4 ? lined : font);
            if (a == 4) TextOutW(d, 5, 2, L"    ", 4);
            else ExtTextOutW(d, 5, 2, a == 0 ? ETO_OPAQUE : a == 1 ? ETO_CLIPPED : a == 2 ? ETO_OPAQUE | ETO_CLIPPED : 0, a < 3 ? &r : NULL, L"Hill", 4, a == 3 ? dx : NULL);
            printf(" %s=", names[a]);
            sc_box(d, px, W, H);
        }
        SetBkMode(d, OPAQUE);
        printf("\n");
        SelectObject(d, old);
        DeleteObject(font);
        DeleteObject(lined);
    }
    /* 一点点看：30 度、90 度、斜的，带背景、带下划线 */
    for (i = 0; i < 8; i++) {
        HFONT lined = CreateFontW(-12, 0, 0, 0, 400, 0, 1, 0, 0, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial");
        HGDIOBJ old = SelectObject(d, lined);
        if (i == 1 || i == 6 || i == 7) { SelectObject(d, old); DeleteObject(lined); continue; }
        tn_mode(d, -1);
        PatBlt(d, 0, 0, W, H, WHITENESS);
        tn_mode(d, i);
        TextOutW(d, 0, 0, L"Li", 2);
        printf("Window/tn_pic_%s\t", tn_names[i]);
        tn_rows(px, W, 40, 40, 40, 40);
        printf("\n");
        SelectObject(d, old);
        DeleteObject(lined);
    }
    tn_mode(d, -1);
    /* 字体自己斜着写的（lfEscapement，十分之一度，逆时针）：平常的坐标 */
    for (i = 0; i < 4; i++) {
        static const int angles[] = {0, 900, 300, -450};
        HFONT font = CreateFontW(-20, 0, angles[i], angles[i], 400, 0, 0, 0, 0, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial");
        HGDIOBJ old = SelectObject(d, font);
        TEXTMETRICW tm;
        SIZE s;
        POINT p;
        int a;
        static const UINT aligns[] = {TA_LEFT, TA_RIGHT, TA_CENTER, TA_BASELINE, TA_BOTTOM, TA_LEFT | TA_UPDATECP};
        GetTextMetricsW(d, &tm);
        GetTextExtentPoint32W(d, L"Hill", 4, &s);
        printf("Window/tn_escapement_%d\t%ld,%ld,%ld,%ld,%ld:%ld,%ld", angles[i], tm.tmHeight, tm.tmAscent, tm.tmDescent, tm.tmInternalLeading, tm.tmAveCharWidth, s.cx, s.cy);
        for (a = 0; a < 6; a++) {
            int bk;
            SetTextAlign(d, aligns[a]);
            printf(" a%x=", aligns[a]);
            for (bk = 0; bk < 2; bk++) {
                PatBlt(d, 0, 0, W, H, WHITENESS);
                SetBkMode(d, bk ? TRANSPARENT : OPAQUE);
                MoveToEx(d, 65, 62, NULL);
                TextOutW(d, 65, 62, L"Hill", 4);
                GetCurrentPositionEx(d, &p);
                if (bk) printf(">");
                sc_box(d, px, W, H);
            }
            printf("@%ld,%ld", p.x, p.y);
        }
        SetTextAlign(d, 0);
        SetBkMode(d, OPAQUE);
        printf("\n");
        SelectObject(d, old);
        DeleteObject(font);
    }
    /* 转过 45 度、很大的裁剪 */
    for (k = 0; k < 3; k++) {
        static const int sizes[] = {1000, 32768, 4194304};
        HRGN g = CreateRectRgn(0, 0, 1, 1);
        RECT b = {0, 0, 0, 0}, c = {0, 0, 0, 0};
        int n = sizes[k], kind, got, box;
        DWORD bytes, t = GetTickCount();
        tn_mode(d, 1);
        kind = IntersectClipRect(d, -n, -n, n - 1, n - 1);
        got = GetClipRgn(d, g);
        GetRgnBox(g, &b);
        bytes = GetRegionData(g, 0, NULL);
        box = GetClipBox(d, &c);
        SelectClipRgn(d, NULL);
        tn_mode(d, -1);
        t = GetTickCount() - t;
        printf("Window/tn_clip_%d\t%d,%d box=%ld,%ld,%ld,%ld rects=%lu clip=%d:%ld,%ld,%ld,%ld slow=%d\n", n, kind, got, b.left, b.top, b.right, b.bottom,
               bytes ? (bytes - 32) / 16 : 0, box, c.left, c.top, c.right, c.bottom, t > 2000);
        DeleteObject(g);
    }
    SelectObject(d, was);
    DeleteObject(bm);
    DeleteDC(d);
}

/* 翻过来的、正好半圈的（没有转角，只有负号）：度量、画成什么样；GM_ADVANCED 的世界变换、映射模式给负的，GM_COMPATIBLE 的映射模式给负的。
 * 转过的 DC 里问一个字的框（文档「GetGlyphOutline」）、三段宽（文档「GetCharABCWidths」） */
static void probe_turned_flip(void)
{
    enum { W = 160, H = 160 };
    static const char *const names[] = {"half", "updown", "leftright", "page", "compat", "corner"};
    BITMAPINFO bi;
    DWORD *px = NULL;
    HDC d = CreateCompatibleDC(NULL);
    HBITMAP bm;
    HGDIOBJ was, old;
    HFONT font = CreateFontW(-12, 0, 0, 0, 400, 0, 1, 0, 0, 0, 0, NONANTIALIASED_QUALITY, 0, L"Arial"), big;
    int i, k;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = W;
    bi.bmiHeader.biHeight = -H;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bm = CreateDIBSection(d, &bi, DIB_RGB_COLORS, (void **)&px, NULL, 0);
    if (!bm) return;
    was = SelectObject(d, bm);
    old = SelectObject(d, font);
    SetBkColor(d, RGB(255, 255, 0));
    for (i = 0; i < 6; i++) {
        static const float m[][4] = {{-1, 0, 0, -1}, {1, 0, 0, -1}, {-1, 0, 0, 1}, {1, 0, 0, 1}, {1, 0, 0, 1}, {0, 1, 1, 0}};
        XFORM x = {m[i][0], m[i][1], m[i][2], m[i][3], 60, 60};
        TEXTMETRICW tm;
        SIZE s;
        POINT p;
        PatBlt(d, 0, 0, W, H, WHITENESS);
        if (i != 4) SetGraphicsMode(d, GM_ADVANCED);
        if (i == 3 || i == 4) {
            SetMapMode(d, MM_ANISOTROPIC);
            SetWindowExtEx(d, 1, 1, NULL);
            SetViewportExtEx(d, 1, -1, NULL);
            SetViewportOrgEx(d, 60, 60, NULL);
        } else SetWorldTransform(d, &x);
        GetTextMetricsW(d, &tm);
        GetTextExtentPoint32W(d, L"Li", 2, &s);
        MoveToEx(d, 0, 0, NULL);
        SetTextAlign(d, TA_UPDATECP);
        TextOutW(d, 0, 0, L"Li", 2);
        SetTextAlign(d, 0);
        GetCurrentPositionEx(d, &p);
        printf("Window/tn_flip_%s\t%ld,%ld,%ld,%ld:%ld,%ld@%ld,%ld ", names[i], tm.tmHeight, tm.tmAscent, tm.tmDescent, tm.tmInternalLeading, s.cx, s.cy, p.x, p.y);
        ModifyWorldTransform(d, NULL, MWT_IDENTITY);
        SetGraphicsMode(d, GM_COMPATIBLE);
        SetMapMode(d, MM_TEXT);
        SetViewportOrgEx(d, 0, 0, NULL);
        tn_rows(px, W, 40, 40, 40, 40);
        printf("\n");
    }
    big = CreateFontW(-100, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, NONANTIALIASED_QUALITY, 0, L"Courier New");
    SelectObject(d, big);
    for (k = -1; k < 8; k++) {
        static const MAT2 same = {{0, 1}, {0, 0}, {0, 0}, {0, 1}};
        GLYPHMETRICS g;
        ABC abc;
        OUTLINETEXTMETRICW o;
        DWORD answer, bits;
        tn_mode(d, k);
        memset(&g, 0, sizeof g);
        memset(&abc, 0, sizeof abc);
        memset(&o, 0, sizeof o);
        answer = GetGlyphOutlineW(d, L'L', GGO_METRICS, &g, 0, NULL, &same);
        bits = GetGlyphOutlineW(d, L'L', GGO_GRAY8_BITMAP, &g, 0, NULL, &same);
        GetCharABCWidthsW(d, L'L', L'L', &abc);
        GetOutlineTextMetricsW(d, sizeof o, &o);
        printf("Window/tn_glyph_%s\t%lu,%lu:%u,%u,%ld,%ld,%d,%d abc=%d,%u,%d otm=%ld,%ld,%ld:%d,%d,%u,%u:%ld,%ld,%ld,%ld:%d,%d,%u,%d\n", k < 0 ? "none" : tn_names[k], answer, bits,
               g.gmBlackBoxX, g.gmBlackBoxY, g.gmptGlyphOrigin.x, g.gmptGlyphOrigin.y, g.gmCellIncX, g.gmCellIncY, abc.abcA, abc.abcB, abc.abcC,
               o.otmTextMetrics.tmHeight, o.otmTextMetrics.tmAscent, o.otmTextMetrics.tmDescent, o.otmAscent, o.otmDescent, o.otmLineGap, o.otmEMSquare,
               o.otmrcFontBox.left, o.otmrcFontBox.top, o.otmrcFontBox.right, o.otmrcFontBox.bottom, o.otmMacAscent, o.otmMacDescent, o.otmsXHeight, o.otmsUnderscorePosition);
    }
    tn_mode(d, -1);
    SelectObject(d, old);
    DeleteObject(big);
    DeleteObject(font);
    SelectObject(d, was);
    DeleteObject(bm);
    DeleteDC(d);
}

typedef struct { UINT device, origin; } TN_SOURCE;
static BOOL(WINAPI *tn_source)(TN_SOURCE *);
static int(WINAPI *tn_points)(UINT, LPMOUSEMOVEPOINT, LPMOUSEMOVEPOINT, int, DWORD);

static LRESULT CALLBACK tn_proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_PAINT) {
        ValidateRect(w, NULL);
        return 0;
    }
    return DefWindowProcW(w, m, a, b);
}

/* 取光，每条记它是哪来的；连着一样的记一次 */
static void tn_drain(int ms)
{
    MSG m;
    char last[32] = "";
    DWORD start = GetTickCount();
    do {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            TN_SOURCE s = {9, 9};
            char now[32];
            tn_source(&s);
            sprintf(now, " %x:%x,%x", m.message, s.device, s.origin);
            if (strcmp(now, last)) printf("%s", now);
            strcpy(last, now);
            if (m.message == WM_QUIT) return;
            DispatchMessageW(&m);
        }
        Sleep(5);
    } while (GetTickCount() - start < (DWORD)ms);
}

static void tn_quiet(int ms)
{
    MSG m;
    DWORD start = GetTickCount();
    do {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(5);
    } while (GetTickCount() - start < (DWORD)ms);
}

static void probe_turned_source(void)
{
    WNDCLASSW wc;
    HWND a, b;
    MSG m;
    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = tn_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    wc.lpszClassName = L"KeainieTurned";
    RegisterClassW(&wc);
    tn_source = (BOOL(WINAPI *)(TN_SOURCE *))(void *)GetProcAddress(GetModuleHandleW(L"user32.dll"), "GetCurrentInputMessageSource");
    tn_points = (int(WINAPI *)(UINT, LPMOUSEMOVEPOINT, LPMOUSEMOVEPOINT, int, DWORD))(void *)GetProcAddress(GetModuleHandleW(L"user32.dll"), "GetMouseMovePointsEx");
    if (!tn_source || !tn_points) return;
    SetCursorPos(700, 500);
    a = CreateWindowW(wc.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 100, 100, 120, 120, NULL, NULL, wc.hInstance, NULL);
    b = CreateWindowW(wc.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 300, 100, 120, 120, NULL, NULL, wc.hInstance, NULL);
    SetForegroundWindow(b);
    tn_quiet(150);

    /* 按键以后的 WM_PAINT、WM_TIMER、WM_QUIT 是哪来的 */
    keybd_event('R', 0x13, 0, 0);
    Sleep(20);
    InvalidateRect(b, NULL, TRUE);
    printf("Window/tn_source_paint\tkey");
    tn_drain(40);
    printf("\nWindow/tn_source_timer\tkey");
    keybd_event('R', 0x13, KEYEVENTF_KEYUP, 0);
    SetTimer(b, 7, 10, NULL);
    tn_drain(60);
    KillTimer(b, 7);
    tn_quiet(20);
    keybd_event('R', 0x13, 0, 0);
    keybd_event('R', 0x13, KEYEVENTF_KEYUP, 0);
    Sleep(20);
    PostQuitMessage(3);
    printf("\nWindow/tn_source_quit\tkey");
    tn_drain(40);
    /* 只看不取：看见的那条算不算 */
    {
        TN_SOURCE s = {9, 9}, t = {9, 9};
        keybd_event('R', 0x13, 0, 0);
        Sleep(20);
        PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
        tn_source(&s);
        PostMessageW(b, WM_USER, 0, 0);
        PeekMessageW(&m, NULL, WM_KEYDOWN, WM_KEYDOWN, PM_REMOVE);
        PeekMessageW(&m, NULL, WM_USER, WM_USER, PM_NOREMOVE);
        tn_source(&t);
        printf("\nWindow/tn_source_peek\tkey=%x,%x posted=%x,%x", s.device, s.origin, t.device, t.origin);
        keybd_event('R', 0x13, KEYEVENTF_KEYUP, 0);
        tn_quiet(30);
    }
    /* SetCursorPos 挪的、窗口挪到光标下面的、点后台窗口激活以后补的那条鼠标移动 */
    printf("\nWindow/tn_source_setpos\t");
    SetCursorPos(340, 140);
    tn_drain(60);
    printf("\nWindow/tn_source_under\t");
    SetWindowPos(b, NULL, 290, 90, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    tn_drain(100);
    SetCursorPos(140, 140);
    tn_quiet(60);
    printf("\nWindow/tn_source_click\tfront=%d", GetForegroundWindow() == b);
    mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
    tn_drain(60);
    printf(" up");
    mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
    tn_drain(60);
    printf(" front=%d\n", GetForegroundWindow() == a);

    /* 照消息的位置、时间去问走过的点 */
    {
        int i, found = 0, seen = 0, same = 0, late = 0, n;
        MOUSEMOVEPOINT in, out[4];
        DWORD pos;
        for (i = 0; i < 40; i++) {
            mouse_event(MOUSEEVENTF_MOVE, i & 1 ? 3 : -2, 1, 0, 0x77);
            if (i % 3) Sleep(3);
            while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
                if (m.message == WM_MOUSEMOVE) {
                    pos = GetMessagePos();
                    memset(&in, 0, sizeof in);
                    in.x = (short)LOWORD(pos);
                    in.y = (short)HIWORD(pos);
                    in.time = (DWORD)GetMessageTime();
                    n = tn_points(sizeof in, &in, out, 4, GMMP_USE_DISPLAY_POINTS);
                    seen++;
                    found += n > 0;
                    if (n > 0) same += out[0].time == in.time, late += out[0].dwExtraInfo == 0x77;
                }
                DispatchMessageW(&m);
            }
        }
        printf("Window/tn_points_message\tall=%d same=%d extra=%d many=%d\n", found == seen, same == found, late == found, seen > 10);
        /* SetCursorPos 挪到的、按下时带着位置一起挪的，算不算走过 */
        memset(&in, 0, sizeof in);
        SetCursorPos(150, 160);
        Sleep(20);
        in.x = 150;
        in.y = 160;
        SetLastError(0xdead);
        n = tn_points(sizeof in, &in, out, 4, GMMP_USE_DISPLAY_POINTS);
        printf("Window/tn_points_setpos\t%d error=%lu", n > 0 ? 1 : n, n > 0 ? 0 : GetLastError());
        mouse_event(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_LEFTDOWN, 170 * 65536 / GetSystemMetrics(SM_CXSCREEN) + 30, 120 * 65536 / GetSystemMetrics(SM_CYSCREEN) + 30, 0, 0);
        mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
        Sleep(20);
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            if (m.message == WM_LBUTTONDOWN) {
                pos = GetMessagePos();
                in.x = (short)LOWORD(pos);
                in.y = (short)HIWORD(pos);
                in.time = (DWORD)GetMessageTime();
                SetLastError(0xdead);
                n = tn_points(sizeof in, &in, out, 4, GMMP_USE_DISPLAY_POINTS);
                printf(" down=%d,%d %d error=%lu", in.x, in.y, n > 0 ? 1 : n, n > 0 ? 0 : GetLastError());
            }
            DispatchMessageW(&m);
        }
        printf("\n");
    }
    DestroyWindow(a);
    DestroyWindow(b);
    tn_quiet(30);
}

/* 线程换到自己开的桌面上：还在跑、退了以后，关得掉这个桌面吗（文档「SetThreadDesktop」「CloseDesktop」） */
static HANDLE tn_set, tn_leave;

static DWORD WINAPI tn_on_desktop(void *desk)
{
    BOOL ok = SetThreadDesktop((HDESK)desk);
    SetEvent(tn_set);
    WaitForSingleObject(tn_leave, 5000);
    return ok;
}

static void probe_turned_more(void)
{
    MSG m;
    TN_SOURCE s = {9, 9};
    HWND a;
    WNDCLASSW wc;
    HDESK desk;
    int i;
    printf("Window/tn_desktop_thread\t");
    for (i = 0; i < 2; i++) {
        HANDLE t;
        DWORD ok = 9, e1, e2;
        BOOL live, dead;
        desk = CreateDesktopW(i ? L"KeainieTurnedTwo" : L"KeainieTurnedOne", NULL, NULL, 0, GENERIC_ALL, NULL);
        if (!desk) {
            printf("no desktop %lu ", GetLastError());
            continue;
        }
        tn_set = CreateEventW(NULL, FALSE, FALSE, NULL);
        tn_leave = CreateEventW(NULL, FALSE, FALSE, NULL);
        t = CreateThread(NULL, 0, tn_on_desktop, desk, 0, NULL);
        WaitForSingleObject(tn_set, 5000);
        SetLastError(0xdead);
        live = CloseDesktop(desk);
        e1 = live ? 0 : GetLastError();
        SetEvent(tn_leave);
        WaitForSingleObject(t, 5000);
        GetExitCodeThread(t, &ok);
        CloseHandle(t);
        SetLastError(0xdead);
        dead = CloseDesktop(desk);
        e2 = dead ? 0 : GetLastError();
        printf("%sset=%lu live=%d,%lu dead=%d,%lu", i ? " " : "", ok, live, e1, dead, e2);
        CloseHandle(tn_set);
        CloseHandle(tn_leave);
    }
    printf("\n");

    memset(&wc, 0, sizeof wc);
    wc.lpfnWndProc = tn_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieTurnedMore";
    RegisterClassW(&wc);
    tn_source = (BOOL(WINAPI *)(TN_SOURCE *))(void *)GetProcAddress(GetModuleHandleW(L"user32.dll"), "GetCurrentInputMessageSource");
    if (!tn_source) return;
    SetCursorPos(700, 500);
    a = CreateWindowW(wc.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 100, 100, 120, 120, NULL, NULL, wc.hInstance, NULL);
    SetForegroundWindow(a);
    tn_quiet(150);
    /* 按键取走以后才来的：WM_QUIT、WM_TIMER 只看、WM_TIMER 取走、投递的只看 */
    printf("Window/tn_source_after\t");
    for (i = 0; i < 4; i++) {
        static const char *const names[] = {"quit", "timerlook", "timer", "postlook"};
        BOOL got;
        keybd_event('R', 0x13, 0, 0);
        Sleep(20);
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE) && m.message != WM_KEYDOWN) DispatchMessageW(&m);
        tn_source(&s);
        printf("%s%s=%x:%x,%x", i ? " " : "", names[i], m.message, s.device, s.origin);
        if (i == 0) PostQuitMessage(3);
        if (i == 1 || i == 2) SetTimer(a, 7, 10, NULL), Sleep(40);
        if (i == 3) PostMessageW(a, WM_USER, 0, 0);
        got = PeekMessageW(&m, NULL, 0, 0, i == 1 || i == 3 ? PM_NOREMOVE : PM_REMOVE);
        tn_source(&s);
        printf(">%d:%x:%x,%x", got, m.message, s.device, s.origin);
        KillTimer(a, 7);
        keybd_event('R', 0x13, KEYEVENTF_KEYUP, 0);
        tn_quiet(40);
    }
    printf("\n");
    DestroyWindow(a);
    tn_quiet(30);
}
