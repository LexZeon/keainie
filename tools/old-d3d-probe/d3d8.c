// SPDX-License-Identifier: MIT
#define COBJMACROS
#include <windows.h>
#include <d3d8.h>
#include <stdio.h>
void d3d8(HWND w, int wait) {
    IDirect3D8 *d = Direct3DCreate8(D3D_SDK_VERSION); printf("d3d8=%d\n", !!d); if (!d) return;
    D3DADAPTER_IDENTIFIER8 id; IDirect3D8_GetAdapterIdentifier(d, 0, 0, &id); printf("info_d3d8_name=%s\n", id.Description);
    D3DDISPLAYMODE m; IDirect3D8_GetAdapterDisplayMode(d, 0, &m);
    D3DPRESENT_PARAMETERS p = {0}; p.Windowed = 1; p.SwapEffect = D3DSWAPEFFECT_DISCARD; p.BackBufferFormat = m.Format; p.EnableAutoDepthStencil = 1; p.AutoDepthStencilFormat = D3DFMT_D24S8;
    IDirect3DDevice8 *v = 0; HRESULT h = IDirect3D8_CreateDevice(d, 0, D3DDEVTYPE_HAL, w, D3DCREATE_HARDWARE_VERTEXPROCESSING, &p, &v); printf("d3d8_device=%08lx\n", h); if (h) return;
    struct { float x, y, z, r; DWORD c; } t[3] = {{160, 30, .5f, 1, 0xffff0000}, {290, 210, .5f, 1, 0xff00ff00}, {30, 210, .5f, 1, 0xff0000ff}};
    for (int i = 0; i < wait * 20 + 1; i++) {
        IDirect3DDevice8_Clear(v, 0, 0, D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER, 0xff402060, 1, 0); IDirect3DDevice8_BeginScene(v);
        IDirect3DDevice8_SetRenderState(v, D3DRS_CULLMODE, D3DCULL_NONE); IDirect3DDevice8_SetRenderState(v, D3DRS_LIGHTING, 0);
        IDirect3DDevice8_SetVertexShader(v, D3DFVF_XYZRHW | D3DFVF_DIFFUSE); h = IDirect3DDevice8_DrawPrimitiveUP(v, D3DPT_TRIANGLELIST, 1, t, sizeof t[0]); IDirect3DDevice8_EndScene(v);
        if (!i) { IDirect3DSurface8 *b = 0, *c = 0; IDirect3DDevice8_GetBackBuffer(v, 0, 0, &b); D3DSURFACE_DESC s; IDirect3DSurface8_GetDesc(b, &s);
            IDirect3DDevice8_CreateImageSurface(v, s.Width, s.Height, s.Format, &c); HRESULT k = IDirect3DDevice8_CopyRects(v, b, 0, 0, c, 0); D3DLOCKED_RECT r = {0}; IDirect3DSurface8_LockRect(c, &r, 0, D3DLOCK_READONLY);
            if (r.pBits) printf("d3d8_draw=%08lx copy=%08lx corner=%06lx\n", h, k, *(DWORD *)((char *)r.pBits + 2 * r.Pitch + 8) & 0xffffff); }
        h = IDirect3DDevice8_Present(v, 0, 0, 0, 0); MSG q; while (PeekMessageA(&q, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&q);
    }
    printf("d3d8_present=%08lx\n", h);
}
