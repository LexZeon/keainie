// SPDX-License-Identifier: MIT
// 每一种 DXGI 格式：不共享的建得成，共享的是不是也建得成、另一个设备是不是也开得了（不带绑定、采样、当目标各一遍）；
// 几种一点一个到十六个字节的格式，各种宽高（单数的、一点宽的、最宽的）带着起始数据建，另一个设备读出来是不是一个字节都不差。
// 视频、贴图编辑、录屏拿来共享的格式什么都有。
#include <windows.h>
#include <d3d11_1.h>
#include <dxgi1_2.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "dxguid.lib")
typedef ID3D11Texture2D Tex;
static ID3D11Device *a, *b; static ID3D11DeviceContext *ca, *cb;
static HRESULT device(ID3D11Device **d, ID3D11DeviceContext **x) { D3D_FEATURE_LEVEL l; HRESULT h = E_FAIL; for (int t = 0; t < 2 && h; t++) h = D3D11CreateDevice(0, t ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, d, &l, x); return h; }
static HRESULT open(Tex *t, Tex **o) { IDXGIResource *r; HANDLE s = 0; t->QueryInterface(__uuidof(IDXGIResource), (void **)&r); r->GetSharedHandle(&s); r->Release(); return b->OpenSharedResource(s, __uuidof(Tex), (void **)o); }
int main() {
    setvbuf(stdout, 0, _IONBF, 0); if (device(&a, &ca) || device(&b, &cb)) { printf("no device\n"); return 1; }
    UINT binds[] = { 0, D3D11_BIND_SHADER_RESOURCE, D3D11_BIND_RENDER_TARGET };
    for (int f = 1; f <= 115; f++) {
        printf("format %d as well shared as not:", f);
        for (int k = 0; k < 3; k++) {
            D3D11_TEXTURE2D_DESC q = { 64, 64, 1, 1, (DXGI_FORMAT)f, { 1, 0 }, D3D11_USAGE_DEFAULT, binds[k], 0, 0 }; Tex *p = 0, *t = 0, *o = 0; HRESULT alone = a->CreateTexture2D(&q, 0, &p); q.MiscFlags = D3D11_RESOURCE_MISC_SHARED; HRESULT made = a->CreateTexture2D(&q, 0, &t), opened = t ? open(t, &o) : alone;
            printf(" %d", made == alone && opened == alone); if (o) o->Release(); if (t) t->Release(); if (p) p->Release();
        }
        printf("\n");
    }
    struct { int format, bytes; } kinds[] = { { 61, 1 }, { 49, 2 }, { 85, 2 }, { 28, 4 }, { 87, 4 }, { 67, 4 }, { 24, 4 }, { 10, 8 }, { 2, 16 } }; int wide[] = { 1, 2, 3, 5, 15, 17, 31, 33, 63, 65, 127, 255, 257, 1023, 1366, 16384 }, high[] = { 1, 2, 3, 17, 768 };
    for (auto &kind : kinds) {
        int right = 0, all = 0;
        for (int x : wide) for (int y : high) {
            if (x == 16384 && y > 17) continue;
            size_t row = (size_t)x * kind.bytes; unsigned char *p = (unsigned char *)malloc(row * y); for (size_t i = 0; i < row * y; i++) p[i] = (unsigned char)(rand() % 60 + 1); if (kind.format == 2) for (size_t i = 0; i + 4 <= row * y; i += 4) *(float *)(p + i) = (float)(rand() % 1000);
            D3D11_TEXTURE2D_DESC q = { (UINT)x, (UINT)y, 1, 1, (DXGI_FORMAT)kind.format, { 1, 0 }, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE, 0, D3D11_RESOURCE_MISC_SHARED }; D3D11_SUBRESOURCE_DATA in = { p, (UINT)row, 0 }; Tex *t = 0, *o = 0, *g = 0; all++;
            if (!a->CreateTexture2D(&q, &in, &t) && !open(t, &o)) {
                q.MiscFlags = q.BindFlags = 0; q.Usage = D3D11_USAGE_STAGING; q.CPUAccessFlags = D3D11_CPU_ACCESS_READ; b->CreateTexture2D(&q, 0, &g); cb->CopyResource(g, o); D3D11_MAPPED_SUBRESOURCE m; bool same = !cb->Map(g, 0, D3D11_MAP_READ, 0, &m); for (int j = 0; same && j < y; j++) same = !memcmp((char *)m.pData + j * m.RowPitch, p + j * row, row);
                cb->Unmap(g, 0); right += same;
            }
            if (g) g->Release(); if (o) o->Release(); if (t) t->Release(); free(p);
        }
        printf("format %d: %d sizes, %d right\n", kind.format, all, right);
    }
    return 0;
}
