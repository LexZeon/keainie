// SPDX-License-Identifier: MIT
// 着色器编译器：同一个中间值在后面用到好几回（循环展开后的迭代），再拿一个条件挑，编多久。底座借来的编译器每多一轮就翻倍。
// x86_64-w64-mingw32-gcc -O1 -static hlslslow.c -ld3dcompiler_47
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <d3dcompiler.h>
int main(void) {
    for (int n = 2; n <= 10; n++) {
        char s[2000]; ID3DBlob *b = NULL, *e = NULL; LARGE_INTEGER a, z, f;
        sprintf(s, "cbuffer C : register(b0) { float4 p; float4 q; };\n"
            "float4 main(float4 pos : SV_Position, float2 v : TEXCOORD0) : SV_Target { float g = v.x;\n"
            "for (int i = 0; i < %d; i++) { float c = cos(g), d = sin(g); g += c * d / (c + d * d); }\n"
            "float r; if (p.x < 0.5) r = g; else r = v.y; return r; }", n);
        QueryPerformanceFrequency(&f); QueryPerformanceCounter(&a);
        HRESULT h = D3DCompile(s, strlen(s), NULL, NULL, NULL, "main", "ps_5_0", 0xc000, 0, &b, &e); QueryPerformanceCounter(&z);
        printf("rounds %d %08lx %lld ms\n", n, h, (z.QuadPart - a.QuadPart) * 1000 / f.QuadPart); fflush(stdout);
    }
}
