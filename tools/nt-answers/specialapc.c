// SPDX-License-Identifier: MIT
// 文档「QueueUserAPC2」「QUEUE_USER_APC_FLAGS」：自己、不进系统调用的线程、不能叫醒的等待、能叫醒的等待分别问。
// x86_64-w64-mingw32-gcc -O1 -static specialapc.c -o specialapc.exe（32 位换 i686）
#include <windows.h>
#include <stdio.h>

typedef BOOL (WINAPI *Queue2)(PAPCFUNC, HANDLE, ULONG_PTR, DWORD);
typedef struct { ULONG_PTR arg; CONTEXT *context; ULONG_PTR reserved[2]; } Data;
static volatile LONG hit, normal, seen, ready, stop, order;
static volatile DWORD who, wait_result;
static HANDLE gate;

static void CALLBACK plain(ULONG_PTR value) { normal = (LONG)value; }
static void CALLBACK check(ULONG_PTR value) {
    if (value > 0xffff) {
        Data *d = (Data *)value;
        seen = d->arg == 42 && d->context && (d->context->ContextFlags & 1);
    }
    if (value < 10) order = 10 * order + (LONG)value;
    who = GetCurrentThreadId();
    InterlockedIncrement(&hit);
}
static DWORD WINAPI worker(void *how) {
    InterlockedExchange(&ready, 1);
    if (how) {
        wait_result = WaitForSingleObjectEx(gate, 2500, (ULONG_PTR)how == 2);
    } else {
        while (!stop && !hit) YieldProcessor();
    }
    return hit;
}
int main(void) {
    Queue2 queue = (Queue2)GetProcAddress(GetModuleHandleW(L"kernel32"), "QueueUserAPC2");
    printf("答 APC2/有\t%d\n", !!queue);
    if (!queue) { puts("END"); return 0; }
    QueueUserAPC(plain, GetCurrentThread(), 9);
    SetLastError(0);
    int ok = queue(check, GetCurrentThread(), 42, 0x10001);
    DWORD error = ok ? 0 : GetLastError();
    printf("答 APC2/自己\t%d %lu %ld %ld %ld\n", !!ok, error, hit, seen, normal);
    DWORD result = SleepEx(0, TRUE);
    printf("答 APC2/普通\t%lu %ld\n", result, normal);
    // 文档只说 WoW 不支持特殊调用。单独要现场、仍等到能叫醒时才跑的，也问一次。
    hit = seen = 0;
    ok = queue(check, GetCurrentThread(), 42, 0x10000);
    error = ok ? 0 : GetLastError();
    LONG early = hit;
    result = SleepEx(0, TRUE);
    printf("答 APC2/只要现场\t%d %lu %ld %lu %ld %ld\n", !!ok, error, early, result, hit, seen);
    for (ULONG_PTR mode = 0; mode < 3; ++mode) {
        DWORD tid = 0, code = 0;
        ready = stop = hit = seen = who = wait_result = 0;
        gate = CreateEventW(NULL, TRUE, FALSE, NULL);
        HANDLE t = CreateThread(NULL, 0, worker, (void *)mode, 0, &tid);
        if (!t || !gate) break;
        for (int i = 0; i < 500 && !ready; ++i) Sleep(2);
        Sleep(50);
        ok = queue(check, t, 42, mode == 1 ? 1 : 0x10001);
        error = ok ? 0 : GetLastError();
        /* 只等 400 毫秒：Sleep(2) 在真机上实际睡十几毫秒，数次数会一直等到那边超时 */
        for (ULONGLONG t0 = GetTickCount64(); ok && GetTickCount64() - t0 < 400 && !hit;) Sleep(2);
        LONG before = hit;
        stop = 1;
        SetEvent(gate);
        DWORD done = WaitForSingleObject(t, 4000);
        GetExitCodeThread(t, &code);
        printf("答 APC2/线程%u\t%d %lu %ld %ld %ld %d %lu %lu %lu\n", (unsigned)mode,
               !!ok, error, before, hit, seen, who == tid, wait_result, done, code);
        if (done != WAIT_OBJECT_0) break;
        CloseHandle(t);
        CloseHandle(gate);
    }
    // 文档没写一次等待期间排两个特殊调用的先后。问各跑几次、哪个先跑。
    ready = hit = order = 0;
    gate = CreateEventW(NULL, TRUE, FALSE, NULL);
    HANDLE t = CreateThread(NULL, 0, worker, (void *)1, 0, NULL);
    if (t && gate) {
        for (int i = 0; i < 500 && !ready; ++i) Sleep(2);
        Sleep(50);
        int a = queue(check, t, 1, 1);
        int b = queue(check, t, 2, 1);
        SetEvent(gate);
        DWORD done = WaitForSingleObject(t, 4000);
        printf("答 APC2/两次\t%d %d %lu %ld %ld\n", !!a, !!b, done, hit, order);
        CloseHandle(t);
        CloseHandle(gate);
    }
    puts("END");
}
