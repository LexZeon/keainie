/* SPDX-License-Identifier: MIT
 * 接 classes.c、nolen.c、conopen.c。问长度、实际写了几字节、边界外有没有改动。
 * 只问自己、新建的空作业和新开的控制台句柄。不记录地址、路径、进程号。
 * 在有控制台的终端直接运行，标准输出可重定向。两种位数各交一份。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

typedef NTSTATUS (NTAPI *Query)(HANDLE, ULONG, void *, ULONG, ULONG *);
typedef NTSTATUS (NTAPI *Set)(HANDLE, ULONG, void *, ULONG);
static union { ULONG64 align; BYTE b[8208]; } buf;

/* 两次填不同的底色，分开「没碰」「清零」和「另有内容」。只报各自个数。 */
static void inspect(const char *who, Query query, HANDLE h, ULONG c, ULONG n)
{
    BYTE first[sizeof buf.b];
    ULONG need = 0x5555, next = 0x5555, untouched = 0, zero = 0, tail = 0, i;
    NTSTATUS a, b;
    memset(buf.b, 0xcc, sizeof buf.b);
    a = query(h, c, buf.b, n, &need);
    memcpy(first, buf.b, sizeof first);
    memset(buf.b, 0xaa, sizeof buf.b);
    b = query(h, c, buf.b, n, &next);
    for (i = 0; i < n; i++) {
        if (first[i] == 0xcc && buf.b[i] == 0xaa) untouched++;
        else if (!first[i] && !buf.b[i]) zero++;
    }
    for (; i < n + 16; i++) tail += first[i] != 0xcc || buf.b[i] != 0xaa;
    printf("IB/%s_%lu_%lu\t%08lx/%lx %08lx/%lx untouched=%lu zero=%lu other=%lu tail=%lu\n",
           who, c, n, (ULONG)a, need, (ULONG)b, next, untouched, zero, n - untouched - zero, tail);
}

/* classes 只到 80，nolen 直接跳到 8192。按连续的 8 字节段记，找出中间每个转折。 */
static void sizes(const char *who, Query query, HANDLE h, ULONG c)
{
    ULONG n, start = 0, last = 0, was = 0;
    printf("IB/%s_%lu_sizes\t", who, c);
    for (n = 0; n <= 8192; n += 8) {
        ULONG need = 0x5555, status;
        memset(buf.b, 0, n);
        status = (ULONG)query(h, c, buf.b, n, &need);
        if (n && (status != last || need != was)) {
            printf("%lu-%lu=%08lx/%lx ", start, n - 8, last, was);
            start = n;
        }
        last = status;
        was = need;
    }
    printf("%lu-8192=%08lx/%lx\n", start, last, was);
}

static void jobs(Query query, Set set)
{
    static const ULONG cases[][2] = {{5,40},{5,72},{9,144},{9,152},{10,4},{11,2},{14,16},{14,32},{15,8}};
    HANDLE job = CreateJobObjectW(NULL, NULL);
    ULONG i, pair[2] = {0,0};
    if (!job) { printf("IB/job\topen %lu\n", GetLastError()); return; }
    for (i = 0; i < ARRAYSIZE(cases); i++) inspect("job", query, job, cases[i][0], cases[i][1]);
    for (i = 0; i < 4; i++) {
        NTSTATUS result;
        pair[0] = i == 1 ? JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP : 0;
        pair[1] = i == 1 ? 5000 : 0;
        result = set(job, 15, pair, sizeof pair);
        printf("IB/rate_%lu\t%08lx\n", i, (ULONG)result);
    }
    CloseHandle(job);
}

static void console(void)
{
    DWORD i, count, err;
    BOOL ok;
    HANDLE out;
    for (i = 0; i < 2; i++) {
        out = CreateFileW(L"CONOUT$", GENERIC_WRITE | GENERIC_READ, 3, NULL, OPEN_EXISTING,
                          i ? FILE_FLAG_OVERLAPPED : 0, NULL);
        if (out == INVALID_HANDLE_VALUE) { printf("IB/open_%lu\t%lu\n", i, GetLastError()); continue; }
        count = 0x5555;
        SetLastError(0x5555);
        ok = WriteFile(out, "", 0, &count, NULL);
        err = GetLastError();
        printf("IB/write_%lu\t%d %lu %lu\n", i, ok, count, err);
        CloseHandle(out);
    }
    out = CreateFileW(L"CONIN$", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL);
    if (out == INVALID_HANDLE_VALUE) { printf("IB/input\t%lu\n", GetLastError()); return; }
    count = 0x5555;
    ok = WriteConsoleW(out, L"x", 1, &count, NULL);
    err = GetLastError();
    printf("IB/wide_input\t%d %lu %lu\n", ok, count, err);
    CloseHandle(out);
}

int main(void)
{
    static const ULONG pc[][2] = {{19,4},{49,8},{54,4},{55,8},{59,4},{66,8},{67,8},{70,1},{74,1},{82,16},{87,4},{88,8},{96,8}};
    static const ULONG tc[][2] = {{21,16},{21,24},{39,8},{41,16},{54,4},{55,4}};
    HMODULE lib = GetModuleHandleW(L"ntdll.dll");
    Query process = (Query)(void *)GetProcAddress(lib, "NtQueryInformationProcess");
    Query thread = (Query)(void *)GetProcAddress(lib, "NtQueryInformationThread");
    Query job = (Query)(void *)GetProcAddress(lib, "NtQueryInformationJobObject");
    Set set = (Set)(void *)GetProcAddress(lib, "NtSetInformationJobObject");
    ULONG i;
    if (!process || !thread || !job || !set) return 2;
    setvbuf(stdout, NULL, _IONBF, 0);
    sizes("process", process, GetCurrentProcess(), 66);
    sizes("process", process, GetCurrentProcess(), 67);
    sizes("thread", thread, GetCurrentThread(), 39);
    for (i = 0; i < ARRAYSIZE(pc); i++) inspect("process", process, GetCurrentProcess(), pc[i][0], pc[i][1]);
    for (i = 0; i < ARRAYSIZE(tc); i++) inspect("thread", thread, GetCurrentThread(), tc[i][0], tc[i][1]);
    jobs(job, set);
    console();
    return 0;
}
