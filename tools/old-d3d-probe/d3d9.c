// SPDX-License-Identifier: MIT
#define COBJMACROS
#include <windows.h>
#include <d3d9.h>
#include <stdio.h>
void d3d9(HWND w, int wait) {
    IDirect3D9 *d = Direct3DCreate9(D3D_SDK_VERSION); printf("d3d9=%d\n", !!d); if (!d) return;
    D3DPRESENT_PARAMETERS p = {0}; p.Windowed = 1; p.SwapEffect = D3DSWAPEFFECT_DISCARD; p.BackBufferFormat = D3DFMT_X8R8G8B8; p.Flags = D3DPRESENTFLAG_LOCKABLE_BACKBUFFER;
    IDirect3DDevice9 *v = 0; HRESULT h = IDirect3D9_CreateDevice(d, 0, D3DDEVTYPE_HAL, w, D3DCREATE_HARDWARE_VERTEXPROCESSING, &p, &v); printf("d3d9_device=%08lx\n", h); if (h) return;
    for (int i = 0; i < wait * 20 + 1; i++) {
        IDirect3DDevice9_Clear(v, 0, 0, D3DCLEAR_TARGET, 0xff206040, 1, 0); IDirect3DSurface9 *b = 0; IDirect3DDevice9_GetBackBuffer(v, 0, 0, 0, &b); HDC dc = 0; h = IDirect3DSurface9_GetDC(b, &dc);
        if (!i) printf("d3d9_getdc=%08lx\n", h);
        if (!h) { RECT r = {40, 40, 200, 100}; HBRUSH q = CreateSolidBrush(0x0080ff); FillRect(dc, &r, q); DeleteObject(q); TextOutA(dc, 50, 60, "D3D9 GetDC", 10); if (!i) printf("d3d9_dc_pixel=%06lx %06lx\n", GetPixel(dc, 45, 45), GetPixel(dc, 5, 5)); IDirect3DSurface9_ReleaseDC(b, dc); }
        IDirect3DSurface9_Release(b); h = IDirect3DDevice9_Present(v, 0, 0, 0, 0); MSG q; while (PeekMessageA(&q, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&q);
    }
    printf("d3d9_present=%08lx\n", h);
    D3DPRESENT_PARAMETERS f = {0}; f.SwapEffect = D3DSWAPEFFECT_DISCARD; f.BackBufferFormat = D3DFMT_X8R8G8B8; f.BackBufferWidth = 640; f.BackBufferHeight = 480; f.Windowed = 1; printf("d3d9_reset=%08lx\n", IDirect3DDevice9_Reset(v, &f));
    D3DCAPS9 c; IDirect3DDevice9_GetDeviceCaps(v, &c); printf("d3d9_vs=%lx ps=%lx tex=%lu mem_ok=%d\n", c.VertexShaderVersion & 0xffff, c.PixelShaderVersion & 0xffff, c.MaxTextureWidth, IDirect3DDevice9_GetAvailableTextureMem(v) > 100 << 20);
    HRESULT ms = IDirect3D9_CheckDeviceMultiSampleType(d, 0, D3DDEVTYPE_HAL, D3DFMT_X8R8G8B8, 1, D3DMULTISAMPLE_4_SAMPLES, 0); printf("d3d9_msaa4=%08lx dxt1=%08lx dxt5=%08lx\n", ms,
        IDirect3D9_CheckDeviceFormat(d, 0, D3DDEVTYPE_HAL, D3DFMT_X8R8G8B8, 0, D3DRTYPE_TEXTURE, D3DFMT_DXT1), IDirect3D9_CheckDeviceFormat(d, 0, D3DDEVTYPE_HAL, D3DFMT_X8R8G8B8, 0, D3DRTYPE_TEXTURE, D3DFMT_DXT5));
}
