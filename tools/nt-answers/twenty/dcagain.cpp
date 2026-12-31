/* SPDX-License-Identifier: LGPL-2.1-or-later */
/* 合成目标提交以后马上放掉、马上在同一个窗口上再建：一回也不该说「已经有了」。
 * 出处：微软文档 IDCompositionDevice::CreateTargetForHwnd、DCOMPOSITION_ERROR_WINDOW_ALREADY_COMPOSED。 */
#include <initguid.h>
#include <stdio.h>
#include <windows.h>
#include <d3d11.h>
#include <dxgi.h>
#include <dcomp.h>

int main(void)
{
    HWND w;
    ID3D11Device *gpu = NULL;
    IDXGIDevice *dx = NULL;
    IDCompositionDevice *d = NULL;
    IDCompositionVisual *v = NULL;
    IDCompositionSurface *s = NULL;
    HRESULT hr;
    int i, k, busy = 0, other = 0, both = 0;
    ULONG left = 0;

    CoInitialize(NULL);
    w = CreateWindowExA(0, "static", "x", WS_POPUP | WS_VISIBLE, 0, 0, 300, 200, NULL, NULL, NULL, NULL);
    hr = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &gpu, NULL, NULL);
    if (FAILED(hr)) hr = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_WARP, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &gpu, NULL, NULL);
    printf("gpu %08lx\n", (unsigned long)hr);
    if (FAILED(hr)) return 1;
    gpu->QueryInterface(IID_IDXGIDevice, (void **)&dx);
    hr = DCompositionCreateDevice(dx, __uuidof(IDCompositionDevice), (void **)&d);
    printf("device %08lx\n", (unsigned long)hr);
    if (FAILED(hr)) return 1;
    d->CreateVisual(&v);
    hr = d->CreateSurface(300, 200, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED, &s);
    printf("surface %08lx\n", (unsigned long)hr);
    v->SetContent(s);
    for (i = 0; i < 200; i++)
    {
        IDCompositionTarget *t = NULL, *again = NULL;
        hr = d->CreateTargetForHwnd(w, TRUE, &t);
        if (hr == (HRESULT)0x88980800) busy++;
        else if (FAILED(hr)) other++;
        if (!t) continue;
        if (SUCCEEDED(d->CreateTargetForHwnd(w, TRUE, &again))) { both++; if (again) again->Release(); }
        t->SetRoot(v);
        d->Commit();
        for (k = 0; k < i % 5; k++) SwitchToThread();
        left += t->Release();
    }
    printf("busy %d, failed another way %d, two at once %d, left %lu\n", busy, other, both, left);
    return 0;
}
