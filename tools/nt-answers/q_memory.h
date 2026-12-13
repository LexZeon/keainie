/* SPDX-License-Identifier: MIT
 * 虚拟内存的题：申请、释放、改保护、查询。两边共用这一份：probe.c（整卷）和 single.c（单题，见 ADR 0130）。
 * NtQueryVirtualMemory 查映射出来的内存的几道在 probe.c 里，要先有 NtMapViewOfSection。
 * 常量照文档「VirtualAlloc」「VirtualFree」「Memory Protection Constants」「MEMORY_BASIC_INFORMATION」。 */
static void region(const char *id, void *at, void *base)
{
    MEMORY_BASIC_INFORMATION m; SIZE_T got = 0;
    NTS s = pNtQueryVirtualMemory(CUR, at, 0, &m, sizeof(m), &got);
    if (s) { st(id, s); return; }
    SAY(id, "base=%llx alloc=%llx aprot=%lx size=%llx state=%lx prot=%lx type=%lx", HEX((char *)m.BaseAddress - (char *)base),
        m.AllocationBase ? HEX((char *)m.AllocationBase - (char *)base) : 0, (unsigned long)m.AllocationProtect, HEX(m.RegionSize), (unsigned long)m.State, (unsigned long)m.Protect, (unsigned long)m.Type);
}

/* 准备和收拾：用的就是被测的调用，它们不对，下面的题也对不了 */
static char *take(SIZE_T size, ULONG type)
{
    void *p = NULL;
    pNtAllocateVirtualMemory(CUR, &p, 0, &size, type, PAGE_READWRITE);
    return p;
}
static void give(void *p) { SIZE_T n = 0; pNtFreeVirtualMemory(CUR, &p, &n, MEM_RELEASE); }

/* 指定地址的申请 */
static void q_memory_addresses(void)
{
    char *p = take(0x100000, MEM_RESERVE), *q; void *at; SIZE_T n; NTS s;

    /* 已经有主的地方 */
    at = p + 0x20000; n = 0x1000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE);
    SAY("NtAllocateVirtualMemory/reserve_taken", "%08lX offset=%llx size=%llx", CODE(s), HEX((char *)at - p), HEX(n));
    at = p + 0x20000; n = 0x1000; st("NtAllocateVirtualMemory/reserve_and_commit_taken", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE));
    at = p + 0xff000; n = 0x2000; st("NtAllocateVirtualMemory/commit_past_the_end", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE));
    /* 空出来的地方：地址往下取到 64 KB 的整数倍，末尾往上取到一页 */
    give(p);
    at = p + 0x20000; n = 0x1000; st("NtAllocateVirtualMemory/commit_not_reserved", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE));
    at = p + 0x12345; n = 0x1000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE);
    SAY("NtAllocateVirtualMemory/reserve_unaligned", "%08lX offset=%llx size=%llx", CODE(s), HEX((char *)at - p), HEX(n));
    /* 同一个 64 KB 里剩下的页，别人能不能要 */
    q = p + 0x14000; at = q; n = 0x1000; st("NtAllocateVirtualMemory/reserve_rest_of_64k", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE));
    give(p + 0x10000);

    at = NULL; n = 0x1000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE);
    SAY("NtAllocateVirtualMemory/commit_only", "%08lX size=%llx align64k=%d", CODE(s), HEX(n), !((ULONG_PTR)at & 0xffff));
    if (!s) give(at);
    at = NULL; n = 0x1000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE | MEM_TOP_DOWN, PAGE_NOACCESS);
    SAY("NtAllocateVirtualMemory/top_down", "%08lX size=%llx align64k=%d", CODE(s), HEX(n), !((ULONG_PTR)at & 0xffff));
    if (!s) give(at);
    at = NULL; n = ~(SIZE_T)0; st("NtAllocateVirtualMemory/size_wraps", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE));
    at = NULL; n = (~(SIZE_T)0 >> 1) - 0xffff; st("NtAllocateVirtualMemory/size_too_big", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE));
    at = (void *)(LONG_PTR)-65536; n = 0x1000; st("NtAllocateVirtualMemory/kernel_address", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE));
    at = p; n = ~(SIZE_T)0 - 0xffff; st("NtAllocateVirtualMemory/end_wraps", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE));
    at = (void *)(ULONG_PTR)0x1000; n = 0x1000; st("NtAllocateVirtualMemory/first_64k", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE));
}

/* 提交过的再提交，取消以后再提交 */
static void q_memory_commit(void)
{
    char *p = take(0x10000, MEM_RESERVE); void *at; SIZE_T n; NTS s;

    at = p + 0x2000; n = 0x1000; pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE);
    p[0x2000] = 42;
    at = p + 0x1000; n = 0x3000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE);
    SAY("NtAllocateVirtualMemory/commit_over_committed", "%08lX offset=%llx size=%llx kept=%d", CODE(s), HEX((char *)at - p), HEX(n), p[0x2000]);
    at = p + 0x2000; n = 0x1000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READONLY);
    SAY("NtAllocateVirtualMemory/commit_again_readonly", "%08lX kept=%d", CODE(s), p[0x2000]);
    region("NtQueryVirtualMemory/after_commit_again_readonly", p + 0x2000, p);
    at = p + 0x2000; n = 0x1000; pNtFreeVirtualMemory(CUR, &at, &n, MEM_DECOMMIT);
    at = p + 0x2000; n = 0x1000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE);
    SAY("NtAllocateVirtualMemory/commit_after_decommit", "%08lX now=%d", CODE(s), s ? -1 : p[0x2000]);
    /* 取消提交：一块里有的提交过、有的没有；地址不齐 */
    at = p; n = 0x10000; s = pNtFreeVirtualMemory(CUR, &at, &n, MEM_DECOMMIT);
    SAY("NtFreeVirtualMemory/decommit_mixed", "%08lX size=%llx", CODE(s), HEX(n));
    at = p; n = 0x10000; st("NtFreeVirtualMemory/decommit_twice", pNtFreeVirtualMemory(CUR, &at, &n, MEM_DECOMMIT));
    region("NtQueryVirtualMemory/after_decommit_mixed", p, p);
    at = p; n = 0x5000; pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE);
    at = p + 0x1234; n = 0x1000; s = pNtFreeVirtualMemory(CUR, &at, &n, MEM_DECOMMIT);
    SAY("NtFreeVirtualMemory/decommit_unaligned", "%08lX offset=%llx size=%llx", CODE(s), HEX((char *)at - p), HEX(n));
    /* 大小是 0：整块都取消，只能从头开始 */
    at = p + 0x3000; n = 0; st("NtFreeVirtualMemory/decommit_zero_from_middle", pNtFreeVirtualMemory(CUR, &at, &n, MEM_DECOMMIT));
    at = p; n = 0; s = pNtFreeVirtualMemory(CUR, &at, &n, MEM_DECOMMIT);
    SAY("NtFreeVirtualMemory/decommit_zero", "%08lX size=%llx", CODE(s), HEX(n));
    region("NtQueryVirtualMemory/after_decommit_zero", p, p);
    at = p; n = 0x11000; st("NtFreeVirtualMemory/decommit_too_big", pNtFreeVirtualMemory(CUR, &at, &n, MEM_DECOMMIT));
    give(p);
}

/* 还回去一部分 */
static void q_memory_release(void)
{
    char *p = take(0x40000, MEM_RESERVE | MEM_COMMIT); void *at; SIZE_T n; NTS s;

    at = p + 0x11234; n = 0x1000; s = pNtFreeVirtualMemory(CUR, &at, &n, MEM_RELEASE);
    SAY("NtFreeVirtualMemory/release_middle", "%08lX offset=%llx size=%llx", CODE(s), HEX((char *)at - p), HEX(n));
    region("NtQueryVirtualMemory/left_of_hole", p, p);
    region("NtQueryVirtualMemory/right_of_hole", p + 0x13000, p);
    at = p + 0x11000; n = 0x1000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE);
    st("NtAllocateVirtualMemory/reserve_the_hole", s);
    at = p + 0x10000; n = 0x4000; st("NtFreeVirtualMemory/release_across_hole", pNtFreeVirtualMemory(CUR, &at, &n, MEM_RELEASE));
    /* 大小是 0，地址不在一页的开头 */
    at = p + 0x10; n = 0; s = pNtFreeVirtualMemory(CUR, &at, &n, MEM_RELEASE);
    SAY("NtFreeVirtualMemory/release_zero_inside_first_page", "%08lX offset=%llx size=%llx", CODE(s), HEX((char *)at - p), HEX(n));
    at = p + 0x13000; n = 0; s = pNtFreeVirtualMemory(CUR, &at, &n, MEM_RELEASE);
    SAY("NtFreeVirtualMemory/release_right_of_hole", "%08lX size=%llx", CODE(s), HEX(n));
    at = p; n = 0x1000; st("NtFreeVirtualMemory/decommit_free", pNtFreeVirtualMemory(CUR, &at, &n, MEM_DECOMMIT));
    at = (void *)(LONG_PTR)-65536; n = 0; st("NtFreeVirtualMemory/kernel_address", pNtFreeVirtualMemory(CUR, &at, &n, MEM_RELEASE));
    at = p; n = 0; st("NtFreeVirtualMemory/bad_type", pNtFreeVirtualMemory(CUR, &at, &n, MEM_RELEASE | MEM_RESERVE));
    at = p; n = 0; st("NtFreeVirtualMemory/bad_handle", pNtFreeVirtualMemory((HANDLE)(ULONG_PTR)0x7ffffff0, &at, &n, MEM_RELEASE));
    n = 0; st("NtFreeVirtualMemory/null_base_pointer", pNtFreeVirtualMemory(CUR, NULL, &n, MEM_RELEASE));
    at = p; st("NtFreeVirtualMemory/null_size_pointer", pNtFreeVirtualMemory(CUR, &at, NULL, MEM_RELEASE));
}

static void q_memory_protect(void)
{
    static const ULONG kinds[] = { PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
        PAGE_EXECUTE_WRITECOPY, PAGE_READWRITE | PAGE_GUARD, PAGE_NOACCESS | PAGE_GUARD, PAGE_READWRITE | PAGE_NOCACHE, PAGE_READWRITE | PAGE_WRITECOMBINE, 0x1000 | PAGE_READWRITE };
    static const char *const names[] = { "noaccess", "readonly", "readwrite", "writecopy", "execute", "execute_read", "execute_readwrite",
        "execute_writecopy", "guard", "guard_noaccess", "nocache", "writecombine", "unknown_bit" };
    char *p = take(0x20000, MEM_RESERVE); void *at; SIZE_T n; NTS s; ULONG old; unsigned i; MEMORY_BASIC_INFORMATION m; char id[64]; unsigned k;

    at = p; n = 0x4000; pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE);
    for (i = 0; i < ARRAYSIZE(kinds); i++) {
        static const char call[] = "NtProtectVirtualMemory/to_";
        for (k = 0; call[k]; k++) id[k] = call[k];
        { const char *c = names[i]; while (*c) id[k++] = *c++; id[k] = 0; }
        at = p + 0x1000; n = 0x1000; old = 0;
        s = pNtProtectVirtualMemory(CUR, &at, &n, kinds[i], &old);
        pNtQueryVirtualMemory(CUR, p + 0x1000, 0, &m, sizeof(m), NULL);
        SAY(id, "%08lX now=%lx", CODE(s), (unsigned long)m.Protect);
        at = p + 0x1000; n = 0x1000; pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READWRITE, &old);
    }
    /* 几页的保护不一样：旧的保护给哪一页的 */
    at = p + 0x1000; n = 0x1000; pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READONLY, &old);
    at = p + 0x1800; n = 0x1000; old = 0; s = pNtProtectVirtualMemory(CUR, &at, &n, PAGE_EXECUTE_READ, &old);
    SAY("NtProtectVirtualMemory/mixed_old", "%08lX offset=%llx size=%llx old=%lx", CODE(s), HEX((char *)at - p), HEX(n), (unsigned long)old);
    region("NtQueryVirtualMemory/after_mixed_old", p + 0x1000, p);
    /* 有一页没提交：前面的改不改 */
    at = p + 0x3000; n = 0x2000; st("NtProtectVirtualMemory/partly_committed", pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READONLY, &old));
    region("NtQueryVirtualMemory/after_partly_committed", p + 0x3000, p);
    at = p + 0x1f000; n = 0x2000; st("NtProtectVirtualMemory/past_the_end", pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READONLY, &old));
    give(p);
    at = p; n = 0x1000; st("NtProtectVirtualMemory/free_memory", pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READONLY, &old));
    at = (void *)(LONG_PTR)-65536; n = 0x1000; st("NtProtectVirtualMemory/kernel_address", pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READONLY, &old));
    at = p; n = 0x1000; st("NtProtectVirtualMemory/bad_handle", pNtProtectVirtualMemory((HANDLE)(ULONG_PTR)0x7ffffff0, &at, &n, PAGE_READONLY, &old));
    n = 0x1000; st("NtProtectVirtualMemory/null_base_pointer", pNtProtectVirtualMemory(CUR, NULL, &n, PAGE_READONLY, &old));
    /* 申请时就给的保护，和什么保护的预留 */
    at = NULL; n = 0x1000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE | PAGE_GUARD);
    st("NtAllocateVirtualMemory/guard", s);
    if (!s) { region("NtQueryVirtualMemory/guard", at, at); give(at); }
    at = NULL; n = 0x1000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE);
    st("NtAllocateVirtualMemory/execute_readwrite", s);
    if (!s) { region("NtQueryVirtualMemory/execute_readwrite", at, at); give(at); }
}

static void q_memory_query(void)
{
    char *p = take(0x20000, MEM_RESERVE); MEMORY_BASIC_INFORMATION m; SIZE_T got = 0; NTS s;
    static const ULONG_PTR near_top = sizeof(void *) == 8 ? (ULONG_PTR)0x7fffffff0000ull : (ULONG_PTR)0x7fff0000;

    s = pNtQueryVirtualMemory(CUR, p, 0, &m, sizeof(m), &got);
    SAY("NtQueryVirtualMemory/length", "%08lX whole=%d", CODE(s), got == sizeof(m));
    st("NtQueryVirtualMemory/bad_handle", pNtQueryVirtualMemory((HANDLE)(ULONG_PTR)0x7ffffff0, p, 0, &m, sizeof(m), NULL));
    st("NtQueryVirtualMemory/unknown_class", pNtQueryVirtualMemory(CUR, p, 999, &m, sizeof(m), NULL));
    st("NtQueryVirtualMemory/null_buffer", pNtQueryVirtualMemory(CUR, p, 0, NULL, sizeof(m), NULL));
    give(p);
    s = pNtQueryVirtualMemory(CUR, p + 0x1234, 0, &m, sizeof(m), NULL);
    SAY("NtQueryVirtualMemory/free", "%08lX base=%llx alloc=%d aprot=%lx enough=%d state=%lx prot=%lx type=%lx", CODE(s), HEX((char *)m.BaseAddress - p), m.AllocationBase != NULL,
        (unsigned long)m.AllocationProtect, m.RegionSize >= 0x1f000, (unsigned long)m.State, (unsigned long)m.Protect, (unsigned long)m.Type);
    s = pNtQueryVirtualMemory(CUR, NULL, 0, &m, sizeof(m), NULL);
    SAY("NtQueryVirtualMemory/null_address", "%08lX base=%llx enough=%d state=%lx prot=%lx", CODE(s), HEX((ULONG_PTR)m.BaseAddress), m.RegionSize >= 0x10000, (unsigned long)m.State, (unsigned long)m.Protect);
    st("NtQueryVirtualMemory/last_64k", pNtQueryVirtualMemory(CUR, (void *)near_top, 0, &m, sizeof(m), NULL));
}

/* 限定地址的上限（文档「ZwAllocateVirtualMemory」的 ZeroBits：小于 21 是高位要有几个 0，大于 32 是掩码） */
static void low_enough(const char *id, ULONG_PTR zero_bits, ULONG_PTR highest)
{
    void *at = NULL; SIZE_T n = 0x1000;
    NTS s = pNtAllocateVirtualMemory(CUR, &at, zero_bits, &n, MEM_RESERVE, PAGE_READWRITE);
    if (s) { st(id, s); return; }
    SAY(id, "%08lX fits=%d", CODE(s), (ULONG_PTR)at <= highest);
    give(at);
}
static void q_memory_zero_bits(void)
{
    char *p; void *at; SIZE_T n; NTS s;

    low_enough("NtAllocateVirtualMemory/zero_bits_1", 1, 0x7fffffff);
    low_enough("NtAllocateVirtualMemory/zero_bits_8", 8, 0xffffff);
    low_enough("NtAllocateVirtualMemory/zero_bits_21", 21, 0x7ff);
    low_enough("NtAllocateVirtualMemory/zero_bits_32", 32, 0);
    low_enough("NtAllocateVirtualMemory/zero_bits_mask", 0x7fffffff, 0x7fffffff);
    low_enough("NtAllocateVirtualMemory/zero_bits_small_mask", 0xfffffff, 0xfffffff);
    low_enough("NtAllocateVirtualMemory/zero_bits_no_room", 0x21, 0x3f);
    /* 给了地址，上限还管不管 */
    p = take(0x10000, MEM_RESERVE); give(p);
    at = p; n = 0x1000; s = pNtAllocateVirtualMemory(CUR, &at, 1, &n, MEM_RESERVE, PAGE_READWRITE);
    SAY("NtAllocateVirtualMemory/zero_bits_with_address", "%08lX same=%d", CODE(s), at == (void *)p);
    if (!s) give(at);
}

/* 进程句柄：权限够不够，是不是进程 */
static void q_memory_handles(void)
{
    HANDLE event = new_handle(), weak = weaker_handle(CUR, PROCESS_QUERY_LIMITED_INFORMATION), strong = weaker_handle(CUR, PROCESS_VM_OPERATION),
           asking = weaker_handle(CUR, PROCESS_QUERY_INFORMATION);
    void *at = NULL; SIZE_T n = 0x1000; ULONG old; MEMORY_BASIC_INFORMATION m;
    char *p;

    st("NtAllocateVirtualMemory/process_handle", pNtAllocateVirtualMemory(strong, &at, 0, &n, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE));
    p = at;
    at = NULL; n = 0x1000; st("NtAllocateVirtualMemory/no_access", pNtAllocateVirtualMemory(weak, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE));
    at = NULL; n = 0x1000; st("NtAllocateVirtualMemory/not_a_process", pNtAllocateVirtualMemory(event, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE));
    at = NULL; n = 0x1000; st("NtAllocateVirtualMemory/current_thread", pNtAllocateVirtualMemory((HANDLE)(LONG_PTR)-2, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE));
    at = p; n = 0x1000; st("NtProtectVirtualMemory/process_handle", pNtProtectVirtualMemory(strong, &at, &n, PAGE_READONLY, &old));
    at = p; n = 0x1000; st("NtProtectVirtualMemory/no_access", pNtProtectVirtualMemory(weak, &at, &n, PAGE_READWRITE, &old));
    at = p; n = 0x1000; st("NtProtectVirtualMemory/not_a_process", pNtProtectVirtualMemory(event, &at, &n, PAGE_READWRITE, &old));
    st("NtQueryVirtualMemory/process_handle", pNtQueryVirtualMemory(asking, p, 0, &m, sizeof(m), NULL));
    st("NtQueryVirtualMemory/limited_process_handle", pNtQueryVirtualMemory(weak, p, 0, &m, sizeof(m), NULL));
    st("NtQueryVirtualMemory/no_access", pNtQueryVirtualMemory(strong, p, 0, &m, sizeof(m), NULL));
    st("NtQueryVirtualMemory/not_a_process", pNtQueryVirtualMemory(event, p, 0, &m, sizeof(m), NULL));
    at = p; n = 0; st("NtFreeVirtualMemory/no_access", pNtFreeVirtualMemory(weak, &at, &n, MEM_RELEASE));
    at = p; n = 0; st("NtFreeVirtualMemory/not_a_process", pNtFreeVirtualMemory(event, &at, &n, MEM_RELEASE));
    at = p; n = 0; st("NtFreeVirtualMemory/process_handle", pNtFreeVirtualMemory(strong, &at, &n, MEM_RELEASE));
    pNtClose(event); pNtClose(weak); pNtClose(strong); pNtClose(asking);
}

/* 其余的用法 */
static void q_memory_more(void)
{
    char *p = take(0x20000, MEM_RESERVE); void *at; SIZE_T n; NTS s; ULONG old;

    /* MEM_RESET：内容不要了，内存留着。以后读到什么，文档说不一定，所以只问状态 */
    at = p; n = 0x2000; pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE);
    at = p + 0x234; n = 0x1000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESET, PAGE_NOACCESS);
    SAY("NtAllocateVirtualMemory/reset", "%08lX offset=%llx size=%llx", CODE(s), HEX((char *)at - p), HEX(n));
    region("NtQueryVirtualMemory/after_reset", p, p);
    at = p + 0x10000; n = 0x1000; st("NtAllocateVirtualMemory/reset_reserved", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESET, PAGE_READWRITE));
    at = p; n = 0x1000; st("NtAllocateVirtualMemory/reset_and_commit", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESET | MEM_COMMIT, PAGE_READWRITE));
    at = p; n = 0x1000; st("NtAllocateVirtualMemory/reset_undo", pNtAllocateVirtualMemory(CUR, &at, 0, &n, 0x1000000, PAGE_READWRITE));
    at = NULL; n = 0x1000; st("NtAllocateVirtualMemory/top_down_only", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_TOP_DOWN, PAGE_READWRITE));
    /* 没地方放旧的保护：保护改没改 */
    at = p + 0x1000; n = 0x1000; pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READONLY, NULL);
    region("NtQueryVirtualMemory/after_null_old", p + 0x1000, p);
    at = p; n = 0x1000; pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READWRITE | PAGE_GUARD, &old);
    at = p; n = 0x1000; old = 0; s = pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READWRITE, &old);
    SAY("NtProtectVirtualMemory/old_guard", "%08lX old=%lx", CODE(s), (unsigned long)old);
    /* 在预留好的地方提交，保护和预留时的不一样：最初的保护是哪个 */
    at = p + 0x8000; n = 0x1000; pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_EXECUTE_READ);
    region("NtQueryVirtualMemory/committed_differently", p + 0x8000, p);
    give(p);
    /* 地址不齐，预留和提交一起做：前面多出来的页也提交吗 */
    at = p + 0x2345; n = 0x1000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    SAY("NtAllocateVirtualMemory/reserve_and_commit_unaligned", "%08lX offset=%llx size=%llx", CODE(s), HEX((char *)at - p), HEX(n));
    region("NtQueryVirtualMemory/reserve_and_commit_unaligned", p, p);
    give(p);
    at = NULL; n = 0x1000; st("NtAllocateVirtualMemory/guard_noaccess", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE, PAGE_NOACCESS | PAGE_GUARD));
    at = NULL; n = 0x1000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE | PAGE_NOCACHE);
    st("NtAllocateVirtualMemory/nocache", s);
    if (!s) { region("NtQueryVirtualMemory/nocache", at, at); give(at); }
    at = NULL; n = 0x1000; st("NtAllocateVirtualMemory/unknown_protect_bit", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE | 0x10000));
    /* 预留时写 PAGE_GUARD */
    at = NULL; n = 0x1000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE | PAGE_GUARD);
    if (!s) { region("NtQueryVirtualMemory/reserved_guard", at, at); give(at); }
}

/* 系统放在固定位置的共享数据页（0x7ffe0000）：程序动不了它 */
static void q_memory_shared_page(void)
{
    char *shared = (char *)(ULONG_PTR)0x7ffe0000; void *at; SIZE_T n; ULONG old;

    region("NtQueryVirtualMemory/shared_page", shared, shared);
    at = shared; n = 0x1000; st("NtProtectVirtualMemory/shared_page", pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READWRITE, &old));
    at = shared; n = 0x1000; st("NtProtectVirtualMemory/shared_page_same", pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READONLY, &old));
    at = shared; n = 0x1000; st("NtAllocateVirtualMemory/commit_shared_page", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE));
    at = shared; n = 0x1000; st("NtAllocateVirtualMemory/reserve_shared_page", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESERVE, PAGE_READWRITE));
    at = shared; n = 0x1000; st("NtFreeVirtualMemory/decommit_shared_page", pNtFreeVirtualMemory(CUR, &at, &n, MEM_DECOMMIT));
    at = shared; n = 0; st("NtFreeVirtualMemory/release_shared_page", pNtFreeVirtualMemory(CUR, &at, &n, MEM_RELEASE));
    region("NtQueryVirtualMemory/shared_page_afterwards", shared, shared);
}

static void q_memory(void)
{
    void *p = NULL, *q; SIZE_T n = 1, m; NTS s; ULONG old = 0; MEMORY_BASIC_INFORMATION mi;

    s = pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    SAY("NtAllocateVirtualMemory/one_byte", "%08lX size=%llx align64k=%d zero=%d", CODE(s), HEX(n), !((ULONG_PTR)p & 0xffff), p && !*(char *)p);
    m = 0; s = pNtFreeVirtualMemory(CUR, &p, &m, MEM_RELEASE);
    SAY("NtFreeVirtualMemory/release", "%08lX size=%llx", CODE(s), HEX(m));
    m = 0; st("NtFreeVirtualMemory/release_twice", pNtFreeVirtualMemory(CUR, &p, &m, MEM_RELEASE));

    p = NULL; n = 0; st("NtAllocateVirtualMemory/zero_size", pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_COMMIT, PAGE_READWRITE));
    p = NULL; n = 4096; st("NtAllocateVirtualMemory/no_type", pNtAllocateVirtualMemory(CUR, &p, 0, &n, 0, PAGE_READWRITE));
    p = NULL; n = 4096; st("NtAllocateVirtualMemory/bad_type", pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_COMMIT | 0x4, PAGE_READWRITE));
    p = NULL; n = 4096; st("NtAllocateVirtualMemory/no_protect", pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_COMMIT, 0));
    p = NULL; n = 4096; st("NtAllocateVirtualMemory/two_protects", pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_COMMIT, PAGE_READONLY | PAGE_READWRITE));
    p = NULL; n = 4096; st("NtAllocateVirtualMemory/writecopy", pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_COMMIT, PAGE_WRITECOPY));
    p = NULL; n = 4096; st("NtAllocateVirtualMemory/bad_handle", pNtAllocateVirtualMemory((HANDLE)(ULONG_PTR)0x7ffffff0, &p, 0, &n, MEM_COMMIT, PAGE_READWRITE));
    n = 4096; st("NtAllocateVirtualMemory/null_base_pointer", pNtAllocateVirtualMemory(CUR, NULL, 0, &n, MEM_COMMIT, PAGE_READWRITE));
    p = NULL; st("NtAllocateVirtualMemory/null_size_pointer", pNtAllocateVirtualMemory(CUR, &p, 0, NULL, MEM_COMMIT, PAGE_READWRITE));

    /* 一段 128 KB 的预留，分别提交、改保护、取消提交，再看每一块的状态 */
    p = NULL; n = 0x20000;
    s = pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_RESERVE, PAGE_READWRITE);
    SAY("NtAllocateVirtualMemory/reserve_128k", "%08lX size=%llx", CODE(s), HEX(n));
    if (s) return;
    region("NtQueryVirtualMemory/reserved", p, p);
    q = (char *)p + 0x1234; n = 0x1000;
    s = pNtAllocateVirtualMemory(CUR, &q, 0, &n, MEM_COMMIT, PAGE_READWRITE);
    SAY("NtAllocateVirtualMemory/commit_unaligned", "%08lX offset=%llx size=%llx", CODE(s), HEX((char *)q - (char *)p), HEX(n));
    region("NtQueryVirtualMemory/committed_middle", (char *)p + 0x1800, p);
    region("NtQueryVirtualMemory/reserved_head", p, p);
    q = (char *)p + 0x1000; n = 1;
    s = pNtProtectVirtualMemory(CUR, &q, &n, PAGE_READONLY, &old);
    SAY("NtProtectVirtualMemory/one_byte", "%08lX offset=%llx size=%llx old=%lx", CODE(s), HEX((char *)q - (char *)p), HEX(n), (unsigned long)old);
    region("NtQueryVirtualMemory/after_protect", (char *)p + 0x1000, p);
    q = p; n = 0x1000; st("NtProtectVirtualMemory/not_committed", pNtProtectVirtualMemory(CUR, &q, &n, PAGE_READONLY, &old));
    q = (char *)p + 0x1000; n = 0x1000; st("NtProtectVirtualMemory/bad_protect", pNtProtectVirtualMemory(CUR, &q, &n, 0, &old));
    q = (char *)p + 0x1000; n = 0x1000; st("NtProtectVirtualMemory/null_old", pNtProtectVirtualMemory(CUR, &q, &n, PAGE_READWRITE, NULL));
    q = (char *)p + 0x1000; n = 0; st("NtProtectVirtualMemory/zero_size", pNtProtectVirtualMemory(CUR, &q, &n, PAGE_READWRITE, &old));
    q = (char *)p + 0x1000; n = 0x1000;
    s = pNtFreeVirtualMemory(CUR, &q, &n, MEM_DECOMMIT);
    SAY("NtFreeVirtualMemory/decommit", "%08lX size=%llx", CODE(s), HEX(n));
    region("NtQueryVirtualMemory/after_decommit", (char *)p + 0x1000, p);
    q = (char *)p + 0x1000; n = 0; st("NtFreeVirtualMemory/release_from_middle", pNtFreeVirtualMemory(CUR, &q, &n, MEM_RELEASE));
    q = p; n = 0x40000; st("NtFreeVirtualMemory/release_too_big", pNtFreeVirtualMemory(CUR, &q, &n, MEM_RELEASE));
    q = p; n = 0; st("NtFreeVirtualMemory/no_type", pNtFreeVirtualMemory(CUR, &q, &n, 0));
    q = p; n = 0; st("NtFreeVirtualMemory/both_types", pNtFreeVirtualMemory(CUR, &q, &n, MEM_DECOMMIT | MEM_RELEASE));
    q = p; n = 0x10000;
    s = pNtFreeVirtualMemory(CUR, &q, &n, MEM_RELEASE);
    SAY("NtFreeVirtualMemory/release_first_half", "%08lX size=%llx", CODE(s), HEX(n));
    region("NtQueryVirtualMemory/second_half", (char *)p + 0x10000, p);
    q = (char *)p + 0x10000; n = 0; pNtFreeVirtualMemory(CUR, &q, &n, MEM_RELEASE);
    st("NtQueryVirtualMemory/short_buffer", pNtQueryVirtualMemory(CUR, p, 0, &mi, sizeof(mi) - 1, NULL));
    st("NtQueryVirtualMemory/kernel_address", pNtQueryVirtualMemory(CUR, (void *)(LONG_PTR)-65536, 0, &mi, sizeof(mi), NULL));

    q_memory_addresses();
    q_memory_commit();
    q_memory_release();
    q_memory_protect();
    q_memory_query();
    q_memory_zero_bits();
    q_memory_handles();
    q_memory_more();
    q_memory_shared_page();
}
