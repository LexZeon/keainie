// SPDX-License-Identifier: MIT
// 着色器编译器：按种子现写小着色器（循环、嵌套 if、[flatten]、switch、数组、提前返回），编好在计算着色器里跑，比算出来的数。
// 全是无符号整数算术，哪张显卡、哪个编译器算都该一样；种子定了文本就定了，两边编的是同一份。
// 真 Windows 有七份和当 C 算的不一样，我们和 C 一样，不追：104、155、175、236 关掉优化就一样，2 去掉 [flatten] 就一样，96、268 没找到为什么。
// 11、244、255、279 真 Windows 编不过（像是条件是常数的 if 拆掉以后，它的 [flatten]、[branch] 落到了里面那句头上），我们编得过，也不追。
//   hlslfuzz.exe <从几号起>         一回 150 份，一行一份：编号、编译返回码、十六条线程结果的摘要
//   hlslfuzz.exe <从几号起> text    只打文本
//   hlslfuzz.exe hand              手写的那几份：数组抄走以后原来的又改了、条件算得出来的 if 里有循环、只走一轮的 do、[flatten] 里跳出去
// x86_64-w64-mingw32-gcc -O1 -static hlslfuzz.c -ld3dcompiler_47 -ld3d11 -ldxguid
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>
static char text[200000]; static int len, depth, loops, serial, budget, inswitch; static unsigned state;
static char counters[8][8]; static int ncounters;
static unsigned roll(unsigned n) { state ^= state << 13; state ^= state >> 17; state ^= state << 5; return (state >> 3) % n; }
// 一句里只许掷一回：参数谁先算，gcc 和 clang 不一样
static void put(const char *f, ...) { va_list v; va_start(v, f); len += vsnprintf(text + len, sizeof text - len, f, v); va_end(v); }
static void tab(void) { put("%*s", depth * 2 + 2, ""); }
static void expr(int d);
static void cond(int d) {
    static const char *cmp[] = {"<", ">", "==", "!=", ">=", "<="};
    switch (d > 0 ? roll(6) : roll(2)) {
    case 0: put("("); expr(d - 1); put(" & %u) != 0", 1u << roll(5)); break;
    case 2: put("("); cond(d - 1); put(") && ("); cond(d - 1); put(")"); break;
    case 3: put("("); cond(d - 1); put(") || ("); cond(d - 1); put(")"); break;
    case 4: put("!("); cond(d - 1); put(")"); break;
    default: put("("); expr(d - 1); put(" & 15) %s", cmp[roll(6)]); put(" %u", 1 + roll(14)); break;
    }
}
static void atom(void) {
    switch (roll(7)) {
    case 0: put("%uu", roll(3) ? roll(20) : roll(100000)); break; // 不带 u 的，真 Windows 先算常数时不照三十二位绕回来（207 号露过）
    case 1: put("p.%c", "xyzw"[roll(4)]); break;
    case 2: put("t[%u]", roll(4)); break;
    case 3: if (ncounters) { put("%s", counters[roll(ncounters)]); break; } /* fallthrough */
    default: put("%c", "abcd"[roll(4)]); break;
    }
}
static void expr(int d) {
    static const char *op[] = {"+", "-", "*", "^", "&", "|"};
    if (d <= 0) { atom(); return; }
    switch (roll(12)) {
    case 0: atom(); break;
    case 1: put("("); expr(d - 1); put(" >> %u)", 1 + roll(8)); break;
    case 2: put("("); expr(d - 1); put(" << %u)", 1 + roll(4)); break;
    case 3: put("("); cond(d - 1); put(" ? "); expr(d - 1); put(" : "); expr(d - 1); put(")"); break;
    case 4: put("%s(", roll(2) ? "min" : "max"); expr(d - 1); put(", "); expr(d - 1); put(")"); break;
    case 5: put("("); expr(d - 1); put(roll(2) ? " %%" : " /"); put(" %u)", 2 + roll(30)); break;
    case 6: put("t[("); expr(d - 1); put(") & 3]"); break;
    default: put("("); expr(d - 1); put(" %s ", op[roll(6)]); expr(d - 1); put(")"); break;
    }
}
static void block(int n);
static void body(int n) { put(" {\n"); depth++; block(n); depth--; tab(); put("}"); }
static void leave(void) { // 条件里跳出去
    tab(); if (roll(3) == 0) put("[flatten] ");
    put("if ("); cond(1); put(") { "); if (roll(2)) { put("%c += ", "abcd"[roll(4)]); expr(1); put("; "); }
    put(!loops || inswitch || roll(6) == 0 ? "return uint4(a, b, c, d); }\n" : roll(2) ? "break; }\n" : "continue; }\n"); // switch 里不许 continue
}
static void statement(void) {
    int me = serial++, was; char *c;
    budget--;
    switch (depth < 4 && budget > 0 ? roll(14) : roll(4)) {
    case 0: case 1: tab(); put("%c", "abcd"[roll(4)]); put(" %s ", roll(2) ? "=" : roll(2) ? "+=" : "^="); expr(2); put(";\n"); break;
    case 2: tab(); put("t[%u] = ", roll(4)); expr(2); put(";\n"); break;
    case 3: tab(); put("t[("); expr(1); put(") & 3] = "); expr(1); put(";\n"); break;
    case 4: case 5: case 6: case 7:
        tab(); put("%sif (", roll(3) ? roll(2) ? "" : "[flatten] " : "[branch] "); cond(2); put(")"); body(1 + roll(3));
        if (roll(2)) { put(" else"); body(1 + roll(3)); }
        put("\n"); break;
    case 8: case 9: case 10:
        if (loops >= 2) { tab(); put("d += "); expr(2); put(";\n"); break; }
        was = inswitch; inswitch = 0; loops++; c = counters[ncounters]; sprintf(c, "i%d", me); tab();
        switch (roll(5)) {
        case 0: put("[unroll] for (uint %s = 0; %s < %u; %s++)", c, c, 1 + roll(5), c); ncounters++; body(1 + roll(3)); break;
        case 1: if (roll(2)) put("[loop] "); put("for (uint %s = 0; %s < (p.%c & 7); %s++)", c, c, "xyzw"[roll(4)], c); ncounters++; body(1 + roll(3)); break;
        case 2: put("uint %s = 0;\n", c); tab(); put("while (true) {\n"); depth++; tab(); put("if (%s >= %u) break;\n", c, 1 + roll(5)); tab(); put("%s++;\n", c);
            ncounters++; block(1 + roll(3)); depth--; tab(); put("}"); break;
        case 3: put("uint %s = 0;\n", c); tab(); put("do {\n"); depth++; ncounters++; block(1 + roll(3)); depth--; tab(); put("} while (false);"); break;
        default: put("for (uint %s = 0; %s < %u; %s++)", c, c, 2 + roll(5), c); ncounters++; body(1 + roll(3)); break;
        }
        put("\n"); ncounters--; loops--; inswitch = was; break;
    case 11:
        was = inswitch; inswitch = 1; tab(); put("switch ("); expr(1); put(" & 3) {\n");
        for (int k = 0; k < 3; k++) { tab(); put(k == 1 && roll(2) ? "case 1: case 3:" : "case %d:", k); put("\n"); depth++; block(1 + roll(2)); tab(); put("break;\n"); depth--; }
        tab(); put("default:\n"); depth++; block(1); tab(); put("break;\n"); depth--; tab(); put("}\n"); inswitch = was; break;
    default:
        if (inswitch && !loops) { tab(); put("a ^= "); expr(1); put(";\n"); break; }
        leave(); break;
    }
}
static void block(int n) { while (n-- > 0) statement(); }
static const struct { const char *name, *body; } hand[] = {
    {"copy", "t[p.x & 3] = b; uint u[4]; for (uint i = 0; i < 4; i++) u[i] = t[i]; a = u[n & 3];"},
    {"copy-then-write", "t[p.x & 3] = b; uint u[4]; for (uint i = 0; i < 4; i++) u[i] = t[i]; t[1] = 1000; a = u[n & 3]; b = t[n & 3];"},
    {"copy-then-write-any", "t[p.x & 3] = b; uint u[4]; for (uint i = 0; i < 4; i++) u[i] = t[i]; t[n & 3] = 7; a = u[(n >> 2) & 3];"},
    {"copy-then-if", "t[p.x & 3] = b; uint u[4]; for (uint i = 0; i < 4; i++) u[i] = t[i]; if (n > 5) t[2] = 9; a = u[n & 3];"},
    {"copy-then-loop", "t[p.x & 3] = b; uint u[4]; for (uint i = 0; i < 4; i++) u[i] = t[i]; for (uint j = 0; j < (p.z & 7); j++) t[j & 3] += j + 1; a = u[n & 3];"},
    {"copy-in-loop", "t[p.x & 3] = b; uint u[4] = {0, 0, 0, 0}; for (uint j = 0; j < (p.z & 7); j++) { a += u[n & 3]; for (uint i = 0; i < 4; i++) u[i] = t[i]; t[j & 3] += j + 1; }"},
    {"copy-itself", "t[p.x & 3] = b; for (uint i = 0; i < 4; i++) t[i] = t[i]; if (n & 1) t[n & 3] = a; a = t[b & 3];"},
    {"true-loop", "if (1 < 2) { for (uint i = 0; i < 3; i++) a += i * b; } for (uint j = 0; j < 3; j++) b += a;"},
    {"false-loop", "if (1 > 2) { for (uint i = 0; i < 3; i++) a += i * b; } else { for (uint k = 0; k < 2; k++) c += b; } for (uint j = 0; j < 3; j++) b += a;"},
    {"false-dynamic-loop", "const bool on = false; if (on) { for (uint i = 0; i < p.z; i++) { if (a > 5) break; a += i; } } for (uint j = 0; j < 3; j++) { if (on) { for (uint i = 0; i < 4; i++) a += i; } b += a; }"},
    {"switch-loop", "switch (2) { case 1: for (uint i = 0; i < 3; i++) a += i; break; case 2: for (uint j = 0; j < 3; j++) a += j * b; break; }"},
    {"once", "do { if (n & 1) { a = 9; break; } if (n & 2) { b = 3; break; } c = a * b; } while (false); d = a + b;"},
    {"once-continue", "do { if (n & 1) continue; a = 5; } while (false); b += a;"},
    {"once-in-loop", "for (uint i = 0; i < 5; i++) { do { if (a & 1) { a += 3; break; } a = a * 2 + 1; if (b > 40) break; b += a; } while (false); if (b > 90) break; }"},
    {"loop-in-once", "do { if (n > 12) break; for (uint i = 0; i < 6; i++) { if (a > 20) break; a += 5; } if (a > 22) break; b = 1; } while (false);"},
    {"flatten-while", "[flatten] if (n > 3) { uint i = 0; while (true) { if (i >= (p.z & 7)) break; a += i * b; i++; } } else a = 77;"},
    {"flatten-switch", "[flatten] if (n > 3) { switch (n & 3) { case 0: a = 5; break; case 1: b = a; break; default: c = 8; break; } } else d = 77;"},
    {"flatten-do", "[flatten] if (n > 9) { a = 3; } else { [loop] do { if (n > 5) { a = 1; break; } a = b * 2; break; } while (false); }"},
    {"flatten-return", "[flatten] if (n > 9) { a = 3; return uint4(a, 1, 2, 3); } a = 4;"},
    {"flatten-return-loop", "[flatten] if (n > 4) { for (uint i = 0; i < 5; i++) { if (n > i * 3) return uint4(i, a, b, c); a += i; } } d = 9;"},
    {"flatten-break", "for (uint i = 0; i < (p.z & 7); i++) { [flatten] if (a > 30) break; a += i * 3; }"},
    {"flatten-continue", "for (uint i = 0; i < (p.z & 7); i++) { [flatten] if ((a & 3) == 1) { a += 2; continue; } a += i * 3; }"},
    {"flatten-array", "[flatten] if (n & 1) { t[n & 3] = 4; t[1] += a; } else t[2] = 8; a = t[b & 3];"},
    {"flatten-in-flatten", "[flatten] if (n & 1) { [flatten] if (n & 4) { for (uint i = 0; i < (p.x & 7); i++) { if (a > 9) break; a += 2; } } else b = 2; } else { c = 1; }"},
    {"same-condition", "bool k = n > 7; for (uint i = 0; i < 20; i++) { if (k) a = a * 3 + i; else a = (a >> 1) ^ i; }"},
    {"shared", "for (uint i = 0; i < 30; i++) { uint x = a * 5, y = a >> 3; a += (x * y) ^ (x + y * y); } if (n & 1) b = a; else b = 3;"},
    {"unroll-three", "[unroll(3)] for (uint i = 0; i < 8; i++) a += i + 1;"},
    {"unroll-break", "[unroll] for (uint i = 0; i < 8; i++) { if (a > 40) break; a += i * 7; }"},
    {"two-exits", "while (true) { if (a > 50) break; if (c > 20) break; a += 7; c += 3; }"},
    {"continue-or-break", "uint i = 0; while (true) { if ((a & 3) != 1 && i < 4) { a += 3; i++; continue; } break; }"},
    {"continue-else-break", "for (uint i = 0; i < 5; i++) { if (a & 1) { a += i; continue; } else { b += 2; if (b > 40) break; } a += 3; if (a > 20) break; }"},
    {"do-continue", "for (uint i = 0; i < 3; i++) { do { if (a & 1) { a += 1; continue; } a = a * 2 + 1; if (a > 90) break; } while (a < 30); b += a; }"},
    {"return-in-once", "do { if (n > 9) return uint4(n, 1, 2, 3); if (n > 5) break; a += 2; } while (false); b = a;"},
    {"dead-loop-in-loop", "for (uint i = 0; i < 3; i++) { if (i > 5) { for (uint j = 0; j < p.z; j++) { if (a > 5) break; a += j; } } b += i; } if (t[0] > 3) { for (uint k = 0; k < 4; k++) t[k] = k; } a = t[b & 3];"},
    {"copy-back", "t[p.x & 3] = b; uint u[4]; uint i; for (i = 0; i < 4; i++) u[i] = t[i]; for (i = 0; i < 4; i++) t[i] = u[3 - i]; a = u[n & 3]; b = t[n & 3];"},
};
#define HAND (sizeof hand / sizeof *hand)
static const char *shader(unsigned seed) {
    if (seed >= 1000000) {
        len = 0; put("cbuffer C : register(b0) { uint4 p; };\nRWBuffer<uint4> o : register(u0);\nuint4 work(uint n) {\n  uint a = n, b = n * 7 + 1, c = p.x, d = 5, t[4] = {1, n, 3, p.y};\n  %s\n", hand[seed - 1000000].body);
        put("  return uint4(a, b, c ^ t[0] ^ t[1], d + t[2] * t[3]);\n}\n[numthreads(16, 1, 1)] void main(uint3 id : SV_DispatchThreadID) { o[id.x] = work(id.x); }\n"); return text;
    }
    state = seed * 2654435761u + 12345; len = depth = loops = serial = inswitch = ncounters = 0; budget = 8 + roll(18);
    put("cbuffer C : register(b0) { uint4 p; };\nRWBuffer<uint4> o : register(u0);\nuint4 work(uint n) {\n  uint a = n, b = n * 7 + 1, c = p.x, d = 5, t[4] = {1, n, 3, p.y};\n");
    block(5 + roll(4)); tab(); put("return uint4(a, b, c ^ t[0] ^ t[1], d + t[2] * t[3]);\n}\n[numthreads(16, 1, 1)] void main(uint3 id : SV_DispatchThreadID) { o[id.x] = work(id.x); }\n");
    return text;
}
#ifdef _WIN32
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <d3d11.h>
#include <d3dcompiler.h>
int main(int argc, char **argv) {
    int byhand = argc > 1 && !strcmp(argv[1], "hand"); unsigned from = byhand ? 1000000 : argc > 1 ? atoi(argv[1]) : 0; ID3D11Device *dev = NULL; ID3D11DeviceContext *ctx = NULL; D3D_FEATURE_LEVEL level = D3D_FEATURE_LEVEL_11_0;
    HRESULT h = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_WARP, NULL, 0, &level, 1, D3D11_SDK_VERSION, &dev, NULL, &ctx); LARGE_INTEGER f, x, y; double all = 0, worst = 0;
    if (FAILED(h)) { printf("device %08lx\n", h); return 1; }
    UINT constant[4] = {3, 0x12345, 6, 77}; D3D11_SUBRESOURCE_DATA init = {constant}; ID3D11Buffer *cb, *out, *back; ID3D11UnorderedAccessView *uav;
    D3D11_BUFFER_DESC d = {16, D3D11_USAGE_DEFAULT, D3D11_BIND_CONSTANT_BUFFER}; ID3D11Device_CreateBuffer(dev, &d, &init, &cb);
    D3D11_BUFFER_DESC u = {256, D3D11_USAGE_DEFAULT, D3D11_BIND_UNORDERED_ACCESS}; ID3D11Device_CreateBuffer(dev, &u, NULL, &out);
    D3D11_BUFFER_DESC r = {256, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ, 0, 0}; ID3D11Device_CreateBuffer(dev, &r, NULL, &back);
    D3D11_UNORDERED_ACCESS_VIEW_DESC v = {DXGI_FORMAT_R32G32B32A32_UINT, D3D11_UAV_DIMENSION_BUFFER}; v.Buffer.NumElements = 16;
    ID3D11Device_CreateUnorderedAccessView(dev, (ID3D11Resource *)out, &v, &uav); QueryPerformanceFrequency(&f);
    for (unsigned s = from; s < from + (byhand ? HAND : 150); s++) {
        char name[40]; if (byhand) sprintf(name, "%s", hand[s - from].name); else sprintf(name, "%u", s);
        const char *t = shader(s); ID3DBlob *b = NULL, *e = NULL; ID3D11ComputeShader *cs = NULL; UINT zero[4] = {0}, sum = 2166136261u; D3D11_MAPPED_SUBRESOURCE m;
        if (argc > 2) { printf("// %s\n%s\n", name, t); continue; }
        QueryPerformanceCounter(&x); h = D3DCompile(t, strlen(t), NULL, NULL, NULL, "main", "cs_5_0", 0, 0, &b, &e); QueryPerformanceCounter(&y);
        double ms = (y.QuadPart - x.QuadPart) * 1000.0 / f.QuadPart; all += ms; if (ms > worst) worst = ms;
        if (FAILED(h)) { printf("%s %08lx\n", name, h); if (e) fprintf(stderr, "%s %.200s\n", name, (char *)ID3D10Blob_GetBufferPointer(e)); continue; }
        h = ID3D11Device_CreateComputeShader(dev, ID3D10Blob_GetBufferPointer(b), ID3D10Blob_GetBufferSize(b), NULL, &cs);
        if (FAILED(h)) { printf("%s create %08lx\n", name, h); continue; }
        ID3D11DeviceContext_ClearUnorderedAccessViewUint(ctx, uav, zero); ID3D11DeviceContext_CSSetShader(ctx, cs, NULL, 0); ID3D11DeviceContext_CSSetConstantBuffers(ctx, 0, 1, &cb);
        ID3D11DeviceContext_CSSetUnorderedAccessViews(ctx, 0, 1, &uav, NULL); ID3D11DeviceContext_Dispatch(ctx, 1, 1, 1); ID3D11DeviceContext_CopyResource(ctx, (ID3D11Resource *)back, (ID3D11Resource *)out);
        h = ID3D11DeviceContext_Map(ctx, (ID3D11Resource *)back, 0, D3D11_MAP_READ, 0, &m);
        if (SUCCEEDED(h)) { const UINT *v = m.pData; for (int i = 0; i < 64; i++) sum = (sum ^ v[i]) * 16777619u;
            printf("%s %08lx %08x", name, h, sum); if (byhand) printf(" %u %u %u %u, %u %u %u %u", v[12], v[13], v[14], v[15], v[40], v[41], v[42], v[43]); printf("\n"); fflush(stdout); ID3D11DeviceContext_Unmap(ctx, (ID3D11Resource *)back, 0); }
        ID3D11ComputeShader_Release(cs); ID3D10Blob_Release(b);
    }
    fprintf(stderr, "compile %.0f ms, worst %.0f\n", all, worst);
}
#else
int main(int argc, char **argv) { // 本机：一份一个文件，给新旧编译器各编一遍
    int from = atoi(argv[2]), to = atoi(argv[3]); if (from >= 1000000 && to > 1000000 + (int)HAND) to = 1000000 + HAND;
    for (int s = from; s < to; s++) { char n[600]; snprintf(n, sizeof n, "%s/f%05d.hlsl", argv[1], s); FILE *f = fopen(n, "w"); fprintf(f, "//cs_5_0\n%s", shader(s)); fclose(f); }
}
#endif
