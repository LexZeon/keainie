// SPDX-License-Identifier: MIT
// 共享的、给 GDI 用的贴图（文档「IDXGISurface1::GetDC」「D3D11_RESOURCE_MISC_GDI_COMPATIBLE」）：一头用 Direct3D 画、用 GDI 接着画，
// 另一个设备看得到吗，它再画、再用 GDI 画，这一头看得到吗。带键控互斥的，没拿着、拿着、放掉以后各取一次 DC。
// WPF、浏览器的插件、老的播放器拿共享贴图当 GDI 的画布。
#include <windows.h>
#include <d3d11_1.h>
#include <dxgi1_2.h>
#include <stdio.h>
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "dxguid.lib")
#pragma comment(lib, "gdi32.lib")
#pragma comment(lib, "user32.lib")
typedef ID3D11Texture2D Tex; typedef IDXGIKeyedMutex Key;
static ID3D11Device *a, *b; static ID3D11DeviceContext *ca, *cb;
static HRESULT device(ID3D11Device **d, ID3D11DeviceContext **x) { D3D_FEATURE_LEVEL l; HRESULT h = E_FAIL; for (int t = 0; t < 2 && h; t++) h = D3D11CreateDevice(0, t ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, d, &l, x); return h; }
static void done(ID3D11Device *d, ID3D11DeviceContext *x) { D3D11_QUERY_DESC qd = { D3D11_QUERY_EVENT, 0 }; ID3D11Query *q; d->CreateQuery(&qd, &q); x->End(q); BOOL ok = 0; while (x->GetData(q, &ok, sizeof ok, 0) == S_FALSE) Sleep(1); q->Release(); }
static UINT look(ID3D11Device *d, ID3D11DeviceContext *x, Tex *t) { D3D11_TEXTURE2D_DESC z; t->GetDesc(&z); z.MiscFlags = z.BindFlags = 0; z.Usage = D3D11_USAGE_STAGING; z.CPUAccessFlags = D3D11_CPU_ACCESS_READ; Tex *g = 0; UINT v = 0; if (d->CreateTexture2D(&z, 0, &g)) return 1; x->CopyResource(g, t); D3D11_MAPPED_SUBRESOURCE m; if (!x->Map(g, 0, D3D11_MAP_READ, 0, &m)) { v = *(UINT *)m.pData; x->Unmap(g, 0); } g->Release(); return v & 0xffffff; }
static void paint(ID3D11Device *d, ID3D11DeviceContext *x, Tex *t, float r, float g) { float k[4] = { r, g, 0, 1 }; ID3D11RenderTargetView *v = 0; if (d->CreateRenderTargetView(t, 0, &v)) return; x->ClearRenderTargetView(v, k); v->Release(); done(d, x); }
// 取 DC、看左上角、涂满，还掉；答取的结果和看到的
static HRESULT gdi(Tex *t, COLORREF fill, COLORREF *seen) { IDXGISurface1 *f = 0; HDC dc = 0; *seen = CLR_INVALID; HRESULT h = t->QueryInterface(__uuidof(IDXGISurface1), (void **)&f); if (h) return h; h = f->GetDC(FALSE, &dc); if (!h) { *seen = GetPixel(dc, 3, 3); RECT all = { 0, 0, 64, 48 }; HBRUSH br = CreateSolidBrush(fill); FillRect(dc, &all, br); DeleteObject(br); h = f->ReleaseDC(0); } f->Release(); return h; }
int main() {
    setvbuf(stdout, 0, _IONBF, 0); if (device(&a, &ca) || device(&b, &cb)) { printf("no device\n"); return 1; }
    UINT misc[] = { 0x200, 0x202, 0x300, 0xa02, 0xb00 };
    for (UINT flags : misc) {
        D3D11_TEXTURE2D_DESC q = { 64, 48, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, { 1, 0 }, D3D11_USAGE_DEFAULT, 8 | 32, 0, flags }; Tex *t = 0, *o = 0; HRESULT h = a->CreateTexture2D(&q, 0, &t); printf("%x make %08lx\n", flags, (unsigned long)h); if (h) continue;
        if (flags & 0x800) { IDXGIResource1 *r; HANDLE s = 0; t->QueryInterface(__uuidof(IDXGIResource1), (void **)&r); r->CreateSharedHandle(0, 0x80000001, 0, &s); r->Release(); ID3D11Device1 *b1; b->QueryInterface(__uuidof(ID3D11Device1), (void **)&b1); h = b1->OpenSharedResource1(s, __uuidof(Tex), (void **)&o); b1->Release(); CloseHandle(s); printf("%x open %08lx\n", flags, (unsigned long)h); }
        else if (flags & 0x102) { IDXGIResource *r; HANDLE s = 0; t->QueryInterface(__uuidof(IDXGIResource), (void **)&r); r->GetSharedHandle(&s); r->Release(); h = b->OpenSharedResource(s, __uuidof(Tex), (void **)&o); printf("%x open %08lx\n", flags, (unsigned long)h); }
        COLORREF seen; Key *k = 0, *ok = 0; if (flags & 0x100) { t->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&k); o->QueryInterface(__uuidof(IDXGIKeyedMutex), (void **)&ok); h = gdi(t, RGB(1, 2, 3), &seen); printf("%x dc before taking it %08lx\n", flags, (unsigned long)h); k->AcquireSync(0, 100); }
        paint(a, ca, t, 1, 0.5f); h = gdi(t, RGB(10, 20, 30), &seen); printf("%x dc %08lx sees %06lx, then %06x\n", flags, (unsigned long)h, seen, look(a, ca, t));
        if (o) {
            done(a, ca); if (k) { h = gdi(o, RGB(4, 5, 6), &seen); printf("%x the other's dc while this one has it %08lx\n", flags, (unsigned long)h); k->ReleaseSync(1); ok->AcquireSync(1, 1000); }
            printf("%x the other sees %06x\n", flags, look(b, cb, o)); paint(b, cb, o, 0.25f, 0); h = gdi(o, RGB(40, 50, 60), &seen); done(b, cb); printf("%x the other's dc %08lx sees %06lx\n", flags, (unsigned long)h, seen);
            if (k) { ok->ReleaseSync(2); h = gdi(o, RGB(4, 5, 6), &seen); printf("%x the other's dc after giving %08lx\n", flags, (unsigned long)h); k->AcquireSync(2, 1000); }
            h = gdi(t, RGB(7, 8, 9), &seen); printf("%x dc again %08lx sees %06lx\n", flags, (unsigned long)h, seen);
        }
    }
    return 0;
}
