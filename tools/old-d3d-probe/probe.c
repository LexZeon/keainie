// SPDX-License-Identifier: MIT
// 编译（mingw 没有 64 位的 d3d8 导入库，只编 32 位）：i686-w64-mingw32-gcc -O1 -static probe.c d3d8.c d3d9.c -lddraw -ld3d8 -ld3d9 -ldxguid -lgdi32 -luser32
// 用法：probe.exe [a 全部 / d DirectDraw 和 D3D7 / 8 / 9] [停几秒给人看]
// 老游戏用的几套画法：DirectDraw（主画面、离屏、Blt、GetDC、锁住写像素）、D3D7、D3D8、D3D9 的 GetDC。带秒数时停着给人看
#define COBJMACROS
#define DIRECTDRAW_VERSION 0x0700
#include <windows.h>
#include <initguid.h>
#include <ddraw.h>
#include <d3d.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b) { return DefWindowProcA(w, m, a, b); }
static void pump(void) { MSG m; while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); }
static HWND window(const char *name, int x, int y) {
    HWND w = CreateWindowA("old", name, WS_OVERLAPPEDWINDOW | WS_VISIBLE, x, y, 336, 279, 0, 0, GetModuleHandleA(0), 0); pump(); return w;
}
static DWORD at(IDirectDrawSurface7 *s, int x, int y) {
    DDSURFACEDESC2 d = {sizeof d}; if (IDirectDrawSurface7_Lock(s, 0, &d, DDLOCK_WAIT | DDLOCK_READONLY, 0)) return 0xdeadbeef;
    DWORD v = *(DWORD *)((char *)d.lpSurface + y * d.lPitch + x * 4) & 0xffffff; IDirectDrawSurface7_Unlock(s, 0); return v;
}
static void ddraw(int wait) {
    HWND w = window("ddraw", 20, 20); IDirectDraw7 *dd = 0;
    HRESULT h = DirectDrawCreateEx(0, (void **)&dd, &IID_IDirectDraw7, 0); printf("dd_create=%08lx\n", h); if (h) return;
    printf("dd_level=%08lx\n", IDirectDraw7_SetCooperativeLevel(dd, w, DDSCL_NORMAL));
    DDCAPS hal = {sizeof hal}; IDirectDraw7_GetCaps(dd, &hal, 0); printf("dd_blt_cap=%d\n", !!(hal.dwCaps & DDCAPS_BLT));
    DDSURFACEDESC2 d = {sizeof d}; d.dwFlags = DDSD_CAPS; d.ddsCaps.dwCaps = DDSCAPS_PRIMARYSURFACE;
    IDirectDrawSurface7 *front = 0, *back = 0; printf("dd_primary=%08lx\n", IDirectDraw7_CreateSurface(dd, &d, &front, 0));
    d.dwFlags = DDSD_CAPS | DDSD_WIDTH | DDSD_HEIGHT; d.ddsCaps.dwCaps = DDSCAPS_OFFSCREENPLAIN | DDSCAPS_3DDEVICE; d.dwWidth = 320; d.dwHeight = 240;
    printf("dd_back=%08lx\n", IDirectDraw7_CreateSurface(dd, &d, &back, 0)); if (!front || !back) return;
    IDirectDrawClipper *c = 0; IDirectDraw7_CreateClipper(dd, 0, &c, 0); IDirectDrawClipper_SetHWnd(c, 0, w); printf("dd_clipper=%08lx\n", IDirectDrawSurface7_SetClipper(front, c));
    DDBLTFX fx = {sizeof fx}; fx.dwFillColor = 0x336699; h = IDirectDrawSurface7_Blt(back, 0, 0, 0, DDBLT_COLORFILL | DDBLT_WAIT, &fx); printf("dd_fill=%08lx pixel=%06lx\n", h, at(back, 5, 5));
    DDSURFACEDESC2 l = {sizeof l}; h = IDirectDrawSurface7_Lock(back, 0, &l, DDLOCK_WAIT, 0); printf("dd_lock=%08lx bits=%lu\n", h, l.ddpfPixelFormat.dwRGBBitCount);
    if (!h) { for (int y = 100; y < 140; y++) for (int x = 100; x < 200; x++) *(DWORD *)((char *)l.lpSurface + y * l.lPitch + x * 4) = 0xff8000; IDirectDrawSurface7_Unlock(back, 0); }
    HDC dc = 0; h = IDirectDrawSurface7_GetDC(back, &dc); printf("dd_getdc=%08lx\n", h);
    if (!h) { SetBkColor(dc, 0x00ffff); TextOutA(dc, 20, 20, "DirectDraw GetDC", 16); printf("dd_dc_pixel=%06lx\n", GetPixel(dc, 150, 120)); printf("dd_release=%08lx\n", IDirectDrawSurface7_ReleaseDC(back, dc)); }
    IDirect3D7 *d3 = 0; IDirect3DDevice7 *dev = 0; printf("d3d7=%08lx\n", IDirectDraw7_QueryInterface(dd, &IID_IDirect3D7, (void **)&d3));
    if (d3) { h = IDirect3D7_CreateDevice(d3, &IID_IDirect3DHALDevice, back, &dev); printf("d3d7_device=%08lx\n", h); }
    if (dev) {
        D3DVIEWPORT7 v = {0, 0, 320, 240, 0, 1}; IDirect3DDevice7_SetViewport(dev, &v);
        D3DTLVERTEX t[3] = {{{220}, {40}, {0}, {1}, {0xffff0000}}, {{300}, {200}, {0}, {1}, {0xff00ff00}}, {{140}, {200}, {0}, {1}, {0xff0000ff}}};
        IDirect3DDevice7_BeginScene(dev); IDirect3DDevice7_SetRenderState(dev, D3DRENDERSTATE_LIGHTING, 0); IDirect3DDevice7_SetRenderState(dev, D3DRENDERSTATE_CULLMODE, D3DCULL_NONE);
        h = IDirect3DDevice7_DrawPrimitive(dev, D3DPT_TRIANGLELIST, D3DFVF_TLVERTEX, t, 3, 0); IDirect3DDevice7_EndScene(dev); printf("d3d7_draw=%08lx near_red=%d\n", h, (at(back, 220, 46) >> 16) > 0xe0);
    }
    RECT r; GetClientRect(w, &r); MapWindowPoints(w, 0, (POINT *)&r, 2);
    for (int i = 0; i < wait * 20 + 1; i++) { h = IDirectDrawSurface7_Blt(front, &r, back, 0, DDBLT_WAIT, 0); pump(); Sleep(wait ? 50 : 0); }
    printf("dd_show=%08lx\n", h);
    HDC s = GetDC(w); printf("info_window_pixel=%06lx\n", GetPixel(s, 150, 120)); ReleaseDC(w, s);
}
void d3d8(HWND, int); void d3d9(HWND, int);
int main(int argc, char **argv) {
    int wait = argc > 2 ? atoi(argv[2]) : 0; const char *which = argc > 1 ? argv[1] : "all"; setvbuf(stdout, 0, _IONBF, 0);
    WNDCLASSA c = {0, proc, 0, 0, GetModuleHandleA(0), 0, LoadCursorA(0, (char *)IDC_ARROW), 0, 0, "old"}; RegisterClassA(&c);
    if (*which == 'a' || *which == 'd') ddraw(wait);
    if (*which == 'a' || *which == '8') d3d8(window("d3d8", 380, 20), wait);
    if (*which == 'a' || *which == '9') d3d9(window("d3d9", 740, 20), wait);
    printf("done\n"); return 0;
}
