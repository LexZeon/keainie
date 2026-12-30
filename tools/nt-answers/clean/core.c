// SPDX-License-Identifier: MIT
// 据 q_memory.h、gstls.c、threadid.c 和微软 TlsGetValue、GetCurrentThreadStackLimits、
// TryEnterCriticalSection、GetTickCount64。只在本进程观察，地址只比关系。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <stdint.h>

static DWORD slot, owner;
static CRITICAL_SECTION lock;
static int failed, delivered;
static void *main_teb;
static char mine, other;
static void check(const char *name, int ok)
{
    printf("%s %d\n", name, !!ok);
    failed |= !ok;
}

static void limits(const char *name)
{
    ULONG_PTR low = 0, high = 0, here = (ULONG_PTR)&low;
    GetCurrentThreadStackLimits(&low, &high);
    check(name, low <= here && here < high);
    // 总卷 start_teb、start_stack_here 只约束启动线程。另问子线程和 APC。
    MEMORY_BASIC_INFORMATION m = {0}, t = {0};
    SIZE_T n = VirtualQuery(&low, &m, sizeof m);
    SIZE_T k = VirtualQuery(NtCurrentTeb(), &t, sizeof t);
    printf("region %s stack=%d top=%d base=%d teb=%d\n", name,
           n && m.State == MEM_COMMIT && m.Protect == PAGE_READWRITE,
           n && (ULONG_PTR)m.BaseAddress + m.RegionSize == high,
           n && (ULONG_PTR)m.AllocationBase == low,
           k && t.State == MEM_COMMIT && t.Protect == PAGE_READWRITE && t.Type == MEM_PRIVATE);
}

static VOID CALLBACK receive(ULONG_PTR data)
{
    ++delivered;
    check("apc", data == 73 && GetCurrentThreadId() == owner &&
          NtCurrentTeb() == main_teb && TlsGetValue(slot) == &mine);
    limits("apc-stack");
}

static DWORD WINAPI worker(void *arg)
{
    limits("worker-stack");
    check("worker", arg == &other && GetCurrentThreadId() != owner && NtCurrentTeb() != main_teb);
    SetLastError(777);
    void *v = TlsGetValue(slot);
    DWORD e = GetLastError();
    check("fresh", !v && e == ERROR_SUCCESS);
    check("write", TlsSetValue(slot, arg) && TlsGetValue(slot) == arg);
    BOOL got = TryEnterCriticalSection(&lock);
    check("busy", !got);
    if (got) LeaveCriticalSection(&lock);
    return 0x12345678;
}

static void memory(void)
{
    SYSTEM_INFO system;
    GetSystemInfo(&system);
    uintptr_t top = (uintptr_t)system.lpMaximumApplicationAddress;
    MEMORY_BASIC_INFORMATION last;
    SIZE_T inside = VirtualQuery((void *)top, &last, sizeof last);
    SIZE_T past = VirtualQuery((void *)(top + 1), &last, sizeof last);
    DWORD error = past ? 0 : GetLastError();
    printf("limit %llx %d %d %lu\n", (unsigned long long)top, !!inside, !!past, error);
    check("last", inside && !past);
    check("feature-64", !IsProcessorFeaturePresent(64));
    // 两侧的状态、区域长度以及 4 GiB 两侧的落点留给真机。只查，绝不写共享页。
    static const uintptr_t pages[] = {0x1000, 0x7ffdf000, 0x7ffe0000, 0x7ffe1000,
#ifdef _WIN64
        0xfffff000, 0x100000000, 0x140000000,
#endif
    };
    for (unsigned i = 0; i < sizeof pages / sizeof *pages; ++i) {
        MEMORY_BASIC_INFORMATION m = {0};
        SIZE_T n = VirtualQuery((void *)pages[i], &m, sizeof m);
        DWORD e = n ? 0 : GetLastError();
        printf("page %u %d %lx %lx %lx %d %lu\n", i, n == sizeof m, m.State, m.Protect, m.Type,
               n && m.RegionSize == 4096, e);
        if (pages[i] == 0x7ffe0000)
            check("shared", n == sizeof m && m.BaseAddress == (void *)pages[i] &&
                  m.AllocationBase == m.BaseAddress && m.State == MEM_COMMIT && m.Protect == PAGE_READONLY &&
                  m.AllocationProtect == PAGE_READONLY && m.Type == MEM_PRIVATE && m.RegionSize == 4096);
    }
    BYTE *p = VirtualAlloc(NULL, 65536, MEM_RESERVE, PAGE_READWRITE);
    check("reserve", p != NULL);
    if (!p) return;
    BYTE *q = VirtualAlloc(p + 4095, 2, MEM_COMMIT, PAGE_READWRITE);
    check("cross", q == p);
    MEMORY_BASIC_INFORMATION second;
    if (q == p && VirtualQuery(p + 4096, &second, sizeof second) &&
        second.State == MEM_COMMIT && second.Protect == PAGE_READWRITE) {
        p[4095] = 42;
        p[4096] = 17;
        check("drop", VirtualFree(p + 4096, 1, MEM_DECOMMIT));
        q = VirtualAlloc(p + 4096, 1, MEM_COMMIT, PAGE_READWRITE);
        check("again", q == p + 4096 && *q == 0 && p[4095] == 42);
    } else check("second-page", 0);
    check("release", VirtualFree(p, 0, MEM_RELEASE));
}

int main(void)
{
#ifdef FIXED_AT
    check("fixed", (uintptr_t)GetModuleHandleW(NULL) == (uintptr_t)FIXED_AT);
#endif
    memory();
    owner = GetCurrentThreadId();
    main_teb = NtCurrentTeb();
    limits("main-stack");
    slot = TlsAlloc();
    if (slot == TLS_OUT_OF_INDEXES) return 2;
    check("set", TlsSetValue(slot, &mine));
    InitializeCriticalSection(&lock);
    EnterCriticalSection(&lock);
    BOOL twice = TryEnterCriticalSection(&lock);
    check("recursive", twice);
    if (twice) LeaveCriticalSection(&lock);
    HANDLE t = CreateThread(NULL, 0, worker, &other, CREATE_SUSPENDED, NULL);
    if (!t || WaitForSingleObject(t, 0) != WAIT_TIMEOUT || ResumeThread(t) != 1 ||
        WaitForSingleObject(t, 5000) != WAIT_OBJECT_0) return 2;
    DWORD code = 0;
    check("exit", GetExitCodeThread(t, &code) && code == 0x12345678);
    CloseHandle(t);
    LeaveCriticalSection(&lock);
    DeleteCriticalSection(&lock);
    check("kept", TlsGetValue(slot) == &mine && NtCurrentTeb() == main_teb);
    ULONGLONG tick = GetTickCount64();
    check("queue", QueueUserAPC(receive, GetCurrentThread(), 73) != 0);
    check("ordinary", SleepEx(0, FALSE) == 0 && !delivered);
    check("alert", SleepEx(100, TRUE) == WAIT_IO_COMPLETION && delivered == 1);
    check("empty", SleepEx(0, TRUE) == 0 && delivered == 1);
    check("clock", GetTickCount64() >= tick);
    check("free", TlsFree(slot));
    return failed;
}
