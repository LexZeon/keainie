// SPDX-License-Identifier: MIT
// 编译：i686-w64-mingw32-gcc -O1 -static（64 位的换 x86_64-）
// 带地址要求要内存、要视图（文档「VirtualAlloc2」「MEM_ADDRESS_REQUIREMENTS」）：答成功的地址得是真能用的那一块：
// 查得到、写得进、放得掉、低地址的别人的内存一个字不少。上限 0 是「没有上限」，32 位程序也只能拿到自己用得了的地址
#include <windows.h>
#include <stdio.h>
typedef LONG NTS;
typedef struct { DWORD64 type, value; } EXT;
typedef struct { PVOID low, high; SIZE_T align; } REQ;
static NTS (WINAPI *pAlloc)(HANDLE, PVOID *, SIZE_T *, ULONG, ULONG, void *, ULONG);
static NTS (WINAPI *pFree)(HANDLE, PVOID *, SIZE_T *, ULONG);
static NTS (WINAPI *pMap)(HANDLE, HANDLE, PVOID *, LARGE_INTEGER *, SIZE_T *, ULONG, ULONG, void *, ULONG);
static NTS (WINAPI *pUnmap)(HANDLE, PVOID, ULONG);
static const char *state(PVOID at, SIZE_T n) { MEMORY_BASIC_INFORMATION m = {0}; if (!VirtualQuery(at, &m, sizeof m)) return "none"; return m.State == MEM_FREE ? "free" : m.AllocationBase == at && m.RegionSize == n ? "mine" : "other"; }
int main(void) {
    HMODULE nt = GetModuleHandleA("ntdll.dll"); HANDLE sec = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, 0x40000, 0);
    pAlloc = (void *)GetProcAddress(nt, "NtAllocateVirtualMemoryEx"); pFree = (void *)GetProcAddress(nt, "NtFreeVirtualMemory");
    pMap = (void *)GetProcAddress(nt, "NtMapViewOfSectionEx"); pUnmap = (void *)GetProcAddress(nt, "NtUnmapViewOfSectionEx");
    static const struct { const char *id; ULONG_PTR low, high, align; } t[] = {
        { "no_limits", 0, 0, 0 }, { "aligned", 0, 0, 0x100000 }, { "low", 0x20000000, 0, 0 }, { "high", 0, 0x6fffffff, 0 }, { "high_2g", 0, 0x7ffeffff, 0 }, { "high_past_2g", 0, 0xfffeffff, 0 }, { "low_past_2g", 0x80000000, 0, 0 } };
    static const SIZE_T sizes[] = { 0x10000, 0x100000, 0x4000000 };
    for (int i = 0; i < 7; i++) {
        REQ r = { (void *)t[i].low, (void *)t[i].high, t[i].align }; EXT e = { 1, (DWORD64)(ULONG_PTR)&r };
        for (int j = 0; j < 3; j++) {
            PVOID at = 0; SIZE_T n = sizes[j], zero = 0; NTS s = pAlloc((HANDLE)-1, &at, &n, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE, &e, 1);
            printf("req/alloc_%s_%lx %08lx", t[i].id, (long)sizes[j], (long)s);
            if (!s) { const char *what = state(at, n); printf(" %s", what); if (*what == 'm') { ((char *)at)[n - 1] = 5; printf(" wrote=%d", ((char *)at)[n - 1]); } s = pFree((HANDLE)-1, &at, &zero, MEM_RELEASE); printf(" free=%08lx then=%s", (long)s, state(at, n)); }
            printf("\n");
        }
        PVOID at = 0; SIZE_T n = 0; LARGE_INTEGER o = {{0}}; NTS s = pMap(sec, (HANDLE)-1, &at, &o, &n, 0, PAGE_READWRITE, &e, 1); printf("req/map_%s %08lx", t[i].id, (long)s);
        if (!s) { printf(" %s", state(at, n)); s = pUnmap((HANDLE)-1, at, 0); printf(" unmap=%08lx", (long)s); } printf("\n");
    }
    printf("done\n"); return 0;
}
