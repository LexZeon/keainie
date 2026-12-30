// SPDX-License-Identifier: MIT
/* 问时间的几个口各要多久（纳秒一次）。x86_64-w64-mingw32-gcc -O1 qpc.c */
#include <windows.h>
#include <stdio.h>
#include <intrin.h>
int main(void) {
    LARGE_INTEGER f, a, b, q; QueryPerformanceFrequency(&f); FILETIME ft; const int n = 1000000; double k = 1e9 / f.QuadPart / n; printf("freq %lld\n", f.QuadPart);
#define T(what, ...) QueryPerformanceCounter(&a); for (int i = 0; i < n; i++) { __VA_ARGS__; } QueryPerformanceCounter(&b); printf("%-32s %7.1f ns\n", what, (b.QuadPart - a.QuadPart) * k)
    for (int r = 0; r < 2; r++) {
    T("QueryPerformanceCounter", QueryPerformanceCounter(&q)); T("GetTickCount64", (void)GetTickCount64()); T("GetSystemTimeAsFileTime", GetSystemTimeAsFileTime(&ft)); T("GetSystemTimePreciseAsFileTime", GetSystemTimePreciseAsFileTime(&ft)); T("rdtsc", (void)__rdtsc()); T("GetCurrentThreadId", (void)GetCurrentThreadId()); T("GetLastError", (void)GetLastError());
    ULONGLONG u; T("QueryUnbiasedInterruptTime", QueryUnbiasedInterruptTime(&u)); }
    return 0;
}
