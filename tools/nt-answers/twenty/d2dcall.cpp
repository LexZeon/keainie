// SPDX-License-Identifier: MIT
// d2dcall.cpp：Direct2D 环境背后那一面（没有公开文档）的第 15 格：递进去一个对象，画到这个次序时叫它的第 3 格，由程序自己往画布上画。
// WinUI 3 的合成器画每一段字、每一块颜色都走它。号码和第几格是 tools/why 看程序怎么叫看到的；这里问的是：什么时候叫、叫的时候显卡上摆着什么、
// 裁剪和层管不管它画的、它失败了怎么答、放不放它。
#include <initguid.h>
#include <windows.h>
#include <d3d11_1.h>
#include <d2d1_1.h>
#include <d3dcompiler.h>
#include <stdio.h>
static const GUID IN_CONTEXT = {0x2ea67ed7, 0xd42e, 0x4c07, {0x9d, 0xd5, 0xa9, 0x1e, 0xa2, 0x3e, 0x01, 0xd2}};
static ID3D11Device *dev; static ID3D11DeviceContext *imm; static ID2D1Factory1 *factory; static ID2D1Device *d2; static ID2D1DeviceContext *dc; static IUnknown *more; static ID3D11Texture2D *t; static ID2D1Bitmap1 *b;
static ID2D1SolidColorBrush *red, *green, *blue; static ID3D11VertexShader *vs; static ID3D11PixelShader *ps; static ID3D11Buffer *cb;
#define TELL(u, k, ...) ((void(__stdcall *)(void *, __VA_ARGS__))(*(void ***)(u))[k])
static bool quiet; static int ran, again;
static void state() /* 只看特意摆好的：画布、视口、裁剪、光栅；混合、着色器这些真机留着上一批的，不收拾 */
{
    ID3D11RenderTargetView *v[8] = {}; ID3D11DepthStencilView *z = 0; imm->OMGetRenderTargets(8, v, &z); D3D11_VIEWPORT vp[4]; UINT n = 4; imm->RSGetViewports(&n, vp); ID3D11Resource *of = 0; if (v[0]) v[0]->GetResource(&of);
    printf("      targets %d%d, mine %d, viewports %u", !!v[0], !!v[1], of == t, n); if (n) printf(" %g %g %g %g %g %g", vp[0].TopLeftX, vp[0].TopLeftY, vp[0].Width, vp[0].Height, vp[0].MinDepth, vp[0].MaxDepth);
    D3D11_RECT r[4]; n = 4; imm->RSGetScissorRects(&n, r); printf(", scissors %u", n); if (n) printf(" %ld %ld %ld %ld", r[0].left, r[0].top, r[0].right, r[0].bottom);
    ID3D11RasterizerState *rs = 0; imm->RSGetState(&rs); if (rs) { D3D11_RASTERIZER_DESC d; rs->GetDesc(&d); printf(", fill %d cull %d front %d scissor %d depth %d", d.FillMode, d.CullMode, d.FrontCounterClockwise, d.ScissorEnable, d.DepthClipEnable); } else printf(", no raster state"); printf("\n");
}
static void leftover() { ID3D11VertexShader *s = 0; imm->VSGetShader(&s, 0, 0); ID3D11RenderTargetView *v = 0; imm->OMGetRenderTargets(1, &v, 0); D3D11_PRIMITIVE_TOPOLOGY pt; imm->IAGetPrimitiveTopology(&pt); D3D11_VIEWPORT vp[4]; UINT n = 4; imm->RSGetViewports(&n, vp); printf("      target %d, vs %d, topology %d, viewports %u", !!v, !!s, pt, n); if (n) printf(" %g %g %g %g", vp[0].TopLeftX, vp[0].TopLeftY, vp[0].Width, vp[0].Height); printf("\n"); }
struct thing /* 除了前四格，别的不该有人叫 */
{
    void **v; const char *n; float c[4]; HRESULT answer; int refs, calls; bool half;
};
static thing A, B, C;
static UINT_PTR __stdcall qi(thing *s, const GUID *g, void **o) { printf("    %s asked for something\n", s->n); *o = 0; return E_NOINTERFACE; }
static ULONG __stdcall add(thing *s) { return ++s->refs; }
static ULONG __stdcall drop(thing *s) { return --s->refs; }
static HRESULT __stdcall draw(thing *s)
{
    s->calls++; ran++; if (!quiet) { printf("    %s is called, refs %d\n", s->n, s->refs); state(); }
    imm->OMSetBlendState(0, 0, ~0u); imm->OMSetDepthStencilState(0, 0); imm->IASetInputLayout(0); imm->GSSetShader(0, 0, 0);
    imm->UpdateSubresource(cb, 0, 0, s->c, 0, 0); imm->VSSetShader(vs, 0, 0); imm->PSSetShader(ps, 0, 0); imm->PSSetConstantBuffers(0, 1, &cb); imm->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    if (again && s != &B) { again = 0; TELL(more, 15, void *)(more, &B); }
    if (s->half) { D3D11_VIEWPORT vp = {0, 0, 32, 32, 0, 1}; imm->RSSetViewports(1, &vp); } imm->Draw(3, 0); return s->answer;
}
static HRESULT __stdcall other(thing *s) { printf("    %s: another place is called\n", s->n); return S_OK; }
static void *table[] = {(void *)qi, (void *)add, (void *)drop, (void *)draw, (void *)other, (void *)other, (void *)other, (void *)other};
static void fresh() { A = {table, "A", {1, 1, 0, 1}, S_OK, 0, 0, false}; B = {table, "B", {0, 1, 1, 1}, S_OK, 0, 0, false}; C = {table, "C", {1, 0, 1, 1}, S_OK, 0, 0, true}; }
static void put(thing &o) { TELL(more, 15, void *)(more, &o); }
static void refs(const char *what) { printf("    %s: refs %d %d %d, calls %d %d %d\n", what, A.refs, B.refs, C.refs, A.calls, B.calls, C.calls); }
static void look(const char *what) /* 每种颜色占着哪一块、几个点 */
{
    D3D11_TEXTURE2D_DESC d; t->GetDesc(&d); d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; ID3D11Texture2D *s; dev->CreateTexture2D(&d, 0, &s); imm->CopyResource(s, t); D3D11_MAPPED_SUBRESOURCE m; imm->Map(s, 0, D3D11_MAP_READ, 0, &m);
    DWORD seen[24]; int box[24][4], many[24], n = 0; for (int y = 0; y < 32; y++) for (int x = 0; x < 64; x++) { DWORD v = ((DWORD *)((BYTE *)m.pData + y * m.RowPitch))[x]; if (!v) continue; int i = 0; while (i < n && seen[i] != v) i++; if (i == n) { if (n == 24) continue; seen[n] = v; box[n][0] = box[n][2] = x; box[n][1] = box[n][3] = y; many[n++] = 0; } many[i]++; if (x < box[i][0]) box[i][0] = x; if (x > box[i][2]) box[i][2] = x; if (y > box[i][3]) box[i][3] = y; }
    printf("    %s:", what); if (!n) printf(" nothing"); for (int i = 0; i < n; i++) printf(" [%08lx %d..%d %d..%d n%d]", seen[i], box[i][0], box[i][2] + 1, box[i][1], box[i][3] + 1, many[i]); printf("\n"); imm->Unmap(s, 0); s->Release();
}
static void fill(float x, ID2D1Brush *br) { dc->FillRectangle(D2D1::RectF(x, 0, x + 8, 32), br); }
static const D2D1_COLOR_F none = {0, 0, 0, 0};
static void begin(const char *what) { printf("%s\n", what); fresh(); dc->SetTarget(b); dc->SetTransform(D2D1::Matrix3x2F::Identity()); dc->SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER); dc->SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); dc->BeginDraw(); dc->Clear(&none); }
static void end() { HRESULT hr = dc->EndDraw(); printf("    end %08lx\n", hr); refs("after"); look("seen"); }
int main(int argc, char **argv)
{
    setvbuf(stdout, 0, _IONBF, 0); if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm);
    IDXGIDevice *gx; dev->QueryInterface(__uuidof(IDXGIDevice), (void **)&gx); D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), 0, (void **)&factory); factory->CreateDevice(gx, &d2); d2->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &dc); printf("%08lx\n", dc->QueryInterface(IN_CONTEXT, (void **)&more));
    D3D11_TEXTURE2D_DESC td = {64, 32, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE}; dev->CreateTexture2D(&td, 0, &t); IDXGISurface *s; t->QueryInterface(__uuidof(IDXGISurface), (void **)&s); D2D1_BITMAP_PROPERTIES1 p = {{DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96, D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, 0}; dc->CreateBitmapFromDxgiSurface(s, &p, &b);
    dc->CreateSolidColorBrush(D2D1::ColorF(1, 0, 0), &red); dc->CreateSolidColorBrush(D2D1::ColorF(0, 1, 0), &green); dc->CreateSolidColorBrush(D2D1::ColorF(0, 0, 1), &blue); HRESULT hr;
    static const char hlsl[] = "float4 c; float4 v(uint i : SV_VertexID) : SV_Position { return float4(i == 1 ? 3 : -1, i == 2 ? -3 : 1, 0, 1); } float4 p() : SV_Target { return c; }"; ID3DBlob *k = 0, *e = 0; D3DCompile(hlsl, sizeof hlsl - 1, 0, 0, 0, "v", "vs_4_0", 0, 0, &k, &e); dev->CreateVertexShader(k->GetBufferPointer(), k->GetBufferSize(), 0, &vs); D3DCompile(hlsl, sizeof hlsl - 1, 0, 0, 0, "p", "ps_4_0", 0, 0, &k, &e); dev->CreatePixelShader(k->GetBufferPointer(), k->GetBufferSize(), 0, &ps); D3D11_BUFFER_DESC bd = {16, D3D11_USAGE_DEFAULT, D3D11_BIND_CONSTANT_BUFFER}; dev->CreateBuffer(&bd, 0, &cb);
    ID2D1Bitmap1 *b2 = 0; { ID3D11Texture2D *x; dev->CreateTexture2D(&td, 0, &x); IDXGISurface *y; x->QueryInterface(__uuidof(IDXGISurface), (void **)&y); dc->CreateBitmapFromDxgiSurface(y, &p, &b2); }

    begin("one, nothing else"); put(A); refs("put"); end();
    begin("in its order"); fill(0, red); put(C); fill(16, green); fill(48, blue); end();
    begin("two in a row"); put(A); put(C); end();
    quiet = true;
    printf("what makes it draw\n"); { static const char *n[] = {"nothing", "a fill", "Flush", "Clear", "SetTarget", "the same target", "a bitmap is made", "a clip", "a clip goes", "a layer", "a layer goes", "GetTags", "SaveDrawingState", "SetTransform", "SetPrimitiveBlend", "SetTextRenderingParams", "CopyFromRenderTarget"}; ID2D1DrawingStateBlock *sb = 0; factory->CreateDrawingStateBlock(&sb);
        for (int i = 0; i < 17; i++) { fresh(); ran = 0; dc->SetTarget(b); dc->BeginDraw(); if (i == 8) dc->PushAxisAlignedClip(D2D1::RectF(0, 0, 9, 9), D2D1_ANTIALIAS_MODE_ALIASED); D2D1_LAYER_PARAMETERS1 l = {D2D1::RectF(0, 0, 40, 20), 0, D2D1_ANTIALIAS_MODE_ALIASED, D2D1::Matrix3x2F::Identity(), 1, 0, D2D1_LAYER_OPTIONS1_NONE}; if (i == 10) dc->PushLayer(&l, 0); put(A); int first = ran; ID2D1Bitmap *q = 0; D2D1_TAG g1, g2; D2D1_POINT_2U o = {0, 0}; D2D1_RECT_U u = {0, 0, 4, 4};
            D2D1_SIZE_U z = {4, 4}; D2D1_BITMAP_PROPERTIES bp = {{DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED}, 96, 96}; switch (i) { case 1: fill(0, red); break; case 2: dc->Flush(); break; case 3: dc->Clear(&none); break; case 4: dc->SetTarget(b2); break; case 5: dc->SetTarget(b); break; case 6: case 16: dc->CreateBitmap(z, 0, 0, &bp, &q); break; case 7: dc->PushAxisAlignedClip(D2D1::RectF(0, 0, 9, 9), D2D1_ANTIALIAS_MODE_ALIASED); break; case 8: dc->PopAxisAlignedClip(); break; case 9: dc->PushLayer(&l, 0); break; case 10: dc->PopLayer(); break; case 11: dc->GetTags(&g1, &g2); break; case 12: dc->SaveDrawingState(sb); break; case 13: dc->SetTransform(D2D1::Matrix3x2F::Scale(2, 2)); break; case 14: dc->SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY); break; case 15: dc->SetTextRenderingParams(0); break; }
            if (i == 16 && q) q->CopyFromRenderTarget(&o, dc, &u); int mid = ran, r = A.refs; if (i == 7) dc->PopAxisAlignedClip(); if (i == 9) dc->PopLayer(); hr = dc->EndDraw(); printf("  %s: put %d, then %d, refs %d, end %d %08lx refs %d\n", n[i], first, mid, r, ran, hr, A.refs); dc->SetTransform(D2D1::Matrix3x2F::Identity()); dc->SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER); } }
    quiet = false;
    begin("clipped"); dc->PushAxisAlignedClip(D2D1::RectF(4, 2, 40, 20), D2D1_ANTIALIAS_MODE_ALIASED); put(A); dc->PopAxisAlignedClip(); end();
    begin("clipped twice"); dc->PushAxisAlignedClip(D2D1::RectF(4, 2, 40, 20), D2D1_ANTIALIAS_MODE_ALIASED); put(A); dc->PushAxisAlignedClip(D2D1::RectF(20, 0, 60, 10), D2D1_ANTIALIAS_MODE_ALIASED); put(B); dc->PopAxisAlignedClip(); dc->PopAxisAlignedClip(); end();
    begin("clipped to nothing"); dc->PushAxisAlignedClip(D2D1::RectF(4, 2, 4, 20), D2D1_ANTIALIAS_MODE_ALIASED); put(A); dc->PopAxisAlignedClip(); end();
    begin("clipped outside"); dc->PushAxisAlignedClip(D2D1::RectF(70, 2, 90, 20), D2D1_ANTIALIAS_MODE_ALIASED); put(A); dc->PopAxisAlignedClip(); end();
    begin("a soft clip"); dc->PushAxisAlignedClip(D2D1::RectF(4.5f, 2.25f, 40.5f, 20.75f), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); put(A); dc->PopAxisAlignedClip(); end();
    begin("a hard clip off the grid"); dc->PushAxisAlignedClip(D2D1::RectF(4.5f, 2.25f, 40.5f, 20.75f), D2D1_ANTIALIAS_MODE_ALIASED); put(A); dc->PopAxisAlignedClip(); end();
    begin("the clip around"); { D2D1_RECT_F c = {6, 4, 50, 28}; TELL(more, 10, const D2D1_RECT_F *, int)(more, &c, 1); put(A); TELL(more, 10, const D2D1_RECT_F *, int)(more, 0, 1); put(C); } end();
    begin("a room"); { RECT r = {8, 8, 40, 24}, all = {0, 0, 64, 32}; TELL(more, 9, ID2D1Bitmap1 *, const RECT *)(more, b, &r); put(A); end(); TELL(more, 9, ID2D1Bitmap1 *, const RECT *)(more, b, &all); }
    begin("moved"); dc->SetTransform(D2D1::Matrix3x2F(2, 0, 0, 3, 5, 7)); dc->SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY); put(A); end();
    { ID2D1RoundedRectangleGeometry *g; ID2D1RectangleGeometry *q; factory->CreateRoundedRectangleGeometry(D2D1::RoundedRect(D2D1::RectF(8, 4, 40, 24), 6, 6), &g); factory->CreateRectangleGeometry(D2D1::RectF(8, 4, 40, 24), &q);
        begin("a layer, half there"); D2D1_LAYER_PARAMETERS1 l = {D2D1::RectF(4, 4, 50, 20), 0, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1::Matrix3x2F::Identity(), .5f, 0, D2D1_LAYER_OPTIONS1_NONE}; dc->PushLayer(&l, 0); put(A); dc->PopLayer(); end();
        begin("a layer, half there, with a fill"); dc->PushLayer(&l, 0); fill(0, red); put(C); fill(40, green); dc->PopLayer(); end();
        begin("a layer with a shape"); l.contentBounds = D2D1::InfiniteRect(); l.opacity = 1; l.geometricMask = q; dc->PushLayer(&l, 0); put(A); dc->PopLayer(); end();
        begin("a layer with a round shape"); l.maskAntialiasMode = D2D1_ANTIALIAS_MODE_ALIASED; l.geometricMask = g; dc->PushLayer(&l, 0); put(A); dc->PopLayer(); end();
        begin("a layer, and out of it"); dc->PushLayer(&l, 0); put(A); dc->PopLayer(); put(C); end();
        begin("a layer in a layer"); { D2D1_LAYER_PARAMETERS1 k = l; k.geometricMask = 0; k.opacity = .5f; k.contentBounds = D2D1::RectF(20, 0, 64, 32); dc->PushLayer(&l, 0); put(A); dc->PushLayer(&k, 0); put(B); dc->PopLayer(); dc->PopLayer(); } end();
        begin("a layer with an opacity brush"); { D2D1_LAYER_PARAMETERS1 k = l; k.geometricMask = 0; ID2D1SolidColorBrush *h; dc->CreateSolidColorBrush(D2D1::ColorF(0, 0, 0, .25f), &h); k.opacityBrush = h; k.contentBounds = D2D1::RectF(4, 4, 50, 20); dc->PushLayer(&k, 0); put(A); dc->PopLayer(); } end();
        begin("a layer with a round shape and a fill"); dc->PushLayer(&l, 0); fill(8, red); put(C); fill(32, green); dc->PopLayer(); end(); }
    begin("it fails"); A.answer = E_FAIL; put(A); put(B); fill(16, green); end();
    begin("the second fails"); fill(0, red); B.answer = 0x88990015; put(A); put(B); fill(16, green); hr = dc->Flush(); printf("    flush %08lx\n", hr); refs("flushed"); put(C); end();
    begin("it answers false"); A.answer = S_FALSE; put(A); fill(16, green); end();
    begin("no target"); dc->SetTarget(0); put(A); end();
    printf("outside begin and end\n"); fresh(); put(A); refs("put"); dc->BeginDraw(); dc->SetTarget(b); hr = dc->EndDraw(); printf("    %08lx\n", hr); refs("after");
    { begin("three hundred"); quiet = true; ran = 0; for (int i = 0; i < 300; i++) { put(A); fill(16, green); } int before = ran; hr = dc->EndDraw(); printf("    before the end %d, after %d, %08lx, refs %d\n", !!before, ran, hr, A.refs); quiet = false; }
    { ID3D11RenderTargetView *v; dev->CreateRenderTargetView(t, 0, &v); D3D11_VIEWPORT vp = {1, 2, 3, 4, 0, 1}; imm->ClearState(); imm->OMSetRenderTargets(1, &v, 0); imm->RSSetViewports(1, &vp); imm->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_LINELIST); begin("what the program had set"); put(C); hr = dc->EndDraw(); leftover(); imm->ClearState(); }
    { ID2D1CommandList *cl; dc->CreateCommandList(&cl); fresh(); printf("into a command list\n"); dc->SetTarget(cl); dc->BeginDraw(); put(A); hr = dc->EndDraw(); printf("    %08lx\n", hr); refs("after"); hr = cl->Close(); printf("    close %08lx\n", hr); begin("the list drawn"); dc->DrawImage(cl); end(); }
    /* 攒着的时候画布换掉了，画出来的还得是交出来那一刻的样子；叫到自己的时候又交一个 */
    begin("a soft clip, then no target"); fill(0, red); fill(48, green); dc->PushAxisAlignedClip(D2D1::RectF(4.5f, 2.25f, 40.5f, 20.75f), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); C.c[1] = 0; put(C); dc->PopAxisAlignedClip(); dc->SetTarget(0); end();
    { ID2D1CommandList *cl; dc->CreateCommandList(&cl); begin("a soft clip, then a list"); fill(0, red); fill(48, green); dc->PushAxisAlignedClip(D2D1::RectF(4.5f, 2.25f, 40.5f, 20.75f), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); put(C); dc->PopAxisAlignedClip(); dc->SetTarget(cl); fill(20, blue); end(); cl->Close(); }
    begin("one hands in another"); again = 1; put(A); end(); again = 0; hr = dc->Flush(); printf("    flush %08lx\n", hr); refs("flushed"); dc->BeginDraw(); hr = dc->EndDraw(); printf("    the next end %08lx\n", hr); refs("after"); look("seen");
    printf("done\n"); return 0;
}
