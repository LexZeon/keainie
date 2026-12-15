/* SPDX-License-Identifier: MIT
 * 要画的地方和 WM_PAINT（ADR 0277；文档「InvalidateRect」「ValidateRect」「GetUpdateRect」「BeginPaint」「PAINTSTRUCT」「WM_PAINT」
 * 「WM_ERASEBKGND」「GetQueueStatus」「GetDpiForWindow」「GetDpiForSystem」「IsProcessDPIAware」「GetDeviceCaps」）。
 * 一扇看得见的 p（客户区 200×100），先把要画的地方清空，再：
 * paint_merge：InvalidateRect 两块不挨着的，GetUpdateRect 答的矩形；
 * paint_validate_*：整个客户区要画，ValidateRect 去掉左半、上半、中间一块以后答的矩形；
 * paint_erase_*：InvalidateRect 带不带擦背景，BeginPaint 前后发了什么、fErase、rcPaint；窗口过程擦背景答 0 的；
 * paint_queue：要画的时候队列里有什么（QS_PAINT）、PeekMessage 取走以后还在不在、BeginPaint、EndPaint 以后；
 * paint_hidden：看不见的窗口要画时有没有 WM_PAINT、显示以后；
 * paint_default：WM_PAINT 交给 DefWindowProc 以后还要不要画；
 * paint_order：投递的、要画的、计时器一起在队列里时先取哪个（priority_* 的另一种问法：不派发）；
 * paint_dpi：没声明 DPI 感知的程序看到的 DPI。
 * window.c 在 main 前包含这个文件，probe_close() 以后调 probe_paint()。 */
#define PAINT_LOG 32

static HWND paint_p;
static char paint_log[PAINT_LOG][64];
static int paint_logged, paint_recording;
static int paint_erase_answer = -1; /* WM_ERASEBKGND 答什么；-1 是交给 DefWindowProc */
static int paint_handle = 1;        /* WM_PAINT 自己 BeginPaint、EndPaint；0 是交给 DefWindowProc */

static void paint_note(const char *text)
{
    if (!paint_recording || paint_logged >= PAINT_LOG) return;
    snprintf(paint_log[paint_logged++], 64, "%s", text);
}

static void paint_rect_text(char *at, size_t n, const RECT *r)
{
    snprintf(at, n, "%ld,%ld,%ld,%ld", r->left, r->top, r->right, r->bottom);
}

static LRESULT CALLBACK paint_proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    char text[64];
    if (m == WM_NCPAINT) paint_note("85");
    if (m == WM_ERASEBKGND) {
        paint_note("14");
        if (paint_erase_answer >= 0) return paint_erase_answer;
    }
    if (m == WM_PAINT) {
        if (paint_handle) {
            PAINTSTRUCT ps;
            char r[24];
            HDC dc = BeginPaint(w, &ps);
            paint_rect_text(r, sizeof r, &ps.rcPaint);
            snprintf(text, sizeof text, "0f(dc=%lu erase=%d %s)", dc ? (unsigned long)GetObjectType(dc) : 0UL, ps.fErase != 0, r);
            paint_note(text);
            EndPaint(w, &ps);
            return 0;
        }
        paint_note("0f");
    }
    return DefWindowProcW(w, m, wp, lp);
}

/* 先把要画的、队列里的都清掉，再开始记 */
static void paint_start(void)
{
    MSG msg;
    int i;
    ValidateRect(paint_p, NULL);
    for (i = 0; i < 64 && PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE); i++) DispatchMessageW(&msg);
    paint_logged = 0;
    paint_recording = 1;
}

static void paint_print(const char *name, const char *tail)
{
    int i;
    paint_recording = 0;
    printf("Window/%s\t", name);
    for (i = 0; i < paint_logged; i++) printf("%s%s", i ? " " : "", paint_log[i]);
    printf("%s%s\n", paint_logged && *tail ? " " : "", tail);
}

/* 答 GetUpdateRect：有没有、矩形 */
static void paint_update_text(char *at, size_t n)
{
    RECT r = {0};
    char text[24];
    BOOL some = GetUpdateRect(paint_p, &r, FALSE);
    paint_rect_text(text, sizeof text, &r);
    snprintf(at, n, "update=%d %s", some != 0, text);
}

/* 照队列取到不再有 WM_PAINT 为止（最多 8 条），派发 */
static void paint_pump(void)
{
    MSG msg;
    int i;
    for (i = 0; i < 8 && PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE); i++) DispatchMessageW(&msg);
}

static void paint_validate(const char *name, int left, int top, int right, int bottom)
{
    RECT part = {left, top, right, bottom};
    char tail[64];
    paint_start();
    InvalidateRect(paint_p, NULL, FALSE);
    ValidateRect(paint_p, &part);
    paint_update_text(tail, sizeof tail);
    paint_print(name, tail);
}

static void paint_erase_case(const char *name, BOOL erase, int answer)
{
    RECT part = {10, 20, 50, 60};
    char tail[64];
    paint_start();
    paint_erase_answer = answer;
    InvalidateRect(paint_p, &part, erase);
    paint_pump();
    paint_update_text(tail, sizeof tail);
    paint_print(name, tail);
    paint_erase_answer = -1;
}

static void probe_paint(void)
{
    WNDCLASSW wc = {0};
    RECT a = {10, 10, 30, 20}, b = {100, 50, 120, 80};
    char tail[160], u[64];
    MSG msg;
    DWORD status;
    BOOL got, again;

    wc.lpfnWndProc = paint_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainiePaint";
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    wc.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&wc);
    /* 客户区 200×100：弹出窗口带细边框，客户区就是去掉边框的 */
    paint_p = CreateWindowExW(0, L"KeainiePaint", L"p", WS_POPUP | WS_VISIBLE, 60, 60, 200, 100, NULL, NULL, wc.hInstance, NULL);
    paint_pump();

    /* 两块不挨着的 */
    paint_start();
    InvalidateRect(paint_p, &a, FALSE);
    InvalidateRect(paint_p, &b, FALSE);
    paint_update_text(u, sizeof u);
    paint_print("paint_merge", u);

    paint_validate("paint_validate_left", 0, 0, 100, 100);
    paint_validate("paint_validate_top", 0, 0, 200, 50);
    paint_validate("paint_validate_middle", 50, 25, 150, 75);
    paint_validate("paint_validate_all", -10, -10, 300, 300);

    paint_erase_case("paint_erase_yes", TRUE, -1);
    paint_erase_case("paint_erase_no", FALSE, -1);
    paint_erase_case("paint_erase_refused", TRUE, 0);

    /* 队列里的 WM_PAINT：取走了还在，画完才没有 */
    paint_start();
    InvalidateRect(paint_p, NULL, FALSE);
    status = GetQueueStatus(QS_PAINT);
    got = PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE) && msg.message == WM_PAINT && msg.hwnd == paint_p;
    again = PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE) && msg.message == WM_PAINT && msg.hwnd == paint_p;
    DispatchMessageW(&msg);
    snprintf(tail, sizeof tail, "status=%lx got=%d again=%d after=%d status_after=%lx", (unsigned long)status, got, again,
             PeekMessageW(&msg, NULL, WM_PAINT, WM_PAINT, PM_NOREMOVE), (unsigned long)GetQueueStatus(QS_PAINT));
    paint_print("paint_queue", tail);

    /* 看不见的窗口 */
    ShowWindow(paint_p, SW_HIDE);
    paint_start();
    InvalidateRect(paint_p, NULL, FALSE);
    paint_update_text(u, sizeof u);
    got = PeekMessageW(&msg, NULL, WM_PAINT, WM_PAINT, PM_NOREMOVE);
    ShowWindow(paint_p, SW_SHOWNA);
    again = PeekMessageW(&msg, NULL, WM_PAINT, WM_PAINT, PM_NOREMOVE);
    paint_pump();
    snprintf(tail, sizeof tail, "%s hidden_paint=%d shown_paint=%d", u, got, again);
    paint_print("paint_hidden", tail);

    /* 交给 DefWindowProc */
    paint_handle = 0;
    paint_start();
    InvalidateRect(paint_p, NULL, TRUE);
    paint_pump();
    paint_update_text(u, sizeof u);
    paint_print("paint_default", u);
    paint_handle = 1;

    /* 投递的、要画的、计时器：不派发，记取到的次序 */
    paint_start();
    SetTimer(paint_p, 7, 1, NULL);
    Sleep(30);
    InvalidateRect(paint_p, NULL, FALSE);
    PostMessageW(paint_p, WM_APP + 7, 0, 0);
    {
        char order[96] = "";
        int i;
        for (i = 0; i < 4 && PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE); i++) {
            char other[24];
            const char *name = msg.message == WM_APP + 7 ? "post" : msg.message == WM_PAINT ? "paint" : msg.message == WM_TIMER ? "timer" : other;
            snprintf(other, sizeof other, "%x%s", msg.message, msg.hwnd == paint_p ? "" : "(other)");
            strncat(order, i ? " " : "", sizeof order - strlen(order) - 1);
            strncat(order, name, sizeof order - strlen(order) - 1);
            if (msg.message == WM_PAINT) ValidateRect(paint_p, NULL);
        }
        KillTimer(paint_p, 7);
        snprintf(tail, sizeof tail, "order=%s", order);
    }
    paint_print("paint_order", tail);

    /* DPI：没声明的程序 */
    {
        HDC dc = GetDC(paint_p);
        snprintf(tail, sizeof tail, "window=%u system=%u aware=%d logpixels=%d,%d", GetDpiForWindow(paint_p), GetDpiForSystem(),
                 IsProcessDPIAware() != 0, dc ? GetDeviceCaps(dc, LOGPIXELSX) : 0, dc ? GetDeviceCaps(dc, LOGPIXELSY) : 0);
        if (dc) ReleaseDC(paint_p, dc);
        printf("Window/paint_dpi\t%s\n", tail);
    }

    /* 擦背景答 0 以后，再要画两次（都不要擦）：fErase 报一次就清，还是一直报到擦成功 */
    paint_start();
    paint_erase_answer = 0;
    InvalidateRect(paint_p, NULL, TRUE);
    paint_pump();
    paint_erase_answer = -1;
    InvalidateRect(paint_p, NULL, FALSE);
    paint_pump();
    InvalidateRect(paint_p, NULL, FALSE);
    paint_pump();
    InvalidateRect(paint_p, NULL, TRUE);
    paint_pump();
    InvalidateRect(paint_p, NULL, FALSE);
    paint_pump();
    paint_print("paint_erase_later", "");
    DestroyWindow(paint_p);
}
