/* SPDX-License-Identifier: MIT
 * 查进程、线程、对象、作业、区段、系统的每一类：给多长答什么、写回来的长度是多少，两种位数各问一遍。
 * 一行一类：CL/<哪个>_<类>\t<从-到>:<状态>/<长度>…；长度起先放 5555，没动的写 =，跟着机器走的写 *。
 * 库：-lntdll -ladvapi32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

typedef NTSTATUS (NTAPI *Q)(HANDLE, ULONG, void *, ULONG, ULONG *);
typedef NTSTATUS (NTAPI *S)(HANDLE, ULONG, void *, ULONG);
static union { BYTE b[1 << 16]; ULONG64 align; } u;

static void sweep(const char *what, Q q, HANDLE h, ULONG c, ULONG most)
{
    NTSTATUS was = 0; ULONG need_was = 0, from = 0, len; int first = 1;
    printf("CL/%s_%lu\t", what, c);
    for (len = 0; len <= most + 1; len++) {
        NTSTATUS s = 0; ULONG need = 0x5555;
        if (len <= most) { memset(u.b, 0xcc, 1024); if (c == 0 && most == 80) *(SIZE_T *)u.b = 8 * sizeof(void *); s = q(h, c, u.b, len, &need); }
        if (first) { was = s; need_was = need; first = 0; continue; }
        /* 长度正好跟着给的走的也算一样 */
        if (len <= most && s == was && need == need_was) continue;
        if (from == len - 1) printf("%lu", from); else printf("%lu-%lu", from, len - 1);
        if (need_was == 0x5555) printf(":%08lx/= ", (ULONG)was); else printf(":%08lx/%lx ", (ULONG)was, need_was);
        was = s; need_was = need; from = len;
    }
    printf("\n"); fflush(stdout);
}
static void set(const char *what, S s, HANDLE h, ULONG c, ULONG most)
{
    NTSTATUS was = 0; ULONG from = 0, len;
    printf("CL/%s_%lu\t", what, c);
    for (len = 0; len <= most + 1; len++) {
        NTSTATUS r = 0;
        if (len <= most) { memset(u.b, 0, 1024); r = s(h, c, u.b, len); }
        if (!len) { was = r; continue; }
        if (len <= most && r == was) continue;
        if (from == len - 1) printf("%lu", from); else printf("%lu-%lu", from, len - 1);
        printf(":%08lx ", (ULONG)was); was = r; from = len;
    }
    printf("\n"); fflush(stdout);
}
static void words(const char *what, const void *at, int n)
{
    const ULONG *w = at; printf("CL/%s\t", what); for (int i = 0; i < n; i++) printf("%lx ", w[i]); printf("\n");
}
static DWORD WINAPI idle(void *x) { Sleep(INFINITE); return 0; }
int main(void)
{
    HMODULE n = GetModuleHandleA("ntdll"); HANDLE event = CreateEventA(0, 0, 0, 0), job = CreateJobObjectA(0, 0), section = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 65536, 0);
    HANDLE thread = CreateThread(0, 0, idle, 0, 0, 0), child, me = GetCurrentProcess(); STARTUPINFOA si = {sizeof si}; PROCESS_INFORMATION p; ULONG c, need; NTSTATUS s; char line[] = "cmd.exe /c ver";
    Q process = (Q)GetProcAddress(n, "NtQueryInformationProcess"), thread_ = (Q)GetProcAddress(n, "NtQueryInformationThread"), object = (Q)GetProcAddress(n, "NtQueryObject"), job_ = (Q)GetProcAddress(n, "NtQueryInformationJobObject");
    S set_process = (S)GetProcAddress(n, "NtSetInformationProcess"), set_thread = (S)GetProcAddress(n, "NtSetInformationThread");
    NTSTATUS (NTAPI *system)(ULONG, void *, ULONG, ULONG *) = (void *)GetProcAddress(n, "NtQuerySystemInformation");
    NTSTATUS (NTAPI *section_)(HANDLE, ULONG, void *, SIZE_T, SIZE_T *) = (void *)GetProcAddress(n, "NtQuerySection");
    setvbuf(stdout, NULL, _IONBF, 0);
    CreateProcessA(0, line, 0, 0, FALSE, CREATE_SUSPENDED, 0, 0, &si, &p); child = p.hProcess;
    /* 基本信息里头：短的、长的 */
    memset(u.b, 0xcc, 200); need = 0x5555; s = process(me, 0, u.b, 6 * sizeof(void *), &need); printf("CL/basic\t%08lx %lx priority=%lx class=%lx mask=%d\n", (ULONG)s, need, ((ULONG *)u.b)[3 * sizeof(void *) / 4], GetPriorityClass(me), ((ULONG *)u.b)[2 * sizeof(void *) / 4] != 0);
    memset(u.b, 0xcc, 200); *(SIZE_T *)u.b = 8 * sizeof(void *); need = 0x5555; s = process(me, 0, u.b, 8 * sizeof(void *), &need);
    printf("CL/basic_extended\t%08lx %lx size=%lx exit=%lx peb=%d priority=%lx pid=%d parent=%d flags=%lx\n", (ULONG)s, need, *(ULONG *)u.b, *(ULONG *)(u.b + sizeof(void *)), ((SIZE_T *)u.b)[2] != 0, (ULONG)((SIZE_T *)u.b)[4], ((SIZE_T *)u.b)[5] == GetCurrentProcessId(), ((SIZE_T *)u.b)[6] != 0, (ULONG)((SIZE_T *)u.b)[7]);
    memset(u.b, 0xcc, 200); need = 0x5555; s = process(me, 0, u.b, 8 * sizeof(void *), &need); printf("CL/basic_extended_unset\t%08lx %lx size=%lx\n", (ULONG)s, need, *(ULONG *)u.b);
    memset(u.b, 0xcc, 200); *(SIZE_T *)u.b = 8 * sizeof(void *); s = process(child, 0, u.b, 8 * sizeof(void *), &need); printf("CL/basic_extended_child\t%08lx flags=%lx priority=%lx\n", (ULONG)s, (ULONG)((SIZE_T *)u.b)[7], (ULONG)((SIZE_T *)u.b)[4]);
    for (c = 0; c <= 118; c++) sweep("process", process, me, c, 80);
    for (c = 0; c <= 60; c++) sweep("thread", thread_, thread, c, 72);
    for (c = 0; c <= 8; c++) sweep("object", object, event, c, 130);
    for (c = 0; c <= 52; c++) sweep("job", job_, job, c, 260);
    for (c = 0; c <= 8; c++) {
        NTSTATUS was = 0; SIZE_T need_was = 0; ULONG from = 0, len;
        printf("CL/section_%lu\t", c);
        for (len = 0; len <= 101; len++) { SIZE_T got = 0x5555; s = len <= 100 ? section_(section, c, u.b, len, &got) : 0;
            if (len && (len > 100 || s != was || got != need_was)) { printf("%lu-%lu:%08lx/%lx ", from, len - 1, (ULONG)was, (ULONG)need_was); from = len; } was = s; need_was = got; }
        printf("\n"); }
    for (c = 0; c <= 118; c++) if (c != 29 && c != 9 && c != 30) set("set_process", set_process, child, c, 40);
    for (c = 0; c <= 60; c++) if (c != 17) set("set_thread", set_thread, thread, c, 40);
    /* 系统信息：先不给地方，再给 64 KB */
    for (c = 0; c <= 250; c++) {
        ULONG a = 0x5555, b = 0x5555, d = 0x5555; NTSTATUS x, y, z;
        x = system(c, NULL, 0, &a); memset(u.b, 0, sizeof u.b); y = system(c, u.b, sizeof u.b, &b); z = system(c, u.b, 1, &d);
        printf("CL/system_%lu\tempty=%08lx/%lx full=%08lx/%lx one=%08lx/%lx\n", c, (ULONG)x, a, (ULONG)y, b, (ULONG)z, d);
    }
    memset(u.b, 0xcc, 200); s = system(1, u.b, 12, &need); words("system_cpu", u.b, 4);
    memset(u.b, 0xcc, 200); s = system(5, u.b, sizeof u.b, &need); words("system_process_first", u.b, 24);
    TerminateProcess(child, 0);
    return 0;
}
