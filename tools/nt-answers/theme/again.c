// SPDX-License-Identifier: MIT
/* 同一个部件画第二遍、第三遍，中间夹着别的状态、大小、部件、DPI，关了主题再开、换一种类再开，都得和头一遍一样；
   不同状态的不能画成一个样。画过的留着下回直接贴的，记错一样东西就会在这里露出来。
   x86_64-w64-mingw32-gcc -O1 again.c -luxtheme -lgdi32 -luser32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <uxtheme.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define W 100
#define H 60
enum { SIZES = 4, DPIS = 2 };
static const struct { const WCHAR *c; int p, states; } k[] = { { L"Button", 1, 5 }, { L"Button", 2, 8 }, { L"Button", 3, 12 }, { L"Button", 4, 2 }, { L"ComboBox", 1, 4 }, { L"ComboBox", 5, 4 }, { L"ComboBox", 6, 4 }, { L"Edit", 6, 4 }, { L"Edit", 1, 5 }, { L"Header", 1, 6 }, { L"ScrollBar", 1, 16 }, { L"ScrollBar", 3, 4 }, { L"Spin", 1, 4 }, { L"Tab", 1, 4 }, { L"ToolBar", 1, 6 }, { L"ToolBar", 4, 6 }, { L"TrackBar", 3, 5 }, { L"Progress", 5, 3 }, { L"Window", 18, 4 }, { L"Menu", 14, 4 }, { L"Explorer::TreeView", 1, 6 }, { L"Explorer::TreeView", 2, 2 } };
static const SIZE sizes[SIZES] = { { 75, 23 }, { 21, 21 }, { 40, 13 }, { 75, 14 } }; static const int dpis[DPIS] = { 96, 144 };
static DWORD *bits, *kept[22][16][SIZES][DPIS]; static HDC dc; static HTHEME (WINAPI *open_for)(HWND, LPCWSTR, UINT);
static void draw(HTHEME t, int i, int s, int z) { RECT r = { 10, 10, 10 + sizes[z].cx, 10 + sizes[z].cy }; for (int q = 0; q < W * H; q++) bits[q] = 0xff336699; DrawThemeBackground(t, dc, k[i].p, s + 1, &r, 0); GdiFlush(); }
/* 半透明的贴一回和画一回会差一点点取整，差 3 以内算一样 */
static int differ(const DWORD *a, const DWORD *b) { int n = 0; for (int q = 0; q < W * H; q++) for (int c = 0; c < 24; c += 8) if (abs((int)(a[q] >> c & 255) - (int)(b[q] >> c & 255)) > 3) { n++; break; } return n; }
int main(void)
{
    static const char *how[] = { "the second time", "the third time, backwards", "reopened each time", "every class open at once" };
    setvbuf(stdout, 0, _IONBF, 0); SetProcessDPIAware(); open_for = (void *)GetProcAddress(LoadLibraryA("uxtheme.dll"), "OpenThemeDataForDpi"); BITMAPINFO bi = { { sizeof(BITMAPINFOHEADER), W, -H, 1, 32 } }; dc = CreateCompatibleDC(0); SelectObject(dc, CreateDIBSection(0, &bi, 0, (void **)&bits, 0, 0));
    for (int g = 0; g < DPIS; g++) for (int i = 0; i < 22; i++) { HTHEME t = open_for(0, k[i].c, dpis[g]); for (int z = 0; z < SIZES; z++) for (int s = 0; s < k[i].states; s++) { draw(t, i, s, z); memcpy(kept[i][s][z][g] = malloc(W * H * 4), bits, W * H * 4); } CloseThemeData(t); }
    for (int round = 0; round < 4; round++)
    {
        HTHEME all[22][DPIS]; int bad = 0, worst = 0; char where[100] = ""; if (round == 3) for (int i = 0; i < 22; i++) for (int g = 0; g < DPIS; g++) all[i][g] = open_for(0, k[i].c, dpis[g]);
        for (int n = 0; n < 22 * 16 * SIZES * DPIS; n++)
        {   /* 2：DPI、大小、部件、状态挨个换着来；1：倒着 */
            int m = round == 1 ? 22 * 16 * SIZES * DPIS - 1 - n : n, i, s, z, g; if (round < 2) { s = m % 16; z = m / 16 % SIZES; i = m / 16 / SIZES % 22; g = m / 16 / SIZES / 22; } else { g = m % DPIS; i = m / DPIS % 22; z = m / DPIS / 22 % SIZES; s = m / DPIS / 22 / SIZES; }
            if (s >= k[i].states) continue;
            HTHEME t = round == 3 ? all[i][g] : open_for(0, k[i].c, dpis[g]); for (int twice = 0; twice < 2; twice++) { draw(t, i, s, z); int d = differ(bits, kept[i][s][z][g]); if (d) { bad++; if (d > worst) { worst = d; sprintf(where, "%ls %d state %d %ldx%ld at %d: %d dots", k[i].c, k[i].p, s + 1, sizes[z].cx, sizes[z].cy, dpis[g], d); } } } if (round != 3) CloseThemeData(t);
        }
        if (round == 3) for (int i = 0; i < 22; i++) for (int g = 0; g < DPIS; g++) CloseThemeData(all[i][g]);
        printf("%s: %s\n", how[round], bad ? "different" : "the same"); if (bad) printf("  %d, the worst %s\n", bad, where);
    }
    static const struct { int i, a, b; const char *n; } pairs[] = { { 0, 0, 2, "push button normal and pressed" }, { 0, 0, 3, "push button normal and disabled" }, { 2, 0, 4, "check box empty and checked" }, { 2, 4, 7, "check box checked and disabled" }, { 1, 0, 4, "radio button empty and checked" }, { 7, 0, 2, "edit border normal and focused" }, { 18, 0, 1, "close button normal and hot" }, { 21, 0, 1, "tree closed and open" } };
    for (int i = 0; i < 8; i++) printf("%s: %s\n", pairs[i].n, differ(kept[pairs[i].i][pairs[i].a][0][0], kept[pairs[i].i][pairs[i].b][0][0]) ? "not alike" : "alike");
    return 0;
}
