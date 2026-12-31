// SPDX-License-Identifier: MIT
// 可视块上那几个「怎么画」的开关：边缘软硬、放大时取点、背面看不看得见、半透明是整枝算还是一块块算、和底下怎么混、
// 前后次序、照谁的变换走。每一格先看收不收、答什么，再抄屏看颜色。公开接口（IDCompositionVisual、Visual2、Visual3）。
#define _WIN32_WINNT 0x0a00
#include <initguid.h>
#include <windows.h>
#include <d3d11_3.h>
#include <d2d1_2.h>
#include <dcomp.h>
#include <stdio.h>
#include <math.h>
#ifdef _MSC_VER
#pragma comment(lib, "user32.lib")
#pragma comment(lib, "gdi32.lib")
#pragma comment(lib, "ole32.lib")
#endif
#ifdef __MINGW32__
__CRT_UUID_DECL(IDCompositionSurface, 0xbb8a4953, 0x2c99, 0x4f5a, 0x96, 0xf5, 0x48, 0x19, 0x02, 0x7f, 0xa3, 0xac)
#endif
static const GUID third = {0x2775f462, 0xb6c1, 0x4015, {0xb0, 0xbe, 0xb3, 0xe7, 0xd6, 0xa4, 0x97, 0x6d}};
typedef HRESULT(WINAPI *Create)(IUnknown *, REFIID, void **);
typedef HRESULT(__stdcall *SetInt)(void *, int); typedef HRESULT(__stdcall *SetFloat)(void *, float); typedef HRESULT(__stdcall *SetMatrix)(void *, const float *);
static ID3D11Device *gpu; static ID3D11DeviceContext *ctx; static IDCompositionDesktopDevice *dev; static IDCompositionTarget *target; static IDCompositionVisual2 *root, *back; static BYTE px[120 * 120 * 4];
static HRESULT seti(IDCompositionVisual2 *v, int slot, int x) { IUnknown *u = 0; HRESULT hr = v->QueryInterface(third, (void **)&u); if (FAILED(hr)) return hr; hr = ((SetInt)(*(void ***)u)[slot])(u, x); u->Release(); return hr; }
static HRESULT setf(IDCompositionVisual2 *v, int slot, float x) { IUnknown *u = 0; HRESULT hr = v->QueryInterface(third, (void **)&u); if (FAILED(hr)) return hr; hr = ((SetFloat)(*(void ***)u)[slot])(u, x); u->Release(); return hr; }
static HRESULT setm(IDCompositionVisual2 *v, const float *m) { IUnknown *u = 0; HRESULT hr = v->QueryInterface(third, (void **)&u); if (FAILED(hr)) return hr; hr = ((SetMatrix)(*(void ***)u)[32])(u, m); u->Release(); return hr; }
static IDCompositionVisual2 *block(float r, float g, float b, float a, int w, int h, int checker = 0)
{
    IDCompositionVisual2 *v = 0; IDCompositionSurface *f = 0; ID3D11Texture2D *t = 0; ID3D11RenderTargetView *rt = 0; ID3D11DeviceContext1 *c1 = 0; POINT off; float c[4] = {r * a, g * a, b * a, a}, w1[4] = {1, 1, 1, 1};
    dev->CreateVisual(&v); if (!w) return v; dev->CreateSurface(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED, &f);
    if (f && SUCCEEDED(f->BeginDraw(0, __uuidof(ID3D11Texture2D), (void **)&t, &off))) { gpu->CreateRenderTargetView(t, 0, &rt); ctx->QueryInterface(&c1); D3D11_RECT all = {off.x, off.y, off.x + w, off.y + h}; c1->ClearView(rt, c, &all, 1);
        if (checker) { D3D11_RECT one = {off.x + w / 2, off.y, off.x + w, off.y + h}; c1->ClearView(rt, w1, &one, 1); } c1->Release(); rt->Release(); t->Release(); f->EndDraw(); v->SetContent(f); f->Release(); }
    return v;
}
static void fresh() { root->RemoveAllVisuals(); if (back) back->Release(); back = block(0, 0, 1, 1, 120, 120); root->AddVisual(back, TRUE, 0); }
static void shoot() { MSG m; dev->Commit(); dev->WaitForCommitCompletion(); for (int i = 0; i < 6; i++) { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(20); }
    HDC s = GetDC(0), d = CreateCompatibleDC(s); BITMAPINFO bi = {{sizeof(BITMAPINFOHEADER), 120, -120, 1, 32}}; void *bits; HBITMAP b = CreateDIBSection(d, &bi, 0, &bits, 0, 0); SelectObject(d, b); BitBlt(d, 0, 0, 120, 120, s, 200, 100, SRCCOPY); GdiFlush(); memcpy(px, bits, sizeof px); DeleteDC(d); DeleteObject(b); ReleaseDC(0, s); }
/* 颜色按 4 一档取，免得差一两级的舍入也算不同 */
static unsigned at(int x, int y) { unsigned v = 0; for (int i = 2; i >= 0; i--) { int c = (px[(y * 120 + x) * 4 + i] + 2) / 4 * 4; v = v << 8 | (c > 255 ? 255 : c); } return v; }
/* 红块压在蓝底上：有几个点是半红半蓝的、红的一共多少（按满红一点算） */
static void edges(const char *what) { shoot(); int mid = 0; long sum = 0; for (int i = 0; i < 120 * 120; i++) { int r = px[i * 4 + 2]; sum += r; if (r > 8 && r < 247) mid++; } printf("%s: %s, %ld red, row %06x %06x %06x\n", what, !mid ? "hard" : mid < 30 ? "a few between" : "soft", (sum / 255 + 8) / 16 * 16, at(19, 40), at(20, 40), at(21, 40)); }
static void row(const char *what, int n, const int (*p)[2]) { shoot(); printf("%s:", what); for (int i = 0; i < n; i++) printf(" %06x", at(p[i][0], p[i][1])); printf("\n"); }
static const D2D1_MATRIX_3X2_F turned = {.8660254f, .5f, -.5f, .8660254f, 50, 15};
int main()
{
    static const int one[][2] = {{30, 30}, {50, 50}, {70, 70}}; Create make = (Create)GetProcAddress(LoadLibraryW(L"dcomp.dll"), "DCompositionCreateDevice2"); HRESULT hr; char s[128]; setvbuf(stdout, 0, _IONBF, 0); CoInitializeEx(0, COINIT_APARTMENTTHREADED); SetProcessDPIAware();
    if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &gpu, 0, &ctx))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &gpu, 0, &ctx);
    IDXGIDevice *gx = 0; gpu->QueryInterface(&gx); hr = make(gx, __uuidof(IDCompositionDesktopDevice), (void **)&dev); if (FAILED(hr)) { printf("device %08lx\n", hr); return 1; }
    HWND w = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST, L"static", L"modes", WS_POPUP | WS_VISIBLE, 200, 100, 120, 120, 0, 0, 0, 0); dev->CreateTargetForHwnd(w, TRUE, &target); dev->CreateVisual(&root); target->SetRoot(root); fresh(); shoot(); printf("backdrop %06x\n", at(60, 60));
    { IDCompositionVisual2 *v = block(1, 0, 0, 1, 10, 10); static const int xs[] = {0, 1, 2, 3, 4, 5, -1, -2, 7}; static const struct { const char *n; int slot; } k[] = {{"interpolation", 11}, {"border", 12}, {"composite", 19}, {"opacity", 20}, {"back face", 21}, {"depth", 26}, {"visible", 33}}; for (auto &t : k) { printf("%s:", t.n); for (int x : xs) printf(" %d=%08lx", x, seti(v, t.slot, x)); printf("\n"); } v->Release(); }
    static const int modes[] = {99, 0, 1, -1}; static const char *names[] = {"left alone", "soft", "hard", "inherit"};
    for (int shape = 0; shape < 4; shape++) for (int parent = 0; parent < 3; parent++) for (int m = 0; m < 4; m++) {
        fresh(); IDCompositionVisual2 *p = block(0, 0, 0, 0, 0, 0), *v = block(1, 0, 0, 1, 40, 40); if (parent) p->SetBorderMode((DCOMPOSITION_BORDER_MODE)(parent - 1)); if (modes[m] != 99) v->SetBorderMode((DCOMPOSITION_BORDER_MODE)modes[m]);
        if (shape == 0) { v->SetOffsetX(20.5f); v->SetOffsetY(20.25f); } else if (shape == 1) v->SetTransform(turned); else if (shape == 2) { D2D_RECT_F c = {5.5f, 5.25f, 30.5f, 30.75f}; v->SetClip(c); v->SetOffsetX(15); v->SetOffsetY(15); } else { D2D_RECT_F c = {5, 5, 30, 30}; v->SetClip(c); v->SetTransform(turned); }
        p->AddVisual(v, TRUE, 0); root->AddVisual(p, TRUE, back); static const char *shapes[] = {"between pixels", "turned", "clip between pixels", "clip turned"}, *ps[] = {"", " under soft", " under hard"}; sprintf(s, "%s, %s%s", shapes[shape], names[m], ps[parent]); edges(s); v->Release(); p->Release(); }
    for (int parent = 0; parent < 3; parent++) for (int m = 0; m < 4; m++) { static const int spots[][2] = {{25, 40}, {45, 40}, {55, 40}, {59, 40}, {60, 40}, {65, 40}, {75, 40}}; fresh(); IDCompositionVisual2 *p = block(0, 0, 0, 0, 0, 0), *v = block(1, 0, 0, 1, 2, 2, 1); D2D1_MATRIX_3X2_F big = {40, 0, 0, 40, 20, 20};
        if (parent) p->SetBitmapInterpolationMode((DCOMPOSITION_BITMAP_INTERPOLATION_MODE)(parent - 1)); if (modes[m] != 99) v->SetBitmapInterpolationMode((DCOMPOSITION_BITMAP_INTERPOLATION_MODE)modes[m]); v->SetTransform(big); p->AddVisual(v, TRUE, 0); root->AddVisual(p, TRUE, back); static const char *n[] = {"left alone", "nearest", "linear", "inherit"}, *ps[] = {"", " under nearest", " under linear"}; sprintf(s, "enlarged, %s%s", n[m], ps[parent]); row(s, 7, spots); v->Release(); p->Release(); }
    for (int flip = 0; flip < 3; flip++) for (int parent = 0; parent < 3; parent++) for (int m = 0; m < 4; m++) { static const float over[16] = {-1, 0, 0, 0, 0, 1, 0, 0, 0, 0, -1, 0, 80, 20, 0, 1}, mirror[16] = {-1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 80, 20, 0, 1}; fresh(); IDCompositionVisual2 *p = block(0, 0, 0, 0, 0, 0), *v = block(1, 0, 0, 1, 60, 60, 1);
        if (parent) p->SetBackFaceVisibility((DCOMPOSITION_BACKFACE_VISIBILITY)(parent - 1)); if (modes[m] != 99) v->SetBackFaceVisibility((DCOMPOSITION_BACKFACE_VISIBILITY)modes[m]); hr = flip == 2 ? setm(p, over) : setm(v, flip ? mirror : over); p->AddVisual(v, TRUE, 0); root->AddVisual(p, TRUE, back); static const char *n[] = {"left alone", "visible", "hidden", "inherit"}, *ps[] = {"", " under visible", " under hidden"}, *fs[] = {"turned over", "mirrored", "parent turned over"}; sprintf(s, "%s, %s%s", fs[flip], n[m], ps[parent]); row(s, 3, one); v->Release(); p->Release(); }
    for (int how = 0; how < 2; how++) for (int m = 0; m < 4; m++) { fresh(); IDCompositionVisual2 *p = block(0, 0, 0, 0, 0, 0), *a = block(1, 0, 0, 1, 40, 40), *b = block(0, 1, 0, 1, 40, 40); a->SetOffsetX(20.f); a->SetOffsetY(20.f); b->SetOffsetX(40.f); b->SetOffsetY(40.f); p->AddVisual(a, TRUE, 0); p->AddVisual(b, TRUE, a); if (modes[m] != 99) p->SetOpacityMode((DCOMPOSITION_OPACITY_MODE)modes[m]);
        if (how) { IDCompositionEffectGroup *g = 0; dev->CreateEffectGroup(&g); g->SetOpacity(.5f); p->SetEffect(g); g->Release(); } else setf(p, 30, .5f); root->AddVisual(p, TRUE, back); static const char *n[] = {"left alone", "as a layer", "multiplied", "inherit"}; sprintf(s, "half seen%s, %s", how ? " by an effect" : "", n[m]); row(s, 3, one); a->Release(); b->Release(); p->Release(); }
    /* 取小的那种真 Windows 上连底下的窗口一起变，看着是没画出来（那台没有显卡），不抄屏 */
    for (int m = 0; m < 6; m++) for (int a = 0; a < 2; a++) { static const int spots[][2] = {{30, 30}, {60, 60}, {90, 90}}; fresh(); IDCompositionVisual2 *under = block(.5f, .75f, .25f, 1, 60, 60), *v = block(.75f, .25f, 1, a ? .5f : 1, 60, 60); v->SetOffsetX(40.f); v->SetOffsetY(40.f); hr = v->SetCompositeMode((DCOMPOSITION_COMPOSITE_MODE)(m == 5 ? -1 : m)); root->AddVisual(under, TRUE, back); root->AddVisual(v, TRUE, under); sprintf(s, "mixed %d%s %08lx", m == 5 ? -1 : m, a ? ", half clear" : "", hr); if (m == 2) printf("%s\n", s); else row(s, 3, spots); v->Release(); under->Release(); }
    for (int m = 0; m < 5; m++) for (int z = 0; z < 2; z++) { static const int dm[] = {99, 0, 1, 3, -1}; fresh(); IDCompositionVisual2 *p = block(0, 0, 0, 0, 0, 0), *a = block(1, 0, 0, 1, 60, 60), *b = block(0, 1, 0, 1, 60, 60); hr = 0; if (dm[m] != 99) hr = seti(p, 26, dm[m]); setf(a, 28, z ? 10.f : 0); setf(b, 28, z ? 0 : 10.f); a->SetOffsetX(20.f); a->SetOffsetY(20.f); b->SetOffsetX(40.f); b->SetOffsetY(40.f); p->AddVisual(a, TRUE, 0); p->AddVisual(b, TRUE, a); root->AddVisual(p, TRUE, back); sprintf(s, "depth %d, %s nearer %08lx", dm[m], z ? "the first" : "the second", hr); row(s, 3, one); a->Release(); b->Release(); p->Release(); }
    { fresh(); IDCompositionVisual2 *p = block(0, 0, 0, 0, 0, 0), *v = block(1, 0, 0, 1, 20, 20), *stranger = block(0, 1, 0, 1, 5, 5); p->SetOffsetX(40.f); p->SetOffsetY(40.f); root->AddVisual(p, TRUE, back); root->AddVisual(v, TRUE, p); static const int spots[][2] = {{10, 10}, {50, 50}, {90, 90}}; row("on its own", 3, spots); hr = v->SetTransformParent(p); sprintf(s, "goes with another %08lx", hr); row(s, 3, spots); hr = v->SetTransformParent(0); sprintf(s, "goes with nobody %08lx", hr); row(s, 3, spots); hr = v->SetTransformParent(v); printf("with itself %08lx\n", hr); hr = v->SetTransformParent(stranger); sprintf(s, "with a stranger %08lx", hr); row(s, 3, spots); hr = p->SetTransformParent(v); printf("the other way as well %08lx\n", hr); }
    return 0;
}
