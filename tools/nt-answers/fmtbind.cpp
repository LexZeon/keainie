// SPDX-License-Identifier: MIT
// 哪种格式能配哪种用途建二维贴图（文档「ID3D11Device::CreateTexture2D」「D3D11_BIND_FLAG」）：
// 一种格式一行：不带用途、当贴图、当画布、当深度、随便写，各答什么。
//   shapes：一维、三维、多重采样、立方、多层的，再加几种用途一起要的。Metal 建不了的它不答错，直接停掉整个程序，所以要先问清。
// 压缩格式不能当画布：硬当画布清零，显卡会写到别人的内存上，这个程序后面的活全都不画了（shfmt 偶尔停住就是它）。
#include <windows.h>
#include <d3d11.h>
#include <stdio.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxguid.lib")
#pragma comment(lib, "uuid.lib")
static int shapes(ID3D11Device *d) {
    const char *names[] = { "1d", "3d", "multisampled", "cube", "mips" };
    for (int k = 0; k < 5; k++) for (int f = 1; f <= 99; f++) {
        printf("%s %d:", names[k], f);
        const UINT binds[] = { 0, 8, 32, 64, 128, 8 | 32, 8 | 64, 8 | 128, 8 | 32 | 128 };
        for (UINT b : binds) {
            HRESULT h; IUnknown *t = 0;
            if (k == 0) { D3D11_TEXTURE1D_DESC q = { 64, 1, 1, (DXGI_FORMAT)f, D3D11_USAGE_DEFAULT, b, 0, 0 }; h = d->CreateTexture1D(&q, 0, (ID3D11Texture1D **)&t); }
            else if (k == 1) { D3D11_TEXTURE3D_DESC q = { 16, 16, 4, 1, (DXGI_FORMAT)f, D3D11_USAGE_DEFAULT, b, 0, 0 }; h = d->CreateTexture3D(&q, 0, (ID3D11Texture3D **)&t); }
            else { D3D11_TEXTURE2D_DESC q = { 64, 64, k == 4 ? 0u : 1u, k == 3 ? 6u : 1u, (DXGI_FORMAT)f, { k == 2 ? 4u : 1u, 0 }, D3D11_USAGE_DEFAULT, b, 0, k == 3 ? (UINT)D3D11_RESOURCE_MISC_TEXTURECUBE : 0u }; h = d->CreateTexture2D(&q, 0, (ID3D11Texture2D **)&t); }
            if (h == S_OK) printf(" ok"); else if (h == E_INVALIDARG) printf(" no"); else printf(" %08lx", (unsigned long)h);
            if (t) t->Release();
        }
        printf("\n");
    }
    return 0;
}
int main(int argc, char **) {
    ID3D11Device *d = 0; ID3D11DeviceContext *c; D3D_FEATURE_LEVEL l; HRESULT h = E_FAIL; setvbuf(stdout, 0, _IONBF, 0);
    for (int t = 0; t < 2 && h; t++) h = D3D11CreateDevice(0, t ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &d, &l, &c);
    if (h) { printf("no device %08lx\n", (unsigned long)h); return 1; }
    if (argc > 1) return shapes(d);
    UINT binds[] = { 0, D3D11_BIND_SHADER_RESOURCE, D3D11_BIND_RENDER_TARGET, D3D11_BIND_DEPTH_STENCIL, D3D11_BIND_UNORDERED_ACCESS };
    for (int f = 1; f <= 115; f++) {
        printf("format %d:", f);
        for (UINT b : binds) { D3D11_TEXTURE2D_DESC q = { 64, 64, 1, 1, (DXGI_FORMAT)f, { 1, 0 }, D3D11_USAGE_DEFAULT, b, 0, 0 }; ID3D11Texture2D *t = 0; h = d->CreateTexture2D(&q, 0, &t); printf(" %08lx", (unsigned long)h); if (t) t->Release(); }
        printf("\n");
    }
    return 0;
}
