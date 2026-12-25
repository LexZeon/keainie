// SPDX-License-Identifier: LGPL-2.1-or-later
// 要的内存和整个地址空间差不多大、比它还大时各答哪一种错：申请（NtAllocateVirtualMemory、NtAllocateVirtualMemoryEx、VirtualAlloc）、
// 映射（NtMapViewOfSection，只问 32 位的：64 位要先有这么大的共享内存，那要看机器有多少内存），配上 ZeroBits 0、1、2、8。
// 都要不到，只看答哪一种。依据文档「VirtualAlloc」「VirtualAlloc2」
// 「MapViewOfFile」；两个 Nt 函数的参数见 WDK 文档「NtAllocateVirtualMemory」「NtMapViewOfSection」的公开页。
// 编：gcc -O1 sizes.c（32 位的 i686-w64-mingw32-gcc，再编一份 -Wl,--large-address-aware 的）
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>

typedef LONG(WINAPI *Allocate)(HANDLE, PVOID *, ULONG_PTR, SIZE_T *, ULONG, ULONG);
typedef LONG(WINAPI *AllocateEx)(HANDLE, PVOID *, SIZE_T *, ULONG, ULONG, void *, ULONG);
typedef LONG(WINAPI *Map)(HANDLE, HANDLE, PVOID *, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, ULONG, ULONG, ULONG);

int main(void)
{
    static const int bits[] = {0, 1, 2, 8};
    static const long long near_end[] = {-0x20000, -0x11000, -0x10000, -0xf000, -0x1000, 0, 0x1000, 0xf000, 0x10000, 0x11000};
    static const long long odd[] = {-0x1001, -0xfff, -1, 0, 1};
    HMODULE ntdll = GetModuleHandleA("ntdll");
    Allocate allocate = (Allocate)GetProcAddress(ntdll, "NtAllocateVirtualMemory");
    AllocateEx allocate_ex = (AllocateEx)GetProcAddress(ntdll, "NtAllocateVirtualMemoryEx");
#ifndef _WIN64
    Map map = (Map)GetProcAddress(ntdll, "NtMapViewOfSection");
    HANDLE section = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE | SEC_RESERVE, 1, 0, NULL); // 4 GB
#endif
    SYSTEM_INFO info;
    unsigned long long end; // 用得到的最高地址以后头一个
    int i, z;

    GetSystemInfo(&info);
    end = (unsigned long long)(ULONG_PTR)info.lpMaximumApplicationAddress + 1;
    printf("Sizes/end\t%llx\n", end);
    for (i = 0; i < 10; i++) {
        unsigned long long size = end + near_end[i];
        LONG status;
        if (size > (SIZE_T)-1) continue;
        for (z = 0; z < 4; z++) {
            PVOID at = NULL;
            SIZE_T n = (SIZE_T)size;
            status = allocate(GetCurrentProcess(), &at, bits[z], &n, MEM_RESERVE, PAGE_READWRITE);
            printf("Sizes/alloc_%llx_%d\t%08lx\n", size, bits[z], status);
            if (!status) VirtualFree(at, 0, MEM_RELEASE);
        }
        if (allocate_ex) {
            PVOID at = NULL;
            SIZE_T n = (SIZE_T)size;
            status = allocate_ex(GetCurrentProcess(), &at, &n, MEM_RESERVE, PAGE_READWRITE, NULL, 0);
            printf("Sizes/alloc_ex_%llx\t%08lx\n", size, status);
            if (!status) VirtualFree(at, 0, MEM_RELEASE);
        }
#ifndef _WIN64
        for (z = 0; z < 4; z++) {
            PVOID at = NULL;
            SIZE_T n = (SIZE_T)size;
            status = map(section, GetCurrentProcess(), &at, bits[z], 0, NULL, &n, 2, 0, PAGE_READWRITE);
            printf("Sizes/map_%llx_%d\t%08lx\n", size, bits[z], status);
            if (!status) UnmapViewOfFile(at);
        }
#endif
        fflush(stdout);
    }
    for (i = 0; i < 5; i++) {
        PVOID at;
        SetLastError(0);
        at = VirtualAlloc(NULL, (SIZE_T)(end + odd[i]), MEM_RESERVE, PAGE_NOACCESS);
        printf("Sizes/virtual_alloc_%llx\t%d %lu\n", end + odd[i], at != NULL, GetLastError());
        if (at) VirtualFree(at, 0, MEM_RELEASE);
    }
    printf("END\tok\n");
    return 0;
}
