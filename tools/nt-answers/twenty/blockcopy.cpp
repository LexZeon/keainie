// SPDX-License-Identifier: MIT
// 压缩格式的贴图和不压缩的互相抄（四个方向、整张和一块、出界）、命令表里套命令表、平铺资源那几个调用拿平常资源去叫（真 Windows 答错或当没看见）、IDXGIDevice::CreateSurface。
#include <initguid.h>
#include <windows.h>
#include <initializer_list>
#include <d3d11_3.h>
#include <d3dcompiler.h>
#include <stdio.h>
#include <string.h>
static ID3D11Device *dev; static ID3D11DeviceContext *imm;
static DWORD cells[4096];
static const char *kind(D3D11_USAGE u) { return u == D3D11_USAGE_STAGING ? "staging" : "default"; }
// 每一块（或每一个点）的头一个字是它的号。
static ID3D11Texture2D *texture(DXGI_FORMAT f, UINT size, UINT mips, D3D11_USAGE u, UINT words, bool block, bool fill)
{
    D3D11_TEXTURE2D_DESC d = {size, size, mips, 2, f, {1, 0}, u, u == D3D11_USAGE_STAGING ? 0u : (UINT)D3D11_BIND_SHADER_RESOURCE, u == D3D11_USAGE_STAGING ? 0x30000u : 0u};
    D3D11_SUBRESOURCE_DATA init[16]; ID3D11Texture2D *t = 0; DWORD *p = cells;
    memset(cells, 0, sizeof cells);
    for (UINT s = 0; s < 2 * mips; s++)
    {
        UINT w = size >> (s % mips); if (!w) w = 1; if (block) w = (w + 3) / 4;
        init[s] = {p, w * words * 4, w * w * words * 4};
        for (UINT i = 0; i < w * w; i++, p += words) if (fill) p[0] = 0x1000 * (s + 1) + i, p[words - 1] = p[0] ^ 0x500000;
    }
    HRESULT hr = dev->CreateTexture2D(&d, init, &t); if (hr) printf("texture %08lx\n", hr); return t;
}
static void show(ID3D11Texture2D *t, UINT words, bool block)
{
    D3D11_TEXTURE2D_DESC d; t->GetDesc(&d); ID3D11Texture2D *r = t; t->AddRef();
    if (d.Usage != D3D11_USAGE_STAGING) { r->Release(); d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = 0x30000; d.MiscFlags = 0; dev->CreateTexture2D(&d, 0, &r); imm->CopyResource(r, t); }
    for (UINT s = 0; s < 2 * d.MipLevels; s++)
    {
        UINT w = d.Width >> (s % d.MipLevels); if (!w) w = 1; if (block) w = (w + 3) / 4;
        D3D11_MAPPED_SUBRESOURCE m; bool any = false; HRESULT hr = imm->Map(r, s, D3D11_MAP_READ, 0, &m); if (hr) { printf(" map %08lx", hr); continue; }
        for (UINT y = 0; y < w; y++) for (UINT x = 0; x < w; x++)
        {
            DWORD *p = (DWORD *)((BYTE *)m.pData + y * m.RowPitch) + x * words; if (!p[0] && !p[words - 1]) continue;
            if (!any) printf(" [%u]", s); any = true; printf(" %u,%u=%lx%s", x, y, p[0], p[words - 1] == (p[0] ^ 0x500000) ? "" : "?");
        }
        imm->Unmap(r, s);
    }
    printf("\n"); r->Release();
}
struct one { const char *name; UINT to, x, y, from; bool whole; D3D11_BOX box; };
static void copies(bool from_blocks)
{
    static const one out[] = {{"whole", 0, 0, 0, 0, true}, {"whole at 2,1", 0, 2, 1, 0, true}, {"part", 0, 1, 1, 0, false, {4, 4, 0, 12, 16, 1}},
        {"level 1", 0, 0, 0, 1, true}, {"level 2", 0, 3, 3, 2, true}, {"level 3", 0, 3, 4, 3, true}, {"level 4", 0, 7, 7, 4, true}, {"second", 1, 0, 0, 5, true}, {"not on blocks", 0, 0, 0, 0, false, {2, 2, 0, 10, 10, 1}},
        {"half blocks", 0, 0, 0, 0, false, {0, 0, 0, 6, 6, 1}}, {"nothing", 0, 0, 0, 0, false, {4, 4, 0, 4, 8, 1}}, {"no such one", 9, 0, 0, 0, true}, {"from no such one", 0, 0, 0, 99, true}};
    static const one in[] = {{"four by four", 0, 0, 0, 0, false, {0, 0, 0, 4, 4, 1}}, {"part", 0, 4, 8, 0, false, {1, 1, 0, 3, 3, 1}}, {"last block", 0, 12, 12, 0, false, {5, 6, 0, 6, 7, 1}},
        {"level 1", 1, 0, 0, 0, false, {2, 2, 0, 4, 4, 1}}, {"level 2", 2, 0, 0, 0, false, {3, 3, 0, 4, 4, 1}}, {"level 3", 3, 0, 0, 0, false, {3, 4, 0, 4, 5, 1}},
        {"level 4", 4, 0, 0, 0, false, {4, 3, 0, 5, 4, 1}}, {"second", 5, 8, 4, 1, false, {0, 0, 0, 1, 2, 1}}, {"not on blocks", 0, 2, 2, 0, false, {0, 0, 0, 1, 1, 1}}, {"from no such one", 0, 0, 0, 99, true}};
    for (UINT words : {2u, 4u}) for (D3D11_USAGE a : {D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING}) for (D3D11_USAGE b : {D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING})
    {
        DXGI_FORMAT block = words == 2 ? DXGI_FORMAT_BC1_UNORM : DXGI_FORMAT_BC3_UNORM, flat = words == 2 ? DXGI_FORMAT_R32G32_UINT : DXGI_FORMAT_R32G32B32A32_UINT;
        printf("%u bytes, %s to %s\n", words * 4, kind(a), kind(b));
        for (int i = 0; i < (from_blocks ? (int)(sizeof out / sizeof *out) : (int)(sizeof in / sizeof *in)); i++)
        {
            const one &o = from_blocks ? out[i] : in[i]; ID3D11Texture2D *s = from_blocks ? texture(block, 16, 5, a, words, true, true) : texture(flat, 8, 1, a, words, false, true);
            ID3D11Texture2D *d = from_blocks ? texture(flat, 8, 1, b, words, false, false) : texture(block, 16, 5, b, words, true, false); if (!s || !d) return;
            imm->CopySubresourceRegion(d, o.to, o.x, o.y, 0, s, o.from, o.whole ? 0 : &o.box); printf("  %s:", o.name); show(d, words, !from_blocks); s->Release(); d->Release();
        }
    }
}
static ID3D11Buffer *buffer(D3D11_USAGE u, UINT bind, UINT cpu, DWORD v) { DWORD all[8]; for (int i = 0; i < 8; i++) all[i] = v + i; D3D11_BUFFER_DESC d = {32, u, bind, cpu}; D3D11_SUBRESOURCE_DATA s = {all}; ID3D11Buffer *b = 0; HRESULT hr = dev->CreateBuffer(&d, &s, &b); if (hr) printf("buffer %08lx\n", hr); return b; }
static void look(const char *what, ID3D11Buffer *b) { ID3D11Buffer *r = buffer(D3D11_USAGE_STAGING, 0, 0x20000, 0); imm->CopyResource(r, b); D3D11_MAPPED_SUBRESOURCE m = {}; HRESULT hr = imm->Map(r, 0, D3D11_MAP_READ, 0, &m); printf("  %s: %08lx", what, hr); if (!hr) for (int i = 0; i < 8; i++) printf(" %lx", ((DWORD *)m.pData)[i]); printf("\n"); r->Release(); }
static void nested()
{
    ID3D11DeviceContext *in = 0, *out = 0, *top = 0; dev->CreateDeferredContext(0, &in); dev->CreateDeferredContext(0, &out); dev->CreateDeferredContext(0, &top);
    for (BOOL keep : {FALSE, TRUE})
    {
        printf("nested, keep %d\n", keep);
        ID3D11Buffer *plain = buffer(D3D11_USAGE_DEFAULT, D3D11_BIND_VERTEX_BUFFER, 0, 0x10), *moving = buffer(D3D11_USAGE_DYNAMIC, D3D11_BIND_VERTEX_BUFFER, 0x10000, 0x20), *back = buffer(D3D11_USAGE_STAGING, 0, 0x30000, 0x30), *cb = buffer(D3D11_USAGE_DEFAULT, D3D11_BIND_CONSTANT_BUFFER, 0, 0), *other = buffer(D3D11_USAGE_DEFAULT, D3D11_BIND_VERTEX_BUFFER, 0, 0x61);
        DWORD v[8] = {0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48}; D3D11_BOX b = {0, 0, 0, 8, 1, 1}; D3D11_MAPPED_SUBRESOURCE m = {}; HRESULT hr; UINT stride = 4, zero = 0; ID3D11Buffer *none = 0;
        ID3D11Query *event = 0; D3D11_QUERY_DESC qd = {D3D11_QUERY_EVENT, 0}; dev->CreateQuery(&qd, &event);
        in->UpdateSubresource(plain, 0, &b, v, 0, 0); hr = in->Map(moving, 0, D3D11_MAP_WRITE_DISCARD, 0, &m); printf("  map inside %08lx\n", hr); if (!hr) { memset(m.pData, 0x55, 32); in->Unmap(moving, 0); }
        b.left = 8; b.right = 16; in->CopySubresourceRegion(plain, 0, 8, 0, 0, moving, 0, &b); in->CopySubresourceRegion(back, 0, 0, 0, 0, plain, 0, 0); in->End(event);
        in->IASetVertexBuffers(0, 1, &plain, &stride, &zero); in->VSSetConstantBuffers(3, 1, &cb); in->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_LINELIST);
        ID3D11CommandList *first = 0, *second = 0, *third = 0; hr = in->FinishCommandList(FALSE, &first); printf("  inside %08lx, flags %x\n", hr, first ? first->GetContextFlags() : 99);
        DWORD w[8] = {0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68}; b.left = 0; b.right = 8; out->CopySubresourceRegion(plain, 0, 16, 0, 0, other, 0, &b); /* 不用 UpdateSubresource 带偏移：文档写明没有驱动命令表时会多跳一次 */
        out->VSSetConstantBuffers(1, 1, &cb); out->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        out->ExecuteCommandList(first, keep);
        ID3D11Buffer *got[2] = {}; D3D11_PRIMITIVE_TOPOLOGY topology; out->VSGetConstantBuffers(1, 1, &got[0]); out->VSGetConstantBuffers(3, 1, &got[1]); out->IAGetPrimitiveTopology(&topology); printf("  after it: slot 1 %d, slot 3 %d, topology %d\n", got[0] == cb, got[1] == cb, topology);
        hr = out->Map(moving, 0, D3D11_MAP_WRITE_NO_OVERWRITE, 0, &m); printf("  map on, outside %08lx\n", hr);
        b.left = 24; b.right = 32; out->CopySubresourceRegion(plain, 0, 24, 0, 0, moving, 0, &b);
        hr = out->FinishCommandList(TRUE, &second); printf("  outside %08lx\n", hr); out->VSGetConstantBuffers(1, 1, &none); printf("  still there %d\n", none == cb);
        look("before", plain); imm->ExecuteCommandList(second, FALSE); look("plain", plain); look("moving", moving); look("back", back); BOOL done = 9; while (imm->GetData(event, &done, 4, 0) == S_FALSE) Sleep(1); printf("  event %d\n", done);
        imm->UpdateSubresource(plain, 0, 0, w, 0, 0); top->ExecuteCommandList(second, keep); top->ExecuteCommandList(first, keep); top->ExecuteCommandList(second, keep); hr = top->FinishCommandList(FALSE, &third); printf("  three deep %08lx\n", hr);
        if (first) first->Release(); if (second) second->Release(); look("before", plain); imm->ExecuteCommandList(third, FALSE); look("plain", plain); look("moving", moving); imm->UpdateSubresource(plain, 0, 0, w, 0, 0); imm->ExecuteCommandList(third, TRUE); look("again", plain); if (third) third->Release();
        out->ClearState(); ID3D11CommandList *drop = 0; out->FinishCommandList(FALSE, &drop); if (drop) drop->Release();
    }
}
static void tiles(D3D_DRIVER_TYPE type, const char *what)
{
    ID3D11Device *d = dev; ID3D11DeviceContext *c = imm; if (type != D3D_DRIVER_TYPE_HARDWARE) { HRESULT hr = D3D11CreateDevice(0, type, 0, 0, 0, 0, D3D11_SDK_VERSION, &d, 0, &c); printf("device %08lx\n", hr); if (hr) return; }
    D3D11_FEATURE_DATA_D3D11_OPTIONS1 o = {}; d->CheckFeatureSupport(D3D11_FEATURE_D3D11_OPTIONS1, &o, sizeof o); if (type == D3D_DRIVER_TYPE_NULL) printf("tier %d\n", o.TiledResourcesTier);
    ID3D11Device2 *d2 = 0; d->QueryInterface(__uuidof(ID3D11Device2), (void **)&d2); ID3D11DeviceContext2 *c2 = 0; c->QueryInterface(__uuidof(ID3D11DeviceContext2), (void **)&c2); printf("second %d %d\n", !!d2, !!c2); if (!d2 || !c2) return;
    if (o.TiledResourcesTier == D3D11_TILED_RESOURCES_NOT_SUPPORTED)
    {
        D3D11_TEXTURE2D_DESC td = {256, 256, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE, 0, D3D11_RESOURCE_MISC_TILED}; ID3D11Texture2D *t = 0; printf("tiled texture %08lx", d->CreateTexture2D(&td, 0, &t));
        D3D11_BUFFER_DESC bd = {65536, D3D11_USAGE_DEFAULT, 0, 0, D3D11_RESOURCE_MISC_TILE_POOL}; ID3D11Buffer *b = 0; printf(" pool %08lx", d->CreateBuffer(&bd, 0, &b)); bd.BindFlags = D3D11_BIND_SHADER_RESOURCE; bd.MiscFlags = D3D11_RESOURCE_MISC_TILED; printf(" tiled buffer %08lx\n", d->CreateBuffer(&bd, 0, &b));
    }
    D3D11_TEXTURE2D_DESC td = {256, 256, 3, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE}; ID3D11Texture2D *t = 0, *u = 0; d->CreateTexture2D(&td, 0, &t); d->CreateTexture2D(&td, 0, &u);
    D3D11_BUFFER_DESC bd = {65536, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE}; ID3D11Buffer *b = 0; d->CreateBuffer(&bd, 0, &b); ID3D11DeviceContext *lc = 0; d->CreateDeferredContext(0, &lc); ID3D11DeviceContext2 *l2 = 0; lc->QueryInterface(__uuidof(ID3D11DeviceContext2), (void **)&l2);
    UINT count = 77, n = 2; D3D11_PACKED_MIP_DESC pack; memset(&pack, 0x11, sizeof pack); D3D11_TILE_SHAPE shape; memset(&shape, 0x22, sizeof shape); D3D11_SUBRESOURCE_TILING tiling[2]; memset(tiling, 0x33, sizeof tiling);
    d2->GetResourceTiling(t, &count, &pack, &shape, &n, 0, tiling); printf("tiling: %u, mips %u %u %u %u, shape %u %u %u, n %u, first %u %u %u %u\n", count, pack.NumStandardMips, pack.NumPackedMips, pack.NumTilesForPackedMips, pack.StartTileIndexInOverallResource, shape.WidthInTexels, shape.HeightInTexels, shape.DepthInTexels, n, tiling[0].WidthInTiles, tiling[0].HeightInTiles, tiling[0].DepthInTiles, tiling[0].StartTileIndexInOverallResource);
    D3D11_TILED_RESOURCE_COORDINATE at = {}; D3D11_TILE_REGION_SIZE size = {1, FALSE, 1, 1, 1}; UINT flag = D3D11_TILE_RANGE_NULL, start = 0, tn = 1;
    for (ID3D11DeviceContext2 *x : {c2, l2})
    {
        printf("%s\n", x == c2 ? "now" : "later"); HRESULT hr = x->UpdateTileMappings(t, 1, &at, &size, 0, 1, &flag, &start, &tn, 0); printf("  map %08lx", hr); hr = x->UpdateTileMappings(t, 1, &at, &size, b, 1, &flag, &start, &tn, 0); printf(" with a buffer %08lx", hr);
        if (what[0] == 'r') { hr = x->ResizeTilePool(b, 131072); printf(" resize %08lx", hr); }
        if (what[0] == 'c') x->CopyTiles(t, &at, &size, b, 0, D3D11_TILE_COPY_LINEAR_BUFFER_TO_SWIZZLED_TILED_RESOURCE); if (what[0] == 'u') x->UpdateTiles(t, &at, &size, cells, 0); if (what[0] == 'n') x->TiledResourceBarrier(0, 0); if (what[0] == 'b') x->TiledResourceBarrier(t, u); printf("  went by\n");
    }
    printf("removed %08lx\n", d->GetDeviceRemovedReason());
}
static void surfaces()
{
    IDXGIDevice *g = 0; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&g);
    struct { const char *name; DXGI_SURFACE_DESC d; UINT n; UINT usage; bool shared; } all[] = {
        {"target", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 1, 0x20}, {"input", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 1, 0x10}, {"both", {8, 6, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}}, 1, 0x30}, {"nothing", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 1, 0},
        {"shared", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 1, 0xa0}, {"back buffer", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 1, 0x60}, {"read only", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 1, 0x110}, {"discard", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 1, 0x220}, {"unordered", {8, 6, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}}, 1, 0x400},
        {"cpu 1", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 1, 0x11}, {"cpu 2", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 1, 0x12}, {"cpu 3", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 1, 0x3}, {"cpu 15", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 1, 0xf},
        {"two", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 2, 0x20}, {"none", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 0, 0x20}, {"four samples", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {4, 0}}, 1, 0x20}, {"no samples", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {0, 0}}, 1, 0x20},
        {"no width", {0, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 1, 0x20}, {"no format", {8, 6, DXGI_FORMAT_UNKNOWN, {1, 0}}, 1, 0x20}, {"blocks", {8, 8, DXGI_FORMAT_BC1_UNORM, {1, 0}}, 1, 0x10}, {"depth", {8, 8, DXGI_FORMAT_D24_UNORM_S8_UINT, {1, 0}}, 1, 0x20}, {"an empty handle", {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}, 1, 0x20, true}};
    for (auto &a : all)
    {
        IDXGISurface *s[2] = {(IDXGISurface *)1, (IDXGISurface *)1}; DXGI_SHARED_RESOURCE sh = {}; HRESULT hr = g->CreateSurface(&a.d, a.n, a.usage, a.shared ? &sh : 0, s); printf("%s: %08lx", a.name, hr); if (hr) { printf(" %d %d\n", s[0] == (IDXGISurface *)1 ? 1 : s[0] ? 2 : 0, s[1] == (IDXGISurface *)1 ? 1 : s[1] ? 2 : 0); continue; }
        for (UINT i = 0; i < a.n && i < 2; i++) { DXGI_SURFACE_DESC d = {}; s[i]->GetDesc(&d); printf(" %ux%u f%u s%u", d.Width, d.Height, d.Format, d.SampleDesc.Count); ID3D11Texture2D *t = 0; s[i]->QueryInterface(__uuidof(ID3D11Texture2D), (void **)&t); if (t) { D3D11_TEXTURE2D_DESC e; t->GetDesc(&e); printf(" texture l%u a%u u%d b%x c%x m%x", e.MipLevels, e.ArraySize, e.Usage, e.BindFlags, e.CPUAccessFlags, e.MiscFlags); t->Release(); }
            IDXGIResource *r = 0; DXGI_USAGE u = 0; s[i]->QueryInterface(__uuidof(IDXGIResource), (void **)&r); if (r) { r->GetUsage(&u); printf(" usage %x", u); r->Release(); } printf(" left %lu;", s[i]->Release()); }
        printf("%s\n", a.n < 2 && s[1] != (IDXGISurface *)1 ? " touched the next" : "");
    }
}
// 压缩的抄给压缩的：格子对不齐、最小的几级。
static void same()
{
    static const one all[] = {{"whole", 0, 0, 0, 0, true}, {"part", 0, 8, 4, 0, false, {4, 4, 0, 12, 8, 1}}, {"not on blocks", 0, 0, 0, 0, false, {2, 2, 0, 10, 10, 1}}, {"half blocks", 0, 0, 0, 0, false, {0, 0, 0, 6, 6, 1}}, {"half of the last", 0, 0, 0, 0, false, {12, 12, 0, 14, 14, 1}},
        {"put off blocks", 0, 2, 2, 0, false, {0, 0, 0, 4, 4, 1}}, {"small, whole", 3, 0, 0, 3, true}, {"small, four", 3, 0, 0, 3, false, {0, 0, 0, 4, 4, 1}}, {"small, two", 3, 0, 0, 3, false, {0, 0, 0, 2, 2, 1}}, {"small, one", 3, 0, 0, 3, false, {0, 0, 0, 1, 1, 1}},
        {"smallest, four", 4, 0, 0, 4, false, {0, 0, 0, 4, 4, 1}}, {"small into big", 0, 4, 4, 3, true}, {"small into big, four", 0, 4, 4, 3, false, {0, 0, 0, 4, 4, 1}}, {"big into small", 3, 0, 0, 0, false, {4, 4, 0, 8, 8, 1}}, {"big into small, two", 3, 0, 0, 0, false, {4, 4, 0, 6, 6, 1}}};
    for (D3D11_USAGE a : {D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING}) for (D3D11_USAGE b : {D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING})
    {
        printf("%s to %s\n", kind(a), kind(b));
        for (const one &o : all) { ID3D11Texture2D *s = texture(DXGI_FORMAT_BC1_UNORM, 16, 5, a, 2, true, true), *d = texture(DXGI_FORMAT_BC1_UNORM, 16, 5, b, 2, true, false); imm->CopySubresourceRegion(d, o.to, o.x, o.y, 0, s, o.from, o.whole ? 0 : &o.box); printf("  %s:", o.name); show(d, 2, true); s->Release(); d->Release(); }
    }
}
// 外头的表先换过一回动态缓冲，里头的表又换一回，外头再接着写。
static void renamed()
{
    ID3D11DeviceContext *in = 0, *out = 0; dev->CreateDeferredContext(0, &in); dev->CreateDeferredContext(0, &out); D3D11_MAPPED_SUBRESOURCE m = {}; ID3D11Buffer *moving = buffer(D3D11_USAGE_DYNAMIC, D3D11_BIND_VERTEX_BUFFER, 0x10000, 0x20), *plain[4]; for (ID3D11Buffer *&p : plain) p = buffer(D3D11_USAGE_DEFAULT, D3D11_BIND_VERTEX_BUFFER, 0, 0);
    in->Map(moving, 0, D3D11_MAP_WRITE_DISCARD, 0, &m); memset(m.pData, 0x55, 32); in->Unmap(moving, 0); in->CopyResource(plain[1], moving); ID3D11CommandList *first = 0, *second = 0; in->FinishCommandList(FALSE, &first);
    out->Map(moving, 0, D3D11_MAP_WRITE_DISCARD, 0, &m); memset(m.pData, 0x66, 32); out->Unmap(moving, 0); out->CopyResource(plain[0], moving); out->ExecuteCommandList(first, TRUE); out->CopyResource(plain[2], moving);
    HRESULT hr = out->Map(moving, 0, D3D11_MAP_WRITE_NO_OVERWRITE, 0, &m); printf("map on %08lx\n", hr); if (!hr) { ((DWORD *)m.pData)[1] = 0x77; out->Unmap(moving, 0); } out->CopyResource(plain[3], moving); out->FinishCommandList(FALSE, &second);
    imm->ExecuteCommandList(second, FALSE); look("outer", plain[0]); look("inner", plain[1]); look("after inner", plain[2]); look("after both", plain[3]); look("moving", moving);
    hr = imm->Map(moving, 0, D3D11_MAP_WRITE_NO_OVERWRITE, 0, &m); printf("map on, now %08lx\n", hr); if (!hr) { ((DWORD *)m.pData)[2] = 0x88; imm->Unmap(moving, 0); } look("moving", moving);
    out->ExecuteCommandList(first, FALSE); hr = out->Map(moving, 0, D3D11_MAP_WRITE_DISCARD, 0, &m); printf("anew %08lx\n", hr); memset(m.pData, 0x99, 32); out->Unmap(moving, 0); out->CopyResource(plain[2], moving); out->ExecuteCommandList(first, FALSE); second->Release(); out->FinishCommandList(FALSE, &second); first->Release();
    imm->ExecuteCommandList(second, FALSE); look("after inner", plain[2]); look("moving", moving); imm->ExecuteCommandList(second, FALSE); second->Release(); look("moving", moving); imm->Map(moving, 0, D3D11_MAP_WRITE_DISCARD, 0, &m); memset(m.pData, 0x11, 32); imm->Unmap(moving, 0); look("moving", moving);
    // 动态贴图也一样（四乘四的真 Windows 在命令表里报每行 0 字节，用大些的）
    D3D11_TEXTURE2D_DESC td = {32, 32, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_DYNAMIC, D3D11_BIND_SHADER_RESOURCE, 0x10000}, rd = td; rd.Usage = D3D11_USAGE_STAGING; rd.BindFlags = 0; rd.CPUAccessFlags = 0x20000; ID3D11Texture2D *t = 0, *back[4]; dev->CreateTexture2D(&td, 0, &t); for (ID3D11Texture2D *&b : back) dev->CreateTexture2D(&rd, 0, &b);
    in->Map(t, 0, D3D11_MAP_WRITE_DISCARD, 0, &m); for (int y = 0; y < 32; y++) memset((BYTE *)m.pData + y * m.RowPitch, 0x21, 128); in->Unmap(t, 0); in->FinishCommandList(FALSE, &first);
    out->Map(t, 0, D3D11_MAP_WRITE_DISCARD, 0, &m); for (int y = 0; y < 32; y++) memset((BYTE *)m.pData + y * m.RowPitch, 0x32, 128); out->Unmap(t, 0); out->CopyResource(back[0], t); out->ExecuteCommandList(first, FALSE); out->CopyResource(back[1], t);
    out->Map(t, 0, D3D11_MAP_WRITE_DISCARD, 0, &m); for (int y = 0; y < 32; y++) memset((BYTE *)m.pData + y * m.RowPitch, 0x43, 128); out->Unmap(t, 0); out->CopyResource(back[2], t); out->ExecuteCommandList(first, FALSE); out->FinishCommandList(FALSE, &second); first->Release();
    // 做一遍、再做一遍、表放掉以后、自己换过以后
    for (int step = 0; step < 4; step++)
    {
        if (step < 2) imm->ExecuteCommandList(second, FALSE); if (step == 2) second->Release(); if (step == 3) { imm->Map(t, 0, D3D11_MAP_WRITE_DISCARD, 0, &m); for (int y = 0; y < 32; y++) memset((BYTE *)m.pData + y * m.RowPitch, 0x54, 128); imm->Unmap(t, 0); }
        imm->CopyResource(back[3], t); printf("texture"); for (ID3D11Texture2D *b : back) { hr = imm->Map(b, 0, D3D11_MAP_READ, 0, &m); if (hr) { printf(" %08lx", hr); continue; } printf(" %lx", *(DWORD *)((BYTE *)m.pData + 3 * m.RowPitch + 12)); imm->Unmap(b, 0); } printf("\n");
    }
    printf("removed %08lx\n", dev->GetDeviceRemovedReason());
}
// 遮挡查询：里外各数各的；一张表做两遍，数的是后一遍；查询跨过里头那张表时，里头画的也算。
static ID3D11VertexShader *vs; static ID3D11PixelShader *ps; static ID3D11RenderTargetView *rtv;
static void draw(ID3D11DeviceContext *c, float side)
{
    D3D11_VIEWPORT v = {0, 0, side, side, 0, 1}; c->OMSetRenderTargets(1, &rtv, 0); c->RSSetViewports(1, &v); c->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST); c->VSSetShader(vs, 0, 0); c->PSSetShader(ps, 0, 0); c->Draw(3, 0);
}
static void told(const char *what, ID3D11Query **q, int n)
{
    printf("  %s:", what); for (int i = 0; i < n; i++) { UINT64 v = 0; HRESULT hr; while ((hr = imm->GetData(q[i], &v, 8, 0)) == S_FALSE) Sleep(1); printf(" %08lx %u", hr, (UINT)v); } printf("\n");
}
static void counted()
{
    static const char code[] = "float4 v(uint i : SV_VertexID) : SV_Position { return float4(i == 2 ? 3 : -1, i == 1 ? 3 : -1, 0, 1); } float4 p() : SV_Target { return 1; }"; ID3DBlob *b = 0;
    D3DCompile(code, sizeof code - 1, 0, 0, 0, "v", "vs_5_0", 0, 0, &b, 0); dev->CreateVertexShader(b->GetBufferPointer(), b->GetBufferSize(), 0, &vs); D3DCompile(code, sizeof code - 1, 0, 0, 0, "p", "ps_5_0", 0, 0, &b, 0); dev->CreatePixelShader(b->GetBufferPointer(), b->GetBufferSize(), 0, &ps);
    D3D11_TEXTURE2D_DESC td = {32, 32, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET}; ID3D11Texture2D *t = 0; dev->CreateTexture2D(&td, 0, &t); dev->CreateRenderTargetView(t, 0, &rtv);
    ID3D11Query *q[4] = {}; D3D11_QUERY_DESC qd = {D3D11_QUERY_OCCLUSION, 0}; for (ID3D11Query *&x : q) dev->CreateQuery(&qd, &x);
    ID3D11DeviceContext *in = 0, *out = 0, *top = 0; dev->CreateDeferredContext(0, &in); dev->CreateDeferredContext(0, &out); dev->CreateDeferredContext(0, &top); ID3D11CommandList *first = 0, *second = 0, *third = 0;
    draw(in, 1); in->Begin(q[0]); draw(in, 10); in->End(q[0]); in->Begin(q[1]); draw(in, 4); draw(in, 5); in->End(q[1]); in->FinishCommandList(FALSE, &first);
    imm->ExecuteCommandList(first, FALSE); told("alone", q, 2);
    out->Begin(q[2]); draw(out, 6); out->End(q[2]); out->ExecuteCommandList(first, FALSE); out->Begin(q[3]); draw(out, 7); out->End(q[3]); out->FinishCommandList(FALSE, &second); imm->ExecuteCommandList(second, FALSE); told("nested", q, 4);
    top->Begin(q[2]); draw(top, 2); top->End(q[2]); top->ExecuteCommandList(second, TRUE); top->ExecuteCommandList(first, TRUE); top->FinishCommandList(FALSE, &third); second->Release(); first->Release(); imm->ExecuteCommandList(third, FALSE); told("three deep", q, 4); imm->ExecuteCommandList(third, FALSE); told("again", q, 4); third->Release();
    draw(in, 10); in->FinishCommandList(FALSE, &first); out->Begin(q[2]); draw(out, 6); out->ExecuteCommandList(first, TRUE); draw(out, 2); out->End(q[2]); out->FinishCommandList(FALSE, &second); imm->ExecuteCommandList(second, FALSE); told("across", q + 2, 1);
    imm->Begin(q[3]); draw(imm, 3); imm->ExecuteCommandList(second, FALSE); imm->End(q[3]); told("across, now", q + 2, 2);
}
// 每一种「拿来干什么」配每一种「处理器怎么读写」。
static void usages()
{
    IDXGIDevice *g = 0; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&g); DXGI_SURFACE_DESC d = {8, 6, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}};
    for (UINT usage : {0u, 0x10u, 0x20u, 0x30u, 0x40u, 0x80u, 0x100u, 0x120u, 0x200u, 0x400u, 0x410u}) for (UINT cpu = 0; cpu < 16; cpu++)
    {
        IDXGISurface *s = 0; HRESULT hr = g->CreateSurface(&d, 1, usage | cpu, 0, &s); if (hr) { if (hr != E_INVALIDARG) printf("%x: %08lx\n", usage | cpu, hr); continue; }
        ID3D11Texture2D *t = 0; D3D11_TEXTURE2D_DESC e = {}; s->QueryInterface(__uuidof(ID3D11Texture2D), (void **)&t); t->GetDesc(&e); t->Release(); IDXGIResource *r = 0; DXGI_USAGE u = 0; s->QueryInterface(__uuidof(IDXGIResource), (void **)&r); r->GetUsage(&u); r->Release(); s->Release();
        printf("%x: u%d b%x c%x m%x usage %x\n", usage | cpu, e.Usage, e.BindFlags, e.CPUAccessFlags, e.MiscFlags, u);
    }
    for (UINT i = 0; i < 12; i++)
    {
        static const UINT make[][4] = {{0, 8, 0, 0}, {0, 0x20, 0, 0}, {0, 0x28, 0, 2}, {0, 0xa8, 0, 0}, {0, 0x40, 0, 0}, {1, 8, 0, 0}, {2, 8, 0x10000, 0}, {3, 0, 0x20000, 0}, {3, 0, 0x10000, 0}, {3, 0, 0x30000, 0}, {0, 0, 0, 0}, {0, 0x20, 0, 0x100}};
        D3D11_TEXTURE2D_DESC e = {8, 6, 1, 1, make[i][1] == 0x40 ? DXGI_FORMAT_D32_FLOAT : DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, (D3D11_USAGE)make[i][0], make[i][1], make[i][2], make[i][3]}; D3D11_SUBRESOURCE_DATA init = {cells, 32, 0}; ID3D11Texture2D *t = 0; HRESULT hr = dev->CreateTexture2D(&e, i == 5 ? &init : 0, &t);
        printf("own u%x b%x c%x m%x: %08lx", make[i][0], make[i][1], make[i][2], make[i][3], hr); if (!hr) { IDXGIResource *r = 0; DXGI_USAGE u = 0; t->QueryInterface(__uuidof(IDXGIResource), (void **)&r); if (r) { hr = r->GetUsage(&u); printf(" %08lx usage %x", hr, u); r->Release(); } t->Release(); } printf("\n");
    }
}
int main(int argc, char **argv)
{
    const char *w = argc > 1 ? argv[1] : ""; setvbuf(stdout, 0, _IONBF, 0); if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm);
    if (!strcmp(w, "from")) copies(true); if (!strcmp(w, "to")) copies(false); if (!strcmp(w, "nested")) nested(); if (!strncmp(w, "tiles", 5)) tiles(D3D_DRIVER_TYPE_HARDWARE, w + 5); if (!strcmp(w, "usages")) usages(); if (!strcmp(w, "same")) same(); if (!strcmp(w, "renamed")) renamed(); if (!strcmp(w, "counted")) counted(); if (!strcmp(w, "surfaces")) surfaces();
    IDXGIDevice *g = 0; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&g); DXGI_SURFACE_DESC d = {8, 6, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}}; IDXGISurface *s = 0;
    if (!strcmp(w, "nodesc")) printf("%08lx\n", g->CreateSurface(0, 1, 0x20, 0, &s)); if (!strcmp(w, "noout")) printf("%08lx\n", g->CreateSurface(&d, 1, 0x20, 0, 0));
    printf("done\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
