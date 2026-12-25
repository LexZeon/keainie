// SPDX-License-Identifier: MIT
// 编译：i686-w64-mingw32-gcc -O1 -static ddraw8.c -lddraw -ldxguid -lgdi32 -luser32
// 8 位色的 DirectDraw，老游戏的用法：窗口里（离屏的 8 位表面带调色板，拷到屏幕）、独占全屏 640x480x8（换画面、改调色板）。
// 参数 w 只跑窗口的、f 只跑全屏的；第二个参数是全屏画面留几秒。依据：文档「IDirectDraw7」「IDirectDrawPalette」「Palette types」
#define INITGUID
#include <windows.h>
#include <ddraw.h>
#include <stdio.h>
#include <stdlib.h>
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b) { return DefWindowProcA(w, m, a, b); }
static void pump(int ms) { DWORD t = GetTickCount(); do { MSG m; while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m); Sleep(5); } while (GetTickCount() - t < (DWORD)ms); }
static PALETTEENTRY colors[256];
static HRESULT hr;
#define SAY(name, call) (hr = (call), printf("%s=%08lx\n", name, hr))
// 竖条：第 x 列写第 x*256/宽 号颜色；上半和下半倒过来，看得出上下反没反
static void stripes(IDirectDrawSurface7 *s, const char *name) {
    DDSURFACEDESC2 d = { sizeof d }; hr = IDirectDrawSurface7_Lock(s, 0, &d, DDLOCK_WAIT, 0);
    printf("%s=%08lx bits=%lu size=%lux%lu pitch_ok=%d pal8=%d\n", name, hr, d.ddpfPixelFormat.dwRGBBitCount, d.dwWidth, d.dwHeight, d.lPitch >= (LONG)d.dwWidth, !!(d.ddpfPixelFormat.dwFlags & DDPF_PALETTEINDEXED8));
    if (hr) return;
    for (DWORD y = 0; y < d.dwHeight; y++) for (DWORD x = 0; x < d.dwWidth; x++) { BYTE v = x * 256 / d.dwWidth; ((BYTE *)d.lpSurface)[y * d.lPitch + x] = y < d.dwHeight / 2 ? v : 255 - v; }
    IDirectDrawSurface7_Unlock(s, 0);
}
static unsigned at32(IDirectDrawSurface7 *s, int x, int y) {
    DDSURFACEDESC2 d = { sizeof d }; if (IDirectDrawSurface7_Lock(s, 0, &d, DDLOCK_WAIT | DDLOCK_READONLY, 0)) return 0xbad;
    unsigned v = d.ddpfPixelFormat.dwRGBBitCount == 8 ? ((BYTE *)d.lpSurface)[y * d.lPitch + x] : *(unsigned *)((BYTE *)d.lpSurface + y * d.lPitch + x * 4) & 0xffffff;
    IDirectDrawSurface7_Unlock(s, 0); return v;
}
static void windowed(IDirectDraw7 *dd, HWND w) {
    IDirectDrawSurface7 *small = 0, *wide = 0; IDirectDrawPalette *pal = 0, *got = 0; DDSURFACEDESC2 d = { sizeof d }; PALETTEENTRY back[4] = {{0}}; DWORD caps = 0;
    SAY("w_level", IDirectDraw7_SetCooperativeLevel(dd, w, DDSCL_NORMAL));
    d.dwFlags = DDSD_CAPS | DDSD_WIDTH | DDSD_HEIGHT | DDSD_PIXELFORMAT; d.dwWidth = 256; d.dwHeight = 64; d.ddsCaps.dwCaps = DDSCAPS_OFFSCREENPLAIN | DDSCAPS_SYSTEMMEMORY;
    d.ddpfPixelFormat.dwSize = sizeof d.ddpfPixelFormat; d.ddpfPixelFormat.dwFlags = DDPF_RGB | DDPF_PALETTEINDEXED8; d.ddpfPixelFormat.dwRGBBitCount = 8;
    SAY("w_surface8", IDirectDraw7_CreateSurface(dd, &d, &small, 0)); if (hr) return;
    d.ddpfPixelFormat.dwFlags = DDPF_RGB; d.ddpfPixelFormat.dwRGBBitCount = 32; d.ddpfPixelFormat.dwRBitMask = 0xff0000; d.ddpfPixelFormat.dwGBitMask = 0xff00; d.ddpfPixelFormat.dwBBitMask = 0xff;
    SAY("w_surface32", IDirectDraw7_CreateSurface(dd, &d, &wide, 0)); if (hr) return;
    SAY("w_no_palette", IDirectDrawSurface7_GetPalette(small, &got));
    SAY("w_palette", IDirectDraw7_CreatePalette(dd, DDPCAPS_8BIT | DDPCAPS_ALLOW256 | DDPCAPS_INITIALIZE, colors, &pal, 0)); if (hr) return;
    IDirectDrawPalette_GetCaps(pal, &caps); IDirectDrawPalette_GetEntries(pal, 0, 10, 4, back); printf("w_palette_caps=%lx entry10=%02x%02x%02x flags=%x\n", caps, back[0].peRed, back[0].peGreen, back[0].peBlue, back[0].peFlags);
    SAY("w_set_palette", IDirectDrawSurface7_SetPalette(small, pal)); SAY("w_palette_on_32", IDirectDrawSurface7_SetPalette(wide, pal));
    stripes(small, "w_lock");
    HDC a, b; SAY("w_getdc8", IDirectDrawSurface7_GetDC(small, &a)); if (!hr) { printf("w_dc8_pixel=%06lx %06lx\n", GetPixel(a, 10, 3), GetPixel(a, 10, 60));
        RGBQUAD q[2] = {{0}}; printf("w_dc8_table=%u %02x%02x%02x\n", GetDIBColorTable(a, 200, 2, q), q[0].rgbRed, q[0].rgbGreen, q[0].rgbBlue);
        if (!IDirectDrawSurface7_GetDC(wide, &b)) { printf("w_bitblt=%d\n", BitBlt(b, 0, 0, 256, 64, a, 0, 0, SRCCOPY)); IDirectDrawSurface7_ReleaseDC(wide, b); } IDirectDrawSurface7_ReleaseDC(small, a); }
    printf("w_converted=%06x %06x %06x\n", at32(wide, 10, 3), at32(wide, 200, 3), at32(wide, 200, 60));
    DDBLTFX fx = { sizeof fx }; fx.dwFillColor = 77; SAY("w_fill", IDirectDrawSurface7_Blt(small, 0, 0, 0, DDBLT_COLORFILL | DDBLT_WAIT, &fx)); printf("w_filled=%x\n", at32(small, 9, 9));
    IDirectDrawSurface7_Release(small); IDirectDrawSurface7_Release(wide); printf("w_palette_left=%lu\n", IDirectDrawPalette_Release(pal));
}
static HRESULT WINAPI mode(DDSURFACEDESC2 *d, void *p) { if (d->dwWidth == 640 && d->dwHeight == 480 && d->ddpfPixelFormat.dwRGBBitCount == 8) *(int *)p |= 1; if (d->ddpfPixelFormat.dwRGBBitCount == 32) *(int *)p |= 2; return DDENUMRET_OK; }
static void full(IDirectDraw7 *dd, HWND w, int seconds) {
    IDirectDrawSurface7 *front = 0, *back = 0; IDirectDrawPalette *pal = 0; DDSURFACEDESC2 d = { sizeof d }; int modes = 0;
    IDirectDraw7_EnumDisplayModes(dd, 0, 0, &modes, mode); printf("f_modes=%d\n", modes);
    SAY("f_level", IDirectDraw7_SetCooperativeLevel(dd, w, DDSCL_EXCLUSIVE | DDSCL_FULLSCREEN));
    SAY("f_mode", IDirectDraw7_SetDisplayMode(dd, 640, 480, 8, 0, 0)); if (hr) return;
    IDirectDraw7_GetDisplayMode(dd, &d); printf("f_now=%lux%lux%lu metrics=%dx%d\n", d.dwWidth, d.dwHeight, d.ddpfPixelFormat.dwRGBBitCount, GetSystemMetrics(0), GetSystemMetrics(1));
    HDC s = GetDC(0); printf("f_dc_bits=%d palette=%d size=%d\n", GetDeviceCaps(s, BITSPIXEL), !!(GetDeviceCaps(s, RASTERCAPS) & RC_PALETTE), GetDeviceCaps(s, SIZEPALETTE)); ReleaseDC(0, s);
    memset(&d, 0, sizeof d); d.dwSize = sizeof d; d.dwFlags = DDSD_CAPS | DDSD_BACKBUFFERCOUNT; d.dwBackBufferCount = 1; d.ddsCaps.dwCaps = DDSCAPS_PRIMARYSURFACE | DDSCAPS_FLIP | DDSCAPS_COMPLEX;
    SAY("f_primary", IDirectDraw7_CreateSurface(dd, &d, &front, 0)); if (hr) goto out;
    DDSCAPS2 c = { DDSCAPS_BACKBUFFER }; SAY("f_back", IDirectDrawSurface7_GetAttachedSurface(front, &c, &back)); if (hr) goto out;
    SAY("f_palette", IDirectDraw7_CreatePalette(dd, DDPCAPS_8BIT | DDPCAPS_ALLOW256, colors, &pal, 0)); SAY("f_set_palette", IDirectDrawSurface7_SetPalette(front, pal));
    stripes(back, "f_lock"); SAY("f_flip", IDirectDrawSurface7_Flip(front, 0, DDFLIP_WAIT)); pump(200);
    printf("f_front=%x %x\n", at32(front, 25, 10), at32(front, 25, 470)); printf("f_begin\n"); pump(seconds * 1000);
    // 老游戏受伤变红、过关淡出：只改调色板，不重画
    PALETTEENTRY red[256]; for (int i = 0; i < 256; i++) { red[i] = colors[i]; red[i].peRed = 255; }
    SAY("f_entries", IDirectDrawPalette_SetEntries(pal, 0, 0, 256, red)); printf("f_red\n"); pump(200 + seconds * 1000);
    stripes(back, "f_lock2"); SAY("f_flip2", IDirectDrawSurface7_Flip(front, 0, DDFLIP_WAIT));
out:
    if (front) IDirectDrawSurface7_Release(front);
    if (pal) IDirectDrawPalette_Release(pal);
    SAY("f_restore", IDirectDraw7_RestoreDisplayMode(dd)); SAY("f_normal", IDirectDraw7_SetCooperativeLevel(dd, w, DDSCL_NORMAL)); pump(100);
    s = GetDC(0); printf("f_after_bits=%d\n", GetDeviceCaps(s, BITSPIXEL)); ReleaseDC(0, s);
}
int main(int argc, char **argv) {
    char what = argc > 1 ? argv[1][0] : 'a'; int seconds = argc > 2 ? atoi(argv[2]) : 0; setvbuf(stdout, 0, _IONBF, 0);
    for (int i = 0; i < 256; i++) { colors[i].peRed = i; colors[i].peGreen = 255 - i; colors[i].peBlue = i < 128 ? 0 : 200; }
    WNDCLASSA c = {0, proc, 0, 0, GetModuleHandleA(0), 0, 0, 0, 0, "dd8"}; RegisterClassA(&c); HWND w = CreateWindowA("dd8", "dd8", WS_POPUP | WS_VISIBLE, 0, 0, 300, 200, 0, 0, c.hInstance, 0);
    IDirectDraw7 *dd = 0; SAY("create", DirectDrawCreateEx(0, (void **)&dd, &IID_IDirectDraw7, 0)); if (hr) return 1;
    if (what != 'f') windowed(dd, w);
    if (what != 'w') full(dd, w, seconds);
    IDirectDraw7_Release(dd); printf("done\n"); return 0;
}
