// SPDX-License-Identifier: MIT
// Learn「ID2D1DeviceContext5」「ID2D1ColorContext1」。mingw 的头文件里这两个接口只有 C++ 写法，
// 这里按公开的方法次序数格子叫。编：-ld2d1 -ld3d11 -ldxguid -lole32
// 问三种来源的上下文能读回哪些信息，不打印配置内容。
#define COBJMACROS
#include <stdio.h>
#include <initguid.h>
#include <d2d1_3.h>
#include <d3d11.h>

#define SLOT(o, n, ret, ...) ((ret (WINAPI *)(void *, ##__VA_ARGS__))(*(void ***)(o))[n])

static void describe(const char *key, UINT index, HRESULT hr, ID2D1ColorContext1 *context)
{
    D2D1_SIMPLE_COLOR_PROFILE profile = {0};
    printf("%s/%u\t%08lx",key,index,hr);
    if (SUCCEEDED(hr) && context)
    {
        hr = SLOT(context,9,HRESULT,D2D1_SIMPLE_COLOR_PROFILE *)(context,&profile);
        printf(" type=%u space=%u dxgi=%u icc=%u simple=%08lx",SLOT(context,7,UINT)(context),
                SLOT(context,4,UINT)(context),SLOT(context,8,UINT)(context),
                !!SLOT(context,5,UINT)(context),hr);
        if (SUCCEEDED(hr))
            printf(" %g %g %g %g %g %g %g %g %u",profile.redPrimary.x,profile.redPrimary.y,
                    profile.greenPrimary.x,profile.greenPrimary.y,profile.bluePrimary.x,profile.bluePrimary.y,
                    profile.whitePointXZ.x,profile.whitePointXZ.y,profile.gamma);
        IUnknown_Release((IUnknown *)context);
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
    if (SUCCEEDED(hr)) hr=IUnknown_QueryInterface((IUnknown *)dc,&IID_ID2D1DeviceContext5,(void **)&dc5);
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
                hr=IUnknown_QueryInterface((IUnknown *)base,&IID_ID2D1ColorContext1,(void **)&c);
                IUnknown_Release((IUnknown *)base);
            }
            describe("icc",i,hr,c);
        }
        for (UINT i=0;i<3;i++)
        {
            ID2D1ColorContext1 *c=NULL;
            D2D1_SIMPLE_COLOR_PROFILE p={{.64f,.33f},{.30f,.60f},{.15f,.06f},{.95047f,1.08883f},i};
            hr=SLOT(dc5,118,HRESULT,const D2D1_SIMPLE_COLOR_PROFILE *,ID2D1ColorContext1 **)(dc5,&p,&c);
            describe("simple",i,hr,c);
        }
        for (UINT i=0;i<25;i++)
        {
            ID2D1ColorContext1 *c=NULL;
            hr=SLOT(dc5,117,HRESULT,UINT,ID2D1ColorContext1 **)(dc5,i,&c);
            describe("dxgi",i,hr,c);
        }
        IUnknown_Release((IUnknown *)dc5);
    }
    if (dc) IUnknown_Release((IUnknown *)dc);
    if (device) IUnknown_Release((IUnknown *)device);
    if (factory) IUnknown_Release((IUnknown *)factory);
    if (dx) IDXGIDevice_Release(dx);
    if (d3) ID3D11Device_Release(d3);
    CoUninitialize();
    return 0;
}
