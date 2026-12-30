// SPDX-License-Identifier: MIT
/* 即时编译器的几种写法各要多久：往可写可执行的内存里写新代码、改已经跑过的调用点。每样 3000 次，报一次多少纳秒。
   Windows：x86_64-w64-mingw32-gcc -O1 smc.c   Mac（查证是不是翻译层本身的钱）：clang -arch x86_64 -O1 smc.c */
#include <stdio.h>
#include <string.h>
#include <stdint.h>
#ifdef _WIN32
#include <windows.h>
static double now(void) { LARGE_INTEGER a, f; QueryPerformanceCounter(&a); QueryPerformanceFrequency(&f); return a.QuadPart * 1e9 / f.QuadPart; }
static uint8_t *get(size_t n) { return VirtualAlloc(0, n, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE); }
#else
#include <sys/mman.h>
#include <time.h>
static double now(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }
static uint8_t *get(size_t n) { return mmap(0, n, 7, MAP_PRIVATE | MAP_ANON, -1, 0); }
#endif
typedef int (*fn)(void);
/* mov eax, k; ret */
static void put(uint8_t *p, int k) { uint8_t c[16] = { 0xb8, 0, 0, 0, 0, 0xc3, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90 }; memcpy(c + 1, &k, 4); memcpy(p, c, 16); }
#define N 3000
int main(void) {
    volatile int bad = 0; double t;
    for (int r = 0; r < 2; r++) {
    uint8_t *a = get(N * 64); put(a, 7); ((fn)a)();
    t = now(); for (int i = 1; i < N; i++) { put(a + i * 64, i); if (((fn)(a + i * 64))() != i) bad++; } printf("new code next to code that ran, run it   %9.0f ns\n", (now() - t) / N);
    uint8_t *b = get(N * 4096); t = now(); for (int i = 0; i < N; i++) { put(b + i * 4096, i); if (((fn)(b + i * 4096))() != i) bad++; } printf("new code, one page each, run it           %9.0f ns\n", (now() - t) / N);
    uint8_t *c = get(N * 64); t = now(); for (int i = 0; i < N; i++) put(c + i * 64, i); printf("write all the code first                  %9.0f ns\n", (now() - t) / N);
    t = now(); for (int i = 0; i < N; i++) if (((fn)(c + i * 64))() != i) bad++; printf("  then run all of it                      %9.0f ns\n", (now() - t) / N);
    t = now(); for (int i = 0; i < N; i++) put(c + i * 64, i + 1); printf("  then write over it, not run in between  %9.0f ns\n", (now() - t) / N);
    /* 改调用点：call rel32 在 e 里，目标在 d 里；mono、CoreCLR 的懒绑定都是这个样子 */
    uint8_t *d = get(65536), *e = d + 32768; put(d, 1); put(d + 64, 2); 
    for (int i = 0; i < 400; i++) { uint8_t *s = e + i * 16; int32_t o = (int32_t)(d - (s + 5)); s[0] = 0xe9; memcpy(s + 1, &o, 4); if (((fn)s)() != 1) bad++; }
    t = now(); for (int k = 0; k < N; k++) { int i = k % 400; uint8_t *s = e + i * 16; int32_t o = (int32_t)(d + (k / 400 % 2 ? 0 : 64) - (s + 5)); memcpy(s + 1, &o, 4); if (((fn)s)() != (k / 400 % 2 ? 1 : 2)) bad++; } printf("patch a call that ran, run it             %9.0f ns\n", (now() - t) / N);
    /* 数据和代码同一页 */
    volatile int *q = (volatile int *)(d + 1024); t = now(); for (int k = 0; k < N; k++) { *q = k; ((fn)d)(); } printf("write data in a code page, run the code   %9.0f ns\n", (now() - t) / N);
    }
    printf("wrong answers %d\n", bad); return 0;
}
