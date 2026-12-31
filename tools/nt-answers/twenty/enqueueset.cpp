/* 问 IDXGIDevice2::EnqueueSetEvent（公开文档）：什么时候响、句柄不对怎么答；旁边对照 ID3D11DeviceContext3::Flush1。
 * SPDX-License-Identifier: MIT */
#define INITGUID
#define NOMINMAX
#include <windows.h>
#include <d3d11_4.h>
#include <dxgi1_3.h>
#include <stdio.h>

static ID3D11Device *device; static ID3D11DeviceContext *context; static IDXGIDevice2 *dxgi;
static ID3D11Texture2D *paint, *back; static ID3D11RenderTargetView *view;

static const char *rang(HANDLE h, DWORD ms) { return WaitForSingleObject(h, ms) == WAIT_OBJECT_0 ? "rang" : "quiet"; }

static bool work(float red)   /* 画一百遍，再抄出来 */
{
    float c[4] = { red, 0, 0, 1 };
    for (int i = 0; i < 100; i++) { c[1] = i / 200.0f; context->ClearRenderTargetView(view, c); }
    context->CopyResource(back, paint); return true;
}

static int now(void)   /* 不等就看：抄出来的到了没有 */
{
    D3D11_MAPPED_SUBRESOURCE m; HRESULT hr = context->Map(back, 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT, &m);
    if (hr == DXGI_ERROR_WAS_STILL_DRAWING) return -1;
    if (FAILED(hr)) return -2;
    int red = *(unsigned char *)m.pData; context->Unmap(back, 0); return red;
}

struct arg { HANDLE e; HRESULT hr; };
static DWORD WINAPI elsewhere(void *p) { struct arg *a = (struct arg *)p; a->hr = dxgi->EnqueueSetEvent(a->e); return 0; }
static ID3D11Fence *asked; static UINT64 at; static HRESULT got = 1;
static DWORD WINAPI waits(void *) { got = asked->SetEventOnCompletion(at, NULL); return 0; }

int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    HRESULT hr = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &device, NULL, &context);
    if (FAILED(hr)) hr = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_WARP, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &device, NULL, &context);
    if (FAILED(hr) || FAILED(device->QueryInterface(IID_IDXGIDevice2, (void **)&dxgi))) { printf("no device\n"); return 0; }
    D3D11_TEXTURE2D_DESC d = { 512, 512, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET, 0, 0 };
    device->CreateTexture2D(&d, NULL, &paint); device->CreateRenderTargetView(paint, NULL, &view);
    d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; device->CreateTexture2D(&d, NULL, &back);

    HANDLE manual = CreateEventW(NULL, TRUE, FALSE, NULL), once = CreateEventW(NULL, FALSE, FALSE, NULL), other = CreateMutexW(NULL, FALSE, NULL);
    printf("nothing drawn yet: %08lx", dxgi->EnqueueSetEvent(manual)); printf(" %s\n", rang(manual, 5000)); ResetEvent(manual);
    for (int i = 0; i < 3; i++) {
        work(i ? 0.0f : 1.0f); hr = dxgi->EnqueueSetEvent(manual); const char *r = rang(manual, 5000); int red = now();
        printf("after drawing: %08lx %s, the picture is %s\n", hr, r, red == (i ? 0 : 255) ? "there" : red == -1 ? "still being drawn" : "wrong"); ResetEvent(manual);
    }
    printf("not again by itself: %s\n", rang(manual, 200));
    work(1); hr = dxgi->EnqueueSetEvent(once); printf("one that resets itself: %08lx %s", hr, rang(once, 5000)); printf(" then %s\n", rang(once, 200));
    work(1); hr = dxgi->EnqueueSetEvent(manual); HRESULT h2 = dxgi->EnqueueSetEvent(once); printf("two at once: %08lx %08lx %s", hr, h2, rang(manual, 5000)); printf(" %s\n", rang(once, 5000)); ResetEvent(manual);
    hr = dxgi->EnqueueSetEvent(manual); printf("nothing new drawn: %08lx %s\n", hr, rang(manual, 5000)); ResetEvent(manual);
    { HANDLE copy; DuplicateHandle(GetCurrentProcess(), manual, GetCurrentProcess(), &copy, 0, FALSE, DUPLICATE_SAME_ACCESS); work(1); hr = dxgi->EnqueueSetEvent(copy); CloseHandle(copy);
      printf("the handle closed right after: %08lx %s\n", hr, rang(manual, 5000)); ResetEvent(manual); }
    { HANDLE weak; DuplicateHandle(GetCurrentProcess(), manual, GetCurrentProcess(), &weak, SYNCHRONIZE, FALSE, 0); hr = dxgi->EnqueueSetEvent(weak); printf("a handle only to wait on: %08lx %s\n", hr, rang(manual, 300)); ResetEvent(manual); }
    hr = dxgi->EnqueueSetEvent(NULL); printf("no handle: %08lx\n", hr);
    hr = dxgi->EnqueueSetEvent((HANDLE)0x7ffc); printf("no such handle: %08lx\n", hr);
    hr = dxgi->EnqueueSetEvent(other); printf("a mutex: %08lx\n", hr);
    printf("the device: %08lx\n", device->GetDeviceRemovedReason());
    ID3D11DeviceContext3 *three = NULL;
    if (SUCCEEDED(context->QueryInterface(IID_ID3D11DeviceContext3, (void **)&three))) {
        ResetEvent(manual); work(0); three->Flush1(D3D11_CONTEXT_TYPE_ALL, manual); const char *r = rang(manual, 5000); printf("Flush1: %s, the picture is %s\n", r, now() == 0 ? "there" : "not there"); ResetEvent(manual);
        three->Flush1(D3D11_CONTEXT_TYPE_ALL, manual); printf("Flush1, nothing new: %s\n", rang(manual, 5000)); ResetEvent(manual); three->Release();
    }
    { struct arg a = { manual, 0 }; work(1);
      HANDLE t = CreateThread(NULL, 0, elsewhere, &a, 0, NULL);
      WaitForSingleObject(t, 5000); printf("from another thread: %08lx %s\n", a.hr, rang(manual, 5000)); }
    ResetEvent(manual);
    ID3D11Device5 *five = NULL; ID3D11DeviceContext4 *four = NULL; ID3D11Fence *fence = NULL;
    if (FAILED(device->QueryInterface(IID_ID3D11Device5, (void **)&five)) || FAILED(context->QueryInterface(IID_ID3D11DeviceContext4, (void **)&four)) ||
        FAILED(five->CreateFence(0, D3D11_FENCE_FLAG_NONE, IID_ID3D11Fence, (void **)&fence))) { printf("no fence\n"); return 0; }
    UINT64 v = 0;
    hr = fence->SetEventOnCompletion(0, manual); printf("fence, already there: %08lx %s\n", hr, rang(manual, 5000)); ResetEvent(manual);
    hr = fence->SetEventOnCompletion(++v, manual); printf("fence, asked first: %08lx %s", hr, rang(manual, 100)); work(1); four->Signal(fence, v); context->Flush(); printf(" then %s", rang(manual, 5000)); printf(", the picture is %s\n", now() == 255 ? "there" : "not there"); ResetEvent(manual);
    { HANDLE copy; DuplicateHandle(GetCurrentProcess(), manual, GetCurrentProcess(), &copy, 0, FALSE, DUPLICATE_SAME_ACCESS); hr = fence->SetEventOnCompletion(++v, copy); CloseHandle(copy);
      work(1); four->Signal(fence, v); context->Flush(); printf("fence, the handle closed right after: %08lx %s\n", hr, rang(manual, 5000)); ResetEvent(manual); }
    { HANDLE weak; DuplicateHandle(GetCurrentProcess(), manual, GetCurrentProcess(), &weak, SYNCHRONIZE, FALSE, 0); hr = fence->SetEventOnCompletion(++v, weak); four->Signal(fence, v); context->Flush(); printf("fence, a handle only to wait on: %08lx %s\n", hr, rang(manual, 300)); ResetEvent(manual); }
    hr = fence->SetEventOnCompletion(v, (HANDLE)0x7ffc); printf("fence, no such handle, there: %08lx\n", hr);
    hr = fence->SetEventOnCompletion(v + 1, (HANDLE)0x7ffc); printf("fence, no such handle, not there: %08lx\n", hr);
    hr = fence->SetEventOnCompletion(v + 1, other); printf("fence, a mutex: %08lx\n", hr);
    hr = fence->SetEventOnCompletion(v, NULL); printf("fence, no handle, there: %08lx\n", hr);
    { asked = fence; at = v + 1;
      HANDLE t = CreateThread(NULL, 0, waits, NULL, 0, NULL);
      printf("fence, no handle, not there: %s", rang(t, 300)); four->Signal(fence, at); context->Flush(); printf(" then %s", rang(t, 5000)); printf(" %08lx\n", got); }
    three = NULL; context->QueryInterface(IID_ID3D11DeviceContext3, (void **)&three);
    { HANDLE copy; DuplicateHandle(GetCurrentProcess(), manual, GetCurrentProcess(), &copy, 0, FALSE, DUPLICATE_SAME_ACCESS); work(1); three->Flush1(D3D11_CONTEXT_TYPE_ALL, copy); CloseHandle(copy); printf("Flush1, the handle closed right after: %s\n", rang(manual, 5000)); ResetEvent(manual); }
    three->Flush1(D3D11_CONTEXT_TYPE_ALL, (HANDLE)0x7ffc); three->Flush1(D3D11_CONTEXT_TYPE_ALL, other); three->Flush1(D3D11_CONTEXT_TYPE_3D, manual); printf("Flush1, only the 3D part: %s\n", rang(manual, 5000));
    printf("the device: %08lx\n", device->GetDeviceRemovedReason());
    // 登记完马上把设备整个放掉：画过的、什么都没画的、栅栏没走到的
    ResetEvent(manual);
    for (int i = 0; i < 6; i++) {
        ID3D11Device *d2 = NULL; ID3D11DeviceContext *c2 = NULL; IDXGIDevice2 *g2 = NULL; ID3D11Device5 *d5 = NULL; ID3D11Fence *f2 = NULL; ID3D11Texture2D *p2 = NULL; ID3D11RenderTargetView *v2 = NULL;
        hr = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &d2, NULL, &c2);
        if (FAILED(hr)) D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_WARP, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &d2, NULL, &c2);
        d2->QueryInterface(IID_IDXGIDevice2, (void **)&g2); d2->QueryInterface(IID_ID3D11Device5, (void **)&d5); d5->CreateFence(0, D3D11_FENCE_FLAG_NONE, IID_ID3D11Fence, (void **)&f2);
        D3D11_TEXTURE2D_DESC td = { 512, 512, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET, 0, 0 };
        d2->CreateTexture2D(&td, NULL, &p2); d2->CreateRenderTargetView(p2, NULL, &v2);
        const float red[4] = { 1, 0, 0, 1 };
        if (i % 3 != 1) for (int k = 0; k < 20; k++) c2->ClearRenderTargetView(v2, red);
        hr = i % 3 == 2 ? f2->SetEventOnCompletion(9, manual) : g2->EnqueueSetEvent(manual);
        v2->Release(); p2->Release(); f2->Release(); d5->Release(); g2->Release(); ULONG c = c2->Release(), l = d2->Release();
        printf("let go right after %s: %08lx, %lu %lu left, %s\n", i % 3 == 2 ? "a fence" : i % 3 ? "nothing drawn" : "drawing", hr, c, l, rang(manual, i % 3 == 2 ? 300 : 5000)); ResetEvent(manual);
    }
    // 设备还在，只放掉栅栏
    { ID3D11Fence *f2 = NULL; five->CreateFence(0, D3D11_FENCE_FLAG_NONE, IID_ID3D11Fence, (void **)&f2); hr = f2->SetEventOnCompletion(9, manual); ULONG l = f2->Release(); context->Flush();
      printf("only the fence let go: %08lx, %lu left, %s\n", hr, l, rang(manual, 300)); }
    return 0;
}
