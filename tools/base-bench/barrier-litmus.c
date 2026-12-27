/* SPDX-License-Identifier: MIT
 * 一头轻一头重的屏障漏不漏：A 只写 x 再读 y（不放屏障），B 写 y、请 A 下来一次、再读 x。两边都读到 0 就是漏了。
 * none 不请它下来，get 问它的寄存器，hop 停下马上放开。见 docs/research/rosettasignal.md。
 *   clang -arch x86_64 -O2 tools/base-bench/barrier-litmus.c -o litmus && ./litmus none 300 && ./litmus hop 200 */
#include <mach/mach.h>
#include <mach/thread_state.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
static _Alignas(128) volatile int x, y; static _Alignas(128) atomic_int turn, a_done; static _Alignas(128) volatile int ra; static _Alignas(128) volatile int cold[64][32];
static void *left(void *p) { (void)p; for (int n = 1;; ++n) { while (atomic_load_explicit(&turn, memory_order_acquire) < n) {} 
    for (int k = 0; k < 24; ++k) cold[(n * 7 + k) & 63][0] = n;
    x = 1; __asm__ volatile("" ::: "memory"); ra = y; atomic_store_explicit(&a_done, n, memory_order_release); } }
int main(int c, char **v) { if (c < 3) return 2; long n = atol(v[2]) * 10000, missed = 0; int how = !strcmp(v[1], "get") ? 1 : !strcmp(v[1], "hop") ? 2 : 0;
  pthread_t t; pthread_create(&t, 0, left, 0); thread_t port = pthread_mach_thread_np(t); unsigned long long from = clock_gettime_nsec_np(CLOCK_MONOTONIC);
  for (long i = 1; i <= n; ++i) { for (int k = 0; k < 64; ++k) cold[k][0] = -1; x = y = 0; __atomic_thread_fence(__ATOMIC_SEQ_CST); atomic_store_explicit(&turn, (int)i, memory_order_release);
    for (volatile int k = 0; k < i % 211; ++k) {}
    y = 1; __atomic_thread_fence(__ATOMIC_SEQ_CST);
    if (how == 1) { uintptr_t sp, r[128]; size_t m = 128; thread_get_register_pointer_values(port, &sp, &m, r); }
    else if (how == 2) { if (!thread_suspend(port)) thread_resume(port); }
    int rb = x; while (atomic_load_explicit(&a_done, memory_order_acquire) < i) {}
    if (!ra && !rb) ++missed; }
  printf("%s %ld 回，漏 %ld，%.2f 微秒一回\n", v[1], n, missed, (clock_gettime_nsec_np(CLOCK_MONOTONIC) - from) / 1000.0 / n); return 0; }
