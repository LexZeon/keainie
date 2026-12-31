// SPDX-License-Identifier: MIT
// 给处理器读写的「暂存」资源直接改内容（UpdateSubresource）、WriteToSubresource 那一对，以及 Direct2D 可读的位图能怎么映射。
#include <initguid.h>
#include <windows.h>
#include <initializer_list>
#include <d3d11_3.h>
#include <d2d1_1.h>
#include <stdio.h>
static ID3D11Device *dev; static ID3D11DeviceContext *imm;
static void show(const char *what, ID3D11Resource *r, UINT sub, int rows, int words)
{
    D3D11_MAPPED_SUBRESOURCE m = {}; HRESULT hr = imm->Map(r, sub, D3D11_MAP_READ, 0, &m); printf("  %s: %08lx", what, hr); if (!hr) { for (int y = 0; y < rows; y++) { printf(" |"); for (int x = 0; x < words; x++) printf(" %lx", ((DWORD *)((BYTE *)m.pData + y * m.RowPitch))[x]); } imm->Unmap(r, sub); } printf("\n");
}
int main()
{
    setvbuf(stdout, 0, _IONBF, 0); if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm);
    DWORD many[64], zero[64] = {}; for (int i = 0; i < 64; i++) many[i] = 0x100 + i;
    for (UINT cpu : {0x20000u, 0x10000u, 0x30000u})
    {
        printf("staging, cpu %x\n", cpu); D3D11_BUFFER_DESC bd = {32, D3D11_USAGE_STAGING, 0, cpu}; D3D11_SUBRESOURCE_DATA init = {zero, 16, 64}; ID3D11Buffer *b = 0, *rb = 0; dev->CreateBuffer(&bd, &init, &b); bd.CPUAccessFlags = 0x20000; dev->CreateBuffer(&bd, &init, &rb);
        imm->UpdateSubresource(b, 0, 0, many, 0, 0); imm->CopyResource(rb, b); show("buffer, whole", rb, 0, 1, 8); D3D11_BOX box = {8, 0, 0, 20, 1, 1}; imm->UpdateSubresource(b, 0, &box, many + 32, 0, 0); imm->CopyResource(rb, b); show("buffer, part", rb, 0, 1, 8);
        D3D11_TEXTURE2D_DESC td = {4, 4, 2, 2, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_STAGING, 0, cpu}; D3D11_SUBRESOURCE_DATA all[4] = {init, init, init, init}; ID3D11Texture2D *t = 0, *rt = 0; dev->CreateTexture2D(&td, all, &t); td.CPUAccessFlags = 0x20000; dev->CreateTexture2D(&td, all, &rt);
        imm->UpdateSubresource(t, 0, 0, many, 16, 0); imm->CopyResource(rt, t); show("texture, whole", rt, 0, 4, 4); box = {1, 1, 0, 3, 4, 1}; imm->UpdateSubresource(t, 2, &box, many + 16, 12, 0); imm->UpdateSubresource(t, 1, 0, many + 40, 8, 0); imm->CopyResource(rt, t); show("texture, part of another", rt, 2, 4, 4); show("texture, a smaller level", rt, 1, 2, 2);
        imm->UpdateSubresource(t, 4, 0, many, 16, 0); imm->UpdateSubresource(b, 1, 0, many, 0, 0); imm->CopyResource(rt, t); show("texture, no such one", rt, 0, 4, 4); td.Format = DXGI_FORMAT_BC1_UNORM; td.Width = td.Height = 8; td.MipLevels = td.ArraySize = 1; td.CPUAccessFlags = cpu; ID3D11Texture2D *c = 0, *rc = 0; dev->CreateTexture2D(&td, all, &c); td.CPUAccessFlags = 0x20000; dev->CreateTexture2D(&td, all, &rc);
        if (c) { imm->UpdateSubresource(c, 0, 0, many, 16, 0); box = {4, 0, 0, 8, 4, 1}; imm->UpdateSubresource(c, 0, &box, many + 24, 8, 0); imm->CopyResource(rc, c); show("blocks", rc, 0, 2, 4); } b->Release(); rb->Release(); t->Release(); rt->Release(); if (c) c->Release(); if (rc) rc->Release();
    }
    ID3D11Device3 *d3 = 0; dev->QueryInterface(__uuidof(ID3D11Device3), (void **)&d3); D3D11_FEATURE_DATA_D3D11_OPTIONS1 o1 = {}; D3D11_FEATURE_DATA_D3D11_OPTIONS2 o2 = {}; dev->CheckFeatureSupport(D3D11_FEATURE_D3D11_OPTIONS1, &o1, sizeof o1); dev->CheckFeatureSupport(D3D11_FEATURE_D3D11_OPTIONS2, &o2, sizeof o2);
    printf("map on default: buffers %d textures %d, swizzle %d, three %d\n", o1.MapOnDefaultBuffers, o2.MapOnDefaultTextures, o2.StandardSwizzle, !!d3);
    for (UINT cpu : {0u, 0x30000u}) { D3D11_TEXTURE2D_DESC td = {4, 4, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE, cpu}; ID3D11Texture2D *t = 0; HRESULT hr = dev->CreateTexture2D(&td, 0, &t); printf("default, cpu %x: %08lx\n", cpu, hr); if (t && d3 && cpu) { DWORD back[16] = {}; D3D11_MAPPED_SUBRESOURCE m; hr = imm->Map(t, 0, D3D11_MAP_READ_WRITE, 0, 0); printf("  map with no place %08lx", hr); d3->WriteToSubresource(t, 0, 0, many, 16, 0); d3->ReadFromSubresource(back, 16, 0, t, 0, 0); imm->Unmap(t, 0); printf(" read %lx %lx\n", back[0], back[15]); } if (t) t->Release(); }
    IDXGIDevice *gx; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&gx); ID2D1Factory1 *f; D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), 0, (void **)&f); ID2D1Device *d2; f->CreateDevice(gx, &d2); ID2D1DeviceContext *dc; d2->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc);
    D2D1_BITMAP_PROPERTIES1 p = {{DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, (D2D1_BITMAP_OPTIONS)6, 0}; ID2D1Bitmap1 *b = 0; D2D1_SIZE_U z = {4, 4}; HRESULT hr = dc->CreateBitmap(z, many, 16, &p, &b); printf("readable bitmap %08lx\n", hr);
    if (b) for (UINT way = 0; way < 9; way++) { D2D1_MAPPED_RECT r = {}; hr = b->Map((D2D1_MAP_OPTIONS)way, &r); printf("  way %u: %08lx %d", way, hr, !!r.bits); if (!hr) { printf(" %lx", *(DWORD *)r.bits); hr = b->Unmap(); printf(" back %08lx", hr); } printf("\n"); }
    if (b) { hr = b->CopyFromMemory(0, many + 32, 16); D2D1_MAPPED_RECT r = {}; HRESULT h2 = b->Map(D2D1_MAP_OPTIONS_READ, &r); printf("  copy into it %08lx, then %08lx %lx\n", hr, h2, h2 ? 0 : *(DWORD *)r.bits); }
    printf("done\n"); return 0;
}
