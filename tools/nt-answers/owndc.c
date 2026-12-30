/* SPDX-License-Identifier: MIT
 * 微软「Private Display Device Contexts」「GetDC」「BeginPaint」「GetDCEx」。
 * 同类两扇窗各取、放、再取，问谁记着原来的画刷、字体、颜色和裁剪。另问类 DC 换窗和销毁次序。
 * 无参数只问私有和普通窗口，加 --class 另问类 DC。编译加 -lgdi32 -luser32。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HDC erasing;
static LRESULT CALLBACK proc(HWND w, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_ERASEBKGND) {
        erasing = (HDC)wp;
        return 1;
    }
    return DefWindowProcW(w, msg, wp, lp);
}

static int probe(UINT style, const char *name)
{
    WNDCLASSW cls = { .style = style, .lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL),
                      .lpszClassName = L"DC-test" };
    if (!RegisterClassW(&cls)) return 1;
    HWND w = CreateWindowW(cls.lpszClassName, L"", WS_POPUP | WS_VISIBLE, 20, 20, 96, 96,
                           NULL, NULL, cls.hInstance, NULL);
    HWND other = CreateWindowW(cls.lpszClassName, L"", WS_POPUP, 140, 20, 96, 96,
                               NULL, NULL, cls.hInstance, NULL);
    if (!w || !other) return 2;
    HDC a = GetDC(w);
    HGDIOBJ brush = GetStockObject(BLACK_BRUSH), font = GetStockObject(ANSI_FIXED_FONT);
    COLORREF color = RGB(12, 34, 56);
    if (!a || !PatBlt(a, 0, 0, 96, 96, WHITENESS) || !SelectObject(a, brush) || !SelectObject(a, font) || SetTextColor(a, color) == CLR_INVALID ||
        IntersectClipRect(a, 0, 0, 60, 60) == ERROR) return 3;
    int level = SaveDC(a);
    if (!level || SetBkMode(a, TRANSPARENT) == 0) return 4;
    int released = ReleaseDC(w, a);
    HDC b = GetDC(w);
    if (!b) return 5;
    printf("%s release=%d same=%d brush=%d font=%d color=%d mode=%d clip=%d\n", name, released,
           a == b, GetCurrentObject(b, OBJ_BRUSH) == brush, GetCurrentObject(b, OBJ_FONT) == font,
           GetTextColor(b) == color, GetBkMode(b) == TRANSPARENT, !PtVisible(b, 70, 70));
    HDC cache = GetDCEx(w, NULL, DCX_CACHE);
    if (!cache) return 6;
    printf("%s cache=%d default=%d", name, cache != b, GetTextColor(cache) != color);
    ReleaseDC(w, cache);
    HDC next = GetDC(other);
    if (!next) return 7;
    printf(" other=%d inherited=%d owner=%d\n", next != b, GetTextColor(next) == color, WindowFromDC(next) == other);
    ReleaseDC(other, next);
    ReleaseDC(w, b);

    ValidateRect(w, NULL);
    RECT r = {2, 2, 12, 12}, s = {32, 32, 42, 42};
    if (!InvalidateRect(w, &r, TRUE) || !InvalidateRect(w, &s, TRUE)) return 8;
    erasing = NULL;
    PAINTSTRUCT ps;
    HDC p = BeginPaint(w, &ps);
    if (!p) return 9;
    printf("%s paint=%d erase=%d color=%d visible=%d%d%d", name, p == a, erasing == p,
           GetTextColor(p) == color, !!PtVisible(p, 5, 5), !!PtVisible(p, 20, 20), !!PtVisible(p, 35, 35));
    /* 文档「PatBlt」「GetPixel」。用留在 DC 里的刷子画满客户区，从公用 DC 读回两块和中间的缝。 */
    if (!PatBlt(p, 0, 0, 96, 96, PATCOPY) || SetBkColor(p, color) == CLR_INVALID || !EndPaint(w, &ps)) return 10;
    cache = GetDCEx(w, NULL, DCX_CACHE);
    if (!cache) return 16;
    printf(" pixels=%06lx,%06lx,%06lx", GetPixel(cache, 5, 5), GetPixel(cache, 20, 20), GetPixel(cache, 35, 35));
    ReleaseDC(w, cache);
    HDC last = GetDC(w);
    if (!last) return 11;
    printf(" after=%d%d saved=%d", !!PtVisible(last, 20, 20), !!PtVisible(last, 70, 70),
           GetBkColor(last) == color);
    int restored = RestoreDC(last, level);
    printf(" restore=%d opaque=%d\n", restored, GetBkMode(last) == OPAQUE);
    ReleaseDC(w, last);
    if (!DestroyWindow(w)) return 12;
    HDC again = GetDC(other);
    if (!again) return 13;
    printf("%s first_gone=%d second_same=%d", name, !GetObjectType(last), again == next);
    ReleaseDC(other, again);
    if (!DestroyWindow(other)) return 14;
    printf(" both_gone=%d\n", !GetObjectType(again));
    return !UnregisterClassW(cls.lpszClassName, cls.hInstance) ? 15 : 0;
}

int main(int argc, char **argv)
{
    int e = probe(CS_OWNDC, "own");
    if (!e) e = probe(0, "common");
    if (!e && argc == 2 && !strcmp(argv[1], "--class")) e = probe(CS_CLASSDC, "class");
    if (e) printf("failed %d\n", e);
    return e;
}
