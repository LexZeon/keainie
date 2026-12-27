// SPDX-License-Identifier: MIT
// Learn「ID2D1DeviceContext5」「ID2D1ColorContext1」。用 Wine 公开 IDL 生成的 C 接口。
// 问三种来源的上下文能读回哪些信息，不打印配置内容。
#define COBJMACROS
#include <stdio.h>
#include <initguid.h>
#include <d2d1_3.h>
#include <d3d11.h>

static void describe(const char *key, UINT index, HRESULT hr, ID2D1ColorContext1 *context)
{
    D2D1_SIMPLE_COLOR_PROFILE profile = {0};
    printf("%s/%u\t%08lx",key,index,hr);
    if (SUCCEEDED(hr) && context)
    {
        hr = ID2D1ColorContext1_GetSimpleColorProfile(context,&profile);
        printf(" type=%u space=%u dxgi=%u icc=%u simple=%08lx",ID2D1ColorContext1_GetColorContextType(context),
                ID2D1ColorContext1_GetColorSpace(context),ID2D1ColorContext1_GetDXGIColorSpace(context),
                !!ID2D1ColorContext1_GetProfileSize(context),hr);
        if (SUCCEEDED(hr))
            printf(" %g %g %g %g %g %g %g %g %u",profile.redPrimary.x,profile.redPrimary.y,
                    profile.greenPrimary.x,profile.greenPrimary.y,profile.bluePrimary.x,profile.bluePrimary.y,
                    profile.whitePointXZ.x,profile.whitePointXZ.y,profile.gamma);
        ID2D1ColorContext1_Release(context);
    }
    puts("");
}

int main(void)
{
    ID3D11Device *d3=NULL;
    IDXGIDevice *dx=NULL;
    ID2D1Factory1 *factory=NULL;
    ID2D1Device *device=NULL;
    ID2D1DeviceContext *dc=NULL;
    ID2D1DeviceContext5 *dc5=NULL;
    HRESULT hr;
    CoInitializeEx(NULL,COINIT_MULTITHREADED);
    for (UINT i=0;i<2;i++)
    {
        hr=D3D11CreateDevice(NULL,i?D3D_DRIVER_TYPE_WARP:D3D_DRIVER_TYPE_HARDWARE,NULL,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,NULL,0,D3D11_SDK_VERSION,&d3,NULL,NULL);
        if (SUCCEEDED(hr)) break;
    }
    if (SUCCEEDED(hr)) hr=ID3D11Device_QueryInterface(d3,&IID_IDXGIDevice,(void **)&dx);
    if (SUCCEEDED(hr)) hr=D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED,&IID_ID2D1Factory1,NULL,(void **)&factory);
    if (SUCCEEDED(hr)) hr=ID2D1Factory1_CreateDevice(factory,dx,&device);
    if (SUCCEEDED(hr)) hr=ID2D1Device_CreateDeviceContext(device,0,&dc);
    if (SUCCEEDED(hr)) hr=ID2D1DeviceContext_QueryInterface(dc,&IID_ID2D1DeviceContext5,(void **)&dc5);
    printf("dc5\t%08lx\n",hr);
    if (dc5)
    {
        for (UINT i=0;i<2;i++)
        {
            ID2D1ColorContext *base=NULL;
            ID2D1ColorContext1 *c=NULL;
            hr=ID2D1DeviceContext_CreateColorContext(dc,i?D2D1_COLOR_SPACE_SCRGB:D2D1_COLOR_SPACE_SRGB,NULL,0,&base);
            if (SUCCEEDED(hr))
            {
                hr=ID2D1ColorContext_QueryInterface(base,&IID_ID2D1ColorContext1,(void **)&c);
                ID2D1ColorContext_Release(base);
            }
            describe("icc",i,hr,c);
        }
        for (UINT i=0;i<3;i++)
        {
            ID2D1ColorContext1 *c=NULL;
            D2D1_SIMPLE_COLOR_PROFILE p={{.64f,.33f},{.30f,.60f},{.15f,.06f},{.95047f,1.08883f},i};
            hr=ID2D1DeviceContext5_CreateColorContextFromSimpleColorProfile(dc5,&p,&c);
            describe("simple",i,hr,c);
        }
        for (UINT i=0;i<25;i++)
        {
            ID2D1ColorContext1 *c=NULL;
            hr=ID2D1DeviceContext5_CreateColorContextFromDxgiColorSpace(dc5,i,&c);
            describe("dxgi",i,hr,c);
        }
        ID2D1DeviceContext5_Release(dc5);
    }
    if (dc) ID2D1DeviceContext_Release(dc);
    if (device) ID2D1Device_Release(device);
    if (factory) ID2D1Factory1_Release(factory);
    if (dx) IDXGIDevice_Release(dx);
    if (d3) ID3D11Device_Release(d3);
    CoUninitialize();
    puts("END");
    return 0;
}
