/* SPDX-License-Identifier: MIT
 * 贴图要得太大时怎么答：libplacebo（mpv）一开就拿两倍两倍的大小去试显卡能到多大。只核对、不真建（文档「CreateTexture2D」：
 * 最后一个参数给空的，参数行就答 S_FALSE） */
#define COBJMACROS
#include <stdio.h>
#include <initguid.h>
#include <d3d11.h>
static ID3D11Device *d;
static void flat(const char *how, UINT w, UINT h, UINT mips, UINT array, UINT samples, UINT misc) {
    D3D11_TEXTURE2D_DESC t = { w, h, mips, array, DXGI_FORMAT_R8_UNORM, { samples, 0 }, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE, 0, misc };
    if (samples > 1) t.BindFlags = D3D11_BIND_RENDER_TARGET;
    printf("二维 %s %ux%u 层%u 张%u：核对 %08lx", how, w, h, mips, array, (unsigned long)ID3D11Device_CreateTexture2D(d, &t, 0, 0));
    if (w > 16384 || h > 16384 || !w || !h || array > 2048 || !array) { ID3D11Texture2D *x = (void *)1; HRESULT r = ID3D11Device_CreateTexture2D(d, &t, 0, &x); printf(" 真建 %08lx %s", (unsigned long)r, x == (void *)1 ? "没碰" : x ? "有" : "空"); }
    printf("\n");
}
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0); D3D_FEATURE_LEVEL want = D3D_FEATURE_LEVEL_11_0, got;
    HRESULT r = D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, 0, &want, 1, D3D11_SDK_VERSION, &d, &got, 0);
    if (FAILED(r)) r = D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, 0, &want, 1, D3D11_SDK_VERSION, &d, &got, 0);
    if (FAILED(r)) { printf("没有设备 %08lx\n", (unsigned long)r); return 1; }
    flat("平常", 64, 64, 1, 1, 1, 0); flat("最大", 16384, 16384, 1, 1, 1, 0); flat("宽多一", 16385, 1, 1, 1, 1, 0); flat("高多一", 1, 16385, 1, 1, 1, 0); flat("两倍", 32768, 32768, 1, 1, 1, 0); flat("四倍", 65536, 65536, 1, 1, 1, 0);
    flat("宽是零", 0, 64, 1, 1, 1, 0); flat("高是零", 64, 0, 1, 1, 1, 0); flat("没有张", 64, 64, 1, 0, 1, 0); flat("张最多", 4, 4, 1, 2048, 1, 0); flat("张多一", 4, 4, 1, 2049, 1, 0);
    flat("层最多", 64, 64, 7, 1, 1, 0); flat("层多一", 64, 64, 8, 1, 1, 0); flat("层全要", 64, 64, 0, 1, 1, 0); flat("立方", 64, 64, 1, 6, 1, D3D11_RESOURCE_MISC_TEXTURECUBE); flat("立方差一张", 64, 64, 1, 5, 1, D3D11_RESOURCE_MISC_TEXTURECUBE); flat("立方不方", 64, 32, 1, 6, 1, D3D11_RESOURCE_MISC_TEXTURECUBE);
    const UINT one[] = { 1, 16384, 16385, 32768, 0 }, three[] = { 1, 2048, 2049, 4096, 0 };
    for (int i = 0; i < 5; i++) { D3D11_TEXTURE1D_DESC t = { one[i], 1, 1, DXGI_FORMAT_R8_UNORM, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE }; printf("一维 %u：核对 %08lx\n", one[i], (unsigned long)ID3D11Device_CreateTexture1D(d, &t, 0, 0)); }
    for (int i = 0; i < 5; i++) { D3D11_TEXTURE3D_DESC t = { three[i], 1, 1, 1, DXGI_FORMAT_R8_UNORM, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE }; printf("三维 %u：核对 %08lx", three[i], (unsigned long)ID3D11Device_CreateTexture3D(d, &t, 0, 0)); t.Width = 1; t.Depth = three[i]; printf(" 深 %08lx\n", (unsigned long)ID3D11Device_CreateTexture3D(d, &t, 0, 0)); }
    D3D11_TEXTURE2D_DESC t = { 64, 64, 1, 1, DXGI_FORMAT_R8_UNORM, { 1, 0 }, D3D11_USAGE_IMMUTABLE, D3D11_BIND_SHADER_RESOURCE }; printf("不变的没给内容 核对 %08lx\n", (unsigned long)ID3D11Device_CreateTexture2D(d, &t, 0, 0));
    printf("没给说明 二维 %08lx\n", (unsigned long)ID3D11Device_CreateTexture2D(d, 0, 0, 0)); return 0;
}
