// SPDX-License-Identifier: LGPL-2.1-or-later
// 特效图用六种插值画出来什么样（filter）；给自己写的特效设属性时先问什么、问不到还设不设（set）。库 d2d1 d3d11 ole32 dxguid uuid
#define _WIN32_WINNT 0x0A00
#define INITGUID
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <d3d11.h>
#include <d2d1_1.h>
#include <initializer_list>
#include <d2d1effects.h>
#include <d2d1effectauthor.h>
#ifndef min
#define min(a, b) ((a) < (b) ? (a) : (b))
#endif
#ifdef __GNUC__   // 不链 C++ 运行库也编得过
extern "C" { void *_ZTVN10__cxxabiv120__si_class_type_infoE[8]; void *_ZTVN10__cxxabiv117__class_type_infoE[8]; void __cxa_pure_virtual() {} }
#endif
static ID2D1Factory1 *fac; static ID2D1Device *dev; static ID2D1DeviceContext *dc;
static const GUID CLSID_Mine = {0x5e7a11c0, 0x1111, 0x4222, {0x83, 0x33, 1, 2, 3, 4, 5, 6}};
static void start()
{
    ID3D11Device *d; IDXGIDevice *x; D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &d, 0, 0); d->QueryInterface(__uuidof(IDXGIDevice), (void **)&x);
    D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), 0, (void **)&fac); fac->CreateDevice(x, &dev); dev->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc);
}
static ID2D1Bitmap1 *bitmap(UINT w, UINT h, const void *bits, D2D1_BITMAP_OPTIONS o)
{
    D2D1_BITMAP_PROPERTIES1 p = {{DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, o, 0}; ID2D1Bitmap1 *b = 0; D2D1_SIZE_U s = {w, h}; HRESULT hr = dc->CreateBitmap(s, bits, w * 4, &p, &b); if (FAILED(hr)) printf("bitmap %08lx\n", hr); return b;
}
// ---- filter
static void filter()
{
    static UINT32 px[24 * 16]; for (int y = 0; y < 16; y++) for (int x = 0; x < 24; x++) { UINT a = x < 2 ? 0x80 : 0xff, r = (x * 37 + y * 11) % 256, g = ((x ^ y) & 3) * 80, b = (x / 4 + y / 4) % 2 * 255; px[y * 24 + x] = a << 24 | (r * a / 255) << 16 | (g * a / 255) << 8 | (b * a / 255); }
    ID2D1Bitmap1 *src = bitmap(24, 16, px, D2D1_BITMAP_OPTIONS_NONE), *to = bitmap(64, 48, 0, D2D1_BITMAP_OPTIONS_TARGET), *back = bitmap(64, 48, 0, (D2D1_BITMAP_OPTIONS)(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW));
    ID2D1Effect *e, *move; dc->CreateEffect(CLSID_D2D1ColorMatrix, &e); e->SetInput(0, src); dc->CreateEffect(CLSID_D2D12DAffineTransform, &move); move->SetInput(0, src); D2D1_MATRIX_3X2_F by = {1, 0, 0, 1, 3, 2}; move->SetValue(D2D1_2DAFFINETRANSFORM_PROP_TRANSFORM_MATRIX, by);
    ID2D1Image *out, *moved; e->GetOutput(&out); move->GetOutput(&moved); static const float scales[][2] = {{1, 1}, {.5f, .5f}, {.3f, .4f}, {2, 2}, {1.7f, .6f}};
    static const char *const names[] = {"bitmap", "effect", "moved"}; ID2D1Image *const images[] = {src, out, moved}; const D2D1_RECT_F part = {4, 3, 20, 13}; const D2D1_POINT_2F at = {5, 4};
    for (int s = 0; s < 5; s++) for (int mode = 0; mode < 6; mode++) for (int r = 0; r < 2; r++) for (int i = 0; i < 3; i++) for (int comp = 0; comp < (r ? 2 : 1); comp++)
    {
        D2D1_MATRIX_3X2_F m = {scales[s][0], 0, 0, scales[s][1], 2.5f, 1.25f}; D2D1_COLOR_F c = {.2f, .4f, .6f, 1}; dc->SetTarget(to); dc->BeginDraw(); dc->SetTransform(D2D1::Matrix3x2F::Identity()); dc->Clear(c); dc->SetTransform(m);
        dc->DrawImage(images[i], r ? &at : 0, r ? &part : 0, (D2D1_INTERPOLATION_MODE)mode, comp ? D2D1_COMPOSITE_MODE_SOURCE_COPY : D2D1_COMPOSITE_MODE_SOURCE_OVER); HRESULT hr = dc->EndDraw(); D2D1_MAPPED_RECT map; back->CopyFromBitmap(0, to, 0); back->Map(D2D1_MAP_OPTIONS_READ, &map);
        printf("%.1f %.1f mode %d %s%s%s: %08lx", scales[s][0], scales[s][1], mode, r ? "part " : "", names[i], comp ? " copy" : "", hr); for (int y = 3; y < 30; y += 6) for (int x = 4; x < 50; x += 9) printf(" %06x", *(UINT32 *)(map.bits + y * map.pitch + x * 4) & 0xffffff); printf("\n"); back->Unmap();
    }
}
// ---- set
static HRESULT sizehr, valuehr, sethr; static UINT tell; static BYTE held[64]; static char calls[512]; static void note(const char *t) { strcat(calls, t); }
struct Mine : ID2D1EffectImpl
{
    LONG refs; STDMETHODIMP QueryInterface(REFIID i, void **o) { if (i == __uuidof(ID2D1EffectImpl) || i == __uuidof(IUnknown)) { *o = this; AddRef(); return S_OK; } *o = 0; return E_NOINTERFACE; } STDMETHODIMP_(ULONG) AddRef() { return InterlockedIncrement(&refs); } STDMETHODIMP_(ULONG) Release() { return InterlockedDecrement(&refs); }
    STDMETHODIMP Initialize(ID2D1EffectContext *, ID2D1TransformGraph *) { return S_OK; } STDMETHODIMP PrepareForRender(D2D1_CHANGE_TYPE) { return S_OK; } STDMETHODIMP SetGraph(ID2D1TransformGraph *) { return S_OK; }
};
static Mine one;
static HRESULT CALLBACK create(IUnknown **o) { one.refs = 1; *o = &one; return S_OK; }
static HRESULT CALLBACK getter(const IUnknown *, BYTE *data, UINT32 size, UINT32 *actual) { char t[64]; HRESULT hr = data ? valuehr : sizehr; sprintf(t, " get(%s %u%s)", data ? "data" : "null", size, actual ? "" : " no count"); note(t); if (actual) *actual = tell; if (data && SUCCEEDED(hr)) memcpy(data, held, min(size, tell)); return hr; }
static HRESULT CALLBACK setter(IUnknown *, const BYTE *data, UINT32 size) { char t[64]; sprintf(t, " set(%s%u %02x)", data ? "" : "null ", size, data && size ? *data : 0); note(t); if (SUCCEEDED(sethr) && data) memcpy(held, data, min(size, 64u)); return sethr; }
static void sets()
{
    static const WCHAR *const kinds[] = {L"blob", L"float", L"vector4", L"string", L"uint32", L"bool"}; static const UINT sizes[] = {12, 4, 16, 8, 4, 4}; static const D2D1_PROPERTY_TYPE types[] = {D2D1_PROPERTY_TYPE_BLOB, D2D1_PROPERTY_TYPE_FLOAT, D2D1_PROPERTY_TYPE_VECTOR4, D2D1_PROPERTY_TYPE_STRING, D2D1_PROPERTY_TYPE_UINT32, D2D1_PROPERTY_TYPE_BOOL};
    for (int k = 0; k < 6; k++) for (int reader = 0; reader < 2; reader++)
    {
        WCHAR xml[1024]; wsprintfW(xml, L"<?xml version='1.0'?><Effect><Property name='DisplayName' type='string' value='M'/><Property name='Author' type='string' value='M'/><Property name='Category' type='string' value='M'/><Property name='Description' type='string' value='M'/><Inputs/><Property name='It' type='%s'><Property name='DisplayName' type='string' value='It'/></Property></Effect>", kinds[k]);
        D2D1_PROPERTY_BINDING bind = {L"It", setter, reader ? getter : 0}; GUID id = CLSID_Mine; id.Data2 = (WORD)(k * 2 + reader); HRESULT hr = fac->RegisterEffectFromString(id, xml, &bind, 1, create); ID2D1Effect *e = 0; calls[0] = 0; sizehr = valuehr = sethr = S_OK; tell = sizes[k]; HRESULT made = dc->CreateEffect(id, &e); printf("%ls%s: %08lx %08lx%s\n", kinds[k], reader ? "" : " no getter", hr, made, calls); if (!e) continue;
        static const struct { const char *name; HRESULT size, value, set; int more; } ways[] = {{"fine", 0, 0, 0, 0}, {"value not there", 0, (HRESULT)0x8007139f, 0, 0}, {"value fails", 0, E_FAIL, 0, 0}, {"value not implemented", 0, E_NOTIMPL, 0, 0}, {"size fails", (HRESULT)0x8007139f, (HRESULT)0x8007139f, 0, 0}, {"size says 0", 0, 0, 0, -100}, {"size says more", 0, 0, 0, 4}, {"set fails", 0, 0, E_ABORT, 0}, {"set false", 0, 0, S_FALSE, 0}, {"both false", S_FALSE, S_FALSE, 0, 0}};
        for (auto &w : ways) for (int how = 0; how < 6; how++)
        {
            memset(held, 0, sizeof held); if (*kinds[k] == L's') memcpy(held, L"abc", 8); sizehr = w.size; valuehr = w.value; sethr = w.set; tell = w.more < 0 ? 0 : sizes[k] + w.more; BYTE data[32] = {1, 0, 0, 0, 2}; if (*kinds[k] == L's') memcpy(data, L"xyz", 8); if (how == 1) memcpy(data, held, sizeof data); calls[0] = 0;
            UINT n = sizes[k]; D2D1_PROPERTY_TYPE t = how == 2 ? D2D1_PROPERTY_TYPE_UNKNOWN : how == 3 ? D2D1_PROPERTY_TYPE_CLSID : types[k]; if (how == 4) n += 4; if (how == 5) n = 0;
            hr = e->SetValue(0, t, data, n); printf("  %s, %s: %08lx%s\n", w.name, how == 0 ? "new" : how == 1 ? "same" : how == 2 ? "untyped" : how == 3 ? "wrong type" : how == 4 ? "longer" : "nothing", hr, calls);
        }
        for (auto &w : ways) { BYTE data[32] = {0}; sizehr = w.size; valuehr = w.value; tell = w.more < 0 ? 0 : sizes[k] + w.more; calls[0] = 0; hr = e->GetValue(0, types[k], data, sizes[k]); printf("  read, %s: %08lx%s", w.name, hr, calls); calls[0] = 0; printf(" size %u%s", e->GetValueSize(0), calls); calls[0] = 0; printf(" type %d%s\n", e->GetType(0), calls); }
    }
}
// ---- near：什么样算「没变」
static float number(UINT32 b) { float f; memcpy(&f, &b, 4); return f; }
static void near_()
{
    static const UINT32 olds[] = {0, 0x3f800000, 0x42c80000, 0x7fc00000, 0x7f800000, 0x80000000, 0x00800000, 0x4b800000}, steps[] = {0, 1, 2, 3, 4, 8, 16, 32, 64, 128, 256, 1024, 0x80000000u};
    for (int reader = 0; reader < 2; reader++) for (int wide = 0; wide < 3; wide++)
    {
        static const WCHAR *const kinds[] = {L"float", L"vector4", L"matrix3x2"}; static const UINT sizes[] = {4, 16, 24}; static const D2D1_PROPERTY_TYPE types[] = {D2D1_PROPERTY_TYPE_FLOAT, D2D1_PROPERTY_TYPE_VECTOR4, D2D1_PROPERTY_TYPE_MATRIX_3X2};
        WCHAR xml[1024]; wsprintfW(xml, L"<?xml version='1.0'?><Effect><Property name='DisplayName' type='string' value='M'/><Property name='Author' type='string' value='M'/><Property name='Category' type='string' value='M'/><Property name='Description' type='string' value='M'/><Inputs/><Property name='It' type='%s'><Property name='DisplayName' type='string' value='It'/></Property></Effect>", kinds[wide]);
        D2D1_PROPERTY_BINDING bind = {L"It", setter, reader ? getter : 0}; GUID id = CLSID_Mine; id.Data3 = (WORD)(0x4300 + wide * 2 + reader); HRESULT hr = fac->RegisterEffectFromString(id, xml, &bind, 1, create); ID2D1Effect *e = 0; sizehr = valuehr = sethr = S_OK; tell = sizes[wide]; hr = dc->CreateEffect(id, &e); printf("%ls%s: %08lx\n", kinds[wide], reader ? "" : " no getter", hr); if (!e) continue;
        for (UINT32 o : olds) for (UINT32 st : steps)
        {
            UINT32 a[6] = {0}, b[6] = {0}, r[6] = {0}; a[wide ? 1 : 0] = o; b[wide ? 1 : 0] = st == 0x80000000u ? o ^ st : o + st; memset(held, 0, sizeof held); calls[0] = 0; e->SetValue(0, types[wide], (BYTE *)a, sizes[wide]); memcpy(held, a, sizes[wide]); char one[512]; strcpy(one, calls); calls[0] = 0;
            hr = e->SetValue(0, types[wide], (BYTE *)b, sizes[wide]); HRESULT h2 = e->GetValue(0, types[wide], (BYTE *)r, sizes[wide]); printf("  %08x then +%x: %08lx %s back %08lx %08x\n", o, st, hr, strstr(calls, "set(") ? "set" : "skipped", h2, r[wide ? 1 : 0]);
        }
        for (UINT32 t : {0x2edbe6ffu, 0x322bcc77u, 0x33d6bf95u, 0x358637bdu, 0x38d1b717u, 0x3a83126fu}) { UINT32 a[6] = {0}, b[6] = {0}; b[0] = t; memset(held, 0, sizeof held); e->SetValue(0, types[wide], (BYTE *)a, sizes[wide]); memset(held, 0, sizeof held); calls[0] = 0; e->SetValue(0, types[wide], (BYTE *)b, sizes[wide]); printf("  0 then %g: %s\n", number(t), strstr(calls, "set(") ? "set" : "skipped"); }
    }
}
// ---- kernel：每种取样在每个倍数下，每个像素用了哪几格、各多少
static ID2D1Bitmap1 *floats(UINT w, UINT h, const void *bits, D2D1_BITMAP_OPTIONS o)
{
    D2D1_BITMAP_PROPERTIES1 p = {{DXGI_FORMAT_R32G32B32A32_FLOAT, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, o, 0}; ID2D1Bitmap1 *b = 0; D2D1_SIZE_U s = {w, h}; HRESULT hr = dc->CreateBitmap(s, bits, w * 16, &p, &b); if (FAILED(hr)) printf("bitmap %08lx\n", hr); return b;
}
enum { N = 40, TALL = 12 };
static float spike[N * TALL][N][4];
static void kernel(int from, int to, int down)
{
    for (int k = 0; k < N; k++) for (int j = 0; j < TALL; j++) for (int x = 0; x < N; x++) { float *p = spike[k * TALL + j][x]; p[0] = x == k; p[1] = j == TALL / 2; p[2] = x == k && j == TALL / 2; p[3] = 1; }
    ID2D1Bitmap1 *src = floats(N, N * TALL, spike, D2D1_BITMAP_OPTIONS_NONE); UINT W = 128, H = N * TALL + 8; ID2D1Bitmap1 *to_ = floats(W, H, 0, D2D1_BITMAP_OPTIONS_TARGET), *back = floats(W, H, 0, (D2D1_BITMAP_OPTIONS)(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)); if (!src || !to_ || !back) return;
    static const float scales[] = {3, 2, 1.5f, 1.2f, 1, .95f, .9f, .75f, .6f, .5f, .45f, .4f, .3f, .25f, .2f, .15f, .125f, .1f};
    for (int s = from; s < to; s++) for (int mode = 1; mode < 6; mode++) for (int off = 0; off < 2; off++)
    {
        float at = off ? .3f : 0, sy = down ? .5f : 1; D2D1_MATRIX_3X2_F m = {scales[s], 0, 0, sy, at, 0}; D2D1_COLOR_F c = {0, 0, 0, 1}; dc->SetTarget(to_); dc->BeginDraw(); dc->SetTransform(D2D1::Matrix3x2F::Identity()); dc->Clear(c); dc->SetTransform(m); dc->DrawBitmap(src, 0, 1, (D2D1_INTERPOLATION_MODE)mode, 0, 0); HRESULT hr = dc->EndDraw(); D2D1_MAPPED_RECT map; back->CopyFromBitmap(0, to_, 0); back->Map(D2D1_MAP_OPTIONS_READ, &map); printf("x%g y%g mode %d at %g: %08lx\n", scales[s], sy, mode, at, hr);
        int mid = (int)(N / 2 * scales[s]), cnt = 0; for (int x = -1; x < 6; x++) { int px = x < 0 ? 1 : mid + x; if (px >= (int)(N * scales[s])) break; printf("  %d:", px); for (int k = 0; k < N; k++) { float *p = (float *)(map.bits + (int)((k * TALL + TALL / 2) * sy) * map.pitch + px * 16); if (p[0] > 1e-5f || p[0] < -1e-5f) printf(" %d:%.4f", k, p[0]); } printf("\n"); cnt++; }
        printf("  rows:"); int px = mid; for (int y = 0; y < TALL + 2; y++) { float *p = (float *)(map.bits + (int)(20 * TALL * sy + y) * map.pitch + px * 16); if (p[1] > 1e-5f || p[1] < -1e-5f) printf(" %d:%.4f", y, p[1]); } printf("\n"); back->Unmap();
    }
}
// ---- edge2：门槛到底在哪（门槛两边都试，谁在前谁在后都试）
static void close_()
{
    WCHAR xml[1024]; wsprintfW(xml, L"<?xml version='1.0'?><Effect><Property name='DisplayName' type='string' value='M'/><Property name='Author' type='string' value='M'/><Property name='Category' type='string' value='M'/><Property name='Description' type='string' value='M'/><Inputs/><Property name='It' type='vector4'><Property name='DisplayName' type='string' value='It'/></Property></Effect>");
    D2D1_PROPERTY_BINDING bind = {L"It", setter, getter}; GUID id = CLSID_Mine; id.Data3 = 0x4444; fac->RegisterEffectFromString(id, xml, &bind, 1, create); ID2D1Effect *e = 0; sizehr = valuehr = sethr = S_OK; tell = 16; dc->CreateEffect(id, &e); if (!e) return;
    static const float pairs[][2] = {{0, 1.1e-6f}, {0, 1.19e-6f}, {0, 1.2e-6f}, {0, 1.3e-6f}, {0, 2e-6f}, {1.1e-6f, 0}, {1.3e-6f, 0}, {2e-6f, 0}, {1e-4f, 0}, {1e-20f, 0}, {1e-30f, 1e-20f}, {1e-20f, 1e-30f}, {1, 2}, {2, 1}, {-1, 1}, {1e-7f, 2e-7f}, {1e-3f, 1.000001e-3f}, {1e30f, 1.000001e30f}, {1e30f, 1.00001e30f}};
    for (auto &p : pairs) for (int at = 0; at < 4; at += 3) { float a[4] = {3, 4, 5, 6}, b[4] = {3, 4, 5, 6}; a[at] = p[0]; b[at] = p[1]; memcpy(held, a, 16); calls[0] = 0; e->SetValue(0, D2D1_PROPERTY_TYPE_VECTOR4, (BYTE *)b, 16); printf("  %g then %g at %d: %s\n", p[0], p[1], at, strstr(calls, "set(") ? "set" : "skipped"); }
    static const UINT32 olds[] = {0x3f800000, 0x3fa00000, 0x3fc00000, 0x3ffffff0, 0xbf800000, 0x42c80000}; for (UINT32 o : olds) for (int st = -18; st < 19; st++) { UINT32 a[4] = {o}, b[4] = {o + st}; memset(held, 0, sizeof held); memcpy(held, a, 16); calls[0] = 0; e->SetValue(0, D2D1_PROPERTY_TYPE_VECTOR4, (BYTE *)b, 16); if (abs(st) > 4) printf("  %08x %+d: %s\n", o, st, strstr(calls, "set(") ? "set" : "skipped"); }
}
// ---- spot：一个亮点画出来散到哪（转着、斜着、缩得很小、放大），六种取样
static void spot()
{
    enum { M = 256 }; static float px[M * M][4]; for (int i = 0; i < M * M; i++) px[i][3] = 1; px[128 * M + 128][0] = 1; px[120 * M + 128][1] = 1; px[128 * M + 120][2] = 1; ID2D1Bitmap1 *src = floats(M, M, px, D2D1_BITMAP_OPTIONS_NONE), *to_ = floats(64, 64, 0, D2D1_BITMAP_OPTIONS_TARGET), *back = floats(64, 64, 0, (D2D1_BITMAP_OPTIONS)(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)); if (!src || !to_ || !back) return;
    static const struct { float a, b, c, d; } ms[] = {{.05f, 0, 0, .05f}, {.02f, 0, 0, .1f}, {.25f, 0, 0, .5f}, {0, .5f, -.5f, 0}, {-.5f, 0, 0, .5f}, {.4330127f, .25f, -.25f, .4330127f}, {.8660254f, .5f, -.5f, .8660254f}, {1.732051f, 1, -1, 1.732051f}, {.5f, .25f, 0, .5f}, {.1f, .1f, -.1f, .1f}, {.25f, 0, .25f, 1}, {2, 0, 0, .25f}, {.9999f, 0, 0, .9999f}, {.999f, 0, 0, .99f}};
    for (auto &q : ms) for (int mode = 1; mode < 6; mode++)
    {
        D2D1_MATRIX_3X2_F m = {q.a, q.b, q.c, q.d, 32.3f - (128.5f * q.a + 128.5f * q.c), 32.1f - (128.5f * q.b + 128.5f * q.d)}; D2D1_COLOR_F c = {0, 0, 0, 1}; dc->SetTarget(to_); dc->BeginDraw(); dc->SetTransform(D2D1::Matrix3x2F::Identity()); dc->Clear(c); dc->SetTransform(m); dc->DrawBitmap(src, 0, 1, (D2D1_INTERPOLATION_MODE)mode, 0, 0); HRESULT hr = dc->EndDraw(); D2D1_MAPPED_RECT map; back->CopyFromBitmap(0, to_, 0); back->Map(D2D1_MAP_OPTIONS_READ, &map);
        printf("%g %g %g %g mode %d: %08lx\n", q.a, q.b, q.c, q.d, mode, hr); for (int y = 29; y < 36; y++) { printf("  "); for (int x = 29; x < 36; x++) { float *p = (float *)(map.bits + y * map.pitch + x * 16); printf(" %.5f", p[0]); } printf("\n"); } back->Unmap();
    }
}
// ---- rim：画面边上那一圈、取一块来画时边上借不借外面的颜色
static void rim()
{
    enum { M = 24 }; static float px[M * M][4]; for (int y = 0; y < M; y++) for (int x = 0; x < M; x++) { float *p = px[y * M + x]; p[0] = (x * 7 + y * 3) % 11 / 11.f; p[1] = x == 0 || x == M - 1 ? 1.f : 0; p[2] = x == 7 || x == 16 ? 1.f : 0; p[3] = 1; }
    ID2D1Bitmap1 *src = floats(M, M, px, D2D1_BITMAP_OPTIONS_NONE), *to_ = floats(64, 64, 0, D2D1_BITMAP_OPTIONS_TARGET), *back = floats(64, 64, 0, (D2D1_BITMAP_OPTIONS)(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)); if (!src || !to_ || !back) return;
    static const float scales[] = {.3f, .5f, 1, 2}; static const D2D1_RECT_F parts[] = {{0, 0, 24, 24}, {8, 8, 16, 16}, {8.5f, 8, 15.75f, 16}, {-4, -4, 10, 10}}; static const char *const ways[] = {"bitmap", "image", "brush", "image brush"};
    for (float s : scales) for (auto &r : parts) for (int mode = 1; mode < 6; mode++) for (int way = 0; way < 4; way++)
    {
        D2D1_MATRIX_3X2_F m = {s, 0, 0, s, 4.3f, 6.1f}; D2D1_COLOR_F c = {.25f, .25f, .25f, 1}; dc->SetTarget(to_); dc->BeginDraw(); dc->SetTransform(D2D1::Matrix3x2F::Identity()); dc->Clear(c); dc->SetTransform(m); D2D1_INTERPOLATION_MODE im = (D2D1_INTERPOLATION_MODE)mode; D2D1_RECT_F d = {0, 0, r.right - r.left, r.bottom - r.top};
        if (way == 0) dc->DrawBitmap(src, &d, 1, im, &r, 0); else if (way == 1) dc->DrawImage(src, 0, &r, im, D2D1_COMPOSITE_MODE_SOURCE_OVER);
        else if (way == 2) { ID2D1BitmapBrush1 *b = 0; D2D1_BITMAP_BRUSH_PROPERTIES1 bp = {D2D1_EXTEND_MODE_WRAP, D2D1_EXTEND_MODE_CLAMP, im}; dc->CreateBitmapBrush(src, &bp, 0, &b); if (b) { dc->FillRectangle(&r, b); b->Release(); } }
        else { ID2D1ImageBrush *b = 0; D2D1_IMAGE_BRUSH_PROPERTIES bp = {r, D2D1_EXTEND_MODE_WRAP, D2D1_EXTEND_MODE_CLAMP, im}; dc->CreateImageBrush(src, &bp, 0, &b); if (b) { dc->FillRectangle(&r, b); b->Release(); } }
        HRESULT hr = dc->EndDraw(); D2D1_MAPPED_RECT map; back->CopyFromBitmap(0, to_, 0); back->Map(D2D1_MAP_OPTIONS_READ, &map); printf("x%g part %g %g mode %d %s: %08lx", s, r.left, r.right, mode, ways[way], hr); for (int y = 6; y < 20; y += 5) { printf(" |"); for (int x = 3; x < 30; x += x < 7 ? 1 : 4) { float *p = (float *)(map.bits + y * map.pitch + x * 16); printf(" %.2f,%.2f,%.2f", p[0], p[1], p[2]); } } printf("\n"); back->Unmap();
    }
}
// ---- frame：DrawImage 的外框：不给来源框、整张、一块、比图大，三种合成，位图和特效
static void frame()
{
    enum { M = 12 }; static float px[M * M][4]; for (int y = 0; y < M; y++) for (int x = 0; x < M; x++) { float *p = px[y * M + x]; p[0] = (x + 1) / 16.f; p[1] = (y + 1) / 16.f; p[2] = (x + y) % 2; p[3] = 1; }
    ID2D1Bitmap1 *src = floats(M, M, px, D2D1_BITMAP_OPTIONS_NONE), *to_ = floats(48, 48, 0, D2D1_BITMAP_OPTIONS_TARGET), *back = floats(48, 48, 0, (D2D1_BITMAP_OPTIONS)(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)); if (!src || !to_ || !back) return;
    ID2D1Effect *e; dc->CreateEffect(CLSID_D2D1ColorMatrix, &e); e->SetInput(0, src); ID2D1Image *out; e->GetOutput(&out); ID2D1Image *const images[] = {src, out}; static const char *const names[] = {"bitmap", "effect"};
    static const struct { const char *name; int given, at; D2D1_RECT_F r; } ways[] = {{"none", 0, 0, {0}}, {"none moved", 0, 1, {0}}, {"whole", 1, 0, {0, 0, 12, 12}}, {"part", 1, 1, {3, 4, 9, 10}}, {"odd part", 1, 1, {3.4f, 4, 9.25f, 10.5f}}, {"beyond", 1, 1, {-3, -2, 15, 14}}, {"outside", 1, 1, {20, 20, 30, 30}}, {"backwards", 1, 1, {9, 10, 3, 4}}};
    static const float ms[][4] = {{1, 0, 0, 1}, {2, 0, 0, 2}, {.5f, 0, 0, .5f}, {.8660254f, .5f, -.5f, .8660254f}}; static const int filters[] = {0, 1, 2, 5}, comps[] = {D2D1_COMPOSITE_MODE_SOURCE_OVER, D2D1_COMPOSITE_MODE_SOURCE_COPY, D2D1_COMPOSITE_MODE_BOUNDED_SOURCE_COPY, D2D1_COMPOSITE_MODE_SOURCE_IN, D2D1_COMPOSITE_MODE_PLUS}; static const char *const cn[] = {"over", "copy", "bounded", "in", "plus"};
    for (int k = 0; k < 4; k++) for (auto &w : ways) for (int i = 0; i < 2; i++) for (int f : filters) for (int c = 0; c < 5; c++)
    {
        if (c && f > 1) continue; const float *q = ms[k]; D2D1_MATRIX_3X2_F m = {q[0], q[1], q[2], q[3], k == 3 ? 18.3f : 8.3f, 7.6f}; D2D1_COLOR_F bg = {.5f, .5f, .5f, .5f}; D2D1_POINT_2F at = {2.25f, 1}; dc->SetTarget(to_); dc->BeginDraw(); dc->SetTransform(D2D1::Matrix3x2F::Identity()); dc->Clear(bg); dc->SetTransform(m);
        dc->DrawImage(images[i], w.at ? &at : 0, w.given ? &w.r : 0, (D2D1_INTERPOLATION_MODE)f, (D2D1_COMPOSITE_MODE)comps[c]); HRESULT hr = dc->EndDraw(); D2D1_MAPPED_RECT map; back->CopyFromBitmap(0, to_, 0); back->Map(D2D1_MAP_OPTIONS_READ, &map);
        printf("%g,%g %s %s mode %d %s: %08lx\n", q[0], q[1], w.name, names[i], f, cn[c], hr); float *mid = (float *)(map.bits + 13 * map.pitch); printf("   row"); for (int x = 6; x < 36; x += x < 12 ? 1 : 2) printf(" %.2f,%.2f,%.2f", mid[x * 4], mid[x * 4 + 1], mid[x * 4 + 3]); printf("\n   col"); for (int y = 5; y < 34; y += y < 11 ? 1 : 2) { float *p = (float *)(map.bits + y * map.pitch + 13 * 16); printf(" %.2f,%.2f,%.2f", p[0], p[1], p[3]); } printf("\n"); back->Unmap();
    }
}
// ---- corner：DrawImage 的倍数、不抗锯齿、带裁剪、不看透明度的格式
static void corner()
{
    enum { M = 12 }; static BYTE px[M * M * 4]; for (int y = 0; y < M; y++) for (int x = 0; x < M; x++) { BYTE *p = px + (y * M + x) * 4; p[2] = (x + 1) * 16; p[1] = (y + 1) * 16; p[0] = (x + y) % 2 * 255; p[3] = 255; }
    static BYTE low[M * M * 4]; memcpy(low, px, sizeof(px)); for (int i = 3; i < (int)sizeof(low); i += 4) low[i] = 77;
    ID2D1Bitmap1 *to_ = floats(48, 48, 0, D2D1_BITMAP_OPTIONS_TARGET), *back = floats(48, 48, 0, (D2D1_BITMAP_OPTIONS)(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)); if (!to_ || !back) return;
    static const int comps[] = {D2D1_COMPOSITE_MODE_SOURCE_OVER, D2D1_COMPOSITE_MODE_SOURCE_COPY, D2D1_COMPOSITE_MODE_BOUNDED_SOURCE_COPY, D2D1_COMPOSITE_MODE_SOURCE_IN}; static const char *const cn[] = {"over", "copy", "bounded", "in"};
    static const struct { const char *name; float image, page; int pixels, alias, clip, ignore; } hows[] = {{"plain", 96, 96, 0, 0, 0, 0}, {"image192", 192, 96, 0, 0, 0, 0}, {"page192", 96, 192, 0, 0, 0, 0}, {"both192", 192, 192, 0, 0, 0, 0}, {"image192 pixels", 192, 96, 1, 0, 0, 0}, {"page192 pixels", 96, 192, 1, 0, 0, 0}, {"alias", 96, 96, 0, 1, 0, 0}, {"clip", 96, 96, 0, 0, 1, 0}, {"clip alias", 96, 96, 0, 0, 2, 0}, {"ignore", 96, 96, 0, 0, 0, 1}};
    for (auto &h : hows)
    {
        D2D1_BITMAP_PROPERTIES1 bp = {{DXGI_FORMAT_B8G8R8A8_UNORM, h.ignore ? D2D1_ALPHA_MODE_IGNORE : D2D1_ALPHA_MODE_PREMULTIPLIED}, h.image, h.image, D2D1_BITMAP_OPTIONS_NONE, 0}; D2D1_SIZE_U sz = {M, M}; ID2D1Bitmap1 *src = 0; HRESULT made = dc->CreateBitmap(sz, h.ignore ? low : px, M * 4, &bp, &src); if (!src) { printf("%s make %08lx\n", h.name, made); continue; }
        ID2D1Effect *e; dc->CreateEffect(CLSID_D2D1ColorMatrix, &e); e->SetInput(0, src); ID2D1Image *out; e->GetOutput(&out); ID2D1Image *const images[] = {src, out}; static const char *const names[] = {"bitmap", "effect"};
        for (int w = 0; w < 2; w++) for (int i = 0; i < 2; i++) for (int f = 0; f < 2; f++) for (int c = 0; c < 4; c++)
        {
            D2D1_RECT_F part = {2, 1, 5.5f, 5}, clip = {4.3f, 3.2f, 9.6f, 8.7f}; D2D1_MATRIX_3X2_F m = {1.25f, 0, 0, 1.25f, 3.3f, 2.6f}; D2D1_COLOR_F bg = {.5f, .5f, .5f, .5f}; dc->SetTarget(to_); dc->SetDpi(h.page, h.page); dc->SetUnitMode(h.pixels ? D2D1_UNIT_MODE_PIXELS : D2D1_UNIT_MODE_DIPS); dc->SetAntialiasMode(h.alias ? D2D1_ANTIALIAS_MODE_ALIASED : D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            dc->BeginDraw(); dc->SetTransform(D2D1::Matrix3x2F::Identity()); dc->Clear(bg); if (h.clip) dc->PushAxisAlignedClip(clip, h.clip == 1 ? D2D1_ANTIALIAS_MODE_PER_PRIMITIVE : D2D1_ANTIALIAS_MODE_ALIASED); dc->SetTransform(m); dc->DrawImage(images[i], 0, w ? &part : 0, (D2D1_INTERPOLATION_MODE)f, (D2D1_COMPOSITE_MODE)comps[c]); if (h.clip) dc->PopAxisAlignedClip(); HRESULT hr = dc->EndDraw(); D2D1_MAPPED_RECT map; back->CopyFromBitmap(0, to_, 0); back->Map(D2D1_MAP_OPTIONS_READ, &map);
            printf("%s %s %s mode %d %s: %08lx\n", h.name, w ? "part" : "none", names[i], f, cn[c], hr); float *mid = (float *)(map.bits + 6 * map.pitch); printf("   row"); for (int x = 0; x < 44; x += x < 14 ? 1 : 3) printf(" %.2f,%.2f,%.2f", mid[x * 4], mid[x * 4 + 1], mid[x * 4 + 3]); printf("\n   col"); for (int y = 0; y < 44; y += y < 14 ? 1 : 3) { float *p = (float *)(map.bits + y * map.pitch + 6 * 16); printf(" %.2f,%.2f,%.2f", p[0], p[1], p[3]); } printf("\n"); back->Unmap();
        }
        src->Release(); dc->SetDpi(96, 96); dc->SetUnitMode(D2D1_UNIT_MODE_DIPS); dc->SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
}
int main(int c, char **v) { setvbuf(stdout, 0, _IONBF, 0); start(); const char *w = c > 1 ? v[1] : "filter"; if (!strcmp(w, "set")) sets(); else if (!strcmp(w, "near")) near_(); else if (!strcmp(w, "close")) close_(); else if (!strcmp(w, "spot")) spot(); else if (!strcmp(w, "rim")) rim(); else if (!strcmp(w, "frame")) frame(); else if (!strcmp(w, "corner")) corner(); else if (!strcmp(w, "big")) kernel(0, 9, 0); else if (!strcmp(w, "little")) kernel(9, 18, 0); else if (!strcmp(w, "down")) kernel(4, 14, 1); else filter(); printf("done\n"); TerminateProcess(GetCurrentProcess(), 0); }
