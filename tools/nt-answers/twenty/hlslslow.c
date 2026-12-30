// SPDX-License-Identifier: MIT
// 着色器编译器：同一个中间值在后面用到好几回（循环展开后的迭代），再拿一个条件挑，编多久。底座借来的编译器以前每多一轮慢五六倍，10 轮 2.7 秒。
// x86_64-w64-mingw32-gcc -O1 -static hlslslow.c -ld3dcompiler_47
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <d3dcompiler.h>
int main(void) {
    static const int rounds[] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 20, 40, 80, 160}; // 头一份带着载入的时间，也算
    for (int i = 0; i < (int)(sizeof rounds / sizeof *rounds); i++) {
        int n = rounds[i];
        char s[2000]; ID3DBlob *b = NULL, *e = NULL; LARGE_INTEGER a, z, f;
        sprintf(s, "cbuffer C : register(b0) { float4 p; float4 q; };\n"
            "float4 main(float4 pos : SV_Position, float2 v : TEXCOORD0) : SV_Target { float g = v.x;\n"
            "for (int i = 0; i < %d; i++) { float c = cos(g), d = sin(g); g += c * d / (c + d * d); }\n"
            "float r; if (p.x < 0.5) r = g; else r = v.y; return r; }", n);
        QueryPerformanceFrequency(&f); QueryPerformanceCounter(&a);
        HRESULT h = D3DCompile(s, strlen(s), NULL, NULL, NULL, "main", "ps_5_0", 0xc000, 0, &b, &e); QueryPerformanceCounter(&z);
        LONGLONG ms = (z.QuadPart - a.QuadPart) * 1000 / f.QuadPart; if (b) b->lpVtbl->Release(b);
        printf("rounds %d %08lx %s\n", n, h, ms < 1000 ? "quick" : "slow"); fflush(stdout); fprintf(stderr, "%d %lld ms\n", n, ms);
        if (ms > 5000) return 1; // 后面的只会更慢
    }
}
