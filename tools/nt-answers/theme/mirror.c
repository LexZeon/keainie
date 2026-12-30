// SPDX-License-Identifier: MIT
/* 从右到左的 DC 上画主题部件，图翻不翻：样式里说了不许翻的（复选框的勾）、DTBG_NOMIRROR、DTBG_MIRRORDC，
   裁一半、画第二遍。只说翻没翻，图本身长什么样不比；图左右一样的部件看不出来，不放。
   x86_64-w64-mingw32-gcc -O1 mirror.c -luxtheme -lgdi32 -luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <uxtheme.h>
#include <vssym32.h>
#include <stdio.h>
#include <string.h>
#define W 100
#define H 40
static const struct { const WCHAR *c; int p, s; const char *n; } k[] = { { L"Button", 3, 5, "check box" }, { L"Button", 2, 5, "radio button" }, { L"Spin", 3, 1, "spin right" }, { L"Spin", 4, 1, "spin left" }, { L"Menu", 11, 1, "menu check" }, { L"Menu", 16, 1, "menu more" }, { L"Explorer::TreeView", 2, 1, "tree closed" }, { L"Explorer::TreeView", 2, 2, "tree open" }, { L"ToolBar", 4, 2, "split arrow" }, { L"Header", 1, 1, "header" }, { L"Tab", 1, 3, "tab" }, { L"Progress", 5, 1, "progress" }, { L"Window", 18, 1, "close" } };
static DWORD left[W * H];
static void one(HTHEME t, int i, int mirrored, int flags, int cx, int cy, int clip)
{
    static const BITMAPINFO bi = { { sizeof(BITMAPINFOHEADER), W, -H, 1, 32 } }; RECT all = { 0, 0, W, H }, q = { 10, 10, 10 + cx, 10 + cy }; DWORD *bits, first[W * H]; HRESULT hr = 0; int again = 0;
    HDC a = CreateCompatibleDC(0); HBITMAP h = CreateDIBSection(0, &bi, 0, (void **)&bits, 0, 0); HGDIOBJ old = SelectObject(a, h); if (mirrored) SetLayout(a, LAYOUT_RTL);
    DTBGOPTS opt = { sizeof opt, flags }; if (clip) { opt.dwFlags |= DTBG_CLIPRECT; SetRect(&opt.rcClip, 10, 10, 10 + cx / 2, 10 + cy); }
    for (int n = 0; n < 3; n++) { FillRect(a, &all, GetStockObject(WHITE_BRUSH)); hr = DrawThemeBackgroundEx(t, a, k[i].p, k[i].s, &q, &opt); GdiFlush(); if (!n) memcpy(first, bits, sizeof first); else for (int z = 0; z < W * H; z++) for (int b = 0; b < 24; b += 8) if (abs((int)(first[z] >> b & 255) - (int)(bits[z] >> b & 255)) > 3) again++; }
    if (!mirrored && !flags && !clip) memcpy(left, first, sizeof left);
    int same = 0, flip = 0, out = 0, whole = 0;
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++)
    {   /* x 是逻辑坐标，镜像的从右边数 */
        DWORD v = first[y * W + (mirrored ? W - 1 - x : x)] & 0xffffff; int in = x >= 10 && x < 10 + cx && y >= 10 && y < 10 + cy; if (!in) { out += v != 0xffffff; continue; } if (clip && x >= 10 + cx / 2) { whole += v != 0xffffff; continue; }
        DWORD f = left[y * W + x] & 0xffffff, s = left[y * W + (mirrored ? 19 + cx - x : x)] & 0xffffff, z = left[y * W + 19 + cx - x] & 0xffffff; if (mirrored) { for (int b = 0; b < 24; b += 8) { flip += abs((int)(v >> b & 255) - (int)(f >> b & 255)) > 3; same += abs((int)(v >> b & 255) - (int)(s >> b & 255)) > 3; } } else { for (int b = 0; b < 24; b += 8) { same += abs((int)(v >> b & 255) - (int)(f >> b & 255)) > 3; flip += abs((int)(v >> b & 255) - (int)(z >> b & 255)) > 3; } }
    }
    printf("%s %dx%d %s dc flags %02x%s: %08lx %s%s%s%s", k[i].n, cx, cy, mirrored ? "mirrored" : "plain", flags, clip ? " first half" : "", hr, same < flip ? "not flipped" : same > flip ? "flipped" : "both ways alike", out ? ", outside" : "", whole ? ", past the clip" : "", again ? ", later differs" : ""); printf("\n");
    SelectObject(a, old); DeleteDC(a); DeleteObject(h);
}
int main(void)
{
    setvbuf(stdout, 0, _IONBF, 0); SetProcessDPIAware(); HWND w = CreateWindowExA(0, "STATIC", "", WS_POPUP, 0, 0, 10, 10, 0, 0, 0, 0);
    static const int f[] = { 0, DTBG_NOMIRROR, DTBG_MIRRORDC, DTBG_NOMIRROR | DTBG_MIRRORDC };
    for (int i = 0; i < ARRAYSIZE(k); i++) for (int z = 0; z < 2; z++)
    {
        HTHEME t = OpenThemeData(w, k[i].c); if (!t) { printf("no %s\n", k[i].n); break; } int cx = z ? 60 : 17, cy = z ? 24 : 17; BOOL m = 9; HRESULT hr = GetThemeBool(t, k[i].p, k[i].s, TMT_MIRRORIMAGE, &m); if (!z) printf("%s: mirror image %08lx %d\n", k[i].n, hr, m);
        for (int r = 0; r < 2; r++) for (int o = 0; o < 4; o++) one(t, i, r, f[o], cx, cy, 0);
        for (int o = 0; o < 2; o++) one(t, i, 1, f[o], cx, cy, 1);
        CloseThemeData(t);
    }
    return 0;
}
