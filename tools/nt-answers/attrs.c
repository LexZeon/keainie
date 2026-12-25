/* SPDX-License-Identifier: MIT
 * 对象属性的长度不对、没给、名字是空的，各个建和打开的调用答什么，句柄那一格写不写；够不着的内存、太大的内存答什么。两种位数各问一遍。
 * 每行一个答案：AT/<题>\t<答案>。库：-lntdll -ladvapi32 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#define P(x) ((void *)(ULONG_PTR)(x))
static HMODULE n; static HANDLE h; static const char *mode; static OBJECT_ATTRIBUTES a; static UNICODE_STRING empty;
static void *attr(void)
{
    memset(&a, 0, sizeof a); a.Length = sizeof a; a.Attributes = 0x40;
    if (!strcmp(mode, "short")) a.Length = sizeof a - 4;
    if (!strcmp(mode, "zero")) a.Length = 0;
    if (!strcmp(mode, "none")) return NULL;
    if (!strcmp(mode, "empty")) a.ObjectName = &empty;
    return &a;
}
static void say(const char *what, NTSTATUS s)
{
    printf("AT/%s_%s\t%08lx %s\n", what, mode, (ULONG)s, h == (HANDLE)(ULONG_PTR)0x5555 ? "=" : h ? "handle" : "zero"); fflush(stdout);
    if (!s && h && h != (HANDLE)(ULONG_PTR)0x5555) CloseHandle(h);
}
typedef void *V;
#define T(k, ...) typedef NTSTATUS (NTAPI *F##k)(__VA_ARGS__);
T(3, V, V, V) T(4, V, V, V, V) T(5, V, V, V, V, V) T(6, V, V, V, V, V, V) T(7, V, V, V, V, V, V, V) T(11, V, V, V, V, V, V, V, V, V, V, V)
#define ASK(k, name, ...) do { h = P(0x5555); F##k f = (F##k)(void *)GetProcAddress(n, #name); say(#name, f(__VA_ARGS__)); } while (0)
static void memory(const char *what, SIZE_T size, SIZE_T at)
{
    typedef NTSTATUS (NTAPI *F)(HANDLE, void **, ULONG_PTR, SIZE_T *, ULONG, ULONG); F f = (F)(void *)GetProcAddress(n, "NtAllocateVirtualMemory"); void *p = (void *)at; SIZE_T z = size, none = 0;
    NTSTATUS s = f(GetCurrentProcess(), &p, 0, &z, MEM_RESERVE, PAGE_NOACCESS); printf("AT/%s\t%08lx\n", what, (ULONG)s); fflush(stdout);
    if (!s) VirtualFree(p, none, MEM_RELEASE);
}
int main(void)
{
    static const char *modes[] = {"short", "zero", "none", "empty", "plain"}; IO_STATUS_BLOCK io; LARGE_INTEGER size; HANDLE token; CLIENT_ID id; ULONG got; char what[40];
    n = GetModuleHandleA("ntdll"); size.QuadPart = 0x10000; OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &token);
    for (int i = 0; i < 5; i++) {
        mode = modes[i]; id.UniqueProcess = (HANDLE)(ULONG_PTR)GetCurrentProcessId(); id.UniqueThread = 0;
        ASK(5, NtCreateEvent, &h, P(0x1f0003), attr(), P(0), P(0));
        ASK(3, NtOpenEvent, &h, P(0x1f0003), attr());
        ASK(4, NtCreateMutant, &h, P(0x1f0001), attr(), P(0));
        ASK(3, NtOpenMutant, &h, P(0x1f0001), attr());
        ASK(5, NtCreateSemaphore, &h, P(0x1f0003), attr(), P(0), P(1));
        ASK(3, NtOpenSemaphore, &h, P(0x1f0003), attr());
        ASK(4, NtCreateTimer, &h, P(0x1f0003), attr(), P(0));
        ASK(3, NtOpenTimer, &h, P(0x1f0003), attr());
        ASK(7, NtCreateSection, &h, P(0xf001f), attr(), &size, P(4), P(0x8000000), P(0));
        ASK(3, NtOpenSection, &h, P(4), attr());
        ASK(3, NtCreateJobObject, &h, P(0x1f001f), attr());
        ASK(3, NtOpenJobObject, &h, P(0x1f001f), attr());
        ASK(4, NtCreateIoCompletion, &h, P(0x1f0003), attr(), P(0));
        ASK(3, NtOpenIoCompletion, &h, P(0x1f0003), attr());
        ASK(4, NtCreateKeyedEvent, &h, P(0xf0003), attr(), P(0));
        ASK(3, NtOpenKeyedEvent, &h, P(0xf0003), attr());
        ASK(3, NtCreateDirectoryObject, &h, P(0xf000f), attr());
        ASK(3, NtOpenDirectoryObject, &h, P(1), attr());
        ASK(3, NtOpenSymbolicLinkObject, &h, P(1), attr());
        ASK(7, NtCreateKey, &h, P(0xf003f), attr(), P(0), P(0), P(0), P(0));
        ASK(3, NtOpenKey, &h, P(0x20019), attr());
        ASK(4, NtOpenKeyEx, &h, P(0x20019), attr(), P(0));
        ASK(11, NtCreateFile, &h, P(0x100001), attr(), &io, P(0), P(0), P(7), P(1), P(0x20), P(0), P(0));
        ASK(6, NtOpenFile, &h, P(0x100001), attr(), &io, P(7), P(0x20));
        ASK(4, NtOpenProcess, &h, P(0x1000), attr(), &id);
        id.UniqueProcess = 0; id.UniqueThread = (HANDLE)(ULONG_PTR)GetCurrentThreadId();
        ASK(4, NtOpenThread, &h, P(0x40), attr(), &id);
        ASK(6, NtDuplicateToken, token, P(0xf01ff), attr(), P(0), P(1), &h);
    }
    memory("size_70000000", 0x70000000, 0); memory("size_7ffd0000", 0x7ffd0000, 0); memory("size_7ffe0000", 0x7ffe0000, 0); memory("size_7ffeffff", 0x7ffeffff, 0); memory("size_7fff0000", 0x7fff0000, 0);
    memory("size_80000000", 0x80000000, 0); memory("size_f0000000", 0xf0000000, 0); memory("size_ffff0000", 0xffff0000, 0); memory("size_fffff000", 0xfffff000, 0);
    memory("at_7ffd0000", 0x1000, 0x7ffd0000); memory("at_7fff0000", 0x1000, 0x7fff0000); memory("at_80000000", 0x1000, 0x80000000); memory("at_c0000000", 0x1000, 0xc0000000); memory("across", 0x20000000, 0x70000000); memory("wraps", 0xf0000000, 0x20000000);
    for (int i = 0; i < 8; i++) {
        typedef NTSTATUS (NTAPI *F)(HANDLE, void *, ULONG, void *, SIZE_T, SIZE_T *); F f = (F)(void *)GetProcAddress(n, "NtQueryVirtualMemory"); SIZE_T out = 0x5555;
        NTSTATUS s = f(GetCurrentProcess(), (void *)main, i, NULL, 4096, &out); sprintf(what, "query_null_%d", i); printf("AT/%s\t%08lx %lx\n", what, (ULONG)s, (ULONG)out); fflush(stdout);
    }
    (void)got; return 0;
}
