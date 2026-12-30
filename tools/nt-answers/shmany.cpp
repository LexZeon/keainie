// SPDX-License-Identifier: MIT
// 一口气开着两千张共享贴图（老的句柄、键控互斥、键控互斥加 NT 句柄），每张都在另一个设备里打开：都建得成吗、都开得了吗，这时还建得了有名字的事件吗。
// 浏览器一个标签页几百块画面、看图软件一屏缩略图，都是一块一张。
#include <windows.h>
#include <d3d11_1.h>
#include <dxgi1_2.h>
#include <stdio.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "dxguid.lib")
static ID3D11Device *a, *b; static ID3D11DeviceContext *ca, *cb; typedef ID3D11Texture2D Tex;
static HRESULT device(ID3D11Device **d, ID3D11DeviceContext **x) { D3D_FEATURE_LEVEL l; HRESULT h = E_FAIL; for (int t = 0; t < 2 && h; t++) h = D3D11CreateDevice(0, t ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, d, &l, x); return h; }
int main(int argc, char **argv) {
    setvbuf(stdout, 0, _IONBF, 0); if (device(&a, &ca) || device(&b, &cb)) return 1; static Tex *t[3000], *o[3000]; UINT misc[] = { 2, 0x100, 0x900 };
    for (int k = 0; k < 3; k++) {
        int n = 0, opened = 0; HRESULT h = 0; for (; n < 2000; n++) { D3D11_TEXTURE2D_DESC q = { 16, 16, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, 8 | 32, 0, misc[k] }; t[n] = 0; h = a->CreateTexture2D(&q, 0, &t[n]); if (h) break; o[n] = 0; if (misc[k] & 0x800) { opened++; continue; } IDXGIResource *r; HANDLE s = 0; t[n]->QueryInterface(__uuidof(IDXGIResource), (void **)&r); r->GetSharedHandle(&s); r->Release(); if (!b->OpenSharedResource(s, __uuidof(Tex), (void **)&o[n])) opened++; }
        printf("misc %x: made %d, last %08lx, opened %d\n", misc[k], n, h, opened);
        HANDLE e = CreateEventA(0, 0, 0, sizeof(void *) == 8 ? "Local\\keainie.many" : "Local\\keainie32.many"); printf("event %d\n", !!e); if (e) CloseHandle(e);
        for (int i = 0; i < n; i++) { if (o[i]) o[i]->Release(); t[i]->Release(); } ca->ClearState(); ca->Flush(); cb->Flush(); Sleep(100);
    }
    return 0;
}
