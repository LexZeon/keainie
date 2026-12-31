// SPDX-License-Identifier: MIT
// SetPrimitiveBlend 收到不认的值，画完时报不报错
#include <windows.h>
#include <initializer_list>
#include <stdio.h>
#include <d3d11.h>
#include <d2d1_1.h>
int main()
{
    setvbuf(stdout, NULL, _IONBF, 0);
    ID3D11Device *g = 0; IDXGIDevice *x = 0; ID2D1Factory1 *f = 0; ID2D1Device *d = 0; ID2D1DeviceContext *dc = 0; ID2D1Bitmap1 *b = 0;
    D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &g, 0, 0); g->QueryInterface(&x);
    D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), 0, (void **)&f); f->CreateDevice(x, &d); d->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc);
    D2D1_BITMAP_PROPERTIES1 p = { { DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED }, 96, 96, D2D1_BITMAP_OPTIONS_TARGET, 0 };
    D2D1_SIZE_U s = { 8, 8 }; dc->CreateBitmap(s, 0, 0, &p, &b); dc->SetTarget(b);
    printf("flush with nothing begun %08lx\n", dc->Flush());
    for (int v : { 0, 1, 2, 3, 4, 5, 77, -1 })
    {
        dc->SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER); dc->BeginDraw(); dc->Clear(0); dc->SetPrimitiveBlend((D2D1_PRIMITIVE_BLEND)v);
        HRESULT a = dc->Flush(); HRESULT e = dc->EndDraw(); printf("%d: gives %d, flush %08lx, end %08lx\n", v, dc->GetPrimitiveBlend(), a, e);
    }
    printf("done\n"); return 0;
}
