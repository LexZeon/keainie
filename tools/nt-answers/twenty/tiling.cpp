// SPDX-License-Identifier: MIT
// D3D11 设备上两个没有公开文档的接口，WinUI 3 的合成线程每画一帧都用。号码、第几格、参数的样子是 tools/why 看程序怎么叫看到的。
// 真 Windows 上第 6 格是「旧内容不要了，接下来只画这一块」，第 8 格是「接下来整张都画」，第 7 格是「这张不要了」。说过以后别处是什么没有准数，这里只看该在的在不在。
#include <initguid.h>
#include <windows.h>
#include <d3d11_4.h>
#include <stdio.h>
static const GUID ONE = {0xf13ebcd1, 0x672c, 0x4f8b, {0xa6, 0x31, 0x95, 0x39, 0xca, 0x74, 0x8d, 0x71}}, TWO = {0x26c5dc23, 0xe49c, 0x4b0a, {0x8f, 0x79, 0xe7, 0xb1, 0xac, 0x80, 0x4d, 0x32}};
#define SLOT(u, k, ...) ((HRESULT(__stdcall *)(void *, __VA_ARGS__))(*(void ***)(u))[k])
static ID3D11Device *dev; static ID3D11DeviceContext *imm;
static void paint(const char *what, ID3D11Texture2D *t, float v, RECT in)
{
    ID3D11RenderTargetView *r = 0; dev->CreateRenderTargetView(t, 0, &r); ID3D11DeviceContext1 *one = 0; imm->QueryInterface(__uuidof(ID3D11DeviceContext1), (void **)&one); float z[4] = {v, v, v, v}; one->ClearView(r, z, &in, 1); one->Release(); r->Release();
    D3D11_TEXTURE2D_DESC d; t->GetDesc(&d); d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; ID3D11Texture2D *s; dev->CreateTexture2D(&d, 0, &s); imm->CopyResource(s, t); D3D11_MAPPED_SUBRESOURCE m = {}; imm->Map(s, 0, D3D11_MAP_READ, 0, &m); int wrong = 0; BYTE want = (BYTE)(v * 255 + .5f);
    for (int y = in.top; y < in.bottom; y++) for (int x = in.left; x < in.right; x++) wrong += ((BYTE *)m.pData)[y * m.RowPitch + x * 4] != want; imm->Unmap(s, 0); s->Release(); printf("  %s: %d wrong\n", what, wrong);
}
int main()
{
    setvbuf(stdout, 0, _IONBF, 0); if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm);
    IUnknown *one = 0, *two = 0, *a = 0, *b = 0, *c = 0; HRESULT h1 = dev->QueryInterface(ONE, (void **)&one), h2 = dev->QueryInterface(TWO, (void **)&two); printf("%08lx %08lx\n", h1, h2); if (!one || !two) return 0;
    dev->QueryInterface(IID_IUnknown, (void **)&a); one->QueryInterface(IID_IUnknown, (void **)&b); two->QueryInterface(IID_IUnknown, (void **)&c); printf("one object %d %d, next to each other %d\n", a == b, a == c, (int)(((char *)two - (char *)one) / (int)sizeof(void *)));
    DWORD x[16]; for (auto &v : x) v = 0xcccccccc; x[0] = 0; HRESULT hr = SLOT(one, 3, DWORD *)(one, x); printf("command 0: %08lx, then %lx, after it %s\n", hr, x[1], x[2] == 0xcccccccc ? "untouched" : "written");
    for (auto &v : x) v = 0xcccccccc; hr = ((HRESULT(__stdcall *)(void *))(*(void ***)two)[3])(two); printf("place 3: %08lx %s\n", hr, x[0] == 0xcccccccc ? "untouched" : "written");
    D3D11_TEXTURE2D_DESC d = {64, 32, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE}; ID3D11Texture2D *t = 0; dev->CreateTexture2D(&d, 0, &t); RECT part = {4, 2, 20, 10}, all = {0, 0, 64, 32}, far_ = {30, 4, 40, 12};
    paint("before", t, 1.f, all); for (int i = 0; i < 3; i++) { hr = SLOT(two, 6, ID3D11Texture2D *, RECT)(two, t, i & 1 ? far_ : part); printf("place 6: %08lx\n", hr); paint("painted there", t, .2f + i * .2f, i & 1 ? far_ : part); hr = SLOT(two, 7, ID3D11Texture2D *)(two, t); printf("place 7: %08lx\n", hr); hr = SLOT(two, 8, ID3D11Texture2D *)(two, t); printf("place 8: %08lx\n", hr); paint("painted all over", t, 1.f - i * .2f, all); }
    printf("device %08lx\ndone\n", dev->GetDeviceRemovedReason()); return 0;
}
