// SPDX-License-Identifier: MIT
// 常数缓冲改一次画一笔、再改再画：每一笔用的都该是它自己那一刻的数
#include <windows.h>
#include <d3d11_1.h>
#include <d3dcompiler.h>
#include <stdio.h>
static ID3D11Device *dev; static ID3D11DeviceContext *imm; static ID3D11Buffer *cb; static ID3D11Texture2D *t; static ID3D11RenderTargetView *v; static ID3D11VertexShader *vs; static ID3D11PixelShader *ps;
static void one(int x, float r, float g, float b, bool state) { float c[4] = {r, g, b, 1};
    if (state) { imm->OMSetRenderTargets(0, 0, 0); imm->OMSetRenderTargets(1, &v, 0); }
    D3D11_VIEWPORT vp = {(float)x, 0, 8, 8, 0, 1}; imm->RSSetViewports(1, &vp); imm->UpdateSubresource(cb, 0, 0, c, 0, 0); imm->VSSetShader(vs, 0, 0); imm->PSSetShader(ps, 0, 0); imm->PSSetConstantBuffers(0, 1, &cb); imm->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST); imm->Draw(3, 0); }
static void look(const char *n) { D3D11_TEXTURE2D_DESC d; t->GetDesc(&d); d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; ID3D11Texture2D *s; dev->CreateTexture2D(&d, 0, &s); imm->CopyResource(s, t); D3D11_MAPPED_SUBRESOURCE m; imm->Map(s, 0, D3D11_MAP_READ, 0, &m); printf("%s:", n); for (int i = 0; i < 4; i++) printf(" %08lx", ((DWORD *)m.pData)[i * 8 + 3]); printf("\n"); imm->Unmap(s, 0); s->Release(); }
int main()
{
    if (FAILED(D3D11CreateDevice(0, D3D_DRIVER_TYPE_HARDWARE, 0, 0, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm))) D3D11CreateDevice(0, D3D_DRIVER_TYPE_WARP, 0, 0, 0, 0, D3D11_SDK_VERSION, &dev, 0, &imm);
    D3D11_TEXTURE2D_DESC td = {32, 8, 1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET}; dev->CreateTexture2D(&td, 0, &t); dev->CreateRenderTargetView(t, 0, &v); imm->OMSetRenderTargets(1, &v, 0);
    static const char h[] = "float4 c; float4 v(uint i : SV_VertexID) : SV_Position { return float4(i == 1 ? 3 : -1, i == 2 ? -3 : 1, 0, 1); } float4 p() : SV_Target { return c; }"; ID3DBlob *k = 0, *e = 0;
    D3DCompile(h, sizeof h - 1, 0, 0, 0, "v", "vs_4_0", 0, 0, &k, &e); dev->CreateVertexShader(k->GetBufferPointer(), k->GetBufferSize(), 0, &vs); D3DCompile(h, sizeof h - 1, 0, 0, 0, "p", "ps_4_0", 0, 0, &k, &e); dev->CreatePixelShader(k->GetBufferPointer(), k->GetBufferSize(), 0, &ps);
    for (int st = 0; st < 2; st++) for (int fresh = 0; fresh < 2; fresh++) { static const float none[4] = {0}; D3D11_BUFFER_DESC bd = {16, D3D11_USAGE_DEFAULT, D3D11_BIND_CONSTANT_BUFFER}; dev->CreateBuffer(&bd, 0, &cb); if (!fresh) { imm->ClearRenderTargetView(v, none); one(24, 1, 1, 1, st); imm->Flush(); }
        imm->ClearRenderTargetView(v, none); one(0, 1, 0, 0, st); one(8, 0, 1, 0, st); one(16, 0, 0, 1, st); char n[60]; sprintf(n, "%s, %s", st ? "target set anew" : "target stays", fresh ? "a new buffer" : "a used one"); look(n); cb->Release(); }
    return 0;
}
