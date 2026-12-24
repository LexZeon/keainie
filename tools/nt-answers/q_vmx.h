/* SPDX-License-Identifier: MIT
 * 没接住的系统调用第二批：内存这一边的新接口。只放整卷，只问 64 位。依据（文档名）：
 * - 「VirtualAlloc2」「MapViewOfFile3」「UnmapViewOfFile2」「MEM_EXTENDED_PARAMETER」「MEM_ADDRESS_REQUIREMENTS」「VirtualFree」
 *   （占位：MEM_RESERVE_PLACEHOLDER、MEM_REPLACE_PLACEHOLDER、MEM_PRESERVE_PLACEHOLDER、MEM_COALESCE_PLACEHOLDERS）；
 * - 「PrefetchVirtualMemory」「VirtualLock」「VirtualUnlock」「GetWriteWatch」「ResetWriteWatch」「VirtualAlloc」的 MEM_WRITE_WATCH；
 * - 「GetMappedFileName」「QueryWorkingSetEx」「QueryVirtualMemoryInformation」；
 * - Nt 函数没有公开文档，参数次序参照 Wine 的 include/winternl.h（LGPL，只取接口）；怎么答以真 Windows 为准。 */
typedef struct { ULONG64 Type; ULONG64 Value; } VX_PARAM;
typedef struct { ULONG64 Lowest, Highest, Alignment; } VX_RANGE;
typedef struct { void *Address; SIZE_T Bytes; } VX_ENTRY;
#define VX_RESERVE_PLACEHOLDER 0x40000
#define VX_REPLACE_PLACEHOLDER 0x4000
#define VX_COALESCE 1
#define VX_PRESERVE 2
#define VX_FN(ret, name, args) static ret (NTAPI *vx_##name) args
VX_FN(NTS, NtAllocateVirtualMemoryEx, (HANDLE, void **, SIZE_T *, ULONG, ULONG, VX_PARAM *, ULONG));
VX_FN(NTS, NtAllocateVirtualMemory, (HANDLE, void **, ULONG_PTR, SIZE_T *, ULONG, ULONG));
VX_FN(NTS, NtFreeVirtualMemory, (HANDLE, void **, SIZE_T *, ULONG));
VX_FN(NTS, NtProtectVirtualMemory, (HANDLE, void **, SIZE_T *, ULONG, ULONG *));
VX_FN(NTS, NtCreateSectionEx, (HANDLE *, ACCESS_MASK, OATTR *, LARGE_INTEGER *, ULONG, ULONG, HANDLE, VX_PARAM *, ULONG));
VX_FN(NTS, NtMapViewOfSectionEx, (HANDLE, HANDLE, void **, LARGE_INTEGER *, SIZE_T *, ULONG, ULONG, VX_PARAM *, ULONG));
VX_FN(NTS, NtUnmapViewOfSectionEx, (HANDLE, void *, ULONG));
VX_FN(NTS, NtUnmapViewOfSection, (HANDLE, void *));
VX_FN(NTS, NtSetInformationVirtualMemory, (HANDLE, int, ULONG_PTR, VX_ENTRY *, void *, ULONG));
VX_FN(NTS, NtLockVirtualMemory, (HANDLE, void **, SIZE_T *, ULONG));
VX_FN(NTS, NtUnlockVirtualMemory, (HANDLE, void **, SIZE_T *, ULONG));
VX_FN(NTS, NtGetWriteWatch, (HANDLE, ULONG, void *, SIZE_T, void **, ULONG_PTR *, ULONG *));
VX_FN(NTS, NtResetWriteWatch, (HANDLE, void *, SIZE_T));
VX_FN(NTS, NtQueryVirtualMemory, (HANDLE, void *, int, void *, SIZE_T, SIZE_T *));
VX_FN(NTS, NtClose, (HANDLE));
#undef VX_FN
static int vx_get(void)
{
    HMODULE nt = GetModuleHandleW(L"ntdll.dll"); int all = 1;
#define VX_GET(name) do { vx_##name = (void *)GetProcAddress(nt, #name); if (!vx_##name) { fprintf(stderr, "没有 %s\n", #name); all = 0; } } while (0)
    VX_GET(NtAllocateVirtualMemoryEx); VX_GET(NtAllocateVirtualMemory); VX_GET(NtFreeVirtualMemory); VX_GET(NtProtectVirtualMemory); VX_GET(NtCreateSectionEx); VX_GET(NtMapViewOfSectionEx);
    VX_GET(NtUnmapViewOfSectionEx); VX_GET(NtUnmapViewOfSection); VX_GET(NtSetInformationVirtualMemory); VX_GET(NtLockVirtualMemory); VX_GET(NtUnlockVirtualMemory);
    VX_GET(NtGetWriteWatch); VX_GET(NtResetWriteWatch); VX_GET(NtQueryVirtualMemory); VX_GET(NtClose);
#undef VX_GET
    return all;
}
/* at 那里是什么：状态、种类、保护、申请时的保护、从 base 数起块从哪开始、多大 */
static const char *vx_what(void *at, void *base)
{
    static char out[4][160]; static int turn; char *o = out[turn++ & 3]; MEMORY_BASIC_INFORMATION m; memset(&m, 0, sizeof(m));
    if (!VirtualQuery(at, &m, sizeof(m))) { strcpy(o, "bad"); return o; }
    if (m.State == MEM_FREE) { strcpy(o, "free"); return o; }
    snprintf(o, 160, "state=%lx type=%lx protect=%lx alloc=%lx alloc_base=%llx size=%llx", (unsigned long)m.State, (unsigned long)m.Type, (unsigned long)m.Protect, (unsigned long)m.AllocationProtect,
             (unsigned long long)((ULONG_PTR)m.AllocationBase - (ULONG_PTR)base), (unsigned long long)m.RegionSize);
    return o;
}
/* 带地址要求申请一块，说在不在范围里、对没对齐 */
static void vx_range(const char *id, void *base, SIZE_T size, ULONG kind, ULONG64 low, ULONG64 high, ULONG64 align)
{
    VX_RANGE r = { low, high, align }; VX_PARAM p = { 1, (ULONG_PTR)&r }; void *at = base; SIZE_T n = size;
    NTS s = vx_NtAllocateVirtualMemoryEx(CUR, &at, &n, kind, PAGE_READWRITE, &p, 1); ULONG64 a = (ULONG_PTR)at;
    if (s) { SAY(id, "%08lX base_untouched=%d", CODE(s), at == base); return; }
    SAY(id, "%08lX size=%llx in_range=%d aligned=%d", CODE(s), (unsigned long long)n, a >= low && a + n - 1 <= (high ? high : ~0ull), !(a & ((align ? align : 0x10000) - 1)));
    VirtualFree(at, 0, MEM_RELEASE);
}
static void vx_params(const char *id, VX_PARAM *p, ULONG count)
{
    void *at = NULL; SIZE_T n = 0x1000; NTS s = vx_NtAllocateVirtualMemoryEx(CUR, &at, &n, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE, p, count);
    SAY(id, "%08lX size=%llx", CODE(s), s ? 0ull : (unsigned long long)n); if (!s) VirtualFree(at, 0, MEM_RELEASE);
}
static void q_vmx_allocate(void)
{
    const ULONG rc = MEM_RESERVE | MEM_COMMIT; void *at; SIZE_T n; NTS s; VX_RANGE none = { 0, 0, 0 };
    vx_params("NtAllocateVirtualMemoryEx/plain", NULL, 0);
    { VX_PARAM p = { 1, (ULONG_PTR)&none }; vx_params("NtAllocateVirtualMemoryEx/pointer_count_zero", &p, 0); }
    vx_params("NtAllocateVirtualMemoryEx/null_count_one", NULL, 1);
    vx_params("NtAllocateVirtualMemoryEx/bad_pointer", (VX_PARAM *)0x10, 1);
    { VX_PARAM p[2] = { { 1, (ULONG_PTR)&none }, { 1, (ULONG_PTR)&none } }; vx_params("NtAllocateVirtualMemoryEx/two_the_same", p, 2); }
    for (int t = 0; t < 10; t++) { static const char *ids[] = { "NtAllocateVirtualMemoryEx/type_0", "NtAllocateVirtualMemoryEx/type_1_null", "NtAllocateVirtualMemoryEx/type_2_numa_0", "NtAllocateVirtualMemoryEx/type_3_partition_0", "NtAllocateVirtualMemoryEx/type_4_physical_0",
            "NtAllocateVirtualMemoryEx/type_5_flags_0", "NtAllocateVirtualMemoryEx/type_6_machine_0", "NtAllocateVirtualMemoryEx/type_7", "NtAllocateVirtualMemoryEx/type_8", "NtAllocateVirtualMemoryEx/type_255" };
        VX_PARAM p = { t == 9 ? 255 : (ULONG64)t, 0 }; vx_params(ids[t], &p, 1); }
    { VX_PARAM p = { 2, 77 }; vx_params("NtAllocateVirtualMemoryEx/numa_77", &p, 1); p.Value = 0xffffffff; vx_params("NtAllocateVirtualMemoryEx/numa_none", &p, 1); }
    { VX_PARAM p = { 5, 0x40 }; vx_params("NtAllocateVirtualMemoryEx/flags_ec_code", &p, 1); p.Value = 1; vx_params("NtAllocateVirtualMemoryEx/flags_1", &p, 1); p.Value = 4; vx_params("NtAllocateVirtualMemoryEx/flags_4", &p, 1); }
    { VX_PARAM p = { 1 | 0x100, (ULONG_PTR)&none }; vx_params("NtAllocateVirtualMemoryEx/reserved_bits", &p, 1); }
    vx_range("NtAllocateVirtualMemoryEx/all_zero", NULL, 0x1000, rc, 0, 0, 0);
    vx_range("NtAllocateVirtualMemoryEx/below_4g", NULL, 0x3000, rc, 0, 0xffffffff, 0);
    vx_range("NtAllocateVirtualMemoryEx/below_2g_top_down", NULL, 0x3000, rc | MEM_TOP_DOWN, 0, 0x7fffffff, 0);
    vx_range("NtAllocateVirtualMemoryEx/window", NULL, 0x20000, rc, 0x300000000000, 0x30000fffffff, 0);
    vx_range("NtAllocateVirtualMemoryEx/window_exact", NULL, 0x20000, rc, 0x310000000000, 0x31000001ffff, 0);
    vx_range("NtAllocateVirtualMemoryEx/window_too_small", NULL, 0x20000, rc, 0x310000000000, 0x31000000ffff, 0);
    vx_range("NtAllocateVirtualMemoryEx/window_only_low", NULL, 0x20000, rc, 0x320000000000, 0, 0);
    vx_range("NtAllocateVirtualMemoryEx/low_not_aligned", NULL, 0x1000, rc, 0x300000001000, 0x30000fffffff, 0);
    vx_range("NtAllocateVirtualMemoryEx/high_not_aligned", NULL, 0x1000, rc, 0, 0xfffffffe, 0);
    vx_range("NtAllocateVirtualMemoryEx/high_page_aligned", NULL, 0x1000, rc, 0, 0x7ffe0fff, 0);
    vx_range("NtAllocateVirtualMemoryEx/high_64k_exclusive", NULL, 0x1000, rc, 0, 0x100000000, 0);
    vx_range("NtAllocateVirtualMemoryEx/low_above_high", NULL, 0x1000, rc, 0x200000000, 0xffffffff, 0);
    vx_range("NtAllocateVirtualMemoryEx/high_beyond", NULL, 0x1000, rc, 0, 0x7fffffffffff, 0);
    vx_range("NtAllocateVirtualMemoryEx/high_last", NULL, 0x1000, rc, 0, 0x7ffffffeffff, 0);
    vx_range("NtAllocateVirtualMemoryEx/align_2m", NULL, 0x3000, rc, 0, 0, 0x200000);
    vx_range("NtAllocateVirtualMemoryEx/align_1g_reserve", NULL, 0x3000, MEM_RESERVE, 0, 0, 0x40000000);
    vx_range("NtAllocateVirtualMemoryEx/align_64k", NULL, 0x3000, rc, 0, 0, 0x10000);
    vx_range("NtAllocateVirtualMemoryEx/align_4k", NULL, 0x3000, rc, 0, 0, 0x1000);
    vx_range("NtAllocateVirtualMemoryEx/align_192k", NULL, 0x3000, rc, 0, 0, 0x30000);
    vx_range("NtAllocateVirtualMemoryEx/align_and_window", NULL, 0x3000, rc, 0x330000000000, 0x3300ffffffff, 0x1000000);
    vx_range("NtAllocateVirtualMemoryEx/commit_only", NULL, 0x1000, MEM_COMMIT, 0, 0xffffffff, 0);
    vx_range("NtAllocateVirtualMemoryEx/base_and_range", (void *)0x340000000000, 0x1000, rc, 0x340000000000, 0x34000fffffff, 0);
    vx_range("NtAllocateVirtualMemoryEx/base_and_zero_range", (void *)0x340000000000, 0x1000, rc, 0, 0, 0);
    at = NULL; n = 0; s = vx_NtAllocateVirtualMemoryEx(CUR, &at, &n, rc, PAGE_READWRITE, NULL, 0); SAY("NtAllocateVirtualMemoryEx/zero_size", "%08lX", CODE(s));
    at = NULL; n = 0x1000; s = vx_NtAllocateVirtualMemoryEx((HANDLE)0x7ffc, &at, &n, rc, PAGE_READWRITE, NULL, 0); SAY("NtAllocateVirtualMemoryEx/bad_handle", "%08lX", CODE(s));
    s = vx_NtAllocateVirtualMemoryEx(CUR, NULL, &n, rc, PAGE_READWRITE, NULL, 0); SAY("NtAllocateVirtualMemoryEx/null_base", "%08lX", CODE(s));
}
static void vx_kinds(const char *id, ULONG kind, ULONG protect)
{
    void *at = NULL; SIZE_T n = 0x30000; NTS s = vx_NtAllocateVirtualMemoryEx(CUR, &at, &n, kind, protect, NULL, 0);
    if (s) { SAY(id, "%08lX", CODE(s)); return; }
    SAY(id, "%08lX %s", CODE(s), vx_what(at, at)); VirtualFree(at, 0, MEM_RELEASE);
}
static NTS vx_free(void *at, SIZE_T size, ULONG how, char *back) { void *b = at; SIZE_T n = size; NTS s = vx_NtFreeVirtualMemory(CUR, &b, &n, how); if (back) sprintf(back, "%08lX base=%llx size=%llx", CODE(s), (unsigned long long)((BYTE *)b - (BYTE *)at), (unsigned long long)n); return s; }
static NTS vx_put(void *at, SIZE_T size, ULONG kind, ULONG protect, char *back) { void *b = at; SIZE_T n = size; NTS s = vx_NtAllocateVirtualMemoryEx(CUR, &b, &n, kind, protect, NULL, 0); if (back) sprintf(back, "%08lX base=%llx size=%llx", CODE(s), (unsigned long long)((BYTE *)b - (BYTE *)at), (unsigned long long)n); return s; }
static BYTE *vx_holder(SIZE_T size) { void *at = NULL; SIZE_T n = size; return vx_NtAllocateVirtualMemoryEx(CUR, &at, &n, MEM_RESERVE | VX_RESERVE_PLACEHOLDER, PAGE_NOACCESS, NULL, 0) ? NULL : at; }
static NTS vx_map(HANDLE sec, void *at, SIZE_T size, LONGLONG off, ULONG kind, ULONG protect, char *back)
{
    void *b = at; SIZE_T n = size; LARGE_INTEGER o; o.QuadPart = off; NTS s = vx_NtMapViewOfSectionEx(sec, CUR, &b, &o, &n, kind, protect, NULL, 0);
    sprintf(back, "%08lX base=%llx size=%llx", CODE(s), (unsigned long long)((BYTE *)b - (BYTE *)at), (unsigned long long)n); return s;
}
static void q_vmx_placeholder(void)
{
    NTS s;
    char b[200], b2[200]; BYTE *p; HANDLE sec = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x40000, NULL);
    vx_kinds("NtAllocateVirtualMemoryEx/placeholder", MEM_RESERVE | VX_RESERVE_PLACEHOLDER, PAGE_NOACCESS);
    vx_kinds("NtAllocateVirtualMemoryEx/placeholder_readwrite", MEM_RESERVE | VX_RESERVE_PLACEHOLDER, PAGE_READWRITE);
    vx_kinds("NtAllocateVirtualMemoryEx/placeholder_commit", MEM_RESERVE | MEM_COMMIT | VX_RESERVE_PLACEHOLDER, PAGE_NOACCESS);
    vx_kinds("NtAllocateVirtualMemoryEx/placeholder_no_reserve", VX_RESERVE_PLACEHOLDER, PAGE_NOACCESS);
    vx_kinds("NtAllocateVirtualMemoryEx/placeholder_top_down", MEM_RESERVE | VX_RESERVE_PLACEHOLDER | MEM_TOP_DOWN, PAGE_NOACCESS);
    { void *at = NULL; SIZE_T n = 0x10000; NTS s = vx_NtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE | VX_RESERVE_PLACEHOLDER, PAGE_NOACCESS); SAY("NtAllocateVirtualMemory/placeholder_old_call", "%08lX", CODE(s)); if (!s) VirtualFree(at, 0, MEM_RELEASE); }
    { void *at = NULL; SIZE_T n = 0x1000; NTS s = vx_NtAllocateVirtualMemoryEx(CUR, &at, &n, MEM_RESERVE | VX_RESERVE_PLACEHOLDER, PAGE_NOACCESS, NULL, 0); SAY("NtAllocateVirtualMemoryEx/placeholder_one_page", "%08lX size=%llx", CODE(s), (unsigned long long)n); if (!s) VirtualFree(at, 0, MEM_RELEASE); }

    /* 占位里直接提交、改保护，不行；切开、并回去 */
    p = vx_holder(0x40000);
    vx_put(p, 0x1000, MEM_COMMIT, PAGE_READWRITE, b); SAY("NtAllocateVirtualMemoryEx/commit_in_placeholder", "%s", b);
    { void *at = p; SIZE_T n = 0x1000; NTS s = vx_NtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE); SAY("NtAllocateVirtualMemory/commit_in_placeholder", "%08lX", CODE(s)); }
    vx_put(p, 0x10000, MEM_RESERVE | MEM_COMMIT | VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, b); SAY("NtAllocateVirtualMemoryEx/replace_part", "%s", b);
    vx_free(p, 0x10000, MEM_RELEASE | VX_PRESERVE, b); SAY("NtFreeVirtualMemory/split_first", "%s", b);
    SAY("NtFreeVirtualMemory/split_first_left", "%s", vx_what(p, p)); SAY("NtFreeVirtualMemory/split_first_right", "%s", vx_what(p + 0x10000, p));
    vx_free(p + 0x20000, 0x10000, MEM_RELEASE | VX_PRESERVE, b); SAY("NtFreeVirtualMemory/split_middle", "%s", b); SAY("NtFreeVirtualMemory/split_middle_right", "%s", vx_what(p + 0x30000, p));
    vx_free(p + 0x20000, 0x1000, MEM_RELEASE | VX_PRESERVE, b); SAY("NtFreeVirtualMemory/split_page", "%s", b); SAY("NtFreeVirtualMemory/split_page_left", "%s", vx_what(p + 0x20000, p)); SAY("NtFreeVirtualMemory/split_page_right", "%s", vx_what(p + 0x21000, p));
    vx_free(p, 0x10000, MEM_RELEASE | VX_PRESERVE, b); SAY("NtFreeVirtualMemory/split_whole", "%s", b);
    vx_free(p, 0, MEM_RELEASE | VX_PRESERVE, b); SAY("NtFreeVirtualMemory/split_zero_size", "%s", b);
    vx_free(p, 0x20000, MEM_RELEASE | VX_PRESERVE, b); SAY("NtFreeVirtualMemory/split_across", "%s", b);
    vx_free(p, 0x20000, MEM_RELEASE | VX_COALESCE, b); SAY("NtFreeVirtualMemory/coalesce_two", "%s", b); SAY("NtFreeVirtualMemory/coalesce_two_after", "%s", vx_what(p, p));
    vx_free(p, 0x20000, MEM_RELEASE | VX_COALESCE, b); SAY("NtFreeVirtualMemory/coalesce_one", "%s", b);
    vx_free(p, 0x28000, MEM_RELEASE | VX_COALESCE, b); SAY("NtFreeVirtualMemory/coalesce_partial", "%s", b);
    vx_free(p, 0, MEM_RELEASE | VX_COALESCE, b); SAY("NtFreeVirtualMemory/coalesce_zero_size", "%s", b);
    vx_free(p, 0x40000, MEM_RELEASE | VX_COALESCE | VX_PRESERVE, b); SAY("NtFreeVirtualMemory/coalesce_and_preserve", "%s", b);
    vx_free(p, 0x40000, MEM_RELEASE | VX_COALESCE, b); SAY("NtFreeVirtualMemory/coalesce_all", "%s", b); SAY("NtFreeVirtualMemory/coalesce_all_after", "%s", vx_what(p, p));

    /* 换成自己的内存、换成视图，再还成占位 */
    vx_free(p, 0x10000, MEM_RELEASE | VX_PRESERVE, NULL); vx_free(p + 0x10000, 0x10000, MEM_RELEASE | VX_PRESERVE, NULL);
    vx_put(p, 0x8000, MEM_RESERVE | MEM_COMMIT | VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, b); SAY("NtAllocateVirtualMemoryEx/replace_shorter", "%s", b);
    vx_put(p, 0x20000, MEM_RESERVE | MEM_COMMIT | VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, b); SAY("NtAllocateVirtualMemoryEx/replace_longer", "%s", b);
    vx_put(p, 0x10000, MEM_COMMIT | VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, b); SAY("NtAllocateVirtualMemoryEx/replace_no_reserve", "%s", b);
    vx_put(p, 0x10000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE, b); SAY("NtAllocateVirtualMemoryEx/reserve_over_placeholder", "%s", b);
    vx_put(p, 0x10000, MEM_RESERVE | MEM_COMMIT | VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, b); SAY("NtAllocateVirtualMemoryEx/replace", "%s", b); SAY("NtAllocateVirtualMemoryEx/replace_after", "%s", vx_what(p, p));
    p[0] = 0x77;
    vx_put(p, 0x10000, MEM_RESERVE | MEM_COMMIT | VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, b); SAY("NtAllocateVirtualMemoryEx/replace_not_placeholder", "%s", b);
    vx_free(p, 0x10000, MEM_RELEASE | VX_COALESCE, b); SAY("NtFreeVirtualMemory/coalesce_private", "%s", b);
    vx_free(p, 0x8000, MEM_RELEASE | VX_PRESERVE, b); SAY("NtFreeVirtualMemory/preserve_part", "%s", b); SAY("NtFreeVirtualMemory/preserve_part_left", "%s", vx_what(p, p)); SAY("NtFreeVirtualMemory/preserve_part_right", "%s", vx_what(p + 0x8000, p));
    vx_free(p + 0x8000, 0x8000, MEM_RELEASE | VX_PRESERVE, b); SAY("NtFreeVirtualMemory/preserve", "%s", b); SAY("NtFreeVirtualMemory/preserve_after", "%s", vx_what(p + 0x8000, p));
    vx_free(p, 0x10000, MEM_RELEASE | VX_COALESCE, b); SAY("NtFreeVirtualMemory/coalesce_after_preserve", "%s", b);
    vx_put(p, 0x10000, MEM_RESERVE | VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, b); SAY("NtAllocateVirtualMemoryEx/replace_reserve_only", "%s %s", b, vx_what(p, p));
    vx_free(p, 0, MEM_RELEASE, b); SAY("NtFreeVirtualMemory/release_replaced", "%s after=%s", b, vx_what(p, p));

    BYTE *v = p + 0x10000;
    vx_map(sec, v, 0x8000, 0, VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, b); SAY("NtMapViewOfSectionEx/replace_shorter", "%s", b);
    vx_map(sec, v, 0x10000, 0, 0, PAGE_READWRITE, b); SAY("NtMapViewOfSectionEx/over_placeholder", "%s", b);
    vx_map(sec, v, 0x10000, 0x1000, VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, b); SAY("NtMapViewOfSectionEx/replace_offset_page", "%s", b); vx_NtUnmapViewOfSectionEx(CUR, v, VX_PRESERVE);
    vx_map(sec, v, 0x10000, 0x10000, VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, b); SAY("NtMapViewOfSectionEx/replace", "%s %s", b, vx_what(v, v));
    vx_free(v, 0x10000, MEM_RELEASE | VX_PRESERVE, b); SAY("NtFreeVirtualMemory/preserve_view", "%s", b);
    SAY("NtUnmapViewOfSectionEx/flag_4", "%08lX", CODE(vx_NtUnmapViewOfSectionEx(CUR, v, 4)));
    s = vx_NtUnmapViewOfSectionEx(CUR, v, VX_PRESERVE); SAY("NtUnmapViewOfSectionEx/preserve", "%08lX after=%s", CODE(s), vx_what(v, v));
    /* 环形缓冲：同一段在两块占位里各映射一次 */
    { BYTE *ring = vx_holder(0x20000); vx_free(ring, 0x10000, MEM_RELEASE | VX_PRESERVE, NULL); vx_map(sec, ring, 0x10000, 0, VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, b); vx_map(sec, ring + 0x10000, 0x10000, 0, VX_REPLACE_PLACEHOLDER, PAGE_READWRITE, b2);
      ring[0x123] = 0x42; SAY("NtMapViewOfSectionEx/ring", "%s | %s same=%d", b, b2, ring[0x10123] == 0x42);
      s = vx_NtUnmapViewOfSectionEx(CUR, ring, 0); SAY("NtUnmapViewOfSectionEx/plain", "%08lX after=%s", CODE(s), vx_what(ring, ring));
      s = vx_NtUnmapViewOfSection(CUR, ring + 0x10000); SAY("NtUnmapViewOfSection/replaced_view", "%08lX after=%s", CODE(s), vx_what(ring + 0x10000, ring)); }
    vx_free(v, 0, MEM_RELEASE, b); SAY("NtFreeVirtualMemory/release_placeholder", "%s after=%s", b, vx_what(v, v));
    vx_free(p + 0x20000, 0x10000, MEM_RELEASE, b); SAY("NtFreeVirtualMemory/release_placeholder_part", "%s after=%s right=%s", b, vx_what(p + 0x20000, p), vx_what(p + 0x30000, p));
    vx_free(p + 0x30000, 0, MEM_DECOMMIT, b); SAY("NtFreeVirtualMemory/decommit_placeholder", "%s", b);
    { void *at = p + 0x30000; SIZE_T n = 0x1000; ULONG old = 0; NTS s = vx_NtProtectVirtualMemory(CUR, &at, &n, PAGE_READWRITE, &old); SAY("NtProtectVirtualMemory/placeholder", "%08lX", CODE(s)); }
    vx_free(p + 0x30000, 0, MEM_RELEASE, b);
    { BYTE *plain = VirtualAlloc(NULL, 0x20000, MEM_RESERVE, PAGE_READWRITE); vx_free(plain, 0x10000, MEM_RELEASE | VX_PRESERVE, b); SAY("NtFreeVirtualMemory/preserve_plain", "%s", b); SAY("NtFreeVirtualMemory/preserve_plain_after", "%s | %s", vx_what(plain, plain), vx_what(plain + 0x10000, plain));
      vx_free(plain, 0, MEM_RELEASE, b); vx_free(plain + 0x10000, 0, MEM_RELEASE, b); }
    CloseHandle(sec);
}
static void q_vmx_map(void)
{
    char b[200]; HANDLE sec = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x40000, NULL), h; void *at; SIZE_T n; NTS s; LARGE_INTEGER size;
    vx_map(sec, NULL, 0, 0, 0, PAGE_READWRITE, b); SAY("NtMapViewOfSectionEx/whole", "%.8s size=%s", b, strstr(b, "size=") + 5);
    vx_map(sec, NULL, 0x1234, 0x10000, 0, PAGE_READONLY, b); SAY("NtMapViewOfSectionEx/part", "%.8s size=%s", b, strstr(b, "size=") + 5);
    at = NULL; n = 0; s = vx_NtMapViewOfSectionEx(sec, CUR, &at, NULL, &n, 0, PAGE_READWRITE, NULL, 0); SAY("NtMapViewOfSectionEx/null_offset", "%08lX size=%llx", CODE(s), (unsigned long long)n); if (!s) SAY("NtUnmapViewOfSectionEx/transient_boost", "%08lX", CODE(vx_NtUnmapViewOfSectionEx(CUR, at, 1)));
    at = NULL; n = 0; s = vx_NtMapViewOfSectionEx(sec, CUR, &at, NULL, &n, 0x10000000, PAGE_READWRITE, NULL, 0); SAY("NtMapViewOfSectionEx/bad_kind", "%08lX", CODE(s));
    at = NULL; n = 0; s = vx_NtMapViewOfSectionEx(sec, CUR, &at, NULL, &n, 0, 0x1234, NULL, 0); SAY("NtMapViewOfSectionEx/bad_protect", "%08lX", CODE(s));
    { VX_RANGE r = { 0x350000000000, 0x35000fffffff, 0 }; VX_PARAM p = { 1, (ULONG_PTR)&r }; at = NULL; n = 0; s = vx_NtMapViewOfSectionEx(sec, CUR, &at, NULL, &n, 0, PAGE_READWRITE, &p, 1); SAY("NtMapViewOfSectionEx/window", "%08lX in_range=%d", CODE(s), !s && (ULONG_PTR)at >= r.Lowest && (ULONG_PTR)at + n - 1 <= r.Highest); if (!s) UnmapViewOfFile(at);
      r.Lowest = r.Highest = 0; r.Alignment = 0x200000; at = NULL; n = 0; s = vx_NtMapViewOfSectionEx(sec, CUR, &at, NULL, &n, 0, PAGE_READWRITE, &p, 1); SAY("NtMapViewOfSectionEx/align_2m", "%08lX aligned=%d", CODE(s), !s && !((ULONG_PTR)at & 0x1fffff)); if (!s) UnmapViewOfFile(at);
      at = NULL; n = 0; s = vx_NtMapViewOfSectionEx(sec, CUR, &at, NULL, &n, 0, PAGE_READWRITE, NULL, 1); SAY("NtMapViewOfSectionEx/null_count_one", "%08lX", CODE(s)); }
    at = NULL; n = 0; s = vx_NtMapViewOfSectionEx((HANDLE)0x7ffc, CUR, &at, NULL, &n, 0, PAGE_READWRITE, NULL, 0); SAY("NtMapViewOfSectionEx/bad_section", "%08lX", CODE(s));
    s = vx_NtUnmapViewOfSectionEx(CUR, (void *)0x10000, 0); SAY("NtUnmapViewOfSectionEx/not_a_view", "%08lX", CODE(s));
    s = vx_NtUnmapViewOfSectionEx((HANDLE)0x7ffc, NULL, 0); SAY("NtUnmapViewOfSectionEx/bad_handle", "%08lX", CODE(s));
    at = MapViewOfFile(sec, FILE_MAP_WRITE, 0, 0, 0); SAY("NtUnmapViewOfSectionEx/preserve_plain_view", "%08lX", CODE(vx_NtUnmapViewOfSectionEx(CUR, at, VX_PRESERVE))); SAY("NtUnmapViewOfSectionEx/preserve_plain_view_after", "%s", vx_what(at, at)); VirtualFree(at, 0, MEM_RELEASE); UnmapViewOfFile(at);
    size.QuadPart = 0x2000; h = NULL; s = vx_NtCreateSectionEx(&h, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, NULL, NULL, 0); SAY("NtCreateSectionEx/plain", "%08lX", CODE(s)); if (!s) vx_NtClose(h);
    s = vx_NtCreateSectionEx(&h, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, NULL, NULL, 1); SAY("NtCreateSectionEx/null_count_one", "%08lX", CODE(s)); if (!s) vx_NtClose(h);
    for (int t = 0; t < 5; t++) { static const char *ids[] = { "NtCreateSectionEx/type_0", "NtCreateSectionEx/type_1_flags_0", "NtCreateSectionEx/type_2_numa_0", "NtCreateSectionEx/type_3", "NtCreateSectionEx/type_4" }; VX_PARAM p = { (ULONG64)t, 0 }; s = vx_NtCreateSectionEx(&h, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, NULL, &p, 1); SAY(ids[t], "%08lX", CODE(s)); if (!s) vx_NtClose(h); }
    CloseHandle(sec);
}
static void q_vmx_set(void)
{
    BYTE *p = VirtualAlloc(NULL, 0x20000, MEM_RESERVE, PAGE_READWRITE); VirtualAlloc(p, 0x10000, MEM_COMMIT, PAGE_READWRITE); ULONG zero = 0, one = 1, prio = 1; NTS s; void *at; SIZE_T n;
    VX_ENTRY e[2] = { { p, 0x8000 }, { p + 0x8000, 0x8000 } }, hole[1] = { { p + 0x10000, 0x1000 } }, empty[1] = { { p, 0 } }, low[1] = { { (void *)0x10, 0x10 } }, odd[1] = { { p + 0x123, 5 } }, wrap[1] = { { p, (SIZE_T)-1 } };
#define VX_SET(id, c, cnt, ent, inf, len) do { s = vx_NtSetInformationVirtualMemory(CUR, c, cnt, ent, inf, len); SAY("NtSetInformationVirtualMemory/" id, "%08lX", CODE(s)); } while (0)
    VX_SET("prefetch", 0, 1, e, &zero, 4); VX_SET("prefetch_two", 0, 2, e, &zero, 4); VX_SET("prefetch_none", 0, 0, e, &zero, 4); VX_SET("prefetch_null_entries", 0, 1, NULL, &zero, 4);
    VX_SET("prefetch_flags_1", 0, 1, e, &one, 4); VX_SET("prefetch_null_flags", 0, 1, e, NULL, 0); VX_SET("prefetch_null_flags_4", 0, 1, e, NULL, 4); VX_SET("prefetch_short", 0, 1, e, &zero, 2); VX_SET("prefetch_long", 0, 1, e, &zero, 8);
    VX_SET("prefetch_reserved", 0, 1, hole, &zero, 4); VX_SET("prefetch_zero_bytes", 0, 1, empty, &zero, 4); VX_SET("prefetch_low", 0, 1, low, &zero, 4); VX_SET("prefetch_odd", 0, 1, odd, &zero, 4); VX_SET("prefetch_wrap", 0, 1, wrap, &zero, 4);
    VX_SET("page_priority", 1, 1, e, &prio, 4); prio = 9; VX_SET("page_priority_9", 1, 1, e, &prio, 4); VX_SET("class_99", 99, 1, e, &zero, 4); VX_SET("class_minus_1", -1, 1, e, &zero, 4);
    s = vx_NtSetInformationVirtualMemory((HANDLE)0x7ffc, 0, 1, e, &zero, 4); SAY("NtSetInformationVirtualMemory/bad_handle", "%08lX", CODE(s));
#undef VX_SET
#define VX_LOCK(id, f, a0, n0, how) do { at = (a0); n = (n0); BYTE *was = at; SIZE_T wasn = n; s = f(CUR, &at, &n, how); SAY(id, "%08lX moved=%lld size=%llx changed=%d", CODE(s), (long long)((BYTE *)at - was), (unsigned long long)n, wasn != n); } while (0)
    VX_LOCK("NtLockVirtualMemory/page", vx_NtLockVirtualMemory, p, 0x1000, 1); VX_LOCK("NtLockVirtualMemory/again", vx_NtLockVirtualMemory, p, 0x1000, 1); VX_LOCK("NtLockVirtualMemory/odd", vx_NtLockVirtualMemory, p + 0x1ff0, 0x20, 1);
    VX_LOCK("NtLockVirtualMemory/zero_size", vx_NtLockVirtualMemory, p, 0, 1); VX_LOCK("NtLockVirtualMemory/reserved", vx_NtLockVirtualMemory, p + 0x10000, 0x1000, 1); VX_LOCK("NtLockVirtualMemory/into_reserved", vx_NtLockVirtualMemory, p + 0xf000, 0x2000, 1);
    VX_LOCK("NtLockVirtualMemory/free", vx_NtLockVirtualMemory, (void *)0x10000000000ull, 0x1000, 1); VX_LOCK("NtLockVirtualMemory/kind_0", vx_NtLockVirtualMemory, p + 0x4000, 0x1000, 0); VX_LOCK("NtLockVirtualMemory/kind_4", vx_NtLockVirtualMemory, p + 0x4000, 0x1000, 4);
    { ULONG old; VirtualProtect(p + 0x5000, 0x1000, PAGE_NOACCESS, &old); VX_LOCK("NtLockVirtualMemory/noaccess", vx_NtLockVirtualMemory, p + 0x5000, 0x1000, 1); VirtualProtect(p + 0x6000, 0x1000, PAGE_READWRITE | PAGE_GUARD, &old); VX_LOCK("NtLockVirtualMemory/guard", vx_NtLockVirtualMemory, p + 0x6000, 0x1000, 1);
      VirtualProtect(p + 0x7000, 0x1000, PAGE_READONLY, &old); VX_LOCK("NtLockVirtualMemory/readonly", vx_NtLockVirtualMemory, p + 0x7000, 0x1000, 1); }
    VX_LOCK("NtUnlockVirtualMemory/page", vx_NtUnlockVirtualMemory, p, 0x1000, 1); VX_LOCK("NtUnlockVirtualMemory/again", vx_NtUnlockVirtualMemory, p, 0x1000, 1); VX_LOCK("NtUnlockVirtualMemory/never", vx_NtUnlockVirtualMemory, p + 0x8000, 0x1000, 1);
    VX_LOCK("NtUnlockVirtualMemory/partly", vx_NtUnlockVirtualMemory, p, 0x3000, 1); VX_LOCK("NtUnlockVirtualMemory/odd", vx_NtUnlockVirtualMemory, p + 0x1ff0, 0x20, 1); VX_LOCK("NtUnlockVirtualMemory/reserved", vx_NtUnlockVirtualMemory, p + 0x10000, 0x1000, 1);
    { BYTE *big = VirtualAlloc(NULL, 0x4000000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE); VX_LOCK("NtLockVirtualMemory/over_quota", vx_NtLockVirtualMemory, big, 0x4000000, 1); VirtualFree(big, 0, MEM_RELEASE); }
    at = p; n = 0x1000; s = vx_NtLockVirtualMemory((HANDLE)0x7ffc, &at, &n, 1); SAY("NtLockVirtualMemory/bad_handle", "%08lX", CODE(s));
    s = vx_NtLockVirtualMemory(CUR, NULL, &n, 1); SAY("NtLockVirtualMemory/null_base", "%08lX", CODE(s));
    VirtualFree(p, 0, MEM_RELEASE);
}
/* 写过哪几页：状态、几个、页多大、每一页从头数第几页 */
static void vx_watch(const char *id, BYTE *p, ULONG flags, void *from, SIZE_T size, ULONG_PTR room)
{
    void *list[40]; ULONG_PTR n = room; ULONG g = 0xa5; char out[200] = ""; NTS s = vx_NtGetWriteWatch(CUR, flags, from, size, list, &n, &g);
    if (!s) for (ULONG_PTR i = 0; i < n && i < 16; i++) sprintf(out + strlen(out), " %llx", (unsigned long long)(((BYTE *)list[i] - p) >> 12));
    SAY(id, "%08lX n=%llx g=%lx pages=%s", CODE(s), (unsigned long long)n, (unsigned long)g, out);
}
static void q_vmx_watch(void)
{
    BYTE *p = VirtualAlloc(NULL, 0x20000, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE); NTS s; ULONG old; void *at; SIZE_T n;
    SAY("NtAllocateVirtualMemory/write_watch", "%s", vx_what(p, p));
    vx_watch("NtGetWriteWatch/fresh", p, 0, p, 0x20000, 32);
    p[0x3000] = 1; p[0x1fff0] = 1; vx_watch("NtGetWriteWatch/two", p, 0, p, 0x20000, 32); vx_watch("NtGetWriteWatch/two_again", p, 0, p, 0x20000, 32);
    vx_watch("NtGetWriteWatch/room_for_one", p, 0, p, 0x20000, 1); vx_watch("NtGetWriteWatch/room_for_one_reset", p, 1, p, 0x20000, 1); vx_watch("NtGetWriteWatch/after_partial_reset", p, 0, p, 0x20000, 32);
    vx_watch("NtGetWriteWatch/reset", p, 1, p, 0x20000, 32); vx_watch("NtGetWriteWatch/after_reset", p, 0, p, 0x20000, 32);
    p[0x3000] = 2; p[0x4000] = 2; vx_watch("NtGetWriteWatch/again", p, 0, p, 0x20000, 32); vx_watch("NtGetWriteWatch/odd_range", p, 0, p + 0x3800, 0x10, 32); vx_watch("NtGetWriteWatch/odd_range_two", p, 0, p + 0x3fff, 2, 32);
    s = vx_NtResetWriteWatch(CUR, p + 0x3000, 0x1000); SAY("NtResetWriteWatch/one", "%08lX", CODE(s)); vx_watch("NtGetWriteWatch/after_reset_one", p, 0, p, 0x20000, 32);
    s = vx_NtResetWriteWatch(CUR, p, 0x20000); SAY("NtResetWriteWatch/all", "%08lX", CODE(s)); vx_watch("NtGetWriteWatch/after_reset_all", p, 0, p, 0x20000, 32);
    VirtualProtect(p + 0x6000, 0x1000, PAGE_READONLY, &old); vx_watch("NtGetWriteWatch/after_protect", p, 0, p, 0x20000, 32); VirtualProtect(p + 0x6000, 0x1000, PAGE_READWRITE, &old); p[0x6000] = 1; vx_watch("NtGetWriteWatch/after_protect_write", p, 1, p, 0x20000, 32);
    /* 系统替程序写的也算 */
    { HANDLE r, w; DWORD got; CreatePipe(&r, &w, NULL, 0); WriteFile(w, "abcd", 4, &got, NULL); ReadFile(r, p + 0x8000, 4, &got, NULL); CloseHandle(r); CloseHandle(w); vx_watch("NtGetWriteWatch/by_system", p, 1, p, 0x20000, 32); }
    p[0x9000] = 1; VirtualFree(p + 0x9000, 0x1000, MEM_DECOMMIT); vx_watch("NtGetWriteWatch/decommitted", p, 0, p, 0x20000, 32); VirtualAlloc(p + 0x9000, 0x1000, MEM_COMMIT, PAGE_READWRITE); vx_watch("NtGetWriteWatch/committed_again", p, 1, p, 0x20000, 32);
    vx_watch("NtGetWriteWatch/zero_size", p, 0, p, 0, 32); vx_watch("NtGetWriteWatch/zero_room", p, 0, p, 0x20000, 0); vx_watch("NtGetWriteWatch/flags_2", p, 2, p, 0x20000, 32); vx_watch("NtGetWriteWatch/past_end", p, 0, p, 0x21000, 32); vx_watch("NtGetWriteWatch/low", p, 0, (void *)0x10, 0x1000, 32);
    { BYTE *q = VirtualAlloc(NULL, 0x10000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE); vx_watch("NtGetWriteWatch/not_watched", q, 0, q, 0x10000, 32); s = vx_NtResetWriteWatch(CUR, q, 0x10000); SAY("NtResetWriteWatch/not_watched", "%08lX", CODE(s)); VirtualFree(q, 0, MEM_RELEASE); }
    s = vx_NtResetWriteWatch(CUR, p, 0); SAY("NtResetWriteWatch/zero_size", "%08lX", CODE(s)); s = vx_NtResetWriteWatch(CUR, p, 0x21000); SAY("NtResetWriteWatch/past_end", "%08lX", CODE(s)); s = vx_NtResetWriteWatch((HANDLE)0x7ffc, p, 0x1000); SAY("NtResetWriteWatch/bad_handle", "%08lX", CODE(s));
    { void *l[2]; ULONG_PTR k = 2; ULONG g; s = vx_NtGetWriteWatch((HANDLE)0x7ffc, 0, p, 0x1000, l, &k, &g); SAY("NtGetWriteWatch/bad_handle", "%08lX", CODE(s)); s = vx_NtGetWriteWatch(CUR, 0, p, 0x1000, NULL, &k, &g); SAY("NtGetWriteWatch/null_list", "%08lX", CODE(s)); s = vx_NtGetWriteWatch(CUR, 0, p, 0x1000, l, NULL, &g); SAY("NtGetWriteWatch/null_count", "%08lX", CODE(s)); s = vx_NtGetWriteWatch(CUR, 0, p, 0x1000, l, &k, NULL); SAY("NtGetWriteWatch/null_granularity", "%08lX", CODE(s)); }
    VirtualFree(p, 0, MEM_RELEASE);
    at = NULL; n = 0x1000; s = vx_NtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE); SAY("NtAllocateVirtualMemory/write_watch_commit_only", "%08lX", CODE(s)); if (!s) VirtualFree(at, 0, MEM_RELEASE);
    p = VirtualAlloc(NULL, 0x10000, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE); VirtualAlloc(p + 0x2000, 0x2000, MEM_COMMIT, PAGE_READWRITE); p[0x2000] = 1; vx_watch("NtGetWriteWatch/reserved_then_committed", p, 0, p, 0x10000, 32); VirtualFree(p, 0, MEM_RELEASE);
}
static void q_vmx_query(void)
{
    WCHAR dirw[MAX_PATH], f[MAX_PATH * 2]; ULONG64 buf[80]; SIZE_T r; NTS s; HANDLE file, sec; BYTE *v; DWORD got;
    BYTE *p = VirtualAlloc(NULL, 0x30000, MEM_RESERVE, PAGE_READWRITE); VirtualAlloc(p + 0x1000, 0x2000, MEM_COMMIT, PAGE_READONLY); (void)*(volatile BYTE *)(p + 0x1000);
    GetTempPathW(MAX_PATH, dirw); swprintf(f, MAX_PATH * 2, L"%lsvmx-%lu.bin", dirw, GetCurrentProcessId());
    file = CreateFileW(f, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL); WriteFile(file, buf, sizeof(buf), &got, NULL); sec = CreateFileMappingW(file, NULL, PAGE_READWRITE, 0, 0x3000, NULL); v = MapViewOfFile(sec, FILE_MAP_WRITE, 0, 0, 0);
    /* 第 2 类：映射的文件叫什么（NT 路径） */
#define VX_NAME(id, at, room) do { memset(buf, 0, sizeof(buf)); r = 0xa5; s = vx_NtQueryVirtualMemory(CUR, at, 2, buf, room, &r); USTR *u = (USTR *)buf; WCHAR *name = u->Buffer; int len = u->Length / 2; int tail = !s && len > 12 && !wcsncmp(name + len - 4, L".bin", 4); \
    SAY("NtQueryVirtualMemory/" id, "%08lX ret_is_need=%d device=%d tail=%d room_is_len_plus_2=%d after_header=%d", CODE(s), s ? r == 0 || r == 0xa5 ? (int)r : 1 : r == 16 + (SIZE_T)u->Length + 2, !s && !wcsncmp(name, L"\\Device\\", 8), tail, !s && u->MaximumLength == u->Length + 2, !s && (BYTE *)name == (BYTE *)buf + 16); } while (0)
    VX_NAME("mapped_name", v, sizeof(buf)); VX_NAME("mapped_name_inside", v + 0x1234, sizeof(buf)); VX_NAME("mapped_name_short", v, 0x20); VX_NAME("mapped_name_tiny", v, 8); VX_NAME("mapped_name_private", p + 0x1000, sizeof(buf)); VX_NAME("mapped_name_free", (void *)0x10000, sizeof(buf)); VX_NAME("mapped_name_image", (BYTE *)GetModuleHandleW(NULL) + 0x1000, sizeof(buf));
    { HANDLE anon = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x3000, NULL); BYTE *w = MapViewOfFile(anon, FILE_MAP_WRITE, 0, 0, 0); VX_NAME("mapped_name_pagefile", w, sizeof(buf)); UnmapViewOfFile(w); CloseHandle(anon); }
    /* 第 3 类：整块是什么（开头、保护、标志、多大、提交了多少） */
#define VX_REGION(id, at, base, room) do { memset(buf, 0xa5, sizeof(buf)); r = 0xa5; s = vx_NtQueryVirtualMemory(CUR, at, 3, buf, room, &r); SAY("NtQueryVirtualMemory/" id, "%08lX ret=%llx base=%llx protect=%lx flags=%lx size=%llx commit=%llx next=%llx", CODE(s), (unsigned long long)r, s ? 0ull : (unsigned long long)(buf[0] - (ULONG_PTR)(base)), s ? 0ul : (unsigned long)(ULONG)buf[1], s ? 0ul : (unsigned long)(buf[1] >> 32), s ? 0ull : (unsigned long long)buf[2], s || (room) < 0x20 ? 0ull : (unsigned long long)buf[3], s || (room) < 0x28 ? 0ull : (unsigned long long)buf[4]); } while (0)
    VX_REGION("region_private", p + 0x5000, p, 0x20); VX_REGION("region_private_28", p + 0x5000, p, 0x28); VX_REGION("region_private_30", p, p, 0x30); VX_REGION("region_18", p, p, 0x18); VX_REGION("region_10", p, p, 0x10); VX_REGION("region_view", v + 0x1000, v, 0x20); VX_REGION("region_free", (void *)0x10000, 0, 0x20);
    { BYTE *im = (BYTE *)GetModuleHandleW(L"ntdll.dll"); memset(buf, 0xa5, sizeof(buf)); s = vx_NtQueryVirtualMemory(CUR, im + 0x1000, 3, buf, 0x20, &r); SAY("NtQueryVirtualMemory/region_image", "%08lX base_same=%d protect=%lx flags=%lx", CODE(s), buf[0] == (ULONG_PTR)im, (unsigned long)(ULONG)buf[1], (unsigned long)(buf[1] >> 32)); }
    { BYTE *h = vx_holder(0x20000); VX_REGION("region_placeholder", h, h, 0x20); VirtualFree(h, 0, MEM_RELEASE); }
    /* 第 4 类：每一页在不在（文档「PSAPI_WORKING_SET_EX_BLOCK」） */
    { BYTE *away = VirtualAlloc(NULL, 0x20000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE); VX_ENTRY e[5] = { { p + 0x1000, 0 }, { away + 0x10000, 0 }, { p, 0 }, { v, 0 }, { (void *)0x10000, 0 } }; v[0] = 1; r = 0xa5; s = vx_NtQueryVirtualMemory(CUR, NULL, 4, e, sizeof(e), &r);
      SAY("NtQueryVirtualMemory/working_set_ex", "%08lX ret=%llx touched=%d,%llx untouched=%d reserved=%d view=%d,%llx,shared=%d free=%d", CODE(s), (unsigned long long)r, (int)(e[0].Bytes & 1), (unsigned long long)(e[0].Bytes >> 4 & 0x7ff), (int)(e[1].Bytes & 1), (int)(e[2].Bytes & 1), (int)(e[3].Bytes & 1), (unsigned long long)(e[3].Bytes >> 4 & 0x7ff), (int)(e[3].Bytes >> 15 & 1), (int)(e[4].Bytes & 1));
      /* 紧挨着碰过的那一页：真 Windows 答不在；Mac 的物理页是 16 KB，几页一起进来，底座照 mincore 答在。不打分 */
      { BYTE *near_page = VirtualAlloc(NULL, 0x10000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE); VX_ENTRY one = { near_page + 0x1000, 0 }; near_page[0] = 1; s = vx_NtQueryVirtualMemory(CUR, NULL, 4, &one, sizeof(one), &r); printf("info_working_set_next_page\t%08lX in=%d\n", CODE(s), (int)(one.Bytes & 1)); VirtualFree(near_page, 0, MEM_RELEASE); }
      r = 0xa5; s = vx_NtQueryVirtualMemory(CUR, NULL, 4, e, 8, &r); SAY("NtQueryVirtualMemory/working_set_ex_short", "%08lX ret=%llx", CODE(s), (unsigned long long)r); r = 0xa5; s = vx_NtQueryVirtualMemory(CUR, NULL, 4, e, 0x18, &r); SAY("NtQueryVirtualMemory/working_set_ex_18", "%08lX ret=%llx", CODE(s), (unsigned long long)r); }
    { ULONG64 one[2] = { 0, 0 }; r = 0xa5; s = vx_NtQueryVirtualMemory(CUR, NULL, 1, one, 8, &r); SAY("NtQueryVirtualMemory/working_set_8", "%08lX ret=%llx count_nonzero=%d", CODE(s), (unsigned long long)r, one[0] != 0); r = 0xa5; s = vx_NtQueryVirtualMemory(CUR, NULL, 1, one, 16, &r); SAY("NtQueryVirtualMemory/working_set_16", "%08lX ret=%llx count_above_100=%d", CODE(s), (unsigned long long)r, one[0] > 100); }
    /* 第 6 类：映像（开头、多大、标志） */
    { BYTE *im = (BYTE *)GetModuleHandleW(L"ntdll.dll"); IMAGE_NT_HEADERS *nt = (void *)(im + ((IMAGE_DOS_HEADER *)im)->e_lfanew); memset(buf, 0xa5, sizeof(buf)); s = vx_NtQueryVirtualMemory(CUR, im + 0x1234, 6, buf, 0x18, &r); SAY("NtQueryVirtualMemory/image", "%08lX ret=%llx base_same=%d size_same=%d", CODE(s), (unsigned long long)r, buf[0] == (ULONG_PTR)im, buf[1] == nt->OptionalHeader.SizeOfImage);
      /* 标志里是签名的等级：真 Windows 的 ntdll 是微软签的（0x70）；底座不验签名，写 0。不打分 */
      printf("info_image_flags\t%08lX flags=%llx\n", CODE(s), (unsigned long long)buf[2]);
      memset(buf, 0xa5, sizeof(buf)); s = vx_NtQueryVirtualMemory(CUR, p + 0x1000, 6, buf, 0x18, &r); SAY("NtQueryVirtualMemory/image_private", "%08lX base=%llx size=%llx flags=%llx", CODE(s), (unsigned long long)buf[0], (unsigned long long)buf[1], (unsigned long long)buf[2]);
      memset(buf, 0xa5, sizeof(buf)); s = vx_NtQueryVirtualMemory(CUR, v, 6, buf, 0x18, &r); SAY("NtQueryVirtualMemory/image_view", "%08lX base=%llx size=%llx flags=%llx", CODE(s), (unsigned long long)buf[0], (unsigned long long)buf[1], (unsigned long long)buf[2]); }
    UnmapViewOfFile(v); CloseHandle(sec); CloseHandle(file); VirtualFree(p, 0, MEM_RELEASE);
}
/* 系统替程序往监视着的内存里写：读文件、读管道。读管道的线程先卡住等数据，这时把监视重置了，数据再到（后台整理内存的程序就是这样） */
typedef struct { HANDLE pipe; BYTE *into; DWORD got; BOOL ok; DWORD error; } VX_READER;
static DWORD WINAPI vx_reader(void *arg)
{
    VX_READER *r = arg;
    r->ok = ReadFile(r->pipe, r->into, 0x3000, &r->got, NULL); r->error = r->ok ? 0 : GetLastError();
    return 0;
}
static void q_vmx_watched_io(void)
{
    BYTE *p = VirtualAlloc(NULL, 0x10000, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    void *list[16]; ULONG_PTR count; DWORD page, got = 0;
    if (!p) return;
    { WCHAR dir[MAX_PATH], name[MAX_PATH]; HANDLE f; BYTE data[0x1800]; memset(data, 7, sizeof(data));
      GetTempPathW(MAX_PATH, dir); GetTempFileNameW(dir, L"vmx", 0, name); f = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
      WriteFile(f, data, sizeof(data), &got, NULL); SetFilePointer(f, 0, NULL, FILE_BEGIN); ResetWriteWatch(p, 0x10000); got = 0;
      BOOL ok = ReadFile(f, p + 0x2000, sizeof(data), &got, NULL); count = 16; GetWriteWatch(0, p, 0x10000, list, &count, &page);
      SAY("NtGetWriteWatch/read_file", "ok=%d got=%lx count=%d first=%d data=%d,%d", ok, got, (int)count, count ? (int)(((BYTE *)list[0] - p) / 0x1000) : -1, p[0x2000], p[0x37ff]); CloseHandle(f); }
    { HANDLE rd, wr, t; VX_READER r = { 0 }; BYTE data[0x1800]; memset(data, 9, sizeof(data)); CreatePipe(&rd, &wr, NULL, 0x10000);
      r.pipe = rd; r.into = p + 0x5000; t = CreateThread(NULL, 0, vx_reader, &r, 0, NULL); Sleep(200); ResetWriteWatch(p, 0x10000);
      WriteFile(wr, data, sizeof(data), &got, NULL); DWORD w = WaitForSingleObject(t, 5000); count = 16; GetWriteWatch(0, p, 0x10000, list, &count, &page);
      SAY("NtGetWriteWatch/read_pipe_after_reset", "wait=%lx ok=%d error=%lu got=%lx count=%d first=%d data=%d,%d", w, r.ok, r.error, r.got, (int)count, count ? (int)(((BYTE *)list[0] - p) / 0x1000) : -1, p[0x5000], p[0x67ff]);
      CloseHandle(rd); CloseHandle(wr); CloseHandle(t); }
    /* 不监视的普通内存，一次写 12 KB：真 Windows 等着的那次读一次拿全；底座的管道先给 8 KB（以前就这样，和写监视无关）。不打分 */
    { HANDLE rd, wr, t; VX_READER r = { 0 }; static BYTE data[0x3000], into[0x3000]; memset(data, 9, sizeof(data)); CreatePipe(&rd, &wr, NULL, 0x10000);
      r.pipe = rd; r.into = into; t = CreateThread(NULL, 0, vx_reader, &r, 0, NULL); Sleep(200); WriteFile(wr, data, sizeof(data), &got, NULL); WaitForSingleObject(t, 5000);
      printf("info_pipe_read_12k\tok=%d got=%lx\n", r.ok, r.got); CloseHandle(rd); CloseHandle(wr); CloseHandle(t); }
    VirtualFree(p, 0, MEM_RELEASE);
}
static void q_vmx(void)
{
    if (sizeof(void *) != 8 || !vx_get()) return;
    q_vmx_allocate(); q_vmx_map(); q_vmx_set(); q_vmx_watch(); q_vmx_query(); q_vmx_placeholder();
    q_vmx_watched_io();
}
