// SPDX-License-Identifier: MIT
// 着色器编译器（d3dcompiler_47）：[flatten] 的 if 里有循环、break、continue、return，编不编得过；层层嵌套的大着色器编多久。
// ANGLE 把 GLSL 换成 HLSL 时就这样写（Flutter 的 Impeller、Chromium 的 WebGL 都经它）。着色器是自己写的。
// x86_64-w64-mingw32-gcc -O1 -static hlslflat.c -ld3dcompiler_47
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <d3dcompiler.h>
static const char *head = "cbuffer C : register(b0) { float4 p; float4 q; };\nTexture2D t : register(t0); SamplerState s : register(s0);\n";
static void one(const char *name, const char *text, const char *target, int timed) {
    size_t n = strlen(head) + strlen(text) + 1; char *all = malloc(n); strcpy(all, head); strcat(all, text);
    ID3DBlob *b = NULL, *e = NULL; LARGE_INTEGER a, z, f; QueryPerformanceFrequency(&f); QueryPerformanceCounter(&a);
    HRESULT h = D3DCompile(all, strlen(all), NULL, NULL, NULL, "main", target, 0xc000, 0, &b, &e); QueryPerformanceCounter(&z);
    char m[160] = ""; if (e && FAILED(h)) { const char *x = strstr((char *)e->lpVtbl->GetBufferPointer(e), "error"); snprintf(m, sizeof m, "%s", x ? x : (char *)e->lpVtbl->GetBufferPointer(e)); m[strcspn(m, "\r\n")] = 0; }
    printf("%s %08lx %s", name, h, m);
    if (timed) printf(" %lld ms", (z.QuadPart - a.QuadPart) * 1000 / f.QuadPart);
    printf("\n"); fflush(stdout); free(all);
}
#define M(body) "float4 main(float4 pos : SV_Position, float2 v : TEXCOORD0) : SV_Target { float4 r = 0; " body " return r; }"
int main(void) {
    one("flatten-plain", M("[flatten] if (p.x < 0.5) { r = p; } else { r = q * v.x; }"), "ps_5_0", 0);
    one("flatten-for", M("[flatten] if (p.x < 0.5) { for (int i = 0; i < 5; i++) r += sin(r + v.x); } else r = q;"), "ps_5_0", 0);
    one("flatten-do-break", M("[flatten] if (p.x < 0.5) { r = p; } else { [loop] do { if (p.y > 1) { r = 1; break; } r = p * v.x; break; } while (false); }"), "ps_5_0", 0);
    one("flatten-do-break-noloop", M("[flatten] if (p.x < 0.5) { r = p; } else { do { if (p.y > 1) { r = 1; break; } r = p * v.x; break; } while (false); }"), "ps_5_0", 0);
    one("flatten-continue", M("[flatten] if (p.x < 0.5) { for (int i = 0; i < 5; ) { r += v.x * i; i++; continue; } }"), "ps_5_0", 0);
    one("flatten-while-break", M("[flatten] if (p.x < 0.5) { int i = 0; while (true) { if (i >= int(q.x)) break; r += v.y; i++; } }"), "ps_5_0", 0);
    one("flatten-switch", M("[flatten] if (p.x < 0.5) { switch (int(p.y)) { case 0: r = p; break; case 1: r = q; break; default: r = v.x; break; } }"), "ps_5_0", 0);
    one("flatten-return", M("[flatten] if (p.x < 0.5) { return p; }"), "ps_5_0", 0);
    one("flatten-return-loop", M("[flatten] if (p.x < 0.5) { for (int i = 0; i < 5; i++) { if (v.x > i) return q; r += v.y; } }"), "ps_5_0", 0);
    one("flatten-discard", M("[flatten] if (p.x < 0.5) { discard; }"), "ps_5_0", 0);
    one("loop-in-flatten-break", M("for (int i = 0; i < 9; i++) { [flatten] if (r.x > p.x) { break; } r += v.x; }"), "ps_5_0", 0);
    one("flatten-do-break-ps4", M("[flatten] if (p.x < 0.5) { r = p; } else { do { if (p.y > 1) { r = 1; break; } r = p * v.x; break; } while (false); }"), "ps_4_0_level_9_3", 0);
    one("flatten-do-break-ps3", "float4 main(float2 v : TEXCOORD0) : COLOR { float4 r = 0; [flatten] if (p.x < 0.5) { r = p; } else { do { if (p.y > 1) { r = 1; break; } r = p * v.x; break; } while (false); } return r; }", "ps_3_0", 0);
    one("branch-do-break", M("if (p.x < 0.5) { r = p; } else { [loop] do { if (p.y > 1) { r = 1; break; } r = p * v.x; break; } while (false); }"), "ps_5_0", 0);
    // 越套越深的 if/else，每层一段算式和一个小循环，像把一堆形状写进一份着色器那样
    for (int depth = 4; depth <= 16; depth += 4) {
        char *s = malloc(200000), name[32]; int n = sprintf(s, "float4 main(float4 pos : SV_Position, float2 v : TEXCOORD0) : SV_Target { float4 r = 0; float2 w = v - p.xy;\n");
        for (int i = 0; i < depth; i++)
            n += sprintf(s + n, "if (q.x < %d.5) { float2 a = abs(w) * %d.0; float g = 0.0; if (a.x < a.y) { g = 1.5; } else { g = 0.5; }\n"
                "for (int k = 0; k < 5; k++) { float c = cos(g); float d = sin(g); float2 u = q.zw * float2(c, d); g += dot(a - u, float2(-d, c)) / (dot(u, u) + %d.0); }\n"
                "float h = length(a - q.zw * float2(cos(g), sin(g))); r = float4(h, length(float2(ddx(h), ddy(h))), g, 1.0); } else {\n", i, i + 1, i + 1);
        for (int i = 0; i < depth; i++) n += sprintf(s + n, "}");
        sprintf(s + n, " return r; }"); sprintf(name, "nested-%d", depth); one(name, s, "ps_5_0", 1); free(s);
    }
}
