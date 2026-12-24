/* SPDX-License-Identifier: MIT
 * 要重画传到哪几层子窗口（文档「RedrawWindow」「InvalidateRect」「ValidateRect」「UpdateWindow」）：RDW_ALLCHILDREN、
 * RDW_NOCHILDREN、都不给时看 WS_CLIPCHILDREN；RDW_FRAME、RDW_ERASENOW、RDW_UPDATENOW 当场发哪些；RDW_INTERNALPAINT；
 * 窗口给 NULL。父窗口 P 里有带边框的 C（里面还有 G）、和 C 叠着的 D、藏着的 H。每题先都清掉再调一次，
 * 记「当场发的 | 每个窗口的更新区域（矩形、要不要擦）| 取消息时发的」。window.c 在 probe_hidden() 以后调 probe_redraw()。 */
static HWND rw_w[5]; /* P C G D H */
static char rw_text[4096];
static int rw_on;

static void rw_log(const char *format, ...)
{
    va_list list;
    size_t used = strlen(rw_text);
    if (!rw_on) return;
    va_start(list, format);
    vsnprintf(rw_text + used, sizeof(rw_text) - used, format, list);
    va_end(list);
}

static char rw_name(HWND w)
{
    int i;
    for (i = 0; i < 5; i++) if (rw_w[i] == w) return "PCGDH"[i];
    return '?';
}

static LRESULT CALLBACK rw_proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        rw_log(" %c:paint(", rw_name(w));
        BeginPaint(w, &ps);
        rw_log(" %d,%ld,%ld,%ld,%ld)", ps.fErase, ps.rcPaint.left, ps.rcPaint.top, ps.rcPaint.right, ps.rcPaint.bottom);
        EndPaint(w, &ps);
        return 0;
    }
    if (m == WM_ERASEBKGND) {
        RECT r = {0};
        GetClipBox((HDC)a, &r);
        rw_log(" %c:erase(%ld,%ld,%ld,%ld)", rw_name(w), r.left, r.top, r.right, r.bottom);
        return 1;
    }
    if (m == WM_NCPAINT) {
        RECT r = {0}, at = {0};
        if (a == 1) rw_log(" %c:nc1", rw_name(w));
        else {
            GetRgnBox((HRGN)a, &r); GetWindowRect(w, &at); OffsetRect(&r, -at.left, -at.top);
            rw_log(" %c:nc(%ld,%ld,%ld,%ld)", rw_name(w), r.left, r.top, r.right, r.bottom);
        }
    }
    return DefWindowProcW(w, m, a, b);
}

static void rw_pump(void)
{
    MSG m;
    int i;
    for (i = 0; i < 200 && PeekMessageW(&m, NULL, 0, 0, PM_REMOVE); i++) DispatchMessageW(&m);
}

/* 都清掉 */
static void rw_clean(void)
{
    int i;
    rw_on = 0;
    rw_pump();
    for (i = 0; i < 5; i++) RedrawWindow(rw_w[i], NULL, NULL, RDW_VALIDATE | RDW_NOERASE | RDW_NOFRAME | RDW_NOINTERNALPAINT | RDW_NOCHILDREN);
    rw_text[0] = 0; rw_on = 1;
}

static void rw_report(const char *name, int ret)
{
    int i;
    rw_log(" |");
    rw_on = 0;
    printf("Window/redraw_%s\t%d%s", name, ret, rw_text);
    for (i = 0; i < 5; i++) {
        RECT r = {0};
        HRGN region = CreateRectRgn(0, 0, 0, 0);
        int kind = GetUpdateRgn(rw_w[i], region, FALSE), any = GetUpdateRect(rw_w[i], &r, FALSE);
        if (any) printf(" %c=%ld,%ld,%ld,%ld:%d", rw_name(rw_w[i]), r.left, r.top, r.right, r.bottom, kind);
        DeleteObject(region);
    }
    printf(" |");
    rw_text[0] = 0; rw_on = 1;
    rw_pump();
    rw_on = 0;
    printf("%s\n", rw_text);
}

static void rw_ask(const char *name, int which, const RECT *r, UINT flags)
{
    int ret;
    rw_clean();
    ret = RedrawWindow(which < 0 ? NULL : rw_w[which], r, NULL, flags);
    rw_report(name, ret);
}

static void rw_round(const char *kind, DWORD style)
{
    static const struct { const char *name; int which; int part; UINT flags; } list[] = {
        {"plain", 0, 0, RDW_INVALIDATE},
        {"erase", 0, 0, RDW_INVALIDATE | RDW_ERASE},
        {"frame", 0, 0, RDW_INVALIDATE | RDW_FRAME},
        {"all", 0, 0, RDW_INVALIDATE | RDW_ALLCHILDREN},
        {"all_erase", 0, 0, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN},
        {"all_frame", 0, 0, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN},
        {"none", 0, 0, RDW_INVALIDATE | RDW_ERASE | RDW_NOCHILDREN},
        {"part", 0, 1, RDW_INVALIDATE | RDW_ERASE},
        {"part_all", 0, 1, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN},
        {"part_frame", 0, 1, RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN},
        {"now", 0, 0, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW},
        {"now_all", 0, 0, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_UPDATENOW | RDW_ALLCHILDREN},
        {"now_none", 0, 0, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW | RDW_NOCHILDREN},
        {"erasenow", 0, 0, RDW_INVALIDATE | RDW_ERASE | RDW_ERASENOW},
        {"erasenow_all", 0, 0, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ERASENOW | RDW_ALLCHILDREN},
        {"erasenow_bare", 0, 0, RDW_INVALIDATE | RDW_ERASENOW},
        {"kid", 1, 0, RDW_INVALIDATE | RDW_ERASE},
        {"kid_all", 1, 0, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN},
        {"hidden", 4, 0, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN},
        {"internal", 0, 0, RDW_INTERNALPAINT},
        {"internal_now", 0, 0, RDW_INTERNALPAINT | RDW_UPDATENOW},
        {"internal_all", 0, 0, RDW_INTERNALPAINT | RDW_ALLCHILDREN},
        {"frame_only", 0, 0, RDW_FRAME},
        {"erase_only", 0, 0, RDW_ERASE | RDW_ALLCHILDREN},
        {"nothing", 0, 0, 0},
        {"both", 0, 0, RDW_INVALIDATE | RDW_VALIDATE},
    };
    static const struct { const char *name; UINT flags; } off[] = {
        {"valid", RDW_VALIDATE}, {"valid_all", RDW_VALIDATE | RDW_ALLCHILDREN}, {"valid_none", RDW_VALIDATE | RDW_NOCHILDREN},
        {"valid_noerase", RDW_VALIDATE | RDW_NOERASE | RDW_ALLCHILDREN}, {"valid_noframe", RDW_VALIDATE | RDW_NOFRAME | RDW_ALLCHILDREN},
        {"noerase", RDW_NOERASE | RDW_ALLCHILDREN}, {"noframe", RDW_NOFRAME | RDW_ALLCHILDREN},
        {"again_noerase", RDW_INVALIDATE | RDW_NOERASE | RDW_ALLCHILDREN}, {"update", RDW_UPDATENOW}, {"update_all", RDW_UPDATENOW | RDW_ALLCHILDREN},
        {"update_none", RDW_UPDATENOW | RDW_NOCHILDREN}, {"erasenow_later", RDW_ERASENOW}, {"erasenow_later_all", RDW_ERASENOW | RDW_ALLCHILDREN},
    };
    WNDCLASSW wc = {0};
    RECT part = {15, 15, 45, 35}, small = {0, 0, 5, 5};
    char name[64];
    unsigned i;
    HRGN region;
    wc.lpfnWndProc = rw_proc; wc.hInstance = GetModuleHandleW(NULL); wc.lpszClassName = L"KeainieRedraw";
    RegisterClassW(&wc);
    rw_on = 0;
    rw_w[0] = CreateWindowExW(0, wc.lpszClassName, L"P", WS_POPUP | WS_VISIBLE | style, 60, 60, 200, 150, NULL, NULL, wc.hInstance, NULL);
    rw_w[1] = CreateWindowExW(0, wc.lpszClassName, L"C", WS_CHILD | WS_VISIBLE | WS_BORDER, 10, 10, 80, 60, rw_w[0], NULL, wc.hInstance, NULL);
    rw_w[2] = CreateWindowExW(0, wc.lpszClassName, L"G", WS_CHILD | WS_VISIBLE, 5, 5, 30, 20, rw_w[1], NULL, wc.hInstance, NULL);
    rw_w[3] = CreateWindowExW(0, wc.lpszClassName, L"D", WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 60, 40, 80, 60, rw_w[0], NULL, wc.hInstance, NULL);
    rw_w[4] = CreateWindowExW(0, wc.lpszClassName, L"H", WS_CHILD, 100, 5, 30, 20, rw_w[0], NULL, wc.hInstance, NULL);
    rw_pump();
    for (i = 0; i < sizeof(list) / sizeof(list[0]); i++) {
        sprintf(name, "%s_%s", kind, list[i].name);
        rw_ask(name, list[i].which, list[i].part ? &part : NULL, list[i].flags);
    }
    /* 先全标上（连边框、连子窗口），再去掉、再当场画 */
    for (i = 0; i < sizeof(off) / sizeof(off[0]); i++) {
        int ret;
        sprintf(name, "%s_%s", kind, off[i].name);
        rw_clean();
        RedrawWindow(rw_w[0], NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
        ret = RedrawWindow(rw_w[0], NULL, NULL, off[i].flags);
        rw_report(name, ret);
    }
    /* 只有子窗口、孙窗口要画时，对父窗口 UpdateWindow */
    sprintf(name, "%s_update_kid", kind); rw_clean();
    InvalidateRect(rw_w[1], &small, TRUE);
    rw_report(name, UpdateWindow(rw_w[0]));
    sprintf(name, "%s_update_kid_all", kind); rw_clean();
    InvalidateRect(rw_w[2], &small, TRUE);
    rw_report(name, RedrawWindow(rw_w[0], NULL, NULL, RDW_UPDATENOW | RDW_ALLCHILDREN));
    sprintf(name, "%s_update_kid_none", kind); rw_clean();
    InvalidateRect(rw_w[2], &small, TRUE);
    rw_report(name, RedrawWindow(rw_w[0], NULL, NULL, RDW_UPDATENOW | RDW_NOCHILDREN));
    /* InvalidateRect、InvalidateRgn、ValidateRect 传不传给子窗口 */
    sprintf(name, "%s_invalidate", kind); rw_clean();
    rw_report(name, InvalidateRect(rw_w[0], NULL, TRUE));
    sprintf(name, "%s_invalidate_plain", kind); rw_clean();
    rw_report(name, InvalidateRect(rw_w[0], &part, FALSE));
    region = CreateEllipticRgn(0, 0, 60, 60);
    sprintf(name, "%s_invalidate_rgn", kind); rw_clean();
    rw_report(name, InvalidateRgn(rw_w[0], region, TRUE));
    sprintf(name, "%s_redraw_rgn", kind); rw_clean();
    rw_report(name, RedrawWindow(rw_w[0], &part, region, RDW_INVALIDATE | RDW_ALLCHILDREN));
    DeleteObject(region);
    sprintf(name, "%s_validate", kind); rw_clean();
    RedrawWindow(rw_w[0], NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
    rw_report(name, ValidateRect(rw_w[0], NULL));
    sprintf(name, "%s_validate_part", kind); rw_clean();
    RedrawWindow(rw_w[0], NULL, NULL, RDW_INVALIDATE | RDW_ALLCHILDREN);
    rw_report(name, ValidateRect(rw_w[0], &part));
    /* 窗口给 NULL：整个桌面 */
    sprintf(name, "%s_null", kind); rw_ask(name, -1, NULL, RDW_INVALIDATE | RDW_ERASE);
    sprintf(name, "%s_null_all", kind); rw_ask(name, -1, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
    sprintf(name, "%s_null_now", kind); rw_ask(name, -1, NULL, RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN | RDW_UPDATENOW);
    sprintf(name, "%s_null_invalidate", kind); rw_clean();
    rw_report(name, InvalidateRect(NULL, NULL, TRUE));
    sprintf(name, "%s_null_invalidate_plain", kind); rw_clean();
    rw_report(name, InvalidateRect(NULL, &part, FALSE));
    sprintf(name, "%s_null_validate", kind); rw_clean();
    RedrawWindow(rw_w[0], NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
    rw_report(name, ValidateRect(NULL, NULL));
    /* 藏着的父窗口 */
    ShowWindow(rw_w[0], SW_HIDE);
    sprintf(name, "%s_off", kind);
    rw_ask(name, 0, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW);
    DestroyWindow(rw_w[0]);
    UnregisterClassW(wc.lpszClassName, wc.hInstance);
}

static void probe_redraw(void)
{
    rw_round("free", 0);
    rw_round("clip", WS_CLIPCHILDREN);
    SetLastError(0xdead);
    {
        int ret = RedrawWindow((HWND)(ULONG_PTR)0x12345678, NULL, NULL, RDW_INVALIDATE);
        printf("Window/redraw_bad\t%d error=%lu\n", ret, GetLastError());
    }
}
