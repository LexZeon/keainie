// SPDX-License-Identifier: MIT
// 同一个设备把自己的共享贴图再打开一次（文档「ID3D11Device::OpenSharedResource」）：两个对象底下是同一块内存，
// 往一个里画、写、拷，Flush 一下（或者等做完、或者交接键控互斥）从另一个读，一定读到刚画的。一层的、两层的、两张一组的、立方的、
// 带键控互斥的各一种，和同一个对象的对照。不 Flush 就读的真 Windows 也读错过（软件画图，draw then copy 五回错五回），不问。
// 播放器、界面库常把共享句柄交来交去，最后又回到同一个设备。
#include <windows.h>
#include <d3d11_1.h>
#include <d3dcompiler.h>
#include <dxgi1_2.h>
#include <stdio.h>
#include <string.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "dxguid.lib")
#pragma comment(lib, "d3dcompiler.lib")
typedef ID3D11Texture2D Tex;
static ID3D11Device *a; static ID3D11DeviceContext *ca; static bool slow;
static HRESULT device() { D3D_FEATURE_LEVEL l; HRESULT h = E_FAIL; for (int t = 0; t < 2 && h; t++) { h = D3D11CreateDevice(0, t ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, 0, 0, 0, 0, D3D11_SDK_VERSION, &a, &l, &ca); } if (!h) { IDXGIDevice *d; IDXGIAdapter *p; DXGI_ADAPTER_DESC s; a->QueryInterface(__uuidof(IDXGIDevice), (void **)&d); d->GetAdapter(&p); p->GetDesc(&s); slow = s.VendorId == 0x1414; } return h; }
static void done() { D3D11_QUERY_DESC qd = { D3D11_QUERY_EVENT, 0 }; ID3D11Query *q; a->CreateQuery(&qd, &q); ca->End(q); BOOL ok = 0; while (ca->GetData(q, &ok, sizeof ok, 0) == S_FALSE) Sleep(0); q->Release(); }
static const char *source =
    "cbuffer C : register(b0) { float4 k; int4 n; }\n"
    "Texture2D<float4> T : register(t0); RWTexture2DArray<unorm float4> U : register(u0);\n"
    "float4 vs(uint i : SV_VertexID) : SV_Position { return float4(i == 2 ? 3 : -1, i == 1 ? 3 : -1, 0, 1); }\n"
    "float work(float2 p) { float x = p.x * 0.001; [loop] for (int i = 0; i < n.x; i++) x = frac(sin(x * 12.9898 + p.y) * 43758.5); return x; }\n" // 画得慢，读得早的就看得出来
    "float4 heavy(float4 p : SV_Position) : SV_Target { return work(p.xy) > 2 ? 0 : k; }\n"
    "float4 copy(float4 p : SV_Position) : SV_Target { return T.Load(int3(p.xy, 0)); }\n"
    "[numthreads(8,8,1)] void cs(uint3 p : SV_DispatchThreadID) { U[uint3(p.xy, 0)] = work(p.xy) > 2 ? 0 : k; }\n";
static ID3DBlob *compiled(const char *e, const char *t) { ID3DBlob *b = 0, *x = 0; HRESULT h = D3DCompile(source, strlen(source), 0, 0, 0, e, t, 0, 0, &b, &x); if (h) { printf("compile %s %08lx %s\n", e, (unsigned long)h, x ? (char *)x->GetBufferPointer() : ""); ExitProcess(9); } return b; }
int main() {
    setvbuf(stdout, 0, _IONBF, 0); HRESULT h = device(); if (h) { printf("no device %08lx\n", (unsigned long)h); return 1; }
    const UINT S = slow ? 64 : 1024; const int turns = slow ? 5 : 10; ID3D11VertexShader *vs; ID3D11PixelShader *heavy, *copy; ID3D11ComputeShader *cs; ID3DBlob *b = compiled("vs", "vs_5_0"); a->CreateVertexShader(b->GetBufferPointer(), b->GetBufferSize(), 0, &vs); b = compiled("heavy", "ps_5_0"); a->CreatePixelShader(b->GetBufferPointer(), b->GetBufferSize(), 0, &heavy); b = compiled("copy", "ps_5_0"); a->CreatePixelShader(b->GetBufferPointer(), b->GetBufferSize(), 0, &copy); b = compiled("cs", "cs_5_0"); a->CreateComputeShader(b->GetBufferPointer(), b->GetBufferSize(), 0, &cs);
    ID3D11Buffer *cb; D3D11_BUFFER_DESC bd = { 32, D3D11_USAGE_DEFAULT, D3D11_BIND_CONSTANT_BUFFER }; a->CreateBuffer(&bd, 0, &cb); ca->VSSetShader(vs, 0, 0); ca->PSSetConstantBuffers(0, 1, &cb); ca->CSSetConstantBuffers(0, 1, &cb); ca->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST); D3D11_VIEWPORT vp = { 0, 0, (float)S, (float)S, 0, 1 }; ca->RSSetViewports(1, &vp);
    struct { const char *name; UINT mips, slices, misc; } kinds[] = { { "one level", 1, 1, 2 }, { "two levels", 2, 1, 2 }, { "two slices", 1, 2, 2 }, { "cube", 1, 6, 2 | 4 }, { "with a key", 1, 1, 0x100 }, { "two levels with a key", 2, 1, 0x100 } };
    const char *ways[] = { "draw then draw", "compute then draw", "draw then copy", "copy then copy" };
    const char *between[] = { "one object", "opened again", "opened again, flush", "opened again, wait" };
    for (auto &kind : kinds) for (int again = 0; again < 4; again++) for (int way = 0; way < 4; way++) {
        if (again == 1 && !(kind.misc & 0x100)) continue;
        D3D11_TEXTURE2D_DESC q = { S, S, kind.mips, kind.slices, DXGI_FORMAT_R8G8B8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, 8 | 32 | 128, 0, kind.misc }; Tex *t = 0, *o = 0; h = a->CreateTexture2D(&q, 0, &t); if (h) { printf("%s: make %08lx\n", kind.name, (unsigned long)h); break; }
        IDXGIResource *r; HANDLE s = 0; t->QueryInterface(__uuidof(IDXGIResource), (void **)&r); r->GetSharedHandle(&s); r->Release(); if (!again) { o = t; o->AddRef(); } else { h = a->OpenSharedResource(s, __uuidof(Tex), (void **)&o); if (h) { printf("%s: open %08lx\n", kind.name, (unsigned long)h); break; } }
        IDXGIKeyedMutex *k = 0, *ok = 0; t->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&k); if (k) { k->AcquireSync(0, 1000); if (again) { o->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&ok); } }
        D3D11_RENDER_TARGET_VIEW_DESC vd = { DXGI_FORMAT_R8G8B8A8_UNORM, D3D11_RTV_DIMENSION_TEXTURE2DARRAY }; vd.Texture2DArray.ArraySize = 1; ID3D11RenderTargetView *v = 0; a->CreateRenderTargetView(t, &vd, &v);
        D3D11_UNORDERED_ACCESS_VIEW_DESC ud = { DXGI_FORMAT_R8G8B8A8_UNORM, D3D11_UAV_DIMENSION_TEXTURE2DARRAY }; ud.Texture2DArray.ArraySize = 1; ID3D11UnorderedAccessView *u = 0; a->CreateUnorderedAccessView(t, &ud, &u);
        D3D11_SHADER_RESOURCE_VIEW_DESC wd = { DXGI_FORMAT_R8G8B8A8_UNORM, D3D11_SRV_DIMENSION_TEXTURE2D }; if (kind.slices > 1) { wd.ViewDimension = D3D11_SRV_DIMENSION_TEXTURE2DARRAY; wd.Texture2DArray.MipLevels = 1; wd.Texture2DArray.ArraySize = 1; } else wd.Texture2D.MipLevels = 1; ID3D11ShaderResourceView *w = 0; a->CreateShaderResourceView(o, &wd, &w);
        D3D11_TEXTURE2D_DESC z = q; z.MipLevels = z.ArraySize = 1; z.MiscFlags = 0; z.BindFlags = 32; Tex *mid, *from, *g; a->CreateTexture2D(&z, 0, &mid); a->CreateTexture2D(&z, 0, &from); ID3D11RenderTargetView *mv, *fv; a->CreateRenderTargetView(mid, 0, &mv); a->CreateRenderTargetView(from, 0, &fv); z.BindFlags = 0; z.Usage = D3D11_USAGE_STAGING; z.CPUAccessFlags = D3D11_CPU_ACCESS_READ; a->CreateTexture2D(&z, 0, &g);
        int wrong = 0;
        for (int i = 0; i < turns; i++) {
            // 带互斥的每一回从 t 手里交给 o，再交回来
            struct { float k[4]; int n[4]; } c = { { (i + 1) / 255.f, 0, 1, 1 }, { slow ? 4 : 400 } }; ca->UpdateSubresource(cb, 0, 0, &c, 0, 0); ID3D11ShaderResourceView *none = 0; ID3D11UnorderedAccessView *nu = 0;
            if (way == 1) { ca->CSSetShader(cs, 0, 0); ca->CSSetUnorderedAccessViews(0, 1, &u, 0); ca->Dispatch(S / 8, S / 8, 1); ca->CSSetUnorderedAccessViews(0, 1, &nu, 0); }
            else { ca->OMSetRenderTargets(1, way == 3 ? &fv : &v, 0); ca->PSSetShader(heavy, 0, 0); ca->Draw(3, 0); if (way == 3) { ca->OMSetRenderTargets(0, 0, 0); ca->CopySubresourceRegion(t, 0, 0, 0, 0, from, 0, 0); } }
            if (again == 2) ca->Flush(); if (again == 3) done();
            if (ok) { k->ReleaseSync(1); ok->AcquireSync(1, 1000); }
            if (way >= 2) { ca->OMSetRenderTargets(0, 0, 0); ca->CopySubresourceRegion(mid, 0, 0, 0, 0, o, 0, 0); }
            else { ca->OMSetRenderTargets(1, &mv, 0); ca->PSSetShaderResources(0, 1, &w); ca->PSSetShader(copy, 0, 0); ca->Draw(3, 0); ca->PSSetShaderResources(0, 1, &none); }
            if (ok) { ok->ReleaseSync(0); k->AcquireSync(0, 1000); }
            ca->CopyResource(g, mid); D3D11_MAPPED_SUBRESOURCE m; bool bad = ca->Map(g, 0, D3D11_MAP_READ, 0, &m) != S_OK; for (UINT y = 0; !bad && y < S; y += 51) for (UINT x = 0; x < S; x += 37) bad = bad || ((UINT *)((char *)m.pData + y * m.RowPitch))[x] != (0xffff0000u | (UINT)(i + 1)); ca->Unmap(g, 0); wrong += bad;
        }
        printf("%s, %s, %s: %d wrong\n", kind.name, between[again], ways[way], wrong);
        IUnknown *gone[] = { k, ok, v, u, w, mid, from, mv, fv, g, o, t }; ca->OMSetRenderTargets(0, 0, 0); for (IUnknown *x : gone) if (x) x->Release();
    }
    return 0;
}
