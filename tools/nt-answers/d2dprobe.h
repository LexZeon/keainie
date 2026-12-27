// SPDX-License-Identifier: MIT
// Learn「Direct2D and Direct3D Interoperation」：同一个 DXGI 设备，不建交换链或窗口。
#pragma once
#define COBJMACROS
#include <windows.h>
#include <d3d11.h>
#include <initguid.h>
#include <d2d1_1.h>
#include <d2d1effects.h>
#include <d2d1effects_1.h>
#include <d2d1effects_2.h>
#include <stdio.h>

#define CALL(p,m,...) ((p)->lpVtbl->m((p), ##__VA_ARGS__))
#define DROP(p) do { if (p) IUnknown_Release((IUnknown *)(p)); } while (0)

// MinGW 的 C 接口只前置声明了这两个类型。按 Learn 的 ID2D1Properties、
// ID2D1Effect 补共同的前缀；子属性只能调到 GetSubProperties。
typedef struct ID2D1Image ID2D1Image;
struct FXMethods {
    IUnknownVtbl base;
    UINT (WINAPI *GetPropertyCount)(ID2D1Effect *);
    HRESULT (WINAPI *GetPropertyName)(ID2D1Effect *,UINT,WCHAR *,UINT);
    UINT (WINAPI *GetPropertyNameLength)(ID2D1Effect *,UINT);
    D2D1_PROPERTY_TYPE (WINAPI *GetType)(ID2D1Effect *,UINT);
    UINT (WINAPI *GetPropertyIndex)(ID2D1Effect *,PCWSTR);
    HRESULT (WINAPI *SetValueByName)(ID2D1Effect *,PCWSTR,D2D1_PROPERTY_TYPE,const BYTE *,UINT);
    HRESULT (WINAPI *SetValue)(ID2D1Effect *,UINT,D2D1_PROPERTY_TYPE,const BYTE *,UINT);
    HRESULT (WINAPI *GetValueByName)(ID2D1Effect *,PCWSTR,D2D1_PROPERTY_TYPE,BYTE *,UINT);
    HRESULT (WINAPI *GetValue)(ID2D1Effect *,UINT,D2D1_PROPERTY_TYPE,BYTE *,UINT);
    UINT (WINAPI *GetValueSize)(ID2D1Effect *,UINT);
    HRESULT (WINAPI *GetSubProperties)(ID2D1Effect *,UINT,ID2D1Properties **);
    void (WINAPI *SetInput)(ID2D1Effect *,UINT,ID2D1Image *,BOOL);
    HRESULT (WINAPI *SetInputCount)(ID2D1Effect *,UINT);
    void (WINAPI *GetInput)(ID2D1Effect *,UINT,ID2D1Image **);
    UINT (WINAPI *GetInputCount)(ID2D1Effect *);
    void (WINAPI *GetOutput)(ID2D1Effect *,ID2D1Image **);
};
struct ID2D1Effect { const struct FXMethods *lpVtbl; };

static ID2D1Factory1 *factory;
static ID2D1DeviceContext *dc;
static HRESULT init;

static BOOL start(void) {
    ID3D11Device *dev = NULL;
    IDXGIDevice *dx = NULL;
    ID2D1Device *d2 = NULL;
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    init = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    HRESULT hr = init;
    if (SUCCEEDED(hr)) hr = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED,
                                             &IID_ID2D1Factory1,NULL,(void **)&factory);
    printf("device/factory\t%08lx\n",hr);
    if (SUCCEEDED(hr)) {
        hr = D3D11CreateDevice(NULL,D3D_DRIVER_TYPE_HARDWARE,NULL,D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                               NULL,0,D3D11_SDK_VERSION,&dev,NULL,NULL);
        printf("device/hardware\t%08lx\n",hr);
        if (FAILED(hr)) {
            hr = D3D11CreateDevice(NULL,D3D_DRIVER_TYPE_WARP,NULL,D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                                   NULL,0,D3D11_SDK_VERSION,&dev,NULL,NULL);
            printf("device/warp\t%08lx\n",hr);
        }
    }
    if (SUCCEEDED(hr)) hr = ID3D11Device_QueryInterface(dev,&IID_IDXGIDevice,(void **)&dx);
    if (SUCCEEDED(hr)) hr = CALL(factory,CreateDevice,dx,&d2);
    if (SUCCEEDED(hr)) hr = CALL(d2,CreateDeviceContext,D2D1_DEVICE_CONTEXT_OPTIONS_NONE,&dc);
    printf("device/context\t%08lx\n",hr);
    DROP(d2);
    DROP(dx);
    DROP(dev);
    return SUCCEEDED(hr) && dc;
}

static int finish(void) {
    DROP(dc);
    DROP(factory);
    if (SUCCEEDED(init)) CoUninitialize();
    puts("END");
    return 0;
}
