/* SPDX-License-Identifier: MIT
 * 几条线程不停地进出系统调用，主线程不停地挂起它们、看现场、放开：从 gs（32 位是 fs）直接读的栈底、栈顶、纤程、进程号、线程号，
 * 和经自己线程数据块的地址读的，一回也不能变。底座进出时要换这几格，换到一半来了挂起的信号就看得出来 */
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>
#include <intrin.h>
#ifdef _WIN64
#define G(at) ((ULONG_PTR)__readgsqword(at))
static const int where[5] = { 0x08, 0x10, 0x20, 0x40, 0x48 };
#define ALL(v) (v[0] = G(0x08), v[1] = G(0x10), v[2] = G(0x20), v[3] = G(0x40), v[4] = G(0x48))
#else
#define G(at) ((ULONG_PTR)__readfsdword(at))
static const int where[5] = { 0x04, 0x08, 0x10, 0x20, 0x24 };
#define ALL(v) (v[0] = G(0x04), v[1] = G(0x08), v[2] = G(0x10), v[3] = G(0x20), v[4] = G(0x24))
#endif
static volatile LONG stop, bad_fast, bad_block; static volatile LONG64 rounds;
static DWORD WINAPI work(void *p) {
    ULONG_PTR first[5], now[5]; char *block = (char *)NtCurrentTeb(); HANDLE e = CreateEventA(0, TRUE, 0, 0); LONG64 n = 0; ALL(first);
    while (!stop) {
        SetEvent(e); ALL(now); n++;
        for (int i = 0; i < 5; i++) {
            if (now[i] != first[i]) InterlockedIncrement(&bad_fast);
            if (*(volatile ULONG_PTR *)(block + where[i]) != first[i]) { InterlockedIncrement(&bad_block); *(volatile ULONG_PTR *)(block + where[i]) = first[i]; }
        }
    }
    InterlockedExchangeAdd64(&rounds, n); return 0;
}
int main(int argc, char **argv) {
    HANDLE t[4]; int seconds = argc > 1 ? atoi(argv[1]) : 5; LONG64 stops = 0;
    for (int i = 0; i < 4; i++) t[i] = CreateThread(0, 0, work, 0, 0, 0);
    for (ULONGLONG end = GetTickCount64() + seconds * 1000; GetTickCount64() < end;) for (int i = 0; i < 4; i++, stops++) {
        CONTEXT c = { 0 }; c.ContextFlags = CONTEXT_CONTROL;
        if (SuspendThread(t[i]) != (DWORD)-1) { GetThreadContext(t[i], &c); ResumeThread(t[i]); }
    }
    stop = 1; DWORD w = WaitForMultipleObjects(4, t, TRUE, 20000);
    fprintf(stderr, "进出 %lld 回，挂起 %lld 回\n", (long long)rounds, (long long)stops);
    printf("都停了 %d\n直接读的变了 %ld\n数据块里的变了 %ld\n", w != WAIT_TIMEOUT, bad_fast, bad_block); return 0;
}
