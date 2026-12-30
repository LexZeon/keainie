/* SPDX-License-Identifier: MIT
 * 作业对象能查的各类信息：多长答得出、答的是什么。据微软「QueryInformationJobObject」「JOBOBJECTINFOCLASS」，
 * 没写的类号只照问回来的长度和内容记。JDK 每数一次处理器就问一回第 14 类。
 * 缓冲先填 0xaa，看哪些字节真写了。跟机器有关的（几个核、多少内存、时间）只说是不是零。链接 -lntdll。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

typedef NTSTATUS (NTAPI *Query)(HANDLE, ULONG, void *, ULONG, ULONG *);
typedef NTSTATUS (NTAPI *Set)(HANDLE, ULONG, void *, ULONG);
static Query query;
static Set set;
static const int classes[] = {5, 10, 12, 13, 14, 16, 17, 18, 20, 26, 28, 29, 30, 32, 44, 46, 48, 49};

static void bytes(const BYTE *b, ULONG n)
{
    for (ULONG i = 0; i < n; i += 4) {
        DWORD v = 0xaaaaaaaa;
        memcpy(&v, b + i, n - i < 4 ? n - i : 4);
        if (v == 0) printf(" .");
        else if (v == 0xaaaaaaaa) printf(" -");
        else printf(" %lx", v);
    }
}

static void one(const char *state, HANDLE job, int k)
{
    BYTE b[512];
    printf("%s_%d\t", state, k);
    NTSTATUS last = 0x7fffffff;
    for (ULONG n = 0; n <= 168; ++n) {
        ULONG got = 0x5555;
        memset(b, 0xaa, sizeof b);
        NTSTATUS s = query(job, k, n ? b : NULL, n, &got);
        if (s < 0) { /* 一串同样的错只印头一个 */
            if (s != last) printf(" %lu:%lx", n, (unsigned long)s);
            if (s != last && got != 0x5555) printf("(%lu)", got);
            last = s;
            continue;
        }
        last = 0x7fffffff;
        if (n > 64 && k == 14) continue;
        printf(" %lu:%lx=%lu[", n, (unsigned long)s, got);
        if (k == 14) { /* 哪几个核看机器 */
            GROUP_AFFINITY *g = (GROUP_AFFINITY *)b;
            DWORD_PTR mine = 0, all = 0;
            GetProcessAffinityMask(GetCurrentProcess(), &mine, &all);
            printf("%d %u %u%u%u", g->Mask == all, g->Group, g->Reserved[0], g->Reserved[1], g->Reserved[2]);
        } else if (k == 30 && n >= 16) { /* 头十六个字节是随机的，最后一个数每个作业不同 */
            static const BYTE none[16];
            printf(" %s", memcmp(b, none, 16) ? "id" : "none");
            if (n > 20) memset(b + n - 4, *(DWORD *)(b + n - 4) ? 1 : 0, 4), bytes(b + 16, n - 16);
        } else bytes(b, n);
        printf(" ]");
    }
    printf("\n");
}

static void all(const char *state, HANDLE job)
{
    for (int i = 0; i < (int)ARRAYSIZE(classes); ++i) one(state, job, classes[i]);
}

int main(int argc, char **argv)
{
    if (argc > 1) { /* 子进程：等着，或者马上走 */
        if (argv[1][0] == 'w') Sleep(20000);
        return 0;
    }
    HMODULE nt = GetModuleHandleA("ntdll.dll");
    query = (Query)(void *)GetProcAddress(nt, "NtQueryInformationJobObject");
    set = (Set)(void *)GetProcAddress(nt, "NtSetInformationJobObject");
    char me[MAX_PATH], line[MAX_PATH + 8];
    GetModuleFileNameA(NULL, me, sizeof me);
    HANDLE job = CreateJobObjectW(NULL, NULL);
    setvbuf(stdout, NULL, _IONBF, 0);
    all("fresh", job);

    /* 一个走了、一个还在的 */
    PROCESS_INFORMATION p[2];
    for (int i = 0; i < 2; ++i) {
        STARTUPINFOA s = {.cb = sizeof s};
        snprintf(line, sizeof line, "\"%s\" %s", me, i ? "wait" : "go");
        if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &s, &p[i])) return 1;
        printf("assign_%d\t%d\n", i, AssignProcessToJobObject(job, p[i].hProcess));
        ResumeThread(p[i].hThread);
        if (!i) WaitForSingleObject(p[i].hProcess, 10000);
    }
    static const int busy[] = {12, 14, 16, 17, 18, 20, 26, 28, 29, 30, 32, 44, 46, 48, 49, 10, 13, 5};
    /* 用了多少内存、多少时间看机器：只问说得准的 */
    for (int i = 0; i < (int)ARRAYSIZE(busy); ++i)
        if (busy[i] != 28 && busy[i] != 13 && busy[i] != 20) one("busy", job, busy[i]);

    /* 设过的读得回来吗 */
    HANDLE other = CreateJobObjectW(NULL, NULL);
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION e = {.BasicLimitInformation = {.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_JOB_MEMORY | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        .ActiveProcessLimit = 5}, .JobMemoryLimit = 64 << 20};
    printf("set_9\t%d", SetInformationJobObject(other, JobObjectExtendedLimitInformation, &e, sizeof e));
    printf(" %lu\n", GetLastError());
    JOBOBJECT_NOTIFICATION_LIMIT_INFORMATION l = {.LimitFlags = JOB_OBJECT_LIMIT_JOB_MEMORY | JOB_OBJECT_LIMIT_JOB_READ_BYTES, .IoReadBytesLimit = 0x12345, .JobMemoryLimit = 32 << 20};
    printf("set_12\t%lx\n", (unsigned long)set(other, 12, &l, sizeof l));
    JOBOBJECT_NET_RATE_CONTROL_INFORMATION r = {.MaxBandwidth = 1000000, .ControlFlags = JOB_OBJECT_NET_RATE_CONTROL_ENABLE | JOB_OBJECT_NET_RATE_CONTROL_MAX_BANDWIDTH};
    printf("set_32\t%lx\n", (unsigned long)set(other, 32, &r, sizeof r));
    JOBOBJECT_CPU_RATE_CONTROL_INFORMATION c = {.ControlFlags = JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP, .CpuRate = 5000};
    printf("set_15\t%lx\n", (unsigned long)set(other, 15, &c, sizeof c));
    DWORD_PTR mine = 0, system = 0;
    GetProcessAffinityMask(GetCurrentProcess(), &mine, &system);
    GROUP_AFFINITY g = {.Mask = 1};
    printf("set_14\t%lx\n", (unsigned long)set(other, 14, &g, sizeof g));
    USHORT group = 0;
    printf("set_11\t%lx\n", (unsigned long)set(other, 11, &group, sizeof group));
    GROUP_AFFINITY back = {0};
    ULONG got = 0;
    printf("back_14\t%lx", (unsigned long)query(other, 14, &back, sizeof back, &got));
    printf(" %lu %s %u\n", got, back.Mask == system ? "all" : "some", back.Group);
    static const int kept[] = {5, 10, 12, 16, 17, 18, 26, 29, 30, 32, 44, 46, 48, 49};
    for (int i = 0; i < (int)ARRAYSIZE(kept); ++i) one("set", other, kept[i]);

    /* 设的值怎么查：每回一个新作业，设完读回来 */
    static const struct { const char *name; int n; GROUP_AFFINITY g[2]; } cores[] = {{"none", 0, {{0}}}, {"zero", 1, {{0}}}, {"two", 1, {{.Mask = 3}}}, {"far", 1, {{.Mask = (KAFFINITY)1 << 31}}},
        {"some_far", 1, {{.Mask = 1 | (KAFFINITY)1 << 31}}}, {"group", 1, {{.Mask = 1, .Group = 1}}}, {"reserved", 1, {{.Mask = 1, .Reserved = {0, 7, 0}}}},
        {"same", 2, {{.Mask = 1}, {.Mask = 2}}}, {"both", 2, {{.Mask = 1}, {.Mask = 1, .Group = 1}}}};
    for (int i = 0; i < (int)ARRAYSIZE(cores); ++i) {
        HANDLE j = CreateJobObjectW(NULL, NULL);
        NTSTATUS s = set(j, 14, (void *)cores[i].g, cores[i].n * sizeof(GROUP_AFFINITY));
        memset(&back, 0xaa, sizeof back);
        NTSTATUS r2 = query(j, 14, &back, sizeof back, &got);
        printf("cores_%s\t%lx %lx ", cores[i].name, (unsigned long)s, (unsigned long)r2);
        printf(back.Mask == system ? "all" : "%llx", (unsigned long long)back.Mask);
        printf(" %u\n", back.Group);
    }
    for (int bit = -1; bit < 32; ++bit) {
        HANDLE j = CreateJobObjectW(NULL, NULL);
        JOBOBJECT_NOTIFICATION_LIMIT_INFORMATION n = {.IoReadBytesLimit = 1, .IoWriteBytesLimit = 2, .PerJobUserTimeLimit.QuadPart = 3, .JobMemoryLimit = 1 << 20, .RateControlTolerance = 1,
            .RateControlToleranceInterval = 1, .LimitFlags = bit < 0 ? 0 : 1u << bit};
        NTSTATUS s = set(j, 12, &n, sizeof n);
        memset(&n, 0xaa, sizeof n);
        NTSTATUS r2 = query(j, 12, &n, sizeof n, &got);
        printf("notify_%d\t%lx %lx", bit, (unsigned long)s, (unsigned long)r2);
        bytes((BYTE *)&n, sizeof n - 4);
        printf("\n");
        DWORD m[14] = {1, 0, 2, 0, 3, 0, 4, 0, 1 << 20, 0, 1, 1, bit < 0 ? 0 : 1u << bit, 0};
        j = CreateJobObjectW(NULL, NULL);
        s = set(j, 12, m, sizeof m);
        memset(m, 0xaa, sizeof m);
        r2 = query(j, 12, m, sizeof m, &got);
        printf("notify56_%d\t%lx %lx", bit, (unsigned long)s, (unsigned long)r2);
        bytes((BYTE *)m, sizeof m - 4);
        printf("\n");
    }
    for (DWORD f = 0; f < 16; ++f) {
        HANDLE j = CreateJobObjectW(NULL, NULL);
        JOBOBJECT_NET_RATE_CONTROL_INFORMATION n = {.MaxBandwidth = f & 1 ? 1000 : 0, .ControlFlags = f >> 1, .DscpTag = 5};
        NTSTATUS s = set(j, 32, &n, sizeof n);
        memset(&n, 0xaa, sizeof n);
        NTSTATUS r2 = query(j, 32, &n, sizeof n, &got);
        printf("net_%lu\t%lx %lx %llx %x %x\n", f, (unsigned long)s, (unsigned long)r2, (unsigned long long)n.MaxBandwidth, n.ControlFlags, n.DscpTag);
    }
    /* 没有公开说明的几类：全 0 真 Windows 收，收了以后读回来变没变 */
    static const struct { int k, n; } plain[] = {{16, 4}, {44, 16}, {46, 8}, {48, 8}, {49, 8}};
    for (int i = 0; i < (int)ARRAYSIZE(plain); ++i) {
        HANDLE j = CreateJobObjectW(NULL, NULL);
        BYTE zero[16] = {0}, b[16];
        printf("zero_%d\t%lx", plain[i].k, (unsigned long)set(j, plain[i].k, zero, plain[i].n));
        memset(b, 0xaa, sizeof b);
        printf(" %lx", (unsigned long)query(j, plain[i].k, b, plain[i].n, &got));
        bytes(b, plain[i].n);
        printf("\n");
    }

    /* 没有查的权限 */
    HANDLE weak = NULL;
    DuplicateHandle(GetCurrentProcess(), job, GetCurrentProcess(), &weak, JOB_OBJECT_ASSIGN_PROCESS, FALSE, 0);
    one("weak", weak, 14);
    one("weak", weak, 32);
    TerminateJobObject(job, 0);
    return 0;
}
