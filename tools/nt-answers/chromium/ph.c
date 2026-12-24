/* SPDX-License-Identifier: MIT
 * 占位内存的题（文档「VirtualAlloc2」「VirtualFree」「MapViewOfFile3」「UnmapViewOfFile2」「MEM_ADDRESS_REQUIREMENTS」）：
 * 占位、切开、合起来、换成真的内存、换成视图、放回占位；VirtualAlloc2 带地址要求。
 * 每题一行：PH/<题> 状态码或者错误码，后面是查到的样子（相对那一块开头的偏移）。 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
typedef LONG NTS;
#ifndef MEM_REPLACE_PLACEHOLDER
#define MEM_REPLACE_PLACEHOLDER 0x4000
#define MEM_RESERVE_PLACEHOLDER 0x40000
#endif
#define PRESERVE 2
#define COALESCE 1
static NTS (WINAPI *pAlloc)(HANDLE, PVOID *, SIZE_T *, ULONG, ULONG, void *, ULONG);
static NTS (WINAPI *pFree)(HANDLE, PVOID *, SIZE_T *, ULONG);
static NTS (WINAPI *pProtect)(HANDLE, PVOID *, SIZE_T *, ULONG, ULONG *);
static NTS (WINAPI *pMap)(HANDLE, HANDLE, PVOID *, LARGE_INTEGER *, SIZE_T *, ULONG, ULONG, void *, ULONG);
static NTS (WINAPI *pUnmap)(HANDLE, PVOID, ULONG);
static NTS (WINAPI *pCreate)(HANDLE *, ACCESS_MASK, void *, LARGE_INTEGER *, ULONG, ULONG, HANDLE);
#define CUR ((HANDLE)-1)
typedef struct { DWORD64 type; DWORD64 value; } EXT;
typedef struct { PVOID low, high; SIZE_T align; } REQ;

static void say(const char *id, NTS s, char *base)
{
    printf("PH/%s %08lX", id, (unsigned long)s);
    if (base) {
        char *at = base - 0x1000; int n = 0;
        MEMORY_BASIC_INFORMATION m;
        at = base;
        while (n++ < 12 && at < base + 0x40000 && VirtualQuery(at, &m, sizeof m)) {
            SIZE_T size = m.RegionSize;
            if (m.State == MEM_FREE) { if ((char *)m.BaseAddress + size > base + 0x40000) size = base + 0x40000 - (char *)m.BaseAddress; printf(" [%llx+%llx free]", (unsigned long long)((char *)m.BaseAddress - base), (unsigned long long)size); }
            else printf(" [%llx+%llx a=%llx ap=%lx st=%lx p=%lx t=%lx]", (unsigned long long)((char *)m.BaseAddress - base), (unsigned long long)size,
                (unsigned long long)((char *)m.AllocationBase - base), m.AllocationProtect, m.State, m.Protect, m.Type);
            at = (char *)m.BaseAddress + size;
        }
    }
    printf("\n"); fflush(stdout);
}
static NTS al(char **p, SIZE_T n, ULONG type, ULONG prot) { PVOID at = *p; NTS s = pAlloc(CUR, &at, &n, type, prot, NULL, 0); if (!s) *p = at; return s; }
static NTS fr(char *p, SIZE_T n, ULONG type) { PVOID at = p; return pFree(CUR, &at, &n, type); }
static char *hold(void) { char *p = NULL; NTS s = al(&p, 0x40000, MEM_RESERVE | MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS); if (s) printf("PH/hold_failed %08lX\n", (unsigned long)s); return p; }
/* 一块里剩下什么都放掉 */
static void drop(char *p) {
    char *at = p; MEMORY_BASIC_INFORMATION m; int n = 0;
    while (n++ < 64 && at < p + 0x40000 && VirtualQuery(at, &m, sizeof m)) {
        char *next = (char *)m.BaseAddress + m.RegionSize;
        if (m.State != MEM_FREE) { if (m.Type == MEM_MAPPED) pUnmap(CUR, m.AllocationBase, 0); else fr(m.AllocationBase, 0, MEM_RELEASE); }
        at = next;
    }
}

int main(void)
{
    HMODULE nt = GetModuleHandleA("ntdll.dll");
    char *p, *q, *a; NTS s; SIZE_T n; PVOID at; ULONG old; HANDLE sec; LARGE_INTEGER size, off;
    pAlloc = (void *)GetProcAddress(nt, "NtAllocateVirtualMemoryEx");
    pFree = (void *)GetProcAddress(nt, "NtFreeVirtualMemory");
    pProtect = (void *)GetProcAddress(nt, "NtProtectVirtualMemory");
    pMap = (void *)GetProcAddress(nt, "NtMapViewOfSectionEx");
    pUnmap = (void *)GetProcAddress(nt, "NtUnmapViewOfSectionEx");
    pCreate = (void *)GetProcAddress(nt, "NtCreateSection");

    p = hold(); say("reserve", 0, p); drop(p);
    p = NULL; s = al(&p, 0x40000, MEM_RESERVE | MEM_RESERVE_PLACEHOLDER, PAGE_READWRITE); say("reserve_readwrite", s, p); if (p) drop(p);
    p = NULL; s = al(&p, 0x40000, MEM_RESERVE | MEM_COMMIT | MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS); say("reserve_commit", s, p); if (p) drop(p);
    p = NULL; s = al(&p, 0x40000, MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS); say("placeholder_only", s, p); if (p) drop(p);
    p = NULL; s = al(&p, 0x40000, MEM_RESERVE | MEM_REPLACE_PLACEHOLDER, PAGE_NOACCESS); say("replace_null", s, p); if (p) drop(p);
    p = NULL; s = al(&p, 0x1234, MEM_RESERVE | MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS); say("reserve_unaligned_size", s, p); if (p) drop(p);

    /* 切开 */
    p = hold(); s = fr(p + 0x10000, 0x10000, MEM_RELEASE | PRESERVE); say("split_middle", s, p);
    s = fr(p + 0x10000, 0x10000, MEM_RELEASE | PRESERVE); say("split_same_again", s, p);
    s = fr(p, 0x20000, MEM_RELEASE | PRESERVE); say("split_across_two", s, p);
    s = fr(p + 0x21000, 0x1000, MEM_RELEASE | PRESERVE); say("split_4k", s, p);
    s = fr(p, 0x40000, MEM_RELEASE | COALESCE); say("coalesce_all", s, p);
    s = fr(p, 0x40000, MEM_RELEASE | COALESCE); say("coalesce_one", s, p);
    s = fr(p, 0, MEM_RELEASE | PRESERVE); say("split_zero", s, p);
    s = fr(p, 0x10000, MEM_RELEASE | PRESERVE); say("split_left", s, p);
    s = fr(p, 0x30000, MEM_RELEASE | COALESCE); say("coalesce_partly", s, p);
    s = fr(p, 0x50000, MEM_RELEASE | COALESCE); say("coalesce_too_much", s, p);
    s = fr(p, 0x10000, MEM_RELEASE | COALESCE | PRESERVE); say("both_flags", s, p);
    s = fr(p, 0x10000, PRESERVE); say("preserve_without_release", s, p);
    s = fr(p, 0x40000, COALESCE); say("coalesce_without_release", s, p);
    s = fr(p, 0x10000, MEM_DECOMMIT | PRESERVE); say("decommit_preserve", s, p);
    s = fr(p, 0, MEM_RELEASE); say("release_zero", s, p);
    drop(p);
    p = hold(); s = fr(p + 0x10000, 0x10000, MEM_RELEASE); say("release_middle", s, p); drop(p);

    /* 占位上做别的 */
    p = hold(); a = p; s = al(&a, 0x1000, MEM_COMMIT, PAGE_READWRITE); say("commit_in_placeholder", s, p);
    a = p + 0x10000; s = al(&a, 0x10000, MEM_RESERVE, PAGE_READWRITE); say("reserve_in_placeholder", s, p);
    s = fr(p, 0x1000, MEM_DECOMMIT); say("decommit_placeholder", s, p);
    at = p; n = 0x1000; s = pProtect(CUR, &at, &n, PAGE_READWRITE, &old); say("protect_placeholder", s, NULL);

    /* 换成真的内存 */
    a = p; s = al(&a, 0x10000, MEM_RESERVE | MEM_COMMIT | MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE); say("replace_part", s, p);
    s = fr(p + 0x10000, 0x10000, MEM_RELEASE | PRESERVE);
    a = p + 0x10000; s = al(&a, 0x10000, MEM_RESERVE | MEM_COMMIT | MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE); say("replace_exact", s, p);
    if (!s) a[0] = 7;
    a = p + 0x10000; s = al(&a, 0x10000, MEM_RESERVE | MEM_COMMIT | MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE); say("replace_again", s, p);
    a = p + 0x20000; s = al(&a, 0x20000, MEM_RESERVE | MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE); say("replace_reserve_only", s, p);
    a = p + 0x21000; s = al(&a, 0x1000, MEM_COMMIT, PAGE_READONLY); say("commit_after_replace", s, p);
    a = p; s = al(&a, 0x10000, MEM_COMMIT | MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE); say("replace_without_reserve", s, p);
    s = fr(p, 0x40000, MEM_RELEASE | COALESCE); say("coalesce_over_real", s, p);
    /* 放回占位 */
    s = fr(p + 0x11000, 0x1000, MEM_RELEASE | PRESERVE); say("real_part_to_placeholder", s, p);
    s = fr(p + 0x20000, 0x20000, MEM_RELEASE | PRESERVE); say("real_to_placeholder", s, p);
    a = p + 0x20000; s = al(&a, 0x20000, MEM_RESERVE | MEM_COMMIT | MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE); say("replace_after_back", s, NULL);
    printf("PH/zeroed %d\n", s ? -1 : a[0x1000]);
    drop(p);
    /* 不是从占位来的内存 */
    p = NULL; s = al(&p, 0x40000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE); s = fr(p, 0x40000, MEM_RELEASE | PRESERVE); say("plain_to_placeholder", s, p);
    s = fr(p + 0x10000, 0x10000, MEM_RELEASE | PRESERVE); say("plain_part_to_placeholder", s, p);
    a = p; s = al(&a, 0x40000, MEM_RESERVE | MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE); say("replace_plain", s, p);
    drop(p);
    /* 4 KB 一格的换 */
    p = hold(); fr(p + 0x3000, 0x2000, MEM_RELEASE | PRESERVE); a = p + 0x3000;
    s = al(&a, 0x2000, MEM_RESERVE | MEM_COMMIT | MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE); say("replace_4k", s, p);
    a = p + 0x3800; s = al(&a, 0x800, MEM_RESERVE | MEM_COMMIT | MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE); say("replace_unaligned", s, NULL);
    drop(p);

    /* 换成视图 */
    size.QuadPart = 0x40000; s = pCreate(&sec, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, NULL); say("section", s, NULL);
    p = hold(); fr(p + 0x10000, 0x10000, MEM_RELEASE | PRESERVE);
    at = p; off.QuadPart = 0; n = 0x10000; s = pMap(sec, CUR, &at, &off, &n, MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE, NULL, 0); say("map_replace", s, p);
    at = p + 0x10000; off.QuadPart = 0x10000; n = 0x10000; s = pMap(sec, CUR, &at, &off, &n, 0, PAGE_READWRITE, NULL, 0); say("map_without_replace", s, p);
    at = p + 0x20000; off.QuadPart = 0; n = 0x10000; s = pMap(sec, CUR, &at, &off, &n, MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE, NULL, 0); say("map_replace_part", s, p);
    s = pUnmap(CUR, p, PRESERVE); say("unmap_preserve", s, p);
    s = pUnmap(CUR, p, PRESERVE); say("unmap_preserve_twice", s, p);
    fr(p + 0x3000, 0x2000, MEM_RELEASE | PRESERVE);
    at = p + 0x3000; off.QuadPart = 0x1000; n = 0x2000; s = pMap(sec, CUR, &at, &off, &n, MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE, NULL, 0); say("map_replace_4k", s, p);
    at = p + 0x5000; off.QuadPart = 0; n = 0; s = pMap(sec, CUR, &at, &off, &n, MEM_REPLACE_PLACEHOLDER, PAGE_READWRITE, NULL, 0); say("map_replace_zero_size", s, p);
    s = pUnmap(CUR, p + 0x4000, 0); say("unmap_plain", s, p);
    drop(p);
    at = NULL; off.QuadPart = 0; n = 0; s = pMap(sec, CUR, &at, &off, &n, 0, PAGE_READWRITE, NULL, 0); p = at; say("map_ex_plain", s, p);
    s = pUnmap(CUR, p, PRESERVE); say("unmap_plain_preserve", s, p);
    s = pUnmap(CUR, p, 4); say("unmap_bad_flags", s, NULL);
    pUnmap(CUR, p, 0);
    p = hold(); s = pUnmap(CUR, p, 0); say("unmap_placeholder", s, p); drop(p);

    /* 地址要求（MEM_ADDRESS_REQUIREMENTS 是第 1 种参数） */
    { REQ r; EXT e; int i;
      static const struct { const char *id; ULONG_PTR low, high, align; ULONG_PTR base; SIZE_T size; } t[] = {
        { "align_1m", 0, 0, 0x100000, 0, 0x10000 }, { "align_4g", 0, 0, 0x100000000, 0, 0x10000 }, { "align_64k", 0, 0, 0x10000, 0, 0x10000 },
        { "align_4k", 0, 0, 0x1000, 0, 0x10000 }, { "align_not_power", 0, 0, 0x30000, 0, 0x10000 }, { "align_zero", 0, 0, 0, 0, 0x10000 },
        { "below_4g", 0, 0xffffffff, 0, 0, 0x10000 }, { "below_4g_64k_end", 0, 0x7ffeffff, 0x100000, 0, 0x10000 }, { "high_not_end", 0, 0x7fff0000, 0, 0, 0x10000 },
        { "low_only", 0x200000000, 0, 0, 0, 0x10000 }, { "low_unaligned", 0x200001000, 0, 0, 0, 0x10000 }, { "both", 0x200000000, 0x2ffffffff, 0x200000, 0, 0x10000 },
        { "too_narrow", 0x200000000, 0x20000ffff, 0, 0, 0x20000 }, { "low_above_high", 0x300000000, 0x2ffffffff, 0, 0, 0x10000 }, { "high_too_high", 0, ~(ULONG_PTR)0, 0, 0, 0x10000 },
        { "with_base", 0x200000000, 0, 0, 0x210000000, 0x10000 }, { "all_zero_with_base", 0, 0, 0, 0x210000000, 0x10000 } };
      for (i = 0; i < (int)(sizeof t / sizeof t[0]); i++) {
        r.low = (void *)t[i].low; r.high = (void *)t[i].high; r.align = t[i].align; e.type = 1; e.value = (DWORD64)&r;
        at = (void *)t[i].base; n = t[i].size; s = pAlloc(CUR, &at, &n, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE, &e, 1);
        printf("PH/req_%s %08lX", t[i].id, (unsigned long)s);
        if (!s) { ULONG_PTR u = (ULONG_PTR)at; printf(" in=%d aligned=%d", u >= t[i].low && (!t[i].high || u + n - 1 <= t[i].high), !(u & ((t[i].align ? t[i].align : 0x10000) - 1))); fr(at, 0, MEM_RELEASE); }
        printf("\n");
      }
      e.type = 0; e.value = 0; at = NULL; n = 0x10000; s = pAlloc(CUR, &at, &n, MEM_RESERVE, PAGE_READWRITE, &e, 1); say("ext_type_0", s, NULL); if (!s) fr(at, 0, MEM_RELEASE);
      e.type = 2; e.value = 0; at = NULL; n = 0x10000; s = pAlloc(CUR, &at, &n, MEM_RESERVE, PAGE_READWRITE, &e, 1); say("ext_numa_0", s, NULL); if (!s) fr(at, 0, MEM_RELEASE);
      e.type = 2; e.value = 77; at = NULL; n = 0x10000; s = pAlloc(CUR, &at, &n, MEM_RESERVE, PAGE_READWRITE, &e, 1); say("ext_numa_77", s, NULL); if (!s) fr(at, 0, MEM_RELEASE);
      e.type = 5; e.value = 0; at = NULL; n = 0x10000; s = pAlloc(CUR, &at, &n, MEM_RESERVE, PAGE_READWRITE, &e, 1); say("ext_attributes_0", s, NULL); if (!s) fr(at, 0, MEM_RELEASE);
      e.type = 5; e.value = 0x40; at = NULL; n = 0x10000; s = pAlloc(CUR, &at, &n, MEM_RESERVE, PAGE_READWRITE, &e, 1); say("ext_attributes_ec", s, NULL); if (!s) fr(at, 0, MEM_RELEASE);
      e.type = 99; e.value = 0; at = NULL; n = 0x10000; s = pAlloc(CUR, &at, &n, MEM_RESERVE, PAGE_READWRITE, &e, 1); say("ext_type_99", s, NULL); if (!s) fr(at, 0, MEM_RELEASE);
      at = NULL; n = 0x10000; s = pAlloc(CUR, &at, &n, MEM_RESERVE, PAGE_READWRITE, NULL, 1); say("ext_null_one", s, NULL); if (!s) fr(at, 0, MEM_RELEASE);
      at = NULL; n = 0x10000; s = pAlloc(CUR, &at, &n, MEM_RESERVE, PAGE_READWRITE, &e, 0); say("ext_pointer_zero", s, NULL); if (!s) fr(at, 0, MEM_RELEASE);
      r.low = r.high = NULL; r.align = 0x100000; { EXT two[2] = { { 1, (DWORD64)&r }, { 1, (DWORD64)&r } }; at = NULL; n = 0x10000; s = pAlloc(CUR, &at, &n, MEM_RESERVE, PAGE_READWRITE, two, 2); say("ext_twice", s, NULL); if (!s) fr(at, 0, MEM_RELEASE); }
      /* 视图也能带地址要求 */
      e.type = 1; e.value = (DWORD64)&r; at = NULL; off.QuadPart = 0; n = 0; s = pMap(sec, CUR, &at, &off, &n, 0, PAGE_READWRITE, &e, 1);
      printf("PH/map_req_align %08lX aligned=%d\n", (unsigned long)s, !((ULONG_PTR)at & 0xfffff)); if (!s) pUnmap(CUR, at, 0);
      /* 很大的占位 */
      p = NULL; s = al(&p, (SIZE_T)1 << 40, MEM_RESERVE | MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS); say("reserve_1t", s, NULL); if (!s) fr(p, 0, MEM_RELEASE);
    }

    /* 只有下限的：成不成、是不是不低于下限。具体给哪里不比：Mac 进程里 63 GB 到 448 GB 放不了东西 */
    { REQ r = { NULL, NULL, 0 }; EXT e; int i, j, bad = 0;
      static const struct { const char *id; ULONG_PTR low; } t[] = { { "8g", 0x200000000 }, { "63g", 0xfc0000000 }, { "64g", 0x1000000000 },
        { "128g", 0x2000000000 }, { "384g", 0x6000000000 }, { "16t", 0x100000000000 } };
      static const struct { const char *id; SIZE_T size; } z[] = { { "64k", 0x10000 }, { "1m", 0x100000 }, { "64m", 0x4000000 }, { "1g", 0x40000000 } };
      e.type = 1; e.value = (DWORD64)&r;
      for (i = 0; i < 6; i++) {
        PVOID views[3] = { NULL, NULL, NULL };
        r.low = (void *)t[i].low;
        for (j = 0; j < 4; j++) {
          at = NULL; n = z[j].size; s = pAlloc(CUR, &at, &n, MEM_RESERVE, PAGE_READWRITE, &e, 1);
          printf("PH/req_low_%s_%s %08lX above=%d\n", t[i].id, z[j].id, (unsigned long)s, (ULONG_PTR)at >= t[i].low); if (!s) fr(at, 0, MEM_RELEASE);
        }
        /* 视图连要三个：都成、不重叠；都取消以后，查着是空的都要得到 */
        for (j = 0; j < 3; j++) {
          off.QuadPart = 0; n = 0; s = pMap(sec, CUR, &views[j], &off, &n, 0, PAGE_READWRITE, &e, 1);
          printf("PH/map_req_low_%s_%d %08lX above=%d\n", t[i].id, j, (unsigned long)s, (ULONG_PTR)views[j] >= t[i].low);
        }
        for (j = 0; j < 3; j++) if (views[j]) pUnmap(CUR, views[j], 0);
        for (j = 0; j < 12; j++) {
          MEMORY_BASIC_INFORMATION m; char *want = (views[0] ? (char *)views[0] : (char *)t[i].low) + j * 0x10000;
          if (!VirtualQuery(want, &m, sizeof m) || m.State != MEM_FREE) continue;
          a = want; if (al(&a, 0x10000, MEM_RESERVE, PAGE_READWRITE)) bad++; else fr(a, 0, MEM_RELEASE);
        }
        printf("PH/map_req_low_%s_free_but_refused %d\n", t[i].id, bad);
      }
    }
    /* 低 8 GB 都占满，只有上限的（16 GB 以下）往上放 */
    { REQ r = { NULL, (void *)0x1ffffffff, 0 }; EXT e; SIZE_T size1;
      NTS (WINAPI *map)(HANDLE, HANDLE, PVOID *, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, DWORD, ULONG, ULONG) = (void *)GetProcAddress(nt, "NtMapViewOfSection");
      e.type = 1; e.value = (DWORD64)&r;
      for (size1 = 0x40000000; size1 >= 0x10000; size1 >>= 1) do { at = NULL; n = size1; } while (!pAlloc(CUR, &at, &n, MEM_RESERVE, PAGE_NOACCESS, &e, 1));
      at = NULL; n = 0; off.QuadPart = 0; s = map(sec, CUR, &at, 0x3ffffffff, 0, &off, &n, 1, 0, PAGE_READWRITE);
      printf("PH/full_low_map_zero_bits %08lX in=%d\n", (unsigned long)s, (ULONG_PTR)at >= 0x200000000 && (ULONG_PTR)at + n <= 0x400000000);
      r.high = (void *)0x3ffffffff;
      at = NULL; n = 0; off.QuadPart = 0; s = pMap(sec, CUR, &at, &off, &n, 0, PAGE_READWRITE, &e, 1);
      printf("PH/full_low_map_highest %08lX in=%d\n", (unsigned long)s, (ULONG_PTR)at >= 0x200000000 && (ULONG_PTR)at + n <= 0x400000000);
      at = NULL; n = 0x100000; s = pAlloc(CUR, &at, &n, MEM_RESERVE, PAGE_READWRITE, &e, 1);
      printf("PH/full_low_alloc_highest %08lX in=%d\n", (unsigned long)s, (ULONG_PTR)at >= 0x200000000 && (ULONG_PTR)at + n <= 0x400000000);
    }
    return 0;
}
