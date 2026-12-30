// SPDX-License-Identifier: MIT
// 哪种格式能配哪种用途建二维贴图（文档「ID3D11Device::CreateTexture2D」「D3D11_BIND_FLAG」）：
// 一种格式一行：不带用途、当贴图、当画布、当深度、随便写，各答什么。
// 压缩格式不能当画布：硬当画布清零，显卡会写到别人的内存上，这个程序后面的活全都不画了（shfmt 偶尔停住就是它）。
#include <windows.h>
#include <d3d11.h>
#include <stdio.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxguid.lib")
#pragma comment(lib, "uuid.lib")
int main() {
    ID3D11Device *d = 0; ID3D11DeviceContext *c; D3D_FEATURE_LEVEL l; HRESULT h = E_FAIL; setvbuf(stdout, 0, _IONBF, 0);
    for (int t = 0; t < 2 && h; t++) h = D3D11CreateDevice(0, t ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &d, &l, &c);
    if (h) { printf("no device %08lx\n", (unsigned long)h); return 1; }
    UINT binds[] = { 0, D3D11_BIND_SHADER_RESOURCE, D3D11_BIND_RENDER_TARGET, D3D11_BIND_DEPTH_STENCIL, D3D11_BIND_UNORDERED_ACCESS };
    for (int f = 1; f <= 115; f++) {
        printf("format %d:", f);
        for (UINT b : binds) { D3D11_TEXTURE2D_DESC q = { 64, 64, 1, 1, (DXGI_FORMAT)f, { 1, 0 }, D3D11_USAGE_DEFAULT, b, 0, 0 }; ID3D11Texture2D *t = 0; h = d->CreateTexture2D(&q, 0, &t); printf(" %08lx", (unsigned long)h); if (t) t->Release(); }
        printf("\n");
    }
    return 0;
}
