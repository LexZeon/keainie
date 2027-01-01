/* 滑块自绘：每一步带的号、状态、矩形，弄脏那块矩形以后还脏不脏（六版控件和五版、几种样式） */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#ifndef TBM_SETPOSNOTIFY
#define TBM_SETPOSNOTIFY (WM_USER + 34)
#endif
#include <string.h>
static HBRUSH paper; static int say, touch, answer, item_answer = CDRF_NOTIFYPOSTPAINT;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_NOTIFY && ((NMHDR *)lp)->code == NM_CUSTOMDRAW) {
        NMCUSTOMDRAW *d = (NMCUSTOMDRAW *)lp; RECT u = {0}; BOOL was;
        was = GetUpdateRect(d->hdr.hwndFrom, NULL, FALSE);
        if (say == 2) { printf(" %lx/%Ix/%x", d->dwDrawStage, d->dwItemSpec, d->uItemState); }
        if (say == 1) printf("  stage %lx item %Ix state %x rect %ld %ld %ld %ld dirty %d", d->dwDrawStage, d->dwItemSpec, d->uItemState, d->rc.left, d->rc.top, d->rc.right, d->rc.bottom, was);
        if (touch && (d->dwDrawStage & CDDS_ITEM)) { InvalidateRect(d->hdr.hwndFrom, &d->rc, FALSE); was = GetUpdateRect(d->hdr.hwndFrom, &u, FALSE); if (say == 1) printf(" -> %d %ld %ld %ld %ld", was, u.left, u.top, u.right, u.bottom); ValidateRect(d->hdr.hwndFrom, NULL); }
        if (say == 1) printf("\n");
        if (d->dwDrawStage == CDDS_PREPAINT) return answer;
        if (d->dwDrawStage == CDDS_ITEMPREPAINT) return item_answer;
        return CDRF_DODEFAULT;
    }
    if (say == 2 && m == WM_CTLCOLORSTATIC) printf(" colour");
    if (say == 2 && m == WM_PRINTCLIENT) printf(" print");
    if (say == 2 && m == WM_ERASEBKGND) printf(" erase");
    if (say == 2 && (m == WM_HSCROLL || m == WM_VSCROLL)) printf(" scroll-%x", LOWORD(wp));
    if (m == WM_CTLCOLORSTATIC && paper) return (LRESULT)paper;
    return DefWindowProcW(w, m, wp, lp);
}
static HWND make(HWND w, DWORD style, int cx, int cy, int range)
{
    HWND bar = CreateWindowExW(0, TRACKBAR_CLASSW, L"", WS_CHILD | style, 5, 5, cx, cy, w, (HMENU)5, GetModuleHandleW(NULL), 0);
    SendMessageW(bar, TBM_SETRANGE, TRUE, MAKELONG(0, range)); if (range > 9) { SendMessageW(bar, TBM_SETTICFREQ, 5, 0); SendMessageW(bar, TBM_SETPOS, TRUE, 7); }
    if (style & TBS_ENABLESELRANGE) SendMessageW(bar, TBM_SETSEL, TRUE, MAKELONG(3, 12));
    ShowWindow(bar, SW_SHOWNA); return bar;
}
static void pump(void) { MSG m; int i; for (i = 0; i < 40; i++) { if (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); else break; } }
static void act(void)
{
    char p[MAX_PATH], f[MAX_PATH]; ULONG_PTR ck; FILE *o; ACTCTXA ac = {sizeof(ac)};
    GetTempPathA(MAX_PATH, p); snprintf(f, MAX_PATH, "%sslider.manifest", p); o = fopen(f, "w");
    fprintf(o, "<?xml version='1.0' encoding='UTF-8' standalone='yes'?><assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><dependency><dependentAssembly><assemblyIdentity type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'/></dependentAssembly></dependency></assembly>");
    fclose(o); ac.lpSource = f; ActivateActCtx(CreateActCtxA(&ac), &ck); DeleteFileA(f);
}
int main(int argc, char **argv)
{
    static const struct { const char *name; DWORD style; int w, h; } bars[] = {{"plain", 0, 150, 40}, {"no ticks", TBS_NOTICKS, 150, 40}, {"both", TBS_BOTH | TBS_AUTOTICKS, 150, 50}, {"upright", TBS_VERT | TBS_AUTOTICKS, 40, 120}, {"selection", TBS_ENABLESELRANGE | TBS_AUTOTICKS, 150, 40}, {"no thumb", TBS_NOTHUMB, 150, 40}, {"fixed", TBS_FIXEDLENGTH | TBS_NOTICKS, 60, 20}, {"small", TBS_NOTICKS, 30, 12}, {"top", TBS_TOP | TBS_AUTOTICKS, 150, 40}};
    WNDCLASSW c = {0}; HWND w, bar; unsigned i; int v6 = argc > 1 && !strcmp(argv[1], "six"); INITCOMMONCONTROLSEX icc = {sizeof(icc), ICC_BAR_CLASSES};
    setvbuf(stdout, NULL, _IONBF, 0);
    if (v6) act();
    { HMODULE h = LoadLibraryW(L"comctl32.dll"); BOOL (WINAPI *init)(const INITCOMMONCONTROLSEX *) = (void *)GetProcAddress(h, "InitCommonControlsEx"); init(&icc); }
    c.lpfnWndProc = proc; c.hInstance = GetModuleHandleW(NULL); c.lpszClassName = L"slider"; c.hbrBackground = GetStockObject(WHITE_BRUSH); RegisterClassW(&c);
    w = CreateWindowExW(0, L"slider", L"a", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 300, 250, 0, 0, c.hInstance, 0);
    for (i = 0; i < sizeof(bars) / sizeof(*bars); i++) {
        printf("%s\n", bars[i].name); say = 1; touch = 1; answer = CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT; bar = make(w, bars[i].style, bars[i].w, bars[i].h, 20); pump();
        printf(" again\n"); InvalidateRect(bar, NULL, FALSE); UpdateWindow(bar); say = 0; DestroyWindow(bar);
    }
    touch = 0;
    for (i = 0; i < 26; i++) {
        static const int a[] = {0, 0x20, 0x10, 0x30, 0x40, 0x60, 0x50, 0x70, 2, 4, 8, 0x22, 0x24, 0x28, 1, 0x100, 0x120, 0x20, 0x20, 0x20, 0x20, 0x20, 0x20, 0x20, 0x20, 0x20}, b[] = {0, 2, 4, 8, 0x10, 0x14, 0x20, 0x40, 0x100, 0x18};
        answer = a[i]; item_answer = i < 16 ? 0 : b[i - 16]; printf("answer %x item answer %x\n", answer, item_answer); say = 2; bar = make(w, TBS_AUTOTICKS, 150, 40, 4); pump(); say = 0; printf("\n"); DestroyWindow(bar);
    }
    answer = CDRF_NOTIFYITEMDRAW; item_answer = 0; bar = make(w, TBS_AUTOTICKS | TBS_ENABLESELRANGE, 150, 40, 20); pump();
    for (i = 0; i < 46; i++) {
        static const char *const n[] = {"invalidate", "redraw erase", "same pos", "other pos", "pos, no redraw", "then invalidate", "tick freq", "set tick", "clear ticks", "range same", "range", "range no redraw", "then invalidate", "selection", "clear selection", "thumb length", "buddy", "page size", "line size", "focus", "focus lost", "disable", "enable", "size same", "size", "move", "sys colour change", "theme changed", "setting change", "style change", "style same", "hide, show", "set font", "unicode", "print client", "paint with dc", "mouse over", "mouse away", "press thumb", "release thumb", "key right", "key at the end", "update ui state", "text", "tip side", "invalidate part"};
        HDC dc = GetDC(w), mem = CreateCompatibleDC(dc); HBITMAP bm = CreateCompatibleBitmap(dc, 150, 40); SelectObject(mem, bm); say = 2; printf("%s:", n[i]);
        switch (i) {
        case 0: InvalidateRect(bar, NULL, FALSE); break; case 1: RedrawWindow(bar, NULL, 0, RDW_INVALIDATE | RDW_ERASE); break;
        case 2: SendMessageW(bar, TBM_SETPOS, TRUE, 7); break; case 3: SendMessageW(bar, TBM_SETPOS, TRUE, 9); break; case 4: SendMessageW(bar, TBM_SETPOS, FALSE, 11); break; case 5: InvalidateRect(bar, NULL, FALSE); break;
        case 6: SendMessageW(bar, TBM_SETTICFREQ, 4, 0); break; case 7: SendMessageW(bar, TBM_SETTIC, 0, 6); break; case 8: SendMessageW(bar, TBM_CLEARTICS, TRUE, 0); break;
        case 9: SendMessageW(bar, TBM_SETRANGE, TRUE, MAKELONG(0, 20)); break; case 10: SendMessageW(bar, TBM_SETRANGE, TRUE, MAKELONG(0, 30)); break; case 11: SendMessageW(bar, TBM_SETRANGE, FALSE, MAKELONG(0, 25)); break; case 12: InvalidateRect(bar, NULL, FALSE); break;
        case 13: SendMessageW(bar, TBM_SETSEL, TRUE, MAKELONG(4, 9)); break; case 14: SendMessageW(bar, TBM_CLEARSEL, TRUE, 0); break; case 15: SendMessageW(bar, TBM_SETTHUMBLENGTH, 24, 0); break; case 16: SendMessageW(bar, TBM_SETBUDDY, TRUE, 0); break;
        case 17: SendMessageW(bar, TBM_SETPAGESIZE, 0, 3); break; case 18: SendMessageW(bar, TBM_SETLINESIZE, 0, 2); break; case 19: SendMessageW(bar, WM_SETFOCUS, 0, 0); break; case 20: SendMessageW(bar, WM_KILLFOCUS, 0, 0); break; case 21: EnableWindow(bar, FALSE); break; case 22: EnableWindow(bar, TRUE); break;
        case 23: SendMessageW(bar, WM_SIZE, 0, MAKELONG(150, 40)); break; case 24: SetWindowPos(bar, 0, 0, 0, 140, 40, SWP_NOMOVE | SWP_NOZORDER); break; case 25: SetWindowPos(bar, 0, 15, 15, 0, 0, SWP_NOSIZE | SWP_NOZORDER); break;
        case 26: SendMessageW(bar, WM_SYSCOLORCHANGE, 0, 0); break; case 27: SendMessageW(bar, WM_THEMECHANGED, 0, 0); break; case 28: SendMessageW(bar, WM_SETTINGCHANGE, 0, 0); break; case 29: SetWindowLongW(bar, GWL_STYLE, GetWindowLongW(bar, GWL_STYLE) | TBS_BOTH); break; case 30: SetWindowLongW(bar, GWL_STYLE, GetWindowLongW(bar, GWL_STYLE)); break;
        case 31: ShowWindow(bar, SW_HIDE); ShowWindow(bar, SW_SHOW); break; case 32: SendMessageW(bar, WM_SETFONT, (WPARAM)GetStockObject(SYSTEM_FONT), TRUE); break; case 33: SendMessageW(bar, TBM_SETUNICODEFORMAT, 1, 0); break;
        case 34: SendMessageW(bar, WM_PRINTCLIENT, (WPARAM)mem, PRF_CLIENT); break; case 35: SendMessageW(bar, WM_PAINT, (WPARAM)mem, 0); break;
        case 36: SendMessageW(bar, WM_MOUSEMOVE, 0, MAKELONG(70, 12)); break; case 37: SendMessageW(bar, WM_MOUSELEAVE, 0, 0); break; case 38: { RECT r; SendMessageW(bar, TBM_GETTHUMBRECT, 0, (LPARAM)&r); SendMessageW(bar, WM_LBUTTONDOWN, 1, MAKELONG((r.left + r.right) / 2, (r.top + r.bottom) / 2)); break; }
        case 39: { RECT r; SendMessageW(bar, TBM_GETTHUMBRECT, 0, (LPARAM)&r); SendMessageW(bar, WM_LBUTTONUP, 0, MAKELONG((r.left + r.right) / 2, (r.top + r.bottom) / 2)); break; } case 40: SendMessageW(bar, WM_KEYDOWN, VK_RIGHT, 0); break; case 41: SendMessageW(bar, TBM_SETPOS, FALSE, 25); pump(); SendMessageW(bar, WM_KEYDOWN, VK_RIGHT, 0); break;
        case 42: SendMessageW(bar, WM_UPDATEUISTATE, MAKELONG(UIS_CLEAR, UISF_HIDEFOCUS), 0); break; case 43: SetWindowTextW(bar, L"x"); break; case 44: SendMessageW(bar, TBM_SETTIPSIDE, TBTS_BOTTOM, 0); break; default: { RECT r = {3, 3, 9, 9}; InvalidateRect(bar, &r, FALSE); } }
        printf(" |"); pump(); say = 0; printf("\n"); DeleteDC(mem); DeleteObject(bm); ReleaseDC(w, dc);
    }
    DestroyWindow(bar);
    /* 哪几样照默认画了：和什么都不管时比四个点 */
    paper = CreateSolidBrush(RGB(10, 200, 30));
    for (i = 0; i < 15; i++) {
        static const int a[] = {0, 4, 0x24, 0x20, 0x20, 0x20, 0x20, 2, 8, 0x22, 0x14, 0x34, 1, 0x28, 0x20}, b[] = {0, 0, 0, 4, 0x14, 2, 8, 0, 0, 0, 0, 0, 0, 0, 1}; static COLORREF ref[6]; int k; HDC dc;
        static const POINT at[] = {{146, 36}, {140, -1}, {142, -2}, {56, 8}, {3, 3}, {62, -2}};
        answer = a[i]; item_answer = b[i]; say = 0; bar = make(w, TBS_AUTOTICKS, 150, 40, 20); pump(); dc = GetDC(bar); printf("drawn with %x, items %x:", answer, item_answer);
        for (k = 0; k < 6; k++) {
            RECT r; COLORREF got; int y = at[k].y; SendMessageW(bar, TBM_GETCHANNELRECT, 0, (LPARAM)&r); if (y == -1) y = (r.top + r.bottom) / 2; if (y == -2) { SendMessageW(bar, TBM_GETTHUMBRECT, 0, (LPARAM)&r); y = r.bottom + 2; }
            got = GetPixel(dc, at[k].x, y); if (!i) ref[k] = got; printf(" %s", got == ref[k] ? "same" : got == RGB(10, 200, 30) ? "paper" : got == 0 ? "black" : got == RGB(255, 255, 255) ? "white" : "else"); }
        printf("\n"); ReleaseDC(bar, dc); DestroyWindow(bar);
    }
    /* 底色换了要不要重问 */
    answer = CDRF_NOTIFYITEMDRAW; item_answer = 0; bar = make(w, TBS_AUTOTICKS | TBS_FIXEDLENGTH | TBS_ENABLESELRANGE, 150, 40, 20); pump();
    for (i = 0; i < 24; i++) {
        static const char *const n[] = {"invalidate", "thumb length", "thumb length same", "range min", "range min same", "range max", "range max, no redraw", "then other pos", "selection start", "selection start, no redraw", "then invalidate", "selection end", "selection, no redraw", "then invalidate", "clear selection, no redraw", "clear ticks, no redraw", "then invalidate", "set pos notify", "press thumb", "drag", "drag same", "release", "press channel", "end"};
        HDC dc; RECT r; int x, y; SendMessageW(bar, TBM_GETTHUMBRECT, 0, (LPARAM)&r); x = (r.left + r.right) / 2; y = (r.top + r.bottom) / 2; say = 2; printf("%s:", n[i]);
        switch (i) {
        case 1: case 2: SendMessageW(bar, TBM_SETTHUMBLENGTH, 15, 0); break; case 3: case 4: SendMessageW(bar, TBM_SETRANGEMIN, TRUE, 2); break; case 5: SendMessageW(bar, TBM_SETRANGEMAX, TRUE, 30); break; case 6: SendMessageW(bar, TBM_SETRANGEMAX, FALSE, 24); break; case 7: SendMessageW(bar, TBM_SETPOS, TRUE, 12); break;
        case 8: SendMessageW(bar, TBM_SETSELSTART, TRUE, 4); break; case 9: SendMessageW(bar, TBM_SETSELSTART, FALSE, 5); break; case 11: SendMessageW(bar, TBM_SETSELEND, TRUE, 15); break; case 12: SendMessageW(bar, TBM_SETSEL, FALSE, MAKELONG(6, 9)); break; case 14: SendMessageW(bar, TBM_CLEARSEL, FALSE, 0); break; case 15: SendMessageW(bar, TBM_CLEARTICS, FALSE, 0); break;
        case 17: SendMessageW(bar, TBM_SETPOSNOTIFY, 0, 10); break; case 18: SendMessageW(bar, WM_LBUTTONDOWN, 1, MAKELONG(x, y)); break; case 19: SendMessageW(bar, WM_MOUSEMOVE, 1, MAKELONG(x + 30, y)); break; case 20: SendMessageW(bar, WM_MOUSEMOVE, 1, MAKELONG(x, y)); break; case 21: SendMessageW(bar, WM_LBUTTONUP, 0, MAKELONG(x, y)); break;
        case 22: SendMessageW(bar, WM_LBUTTONDOWN, 1, MAKELONG(135, y)); break; case 23: SendMessageW(bar, WM_LBUTTONUP, 0, MAKELONG(135, y)); break; default: InvalidateRect(bar, NULL, FALSE); }
        printf(" |"); pump(); say = 0; printf("\n"); (void)dc;
    }
    /* 键到头了还报不报 */
    for (i = 0; i < 18; i++) {
        static const struct { const char *name; int key; } k[] = {{"end", VK_END}, {"end again", VK_END}, {"right at the end", VK_RIGHT}, {"down at the end", VK_DOWN}, {"page down at the end", VK_NEXT}, {"left", VK_LEFT}, {"home", VK_HOME}, {"home again", VK_HOME}, {"left at the start", VK_LEFT}, {"up at the start", VK_UP}, {"page up at the start", VK_PRIOR}, {"page down", VK_NEXT}, {"other key", VK_SPACE}, {"key up", 0}, {"other key up", 0}, {"click at the start", 0}, {"capture taken away", 0}, {"capture never had", 0}};
        say = 2; printf("%s:", k[i].name);
        if (k[i].key) SendMessageW(bar, WM_KEYDOWN, k[i].key, 0); else if (i == 13) SendMessageW(bar, WM_KEYUP, VK_LEFT, 0); else if (i == 14) SendMessageW(bar, WM_KEYUP, VK_SPACE, 0);
        else if (i == 15) { SendMessageW(bar, TBM_SETPOS, FALSE, 2); SendMessageW(bar, WM_LBUTTONDOWN, 1, MAKELONG(2, 12)); } else if (i == 16) { RECT r; SendMessageW(bar, WM_LBUTTONUP, 0, 0); printf(" /"); SendMessageW(bar, TBM_GETTHUMBRECT, 0, (LPARAM)&r); SendMessageW(bar, WM_LBUTTONDOWN, 1, MAKELONG((r.left + r.right) / 2, (r.top + r.bottom) / 2)); printf(" /"); ReleaseCapture(); } else SendMessageW(bar, WM_CAPTURECHANGED, 0, 0);
        printf(" pos %d |", (int)SendMessageW(bar, TBM_GETPOS, 0, 0)); pump(); say = 0; printf("\n");
    }
    return 0;
}
