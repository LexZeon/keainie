// SPDX-License-Identifier: MIT
// Direct2D 的代价：建一个设备、头一帧、每帧一千张小图、一张大图缩小，各多少毫秒。bake.py 也靠它把着色器都用到一遍。
// x86_64-w64-mingw32-g++ -O1 -w -nostdlib++ -o cost.exe cost.cpp -ld2d1 -ld3d11 -lole32 -ldxguid -luuid
#define INITGUID
#include <windows.h>
#include <d3d11_1.h>
#include <d2d1_3.h>
#include <d2d1effects.h>
#include <stdio.h>
static double now() { LARGE_INTEGER t, f; QueryPerformanceCounter(&t); QueryPerformanceFrequency(&f); return t.QuadPart * 1000. / f.QuadPart; }
static ID3D11Device *d3; static ID3D11DeviceContext *im; static ID2D1Factory1 *fac; static ID2D1DeviceContext *dc; static DWORD px[4096 * 4096];
static ID2D1Bitmap1 *make(UINT w, UINT h, const void *p, int o) { D2D1_BITMAP_PROPERTIES1 b = {{DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, (D2D1_BITMAP_OPTIONS)o, 0}; D2D1_SIZE_U s = {w, h}; ID2D1Bitmap1 *r = 0; dc->CreateBitmap(s, p, w * 4, &b, &r); return r; }
static void wait() { ID3D11Query *q; D3D11_QUERY_DESC d = {D3D11_QUERY_EVENT, 0}; BOOL done = 0; d3->CreateQuery(&d, &q); im->End(q); while (im->GetData(q, &done, sizeof done, 0) != S_OK) SwitchToThread(); q->Release(); }
int main()
{
    IDXGIDevice *gi; ID2D1Device *dev; double t; int i, k, f; CoInitialize(0);
    D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, 7, &d3, 0, &im); d3->QueryInterface(IID_IDXGIDevice, (void **)&gi); D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, IID_ID2D1Factory1, 0, (void **)&fac);
    for (i = 0; i < 6; i++) { t = now(); fac->CreateDevice(gi, &dev); dev->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc); t = now() - t; printf("device %d %.2f ms\n", i, t); }
    ID2D1Bitmap1 *to = make(1920, 1080, 0, 1), *icon; for (i = 0; i < 4096 * 4096; i++) px[i] = 0xff000000 | (i * 2654435761u >> 8); icon = make(32, 32, px, 0); ID2D1Bitmap1 *big = make(4096, 4096, px, 0); dc->SetTarget(to);
    ID2D1Effect *e; dc->CreateEffect(CLSID_D2D1ColorMatrix, &e); e->SetInput(0, big); ID2D1Image *out; e->GetOutput(&out);
    static const char *const names[] = {"1000 DrawBitmap", "1000 DrawImage", "1000 DrawImage part", "100 DrawImage copy", "1000 DrawBitmap x.4 high", "big cubic .25", "big high cubic .25", "big aniso .25", "big effect high cubic .25"};
    for (k = 0; k < 9; k++)
    {
        double best = 1e9, sum = 0;
        for (f = 0; f < 12; f++)
        {
            D2D1_MATRIX_3X2_F m = {.25f, 0, 0, .25f, 0, 0}; t = now(); dc->BeginDraw();
            if (k < 5) { m._11 = m._22 = 1; dc->SetTransform(m); for (i = 0; i < (k == 3 ? 100 : 1000); i++) { D2D1_POINT_2F p = {i % 50 * 37 + .3f, i / 50 * 40.f}; D2D1_RECT_F d = {p.x, p.y, p.x + 32, p.y + 32}, r = {2, 2, 30, 30}, s = {p.x, p.y, p.x + 13, p.y + 13}; if (!k) dc->DrawBitmap(icon, d, 1, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR); else if (k == 4) dc->DrawBitmap(icon, &s, 1, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, 0, 0); else dc->DrawImage(icon, &p, k == 2 ? &r : 0, D2D1_INTERPOLATION_MODE_LINEAR, k == 3 ? D2D1_COMPOSITE_MODE_SOURCE_COPY : D2D1_COMPOSITE_MODE_SOURCE_OVER); } }
            else { dc->SetTransform(m); dc->DrawImage(k == 8 ? out : big, 0, 0, k == 5 ? D2D1_INTERPOLATION_MODE_CUBIC : k == 7 ? D2D1_INTERPOLATION_MODE_ANISOTROPIC : D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_COMPOSITE_MODE_SOURCE_OVER); }
            HRESULT hr = dc->EndDraw(); wait(); t = now() - t; if (hr) printf("%08lx\n", hr); if (!f) printf("  first %.2f\n", t); if (f > 1) { sum += t; if (t < best) best = t; }
        }
        printf("%-28s %.2f ms avg %.2f best\n", names[k], sum / 10, best);
    }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
