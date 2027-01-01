/* SPDX-License-Identifier: MIT
 * 文档「UpdateLayeredWindow」：不带图、只带 BLENDFUNCTION 的那一回换什么。淡入淡出的窗口（桌面小部件、弹出的提示）头一回交图，以后每一步只换透明度。
 * 每一步以后看屏幕上三个点：不透明的、半透明的、左半边的。库：-lgdi32 -luser32 */
#include <windows.h>
#include <stdio.h>

static HWND w; static HDC src; static DWORD *bits; static POINT zero;
static void wait(DWORD ms) { MSG m; DWORD t = GetTickCount(); while (GetTickCount() - t < ms) { while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); Sleep(5); } }
static void see(const char *what, BOOL ok) { DWORD e = ok ? 0 : GetLastError(); HDC s; wait(200); s = GetDC(NULL); printf("%s %d 错%lu %06lx %06lx %06lx\n", what, ok, e, GetPixel(s, 310, 310), GetPixel(s, 350, 340), GetPixel(s, 390, 370)); ReleaseDC(NULL, s); }
/* 整扇的透明度、图带不带自己的透明度 */
static BLENDFUNCTION *by(int alpha, int format) { static BLENDFUNCTION b; b.BlendOp = AC_SRC_OVER; b.BlendFlags = 0; b.SourceConstantAlpha = (BYTE)alpha; b.AlphaFormat = (BYTE)format; return &b; }
static void picture(int kind) { for (int y = 0; y < 80; y++) for (int x = 0; x < 100; x++) bits[y * 100 + x] = kind ? 0xff30a050 : x < 34 ? 0xffc04020 : x < 67 ? 0x80602010 : 0x00000000; }
static void fresh(int alpha, int format) {
    POINT p = {300, 300}; SIZE s = {100, 80}; if (w) DestroyWindow(w); picture(0);
    w = CreateWindowExA(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, "fade", "", WS_POPUP, 0, 0, 0, 0, 0, 0, 0, 0); SetLastError(7);
    BOOL ok = UpdateLayeredWindow(w, NULL, &p, &s, src, &zero, 0, by(alpha, format), ULW_ALPHA); ShowWindow(w, SW_SHOWNOACTIVATE); see("交图", ok);
}
static BOOL only(BLENDFUNCTION *b, DWORD flags) { SetLastError(7); return UpdateLayeredWindow(w, NULL, NULL, NULL, NULL, NULL, 0, b, flags); }

int main(int argc, char **argv) {
    const char *what = argc > 1 ? argv[1] : "steps"; WNDCLASSA c = {0}; HWND back; BITMAPINFO i = {{sizeof(BITMAPINFOHEADER), 100, -80, 1, 32}}; POINT p = {300, 300}; SIZE s = {100, 80};
    setvbuf(stdout, NULL, _IONBF, 0);
    c.lpfnWndProc = DefWindowProcA; c.lpszClassName = "fade"; c.hbrBackground = GetStockObject(WHITE_BRUSH); RegisterClassA(&c);
    back = CreateWindowExA(WS_EX_TOPMOST, "fade", "", WS_POPUP | WS_VISIBLE, 250, 250, 300, 300, 0, 0, 0, 0); UpdateWindow(back);
    src = CreateCompatibleDC(0); SelectObject(src, CreateDIBSection(src, &i, 0, (void **)&bits, 0, 0));
    if (!strcmp(what, "steps")) {
        fresh(255, 1); see("到128", only(by(128, 1), ULW_ALPHA)); see("到0", only(by(0, 1), ULW_ALPHA)); see("到64", only(by(64, 1), ULW_ALPHA)); see("回255", only(by(255, 1), ULW_ALPHA));
        fresh(128, 1); see("回255", only(by(255, 1), ULW_ALPHA));
    } else if (!strcmp(what, "format")) {
        fresh(255, 1); see("换成不带", only(by(200, 0), ULW_ALPHA)); see("换回带", only(by(200, 1), ULW_ALPHA));
        fresh(255, 0); see("到128不带", only(by(128, 0), ULW_ALPHA)); see("换成带", only(by(128, 1), ULW_ALPHA));
    } else if (!strcmp(what, "flags")) {
        fresh(255, 1); see("标志0", only(by(128, 1), 0)); see("颜色", only(by(100, 1), ULW_COLORKEY)); see("不透明", only(by(80, 1), ULW_OPAQUE)); see("透明", only(by(128, 1), ULW_ALPHA)); see("没给", only(NULL, ULW_ALPHA)); see("全没给", only(NULL, 0)); see("不许改大小", only(by(60, 1), ULW_ALPHA | ULW_EX_NORESIZE)); see("不透明2", only(by(80, 1), ULW_OPAQUE)); see("颜色2", only(NULL, ULW_COLORKEY));
    } else if (!strcmp(what, "after")) {
        /* 换过透明度以后搬、交新图、只交一块 */
        RECT dirty = {0, 0, 30, 80}; UPDATELAYEREDWINDOWINFO u = {sizeof u}; BLENDFUNCTION *b; DWORD t;
        fresh(255, 1); only(by(128, 1), ULW_ALPHA); SetLastError(7); see("搬", UpdateLayeredWindow(w, NULL, &p, NULL, NULL, NULL, 0, NULL, 0)); SetLastError(7); see("藏", ShowWindow(w, SW_HIDE)); ShowWindow(w, SW_SHOWNOACTIVATE); see("再显", TRUE);
        picture(1); b = by(200, 1); u.psize = &s; u.hdcSrc = src; u.pptSrc = &zero; u.pblend = b; u.dwFlags = ULW_ALPHA; u.prcDirty = &dirty; SetLastError(7); see("只交一块", UpdateLayeredWindowIndirect(w, &u));
        see("到255", only(by(255, 1), ULW_ALPHA)); SetLastError(7); see("整张", UpdateLayeredWindow(w, NULL, NULL, &s, src, &zero, 0, by(128, 1), ULW_ALPHA));
        SetLastError(7); see("整张不说透明", UpdateLayeredWindow(w, NULL, NULL, &s, src, &zero, 0, NULL, ULW_OPAQUE)); see("再到128", only(by(128, 1), ULW_ALPHA));
        { BYTE a = 9; COLORREF k = 9; DWORD f = 9; SetLastError(7); BOOL ok = GetLayeredWindowAttributes(w, &k, &a, &f); t = ok ? 0 : GetLastError(); printf("属性 %d 错%lu\n", ok, t); }
    } else if (!strcmp(what, "first")) {
        /* 从没交过图就只换透明度；普通说法（SetLayeredWindowAttributes）的窗口 */
        w = CreateWindowExA(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, "fade", "", WS_POPUP | WS_VISIBLE, 300, 300, 100, 80, 0, 0, 0, 0); see("没图", only(by(128, 1), ULW_ALPHA)); SetLastError(7); see("交图", UpdateLayeredWindow(w, NULL, &p, &s, (picture(0), src), &zero, 0, by(255, 1), ULW_ALPHA));
        DestroyWindow(w); w = CreateWindowExA(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, "fade", "", WS_POPUP | WS_VISIBLE, 300, 300, 100, 80, 0, 0, 0, 0); SetLayeredWindowAttributes(w, 0, 200, LWA_ALPHA); see("属性的", only(by(128, 1), ULW_ALPHA));
    } else if (!strcmp(what, "hit")) {
        /* 透明到 0 以后点得到谁 */
        POINT at = {310, 310}; fresh(255, 1); printf("点到自己 %d\n", WindowFromPoint(at) == w); only(by(1, 1), ULW_ALPHA); wait(200); printf("1 点到自己 %d\n", WindowFromPoint(at) == w); only(by(0, 1), ULW_ALPHA); wait(200); printf("0 点到自己 %d\n", WindowFromPoint(at) == w); only(by(255, 1), ULW_ALPHA); wait(200); printf("255 点到自己 %d\n", WindowFromPoint(at) == w);
    }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
