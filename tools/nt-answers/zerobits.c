/* SPDX-License-Identifier: MIT
 * 限定地址上限的 ZeroBits 给得怪、给得太低时答什么（文档「ZwAllocateVirtualMemory」「ZwMapViewOfSection」的 ZeroBits：
 * 小于 32 的是高位要有几个 0，大的是哪几位能用），几种大小各问一遍。成功的只说在不在上限里。库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
NTSTATUS NTAPI NtAllocateVirtualMemory(HANDLE, PVOID *, ULONG_PTR, PSIZE_T, ULONG, ULONG);
NTSTATUS NTAPI NtFreeVirtualMemory(HANDLE, PVOID *, PSIZE_T, ULONG);
NTSTATUS NTAPI NtMapViewOfSection(HANDLE, HANDLE, PVOID *, ULONG_PTR, SIZE_T, PLARGE_INTEGER, PSIZE_T, ULONG, ULONG, ULONG);
NTSTATUS NTAPI NtUnmapViewOfSection(HANDLE, PVOID);
static const ULONG_PTR bits[] = {1, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 31, 32, 33, 0xfff, 0x1fff, 0x7fff, 0x8000, 0xffff, 0x10000, 0x1ffff, 0x3ffff, 0xfffff, 0x1fffff};
static const SIZE_T sizes[] = {0, 0x1000, 0x10000, 0x20000, 0x100000};
static ULONG_PTR top(ULONG_PTR b)
{
    ULONG_PTR t = 0xffffffff;
    if (b < 32) return t >> b;
    t = 1; while (t - 1 < b && t) t <<= 1;
    return t - 1;
}
int main(void)
{
    HANDLE section = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x100000, NULL);
    unsigned i, j;
    for (j = 0; j < sizeof sizes / sizeof *sizes; j++)
        for (i = 0; i < sizeof bits / sizeof *bits; i++) {
            void *at = NULL; SIZE_T size = sizes[j]; NTSTATUS s; LARGE_INTEGER from; from.QuadPart = 0;
            // 大小是 0：申请内存总是参数错，只问映射（到末尾，1 MB）
            if (!size) goto map;
            s = NtAllocateVirtualMemory(GetCurrentProcess(), &at, bits[i], &size, MEM_RESERVE, PAGE_READWRITE);
            printf("ZB/alloc_%lx_%lx %08lx", (long)sizes[j], (long)bits[i], (long)s);
            if (!s) { printf(" in=%d", (ULONG_PTR)at + size - 1 <= top(bits[i])); size = 0; NtFreeVirtualMemory(GetCurrentProcess(), &at, &size, MEM_RELEASE); }
            printf("\n");
        map:
            at = NULL; size = sizes[j];
            s = NtMapViewOfSection(section, GetCurrentProcess(), &at, bits[i], 0, &from, &size, 2, 0, PAGE_READWRITE);
            printf("ZB/map_%lx_%lx %08lx", (long)sizes[j], (long)bits[i], (long)s);
            if (!s) { printf(" in=%d", (ULONG_PTR)at + size - 1 <= top(bits[i])); NtUnmapViewOfSection(GetCurrentProcess(), at); }
            printf("\n");
        }
    printf("ZB/END\n");
    return 0;
}
