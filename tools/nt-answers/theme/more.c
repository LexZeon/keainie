// SPDX-License-Identifier: MIT
/* 缓冲画图的边角、带透明度的字、画进图元文件、从右到左的工具栏、日期控件关掉主题、句柄漏不漏。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <commctrl.h>
#include <uxtheme.h>
#include <vssym32.h>
#include <stdio.h>
#include <string.h>
static void act(void) { char p[MAX_PATH], f[MAX_PATH]; ULONG_PTR ck; GetTempPathA(MAX_PATH, p); snprintf(f, MAX_PATH, "%smore.manifest", p); FILE *o = fopen(f, "w"); fprintf(o, "<?xml version='1.0' encoding='UTF-8' standalone='yes'?><assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><dependency><dependentAssembly><assemblyIdentity type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'/></dependentAssembly></dependency></assembly>"); fclose(o); ACTCTXA ac = { sizeof ac }; ac.lpSource = f; ActivateActCtx(CreateActCtxA(&ac), &ck); DeleteFileA(f); }
static void pump(void) { MSG m; for (int i = 0; i < 4; i++) { while (PeekMessageA(&m, 0, 0, 0, 1)) DispatchMessageA(&m); Sleep(2); } }
#define W 200
#define H 100
static DWORD *bits; static HDC dc;
static void target(void) { BITMAPINFO bi = { { sizeof(BITMAPINFOHEADER), W, -H, 1, 32 } }; dc = CreateCompatibleDC(0); SelectObject(dc, CreateDIBSection(0, &bi, 0, (void **)&bits, 0, 0)); }
static void fill(DWORD v) { GdiFlush(); for (int i = 0; i < W * H; i++) bits[i] = v; }
/* 改过的点的范围和个数大概 */
static void box(const char *s, DWORD was, HRESULT h)
{
    RECT b = { W, H, 0, 0 }; int n = 0; GdiFlush();
    for (int i = 0; i < W * H; i++) if (bits[i] != was) { int x = i % W, y = i / W; n++; if (x < b.left) b.left = x; if (x >= b.right) b.right = x + 1; if (y < b.top) b.top = y; if (y >= b.bottom) b.bottom = y + 1; }
    printf("%s: %lx %s", s, h, n ? "" : "nothing\n"); if (n) printf("x %s%s y %s%s\n", b.left < 50 ? "left " : b.left < 100 ? "middle " : "right ", b.right <= 100 ? "to middle" : "past middle", b.top < 40 ? "above" : "in", b.bottom > 60 ? " below" : "");
}
static void buffer(void)
{
    static const RECT want[] = { { 10, 10, 20, 20 }, { -5, -5, 15, 15 }, { 45, 45, 80, 80 }, { 100, 100, 120, 120 }, { 30, 30, 20, 20 } };
    RECT r = { 10, 10, 50, 50 }; HDC m; HPAINTBUFFER b; RGBQUAD *q; int row;
    for (int f = 1; f < 3; f++) for (int i = 0; i < 5; i++)
    {
        fill(0); b = BeginBufferedPaint(dc, &r, f, 0, &m); GetBufferedPaintBits(b, &q, &row); memset(q, 0, row * 40 * 4);
        HRESULT h = BufferedPaintSetAlpha(b, &want[i], 77); int n = 0, top = -1, left = -1;
        for (int y = 0; y < 40; y++) for (int x = 0; x < 40; x++) if (q[(f == 1 ? 39 - y : y) * row + x].rgbReserved == 77) { n++; if (top < 0) { top = y; left = x; } }
        printf("alpha format %d rect %d: %lx %d first %d,%d", f, i, h, n, left, top);
        memset(q, 0xff, row * 40 * 4); h = BufferedPaintClear(b, &want[i]); GdiFlush(); n = 0; top = left = -1;
        for (int y = 0; y < 40; y++) for (int x = 0; x < 40; x++) if (!*(DWORD *)&q[(f == 1 ? 39 - y : y) * row + x]) { n++; if (top < 0) { top = y; left = x; } }
        printf(" clear %lx %d first %d,%d\n", h, n, left, top); EndBufferedPaint(b, 0);
    }
    HRGN g = CreateRectRgn(0, 0, 30, 100); fill(0x11223344); SelectClipRgn(dc, g); b = BeginBufferedPaint(dc, &r, 2, 0, &m); BufferedPaintSetAlpha(b, 0, 255); FillRect(m, &r, GetStockObject(WHITE_BRUSH)); EndBufferedPaint(b, 1); box("clipped target", 0x11223344, 0); SelectClipRgn(dc, 0);
    fill(0x11223344); SetViewportOrgEx(dc, 60, 0, 0); b = BeginBufferedPaint(dc, &r, 2, 0, &m); FillRect(m, &r, GetStockObject(WHITE_BRUSH)); EndBufferedPaint(b, 1); SetViewportOrgEx(dc, 0, 0, 0); box("moved target", 0x11223344, 0); DeleteObject(g);
    BP_PAINTPARAMS pp = { sizeof pp, BPPF_ERASE }; fill(0x11223344); b = BeginBufferedPaint(dc, &r, 2, &pp, &m); EndBufferedPaint(b, 1); GdiFlush(); printf("erased only: %08lx\n", bits[20 * W + 20]);
}
static void text(void)
{
    HTHEME t = OpenThemeData(0, L"Window"); SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
    static const struct { const char *n; DWORD f; RECT r; } k[] = { { "normal", DT_SINGLELINE, { 60, 45, 180, 60 } }, { "empty rect no clip", DT_SINGLELINE | DT_NOCLIP, { 60, 45, 60, 45 } }, { "empty rect", DT_SINGLELINE, { 60, 45, 60, 45 } }, { "narrow no clip", DT_SINGLELINE | DT_NOCLIP, { 60, 45, 70, 50 } }, { "narrow", DT_SINGLELINE, { 60, 45, 70, 50 } }, { "ends", DT_SINGLELINE | DT_END_ELLIPSIS, { 60, 45, 90, 60 } }, { "big", DT_SINGLELINE | DT_VCENTER | DT_CENTER, { -4000, -4000, 4240, 4100 } }, { "from right", DT_SINGLELINE | DT_RIGHT, { 10, 45, 120, 60 } } };
    for (int c = 0; c < 2; c++) for (int i = 0; i < ARRAYSIZE(k); i++)
    {
        DTTOPTS o = { sizeof o, DTT_TEXTCOLOR | (c ? DTT_COMPOSITED : 0), RGB(255, 255, 255) }; RECT r = k[i].r; char s[60]; sprintf(s, "%s %s", c ? "composited" : "plain", k[i].n);
        fill(0xff000000); HRESULT h = DrawThemeTextEx(t, dc, 1, 1, L"Text of some length", -1, k[i].f, &r, &o); box(s, 0xff000000, h);
    }
    { DTTOPTS o = { sizeof o, DTT_TEXTCOLOR | DTT_COMPOSITED | DTT_CALCRECT, RGB(255, 255, 255) }; RECT r = { 60, 45, 61, 46 }; fill(0xff000000); HRESULT h = DrawThemeTextEx(t, dc, 1, 1, L"Text", -1, DT_SINGLELINE | DT_CALCRECT, &r, &o); box("measure composited", 0xff000000, h); printf("  grew %d %d\n", r.right > 65, r.bottom > 50); }
    CloseThemeData(t);
}
static void metafile(void)
{
    static const struct { const WCHAR *c; int p; } k[] = { { L"Button", 1 }, { L"Tab", 9 }, { L"Tab", 10 }, { L"Edit", 6 }, { L"Rebar", 6 }, { L"ToolTip", 1 }, { L"Status", 1 }, { L"Button", 4 } };
    for (int i = 0; i < ARRAYSIZE(k); i++) for (int j = 0; j < 3; j++)
    {
        HTHEME t = OpenThemeData(0, k[i].c); RECT r = { 10, 10, 90, 50 }; HDC e = CreateEnhMetaFileW(0, 0, 0, 0); static DWORD plain[W * H];
        HRESULT h = DrawThemeBackground(t, e, k[i].p, 1, &r, 0); HENHMETAFILE m = CloseEnhMetaFile(e); ENHMETAHEADER hd = { 0 }; GetEnhMetaFileHeader(m, sizeof hd, &hd); RECT to = { hd.rclBounds.left, hd.rclBounds.top, hd.rclBounds.right, hd.rclBounds.bottom };
        fill(0xff808080); DrawThemeBackground(t, dc, k[i].p, 1, &r, 0); GdiFlush(); memcpy(plain, bits, sizeof plain); fill(0xff808080); PlayEnhMetaFile(dc, m, &to); GdiFlush(); int off = 0; for (int q = 0; q < W * H; q++) for (int s = 0; s < 24; s += 8) if (abs((int)(bits[q] >> s & 255) - (int)(plain[q] >> s & 255)) > 8) { off++; break; }
        printf("metafile %ls %d time %d: %lx %s\n", k[i].c, k[i].p, j, h, off > 300 ? "different" : "about the same"); if (off > 300) printf("  center %08lx direct %08lx far %d\n", bits[30 * W + 50], plain[30 * W + 50], off);
        DeleteEnhMetaFile(m); CloseThemeData(t);
    }
}
static int erase_parent = 1;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM l)
{
    char n[8]; if (m == WM_ERASEBKGND && GetWindowTextA(w, n, 8) == 3) { RECT r; GetClientRect(w, &r); r.right = 110; FillRect((HDC)a, &r, GetStockObject(WHITE_BRUSH)); r.left = 110; r.right = 300; HBRUSH y = CreateSolidBrush(RGB(255, 255, 0)); FillRect((HDC)a, &r, y); DeleteObject(y); return 1; }
    if (m == WM_ERASEBKGND && erase_parent) { RECT r; GetClientRect(w, &r); FillRect((HDC)a, &r, GetStockObject(WHITE_BRUSH)); return 1; }
    return DefWindowProcA(w, m, a, l);
}
/* 屏幕上的一块，从上往下 */
static void shot(int x, int y, int cx, int cy, DWORD *to)
{
    DWORD *b; BITMAPINFO bi = { { sizeof(BITMAPINFOHEADER), cx, -cy, 1, 32 } }; HDC s = GetDC(0), m = CreateCompatibleDC(s); HBITMAP h = CreateDIBSection(s, &bi, 0, (void **)&b, 0, 0); HGDIOBJ old = SelectObject(m, h);
    BitBlt(m, 0, 0, cx, cy, s, x, y, SRCCOPY); GdiFlush(); for (int i = 0; i < cx * cy; i++) to[i] = b[i] & 0xffffff; SelectObject(m, old); DeleteDC(m); DeleteObject(h); ReleaseDC(0, s);
}
/* 工具栏：第三行的底是哪几截（父窗口左边 110 点白、右边黄，从右到左的工具栏里挪到哪）；字在左半还是右半，L 的竖在左边就是正的 */
static void toolbar(int parent, DWORD style, DWORD ex, const char *s)
{
    static DWORD d[200 * 30]; HWND top = CreateWindowExA(WS_EX_TOPMOST | (parent ? WS_EX_LAYOUTRTL : 0), "more", "bar", WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN, 20, 20, 300, 200, 0, 0, 0, 0); pump();
    HWND t = CreateWindowExA(ex, TOOLBARCLASSNAMEA, "", WS_CHILD | WS_VISIBLE | TBSTYLE_LIST | CCS_NODIVIDER | CCS_NORESIZE | CCS_NOPARENTALIGN | style, 10, 10, 200, 30, top, 0, 0, 0);
    SendMessageA(t, TB_BUTTONSTRUCTSIZE, sizeof(TBBUTTON), 0); TBBUTTON b = { I_IMAGENONE, 1, TBSTATE_ENABLED, BTNS_AUTOSIZE | BTNS_SHOWTEXT, { 0 }, 0, (INT_PTR)"LLLL" }; SendMessageA(t, TB_ADDBUTTONSA, 1, (LPARAM)&b); SendMessageA(t, TB_AUTOSIZE, 0, 0); pump(); RedrawWindow(t, 0, 0, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW);
    shot(20 + (parent ? 90 : 10), 30, 200, 30, d); printf("toolbar %s in a %s window:", s, parent ? "mirrored" : "plain"); COLORREF f = GetSysColor(COLOR_BTNFACE); f = GetRValue(f) << 16 | GetGValue(f) << 8 | GetBValue(f);
    for (int x = 0, n; x < 200; x += n) { DWORD c = d[2 * 200 + x]; for (n = 0; x + n < 200 && d[2 * 200 + x + n] == c; n++) ; printf(" %d %s", n, c == 0xffffff ? "white" : c == 0xffff00 ? "yellow" : c == f ? "face" : c ? "other" : "black"); }
    int first = -1, last = -1, ink[200] = { 0 }; for (int x = 0; x < 200; x++) { for (int y = 4; y < 28; y++) { DWORD c = d[y * 200 + x]; ink[x] += c != d[2 * 200 + x] && (c >> 16) < 160; } if (ink[x]) { if (first < 0) first = x; last = x; } }
    if (first < 0) printf(", no text\n"); else { int a = 0, z = 0; for (int i = 0; i < 3; i++) { if (ink[first + i] > a) a = ink[first + i]; if (ink[last - i] > z) z = ink[last - i]; } printf(", text on the %s, %s\n", first >= 100 ? "right" : last < 100 ? "left" : "middle", a > z ? "upright" : "mirrored"); } DestroyWindow(top);
}
static void date(HWND top)
{
    HWND q = CreateWindowExA(0, DATETIMEPICK_CLASSA, "caption", WS_CHILD | WS_VISIBLE, 10, 60, 100, 24, top, 0, 0, 0); char s[40] = ""; RECT r; pump(); GetWindowTextA(q, s, 40); GetClientRect(q, &r);
    printf("date ex style %lx client %ldx%ld", GetWindowLongA(q, GWL_EXSTYLE), r.right, r.bottom); HDC d = GetDCEx(top, 0, DCX_CACHE); printf(" corner %06lx", GetPixel(d, 10, 60)); SetWindowTheme(q, L"", L""); pump(); RedrawWindow(q, 0, 0, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_UPDATENOW); GetClientRect(q, &r); printf("; without theme ex %lx client %ldx%ld corner %06lx inside %06lx\n", GetWindowLongA(q, GWL_EXSTYLE), r.right, r.bottom, GetPixel(d, 10, 60), GetPixel(d, 12, 62)); ReleaseDC(top, d); DestroyWindow(q);
}
static void leaks(HWND top)
{
    static const char *cls[] = { "BUTTON", "EDIT", "COMBOBOX", "LISTBOX", TOOLBARCLASSNAMEA, WC_TABCONTROLA, DATETIMEPICK_CLASSA, WC_HEADERA, WC_IPADDRESSA, UPDOWN_CLASSA, TRACKBAR_CLASSA, STATUSCLASSNAMEA, WC_TREEVIEWA, WC_LISTVIEWA };
    int g = 0, u = 0; for (int k = 0; k < 60; k++)
    {
        if (k == 20) { g = GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS); u = GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS); }
        HWND w[14]; for (int i = 0; i < 14; i++) w[i] = CreateWindowExA(0, cls[i], "x", WS_CHILD | WS_VISIBLE | WS_BORDER | (i == 4 ? TBSTYLE_FLAT : 0), 10, 10 + i, 60 + k, 20, top, 0, 0, 0);
        for (int i = 0; i < 14; i++) { RedrawWindow(w[i], 0, 0, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_UPDATENOW); SetWindowTheme(w[i], L"DarkMode_Explorer", 0); EnableWindow(w[i], 0); RedrawWindow(w[i], 0, 0, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_UPDATENOW); }
        for (int i = 0; i < 14; i++) DestroyWindow(w[i]);
        HTHEME t = OpenThemeData(0, L"Button"); HRGN n = 0; RECT r = { 0, 0, 40, 20 }; GetThemeBackgroundRegion(t, dc, 1, 1, &r, &n); if (n) DeleteObject(n); HBITMAP p = 0; GetThemeBitmap(t, 1, 1, TMT_DIBDATA, GBF_COPY, &p); if (p) DeleteObject(p); DTTOPTS o = { sizeof o, DTT_COMPOSITED | DTT_TEXTCOLOR }; DrawThemeTextEx(t, dc, 1, 1, L"x", 1, 0, &r, &o); CloseThemeData(t);
        HDC a, b2; BP_ANIMATIONPARAMS ap = { sizeof ap, 0, BPAS_LINEAR, 50 }; HANIMATIONBUFFER ab = BeginBufferedAnimation(top, dc, &r, BPBF_COMPATIBLEBITMAP, 0, &ap, &a, &b2); if (ab) { EndBufferedAnimation(ab, 0); BufferedPaintStopAllAnimations(top); }
    }
    pump(); int dg = GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) - g, du = GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS) - u; printf("forty rounds leave gdi %s user %s\n", dg > 60 ? "more" : "about the same", du > 20 ? "more" : "about the same"); if (dg > 60 || du > 20) printf("  %d %d\n", dg, du);
}
/* 从右到左的窗口里缓冲画图：矩形不从头开始、带裁剪 */
static void mirrored_buffer(void)
{
    static DWORD d[200 * 30]; HWND top = CreateWindowExA(WS_EX_TOPMOST | WS_EX_LAYOUTRTL, "more", "", WS_POPUP | WS_VISIBLE, 20, 20, 200, 30, 0, 0, 0, 0); pump(); HDC to = GetDC(top), m; RECT all = { 0, 0, 200, 30 };
    for (int f = 0; f < 3; f++) for (int k = 0; k < 3; k++)
    {
        RECT r = { k == 1 ? 40 : 0, 0, k == 2 ? 150 : 200, 30 }, q = { 50, 0, 60, 30 }, e = { 100, 0, 110, 30 }; BP_PAINTPARAMS p = { sizeof p, BPPF_ERASE, k ? &e : 0 }; FillRect(to, &all, GetStockObject(GRAY_BRUSH)); HPAINTBUFFER b = BeginBufferedPaint(to, &r, f, &p, &m); if (!b) { printf("no buffer\n"); continue; }
        RECT got = { 0 }; GetBufferedPaintTargetRect(b, &got); FillRect(m, &r, GetStockObject(WHITE_BRUSH)); FillRect(m, &q, GetStockObject(BLACK_BRUSH)); EndBufferedPaint(b, 1); GdiFlush(); shot(20, 20, 200, 30, d); printf("buffer on a mirrored window format %d rect %ld-%ld target %ld-%ld:", f, r.left, r.right, got.left, got.right);
        for (int x = 0, n; x < 200; x += n) { DWORD c = d[5 * 200 + x]; for (n = 0; x + n < 200 && d[5 * 200 + x + n] == c; n++) ; printf(" %d %s", n, c == 0xffffff ? "white" : c ? "gray" : "black"); } printf("\n");
    }
    ReleaseDC(top, to); DestroyWindow(top);
}
/* 用 WM_SETFONT 给控件的字体是程序的，控件没了它还得在 */
static void fonts(HWND top)
{
    static const char *cls[] = { "BUTTON", "EDIT", "COMBOBOX", "LISTBOX", TOOLBARCLASSNAMEA, WC_TABCONTROLA, DATETIMEPICK_CLASSA, WC_HEADERA, WC_IPADDRESSA, STATUSCLASSNAMEA, WC_TREEVIEWA, WC_LISTVIEWA, TOOLTIPS_CLASSA, MONTHCAL_CLASSA, "SysLink", HOTKEY_CLASSA, "STATIC" };
    for (int i = 0; i < ARRAYSIZE(cls); i++)
    {
        HFONT f = CreateFontA(-13, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, "Tahoma"); LOGFONTA l; HWND q = CreateWindowExA(0, cls[i], "x", WS_CHILD | WS_VISIBLE, 10, 10, 100, 30, top, 0, 0, 0); SendMessageA(q, WM_SETFONT, (WPARAM)f, 1); int same = SendMessageA(q, WM_GETFONT, 0, 0) == (LRESULT)f; pump(); DestroyWindow(q);
        printf("%s font of the program: %s, %s afterwards\n", cls[i], same ? "kept" : "not told", GetObjectA(f, sizeof l, &l) ? "alive" : "gone"); DeleteObject(f);
    }
}
int main(int n, char **v)
{
    setvbuf(stdout, 0, _IONBF, 0); SetProcessDPIAware(); act(); LoadLibraryA("comctl32.dll"); INITCOMMONCONTROLSEX ic = { sizeof ic, 0xffff }; ((BOOL (WINAPI *)(void *))GetProcAddress(GetModuleHandleA("comctl32.dll"), "InitCommonControlsEx"))(&ic); BufferedPaintInit();
    target(); buffer(); text(); metafile();
    WNDCLASSA c = { 0 }; c.lpfnWndProc = proc; c.lpszClassName = "more"; RegisterClassA(&c); HWND w = CreateWindowExA(WS_EX_TOPMOST, "more", "", WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN, 20, 20, 300, 200, 0, 0, 0, 0); pump();
    static const struct { DWORD style, ex; const char *s; } bars[] = { { 0, WS_EX_NOINHERITLAYOUT, "plain" }, { 0, WS_EX_LAYOUTRTL, "mirrored" }, { TBSTYLE_TRANSPARENT, WS_EX_NOINHERITLAYOUT, "transparent" }, { TBSTYLE_TRANSPARENT, WS_EX_LAYOUTRTL, "transparent mirrored" }, { TBSTYLE_FLAT, WS_EX_NOINHERITLAYOUT, "flat" }, { TBSTYLE_FLAT, WS_EX_LAYOUTRTL, "flat mirrored" } };
    for (int p = 0; p < 2; p++) for (int i = 0; i < 6; i++) toolbar(p, bars[i].style, bars[i].ex, bars[i].s);
    mirrored_buffer(); fonts(w); date(w); leaks(w); return 0;
}
