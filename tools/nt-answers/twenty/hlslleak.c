// SPDX-License-Identifier: MIT
// 着色器编译器：同一份着色器编很多遍，进程自己占的内存涨不涨。编得过的、报错的各一份；浏览器、游戏一开就要编成百上千份。
// x86_64-w64-mingw32-gcc -O1 -static hlslleak.c -ld3dcompiler_47 -lpsapi
#include <windows.h>
#include <psapi.h>
#include <stdio.h>
#include <string.h>
#include <d3dcompiler.h>
static SIZE_T used(void) { PROCESS_MEMORY_COUNTERS_EX m = {sizeof m}; GetProcessMemoryInfo(GetCurrentProcess(), (PROCESS_MEMORY_COUNTERS *)&m, sizeof m); return m.PrivateUsage; }
static HRESULT compile(const char *s) {
    ID3DBlob *b = NULL, *e = NULL; HRESULT h = D3DCompile(s, strlen(s), NULL, NULL, NULL, "main", "ps_5_0", 0, 0, &b, &e);
    if (b) b->lpVtbl->Release(b); if (e) e->lpVtbl->Release(e); return h;
}
static void one(const char *name, const char *s) {
    HRESULT h = 0; for (int i = 0; i < 20; i++) h = compile(s); // 头几遍涨的是库自己留着的
    SIZE_T a = used(); for (int i = 0; i < 300; i++) h = compile(s);
    LONGLONG grown = ((LONGLONG)used() - (LONGLONG)a) / 1024; fprintf(stderr, "%s %lld KB\n", name, grown);
    printf("%s %08lx %s\n", name, h, grown < 8192 ? "flat" : "grows"); fflush(stdout);
}
#define HEAD "cbuffer C : register(b0) { float4 p; float4 q; };\nfloat4 main(float4 pos : SV_Position, float2 v : TEXCOORD0) : SV_Target { float g = v.x;\n"
int main(void) {
    one("good", HEAD "for (int i = 0; i < 100; i++) { float c = cos(g), d = sin(g); g += c * d / (c + d * d); } return g; }");
    one("bad", "RWBuffer<uint> u : register(u1);\n" HEAD "for (int i = 0; i < 100; i++) { float c = cos(g), d = sin(g); g += c * d / (c + d * d); } [flatten] if (p.x < 0.5) { u[0] = 1; } return g; }");
}
