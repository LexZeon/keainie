// SPDX-License-Identifier: MIT
// Direct2D 的环境、工厂、设备背后没有公开文档的几格，WinUI 3 画字、画每一帧都用。号码、第几格、参数的样子是 tools/why
// 看程序怎么叫看到的；这里只看真 Windows 对画面、对别的公开接口起什么作用。
// 这一份只问环境第 10 格（所有裁剪外面再套的那一圈）和图层怎么凑：推进去以前套的、里面换的、弹出来那一刻的，各管什么。
#include <initguid.h>
#include <windows.h>
#include <d3d11.h>
#include <d2d1_1.h>
#include <stdio.h>
static const GUID IN_CONTEXT = {0x2ea67ed7, 0xd42e, 0x4c07, {0x9d, 0xd5, 0xa9, 0x1e, 0xa2, 0x3e, 0x01, 0xd2}};
static ID3D11Device *dev; static ID3D11DeviceContext *imm; static ID2D1Factory1 *factory; static ID2D1DeviceContext *dc; static IUnknown *more;
#define TELL(u, k, ...) ((void(__stdcall *)(void *, __VA_ARGS__))(*(void ***)(u))[k])
static ID3D11Texture2D *tex() { D3D11_TEXTURE2D_DESC d = {64, 32, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE}; ID3D11Texture2D *t = 0; dev->CreateTexture2D(&d, 0, &t); return t; }
static void look(const char *what, ID3D11Texture2D *t)
{
    D3D11_TEXTURE2D_DESC d; t->GetDesc(&d); d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; ID3D11Texture2D *s; dev->CreateTexture2D(&d, 0, &s); imm->CopyResource(s, t); D3D11_MAPPED_SUBRESOURCE m = {}; imm->Map(s, 0, D3D11_MAP_READ, 0, &m); DWORD seen[8]; int box[8][4], many[8], n = 0;
    for (int y = 0; y < 32; y++) for (int x = 0; x < 64; x++) { DWORD v = ((DWORD *)((BYTE *)m.pData + y * m.RowPitch))[x]; if (!v) continue; int i = 0; while (i < n && seen[i] != v) i++; if (i == n) { if (n == 8) continue; seen[n] = v; box[n][0] = box[n][2] = x; box[n][1] = box[n][3] = y; many[n++] = 0; } many[i]++; if (x < box[i][0]) box[i][0] = x; if (x > box[i][2]) box[i][2] = x; if (y < box[i][1]) box[i][1] = y; if (y > box[i][3]) box[i][3] = y; }
    printf("    %s:", what); if (!n) printf(" nothing"); for (int i = 0; i < n; i++) printf(" [%08lx %d..%d %d..%d n%d]", seen[i], box[i][0], box[i][2] + 1, box[i][1], box[i][3] + 1, many[i]); printf("\n"); imm->Unmap(s, 0); s->Release();
}
static ID2D1Bitmap1 *over(ID3D11Texture2D *t, D2D1_BITMAP_OPTIONS o = D2D1_BITMAP_OPTIONS_TARGET) { IDXGISurface *s; t->QueryInterface(__uuidof(IDXGISurface), (void **)&s); D2D1_BITMAP_PROPERTIES1 p = {{DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, o, 0}; ID2D1Bitmap1 *b = 0; dc->CreateBitmapFromDxgiSurface(s, &p, &b); s->Release(); return b; }
static ID2D1SolidColorBrush *paint;
static void around(const D2D1_RECT_F *r) { TELL(more, 10, const D2D1_RECT_F *, int)(more, r, 0); }
static void fill(D2D1_COLOR_F c) { paint->SetColor(c); dc->FillRectangle(D2D1::RectF(0, 0, 64, 32), paint); }
static void clip(const D2D1_RECT_F &r) { dc->PushAxisAlignedClip(r, D2D1_ANTIALIAS_MODE_ALIASED); }
static void push(int options, const D2D1_RECT_F *bounds = 0, ID2D1Geometry *mask = 0) { D2D1_LAYER_PARAMETERS1 p = {D2D1::InfiniteRect(), mask, D2D1_ANTIALIAS_MODE_ALIASED, D2D1::IdentityMatrix(), 1, 0, (D2D1_LAYER_OPTIONS1)options}; if (bounds) p.contentBounds = *bounds; dc->PushLayer(&p, 0); }
int main()
{
    setvbuf(stdout, 0, _IONBF, 0); if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm);
    IDXGIDevice *gx; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&gx); D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), 0, (void **)&factory); ID2D1Device *d2 = 0; factory->CreateDevice(gx, &d2); d2->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc);
    if (dc->QueryInterface(IN_CONTEXT, (void **)&more)) { printf("no more\n"); return 0; }
    const D2D1_COLOR_F red = {1, 0, 0, 1}, blue = {0, 0, 1, 1}, green = {0, 1, 0, 1}, half = {0, 0, 1, .5f}, none = {0, 0, 0, 0}; const D2D1_RECT_F a = {4, 2, 20, 10}, b = {12, 6, 40, 20}, c = {30, 12, 60, 30}; dc->CreateSolidColorBrush(red, &paint); ID2D1RectangleGeometry *shape; factory->CreateRectangleGeometry(D2D1::RectF(8, 0, 50, 16), &shape);
    ID3D11Texture2D *t = tex(); ID2D1Bitmap1 *target = over(t); dc->SetTarget(target);
    for (int o = 0; o < 4; o++) for (int k = 0; k < 17; k++)
    {
        if (o >= 2 && k != 0 && k != 2 && k != 6) continue;
        dc->SetTransform(D2D1::IdentityMatrix()); around(0); dc->BeginDraw(); dc->Clear(none); if (o & 1) fill(red); const char *n = "";
        switch (k)
        {
        case 0: n = "around, then a layer"; around(&a); push(o); fill(blue); dc->PopLayer(); break;
        case 1: n = "another one inside"; around(&a); push(o); around(&b); fill(blue); dc->PopLayer(); break;
        case 2: n = "only inside, after the drawing"; push(o); fill(blue); around(&a); dc->PopLayer(); break;
        case 3: n = "only inside, before the drawing"; push(o); around(&a); fill(blue); dc->PopLayer(); break;
        case 4: n = "taken off inside"; around(&a); push(o); around(0); fill(blue); dc->PopLayer(); break;
        case 5: n = "drawn after, set inside"; push(o); around(&a); dc->PopLayer(); fill(blue); break;
        case 6: n = "drawn after, set before and inside"; around(&a); push(o); around(&b); dc->PopLayer(); fill(blue); break;
        case 7: n = "drawn after, taken off inside"; around(&a); push(o); around(0); dc->PopLayer(); fill(blue); break;
        case 8: n = "two layers"; around(&a); push(o); around(&b); push(o); around(&c); fill(blue); dc->PopLayer(); fill(half); dc->PopLayer(); fill(half); break;
        case 9: n = "bounds and a mask"; push(o, &b, shape); fill(blue); around(&a); dc->PopLayer(); break;
        case 10: n = "with a clip outside"; clip(b); around(&a); push(o); fill(blue); dc->PopLayer(); dc->PopAxisAlignedClip(); break;
        case 11: n = "with a clip inside"; push(o); clip(b); fill(blue); dc->PopAxisAlignedClip(); around(&a); dc->PopLayer(); break;
        case 12: n = "moved inside"; dc->SetTransform(D2D1::Matrix3x2F::Translation(3, 1)); around(&a); push(o); dc->SetTransform(D2D1::IdentityMatrix()); around(&b); fill(blue); dc->PopLayer(); fill(half); break;
        case 13: n = "cleared inside"; around(&a); push(o); around(&b); dc->Clear(blue); dc->PopLayer(); break;
        case 14: n = "cleared inside, set after"; push(o); dc->Clear(blue); around(&a); dc->PopLayer(); break;
        case 15: n = "a clear with one around"; around(&a); dc->Clear(green); break;
        case 16: n = "set, popped, set again"; around(&a); push(o); fill(blue); around(&b); dc->PopLayer(); around(&c); fill(half); break;
        }
        HRESULT hr = dc->EndDraw(); printf("  options %d, %s: %08lx\n", o, n, hr); look("there", t);
    }
    HRESULT hr; around(0); dc->BeginDraw(); dc->Clear(red); dc->EndDraw(); around(&a); dc->BeginDraw(); dc->Clear(green); hr = dc->EndDraw(); printf("kept, a clear first %08lx\n", hr); look("there", t);
    around(0); dc->BeginDraw(); dc->Clear(red); dc->EndDraw(); around(&a); dc->BeginDraw(); fill(blue); dc->Clear(green); hr = dc->EndDraw(); printf("kept, a clear second %08lx\n", hr); look("there", t);
    around(0); dc->BeginDraw(); dc->Clear(red); push(0); around(&a); fill(blue); hr = dc->EndDraw(); printf("left open %08lx\n", hr); look("there", t); dc->BeginDraw(); fill(blue); hr = dc->EndDraw(); printf("next %08lx\n", hr); look("there", t); dc->BeginDraw(); dc->Clear(none); hr = dc->EndDraw(); printf("a clear %08lx\n", hr); look("there", t);
    return 0;
}
