// SPDX-License-Identifier: MIT
// 着色器编译器：编译时就算得出来的算式，算出来是多少。每条编三份，在计算着色器里跑，打结果：
// 算式里直接写数、数先放进变量（这两样编译器算）、数从常量缓冲来（跑着算）。
// 差两行：round() 正好一半的，真 Windows 直接写数时往上进、放进变量时进到偶数，借来的编译器分不出这两样，都往上进。
// x86_64-w64-mingw32-gcc -O1 -static hlslfold.c -ld3dcompiler_47 -ld3d11 -ldxguid
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <d3d11.h>
#include <d3dcompiler.h>
static ID3D11Device *dev; static ID3D11DeviceContext *ctx; static ID3D11Buffer *cb, *out, *back; static ID3D11UnorderedAccessView *uav;
// 类型、算式（a、b 是两个数）、a、b。u：结果按位打；f：打四位小数
static const struct { char out; const char *type, *text, *a, *b; } q[] = {
    {'f', "float", "frac(a)", "-2.25", "0"}, {'f', "float", "frac(a)", "2.25", "0"}, {'f', "float", "frac(a)", "-3.0", "0"}, {'f', "float", "a - floor(a)", "-2.25", "0"},
    {'f', "float", "round(a)", "2.5", "0"}, {'f', "float", "round(a)", "-2.5", "0"}, {'f', "float", "round(a)", "0.5", "0"}, {'f', "float", "round(a)", "3.5", "0"},
    {'f', "float", "floor(a)", "-2.5", "0"}, {'f', "float", "ceil(a)", "-2.5", "0"}, {'f', "float", "trunc(a)", "-2.5", "0"}, {'u', "float", "sign(a)", "-0.5", "0"}, {'f', "float", "round(a)", "-0.5", "0"}, {'f', "float", "round(a)", "1.5", "0"},
    {'f', "float", "fmod(a, b)", "-7.5", "2"}, {'f', "float", "a % b", "7.5", "-2"}, {'f', "float", "saturate(a)", "-1.5", "0"}, {'f', "float", "step(a, b)", "2", "2"},
    {'f', "float", "lerp(a, b, 0.25)", "1", "3"}, {'f', "float", "smoothstep(a, b, 1.25)", "1", "3"}, {'f', "float", "pow(a, b)", "2", "0.5"}, {'f', "float", "sqrt(a)", "2", "0"},
    {'f', "float", "rsqrt(a)", "4", "0"}, {'f', "float", "exp(a)", "1", "0"}, {'f', "float", "log(a)", "10", "0"}, {'f', "float", "sin(a)", "-2.2", "0"}, {'f', "float", "cos(a)", "-2.2", "0"},
    {'f', "float", "min(a, b)", "-1", "2"}, {'f', "float", "max(a, b)", "-1", "2"}, {'f', "float", "a / b", "1", "-4"}, {'f', "float", "mad(a, b, 1)", "2", "3"},
    {'u', "float", "a ? 1 : 2", "0.5", "0"}, {'u', "float", "a ? 1 : 2", "-1", "0"}, {'u', "float", "a ? 1 : 2", "0", "0"}, {'u', "float", "(bool)a", "-0.25", "0"}, {'u', "float", "!a", "0.5", "0"},
    {'u', "float", "a && b", "0.5", "-1"}, {'u', "float", "a || b", "0", "0.25"}, {'u', "float", "(int)a", "-2.75", "0"}, {'u', "float", "(uint)a", "2.75", "0"}, {'u', "float", "(uint)a", "3000000000.0", "0"},
    {'u', "float", "asuint(a)", "1.5", "0"}, {'u', "float", "f32tof16(a)", "1.5", "0"}, {'u', "float", "a != b", "0.5", "0"}, {'u', "float", "(int)a == b", "0.5", "0"},
    {'u', "int", "a / b", "-7", "2"}, {'u', "int", "a % b", "-7", "3"}, {'u', "int", "a % b", "7", "-3"}, {'u', "int", "a >> b", "-8", "1"}, {'u', "int", "a << b", "1", "33"}, {'u', "int", "a >> b", "64", "33"},
    {'u', "int", "abs(a)", "-5", "0"}, {'u', "int", "sign(a)", "-5", "0"}, {'u', "int", "-a", "5", "0"}, {'u', "int", "~a", "5", "0"}, {'u', "int", "min(a, b)", "-1", "2"}, {'u', "int", "max(a, b)", "-1", "2"},
    {'u', "int", "a < b", "-1", "2"}, {'u', "int", "clamp(a, b, 9)", "-1", "2"}, {'u', "int", "firstbithigh(a)", "-5", "0"}, {'f', "int", "(float)a", "-5", "0"}, {'u', "int", "a ? 1 : 2", "-256", "0"},
    {'u', "uint", "a >> b", "0x80000000", "31"}, {'u', "uint", "a < b", "0xffffffff", "2"}, {'u', "uint", "max(a, b)", "0xffffffff", "2"}, {'u', "uint", "a * b", "0x10001", "0x10001"}, {'f', "uint", "(float)a", "0xffffffff", "0"},
    {'u', "uint", "countbits(a)", "0xf0f0", "0"}, {'u', "uint", "firstbithigh(a)", "0xf0f0", "0"}, {'u', "uint", "firstbitlow(a)", "0xf0f0", "0"}, {'f', "uint", "f16tof32(a)", "0x3e00", "0"},
    {'f', "uint", "asfloat(a)", "0x3fc00000", "0"}, {'u', "uint", "-a", "1", "0"}, {'u', "uint", "a - b", "1", "2"}, {'u', "uint", "a ? 1 : 2", "0x80000000", "0"},
    // 不带 u 又装不进 int 的整数
    {'f', "uint", "(float)a / 0xffffffff", "3000000000", "0"}, {'f', "uint", "(float)a / 4294967295", "3000000000", "0"}, {'f', "uint", "(float)0xffffffff + a", "0", "0"}, {'f', "uint", "(float)2147483648 + a", "0", "0"},
    {'f', "uint", "(float)-2147483648 + a", "0", "0"}, {'f', "uint", "(float)(0x7fffffff + 1) + a", "0", "0"}, {'f', "uint", "(float)(0x80000000 / 2) + a", "0", "0"}, {'u', "uint", "0xffffffff % 10 + a", "0", "0"},
    {'u', "int", "a < 0x80000000", "-1", "0"}, {'u', "int", "a < 2147483648", "-1", "0"}, {'u', "int", "0xf0000000 >> a", "4", "0"}, {'f', "int", "(float)(a + 0x80000000)", "1", "0"}, {'f', "int", "(float)(a | 0x80000000)", "1", "0"},
    // 小的十六进制数、八进制数是什么类型
    {'f', "int", "(float)(a / 0x2)", "-8", "0"}, {'f', "int", "(float)(a / 02)", "-8", "0"}, {'f', "int", "(float)(a / 2)", "-8", "0"}, {'u', "int", "a < 0x2", "-1", "0"}, {'u', "int", "a % 0x3", "-7", "0"},
    {'u', "int", "max(a, 0x2)", "-1", "0"}, {'u', "int", "a >> 0x1", "-8", "0"}, {'f', "int", "(float)-0x5 + a", "0", "0"}, {'f', "int", "(float)(a + 037777777777)", "0", "0"}, {'f', "int", "(float)(a * -0x5)", "2", "0"},
    // 十六进制数后面紧跟着别的
    {'u', "uint", "0xf^a^0x3", "0x100", "0"}, {'u', "uint", "0X1F+a", "1", "0"}, {'u', "uint", "uint2x2(1, 2, 3, 4)[0x1][0x0]+a", "0", "0"},
};
static void one(int i, int way) {
    char s[1500]; ID3DBlob *code = NULL, *e = NULL; ID3D11ComputeShader *cs = NULL; UINT zero[4] = {0}; D3D11_MAPPED_SUBRESOURCE m;
    const char *ty = q[i].type; int f = ty[0] == 'f';
    int n = sprintf(s, "cbuffer C : register(b0) { %s c0; %s c1; };\nRWBuffer<uint> o : register(u0);\n", ty, ty);
    if (way == 0) n += sprintf(s + n, "#define a (%s)\n#define b (%s)\n", q[i].a, q[i].b);
    n += sprintf(s + n, "[numthreads(1, 1, 1)] void main() { ");
    if (way) n += sprintf(s + n, "%s a = %s, b = %s; ", ty, way == 1 ? q[i].a : "c0", way == 1 ? q[i].b : "c1");
    sprintf(s + n, "%s(%s); }\n", q[i].out == 'f' ? "o[0] = asuint" : "o[0] = (uint)", q[i].text);
    union { float f; UINT u; int i; } c[4] = {{0}}; if (f) { c[0].f = strtod(q[i].a, NULL); c[1].f = strtod(q[i].b, NULL); } else { c[0].u = strtoul(q[i].a, NULL, 0); c[1].u = strtoul(q[i].b, NULL, 0); }
    HRESULT h = D3DCompile(s, strlen(s), NULL, NULL, NULL, "main", "cs_5_0", 0, 0, &code, &e);
    if (FAILED(h)) { printf(" %08lx", h); if (e) fprintf(stderr, "%s %.200s\n", q[i].text, (char *)ID3D10Blob_GetBufferPointer(e)); return; }
    h = ID3D11Device_CreateComputeShader(dev, ID3D10Blob_GetBufferPointer(code), ID3D10Blob_GetBufferSize(code), NULL, &cs); ID3D10Blob_Release(code);
    if (FAILED(h)) { printf(" create %08lx", h); return; }
    ID3D11DeviceContext_UpdateSubresource(ctx, (ID3D11Resource *)cb, 0, NULL, c, 0, 0); ID3D11DeviceContext_ClearUnorderedAccessViewUint(ctx, uav, zero);
    ID3D11DeviceContext_CSSetShader(ctx, cs, NULL, 0); ID3D11DeviceContext_CSSetConstantBuffers(ctx, 0, 1, &cb); ID3D11DeviceContext_CSSetUnorderedAccessViews(ctx, 0, 1, &uav, NULL);
    ID3D11DeviceContext_Dispatch(ctx, 1, 1, 1); ID3D11DeviceContext_CopyResource(ctx, (ID3D11Resource *)back, (ID3D11Resource *)out); h = ID3D11DeviceContext_Map(ctx, (ID3D11Resource *)back, 0, D3D11_MAP_READ, 0, &m);
    if (SUCCEEDED(h)) { UINT v = *(UINT *)m.pData; float x; memcpy(&x, &v, 4); if (q[i].out == 'f' && x != x) printf(" nan"); else if (q[i].out == 'f') printf(" %.4f", x); else printf(" %08x", v); ID3D11DeviceContext_Unmap(ctx, (ID3D11Resource *)back, 0); } else printf(" map %08lx", h);
    ID3D11ComputeShader_Release(cs);
}
int main(void) {
    D3D_FEATURE_LEVEL level = D3D_FEATURE_LEVEL_11_0; HRESULT h = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_WARP, NULL, 0, &level, 1, D3D11_SDK_VERSION, &dev, NULL, &ctx);
    if (FAILED(h)) { printf("device %08lx\n", h); return 1; }
    D3D11_BUFFER_DESC d = {16, D3D11_USAGE_DEFAULT, D3D11_BIND_CONSTANT_BUFFER}; ID3D11Device_CreateBuffer(dev, &d, NULL, &cb);
    D3D11_BUFFER_DESC u = {16, D3D11_USAGE_DEFAULT, D3D11_BIND_UNORDERED_ACCESS}; ID3D11Device_CreateBuffer(dev, &u, NULL, &out);
    D3D11_BUFFER_DESC r = {16, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ, 0, 0}; ID3D11Device_CreateBuffer(dev, &r, NULL, &back);
    D3D11_UNORDERED_ACCESS_VIEW_DESC v = {DXGI_FORMAT_R32_UINT, D3D11_UAV_DIMENSION_BUFFER}; v.Buffer.NumElements = 4; ID3D11Device_CreateUnorderedAccessView(dev, (ID3D11Resource *)out, &v, &uav);
    for (int i = 0; i < (int)(sizeof q / sizeof *q); i++) { printf("%s %s, %s, %s:", q[i].type, q[i].text, q[i].a, q[i].b); one(i, 0); one(i, 1); one(i, 2); printf("\n"); fflush(stdout); }
}
