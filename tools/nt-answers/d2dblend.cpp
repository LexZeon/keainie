/* SPDX-License-Identifier: LGPL-2.1-or-later
 * Learn「Blend effect」二十六种混合各取一点：不透明的两种颜色、半透明的两种颜色。
 * 输入零是底，输入一是盖在上面的。答案在 d2dblend/windows-2025.txt。 */
#include <windows.h>
#include <initguid.h>
#include <d3d11.h>
#include <d2d1_1.h>
#include <d2d1effects.h>
#include <stdio.h>
#include <string.h>

static ID2D1DeviceContext *dc;
static ID3D11Device *gpu;
static ID3D11DeviceContext *ctx;

static ID2D1Image *flood(const float *color, ID2D1Effect **e)
{
    ID2D1Image *out = NULL;
    dc->CreateEffect(CLSID_D2D1Flood, e);
    (*e)->SetValue(0, D2D1_PROPERTY_TYPE_VECTOR4, (const BYTE *)color, 16);
    (*e)->GetOutput(&out);
    return out;
}

int main(void)
{
    static const float colors[2][2][4] = {{{200/255.f,100/255.f,50/255.f,1},{.95f,.9f,.3f,1}},{{.6f,.3f,.1f,.7f},{.1f,.2f,.4f,.5f}}};
    ID3D11Texture2D *target, *read;
    D3D11_TEXTURE2D_DESC desc = {8,8,1,1,DXGI_FORMAT_B8G8R8A8_UNORM,{1,0},D3D11_USAGE_DEFAULT,D3D11_BIND_RENDER_TARGET,0,0};
    IDXGIDevice *dxgi;
    IDXGISurface *surface;
    ID2D1Factory1 *factory;
    ID2D1Device *device;
    ID2D1Bitmap1 *bitmap;
    HRESULT hr;
    UINT32 mode;
    int set;
    hr = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &gpu, NULL, &ctx);
    if (FAILED(hr)) hr = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_WARP, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &gpu, NULL, &ctx);
    if (FAILED(hr)) { printf("没有显卡 %08lx\n", hr); return 0; }
    gpu->CreateTexture2D(&desc, NULL, &target);
    desc.Usage = D3D11_USAGE_STAGING; desc.BindFlags = 0; desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    gpu->CreateTexture2D(&desc, NULL, &read);
    gpu->QueryInterface(IID_IDXGIDevice, (void **)&dxgi);
    D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, IID_ID2D1Factory1, NULL, (void **)&factory);
    factory->CreateDevice(dxgi, &device);
    device->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc);
    target->QueryInterface(IID_IDXGISurface, (void **)&surface);
    dc->CreateBitmapFromDxgiSurface(surface, NULL, &bitmap);
    dc->SetTarget((ID2D1Image *)bitmap);
    for (set = 0; set < 2; ++set) for (mode = 0; mode < 26; ++mode)
    {
        D2D1_COLOR_F clear = {0,0,0,0};
        D3D11_MAPPED_SUBRESOURCE map;
        ID2D1Effect *under, *over, *blend;
        ID2D1Image *a = flood(colors[set][0], &under), *b = flood(colors[set][1], &over), *out = NULL;
        dc->CreateEffect(CLSID_D2D1Blend, &blend);
        blend->SetValue(0, D2D1_PROPERTY_TYPE_ENUM, (const BYTE *)&mode, 4);
        blend->SetInput(0, a);
        blend->SetInput(1, b);
        blend->GetOutput(&out);
        dc->BeginDraw();
        dc->Clear(&clear);
        dc->DrawImage(out, NULL, NULL, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
        hr = dc->EndDraw();
        ctx->CopyResource((ID3D11Resource *)read, (ID3D11Resource *)target);
        if (SUCCEEDED(ctx->Map((ID3D11Resource *)read, 0, D3D11_MAP_READ, 0, &map)))
        {
            printf("%s %u\t%08lx %08x\n", set ? "half" : "solid", mode, hr, ((UINT *)((BYTE *)map.pData + 4*map.RowPitch))[4]);
            ctx->Unmap((ID3D11Resource *)read, 0);
        }
        a->Release(); b->Release(); out->Release();
        under->Release(); over->Release(); blend->Release();
    }
    puts("END");
    return 0;
}
