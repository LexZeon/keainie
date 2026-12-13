/* SPDX-License-Identifier: MIT
 * section 的题：建、映射、取消映射、查询。两边共用这一份：probe.c（整卷）和 single.c（单题，见 ADR 0130）。
 * 映射 exe、dll（SEC_IMAGE）的在 q_image.h 里。
 * 常量照文档「CreateFileMapping」「File-Mapping Security and Access Rights」「NtCreateSection」「NtMapViewOfSection」。 */
typedef struct { void *BaseAddress; ULONG AllocationAttributes; LARGE_INTEGER MaximumSize; } SECTION_BASIC;

static const ULONG view_kinds[] = { PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY };
static const char *const view_names[] = { "noaccess", "readonly", "readwrite", "writecopy", "execute", "execute_read", "execute_readwrite", "execute_writecopy" };
static const char *name(const char *first, const char *second)
{
    static char both[80]; unsigned k = 0;
    while (*first) both[k++] = *first++;
    while (*second) both[k++] = *second++;
    both[k] = 0;
    return both;
}

static NTS make_section(HANDLE *h, ULONG access, LONGLONG bytes, ULONG protect, ULONG attributes, HANDLE file)
{
    LARGE_INTEGER size; size.QuadPart = bytes; *h = NULL;
    return pNtCreateSection(h, access, NULL, bytes ? &size : NULL, protect, attributes, file);
}
static NTS map(HANDLE h, void **at, SIZE_T *n, ULONG protect) { return pNtMapViewOfSection(h, CUR, at, 0, 0, NULL, n, 1, 0, protect); }
static char *view(HANDLE h, ULONG protect) { void *p = NULL; SIZE_T n = 0; return map(h, &p, &n, protect) ? NULL : p; }
/* 八种保护各映射一次，把状态排成一行 */
static void every_view(const char *id, HANDLE h)
{
    ULONG s[8]; unsigned i;
    for (i = 0; i < 8; i++) {
        void *p = NULL; SIZE_T n = 0;
        s[i] = (ULONG)map(h, &p, &n, view_kinds[i]);
        if (!s[i]) pNtUnmapViewOfSection(CUR, p);
    }
    SAY(id, "%08lX %08lX %08lX %08lX %08lX %08lX %08lX %08lX", CODE(s[0]), CODE(s[1]), CODE(s[2]), CODE(s[3]), CODE(s[4]), CODE(s[5]), CODE(s[6]), CODE(s[7]));
}
static void every_protect(const char *id, char *p)
{
    ULONG s[8], old; unsigned i;
    for (i = 0; i < 8; i++) { void *at = p; SIZE_T n = 0x1000; s[i] = (ULONG)pNtProtectVirtualMemory(CUR, &at, &n, view_kinds[i], &old); }
    SAY(id, "%08lX %08lX %08lX %08lX %08lX %08lX %08lX %08lX", CODE(s[0]), CODE(s[1]), CODE(s[2]), CODE(s[3]), CODE(s[4]), CODE(s[5]), CODE(s[6]), CODE(s[7]));
}

static void q_section(void)
{
    HANDLE h = NULL, ro = NULL; LARGE_INTEGER size, off; void *p = NULL, *q = NULL; SIZE_T n = 0; NTS s;

    size.QuadPart = 0; st("NtCreateSection/zero_size", pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, NULL));
    st("NtCreateSection/no_size", pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, NULL, PAGE_READWRITE, SEC_COMMIT, NULL));
    size.QuadPart = 0x1001; st("NtCreateSection/no_attributes", pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, 0, NULL));
    size.QuadPart = 0x1001; st("NtCreateSection/bad_protect", pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, &size, 0, SEC_COMMIT, NULL));
    size.QuadPart = 0x1001; s = pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, NULL);
    st("NtCreateSection/pagefile", s);
    if (s) return;
    s = pNtMapViewOfSection(h, CUR, &p, 0, 0, NULL, &n, 1, 0, PAGE_READWRITE);
    SAY("NtMapViewOfSection/whole", "%08lX size=%llx align64k=%d", CODE(s), HEX(n), !((ULONG_PTR)p & 0xffff));
    region("NtQueryVirtualMemory/mapped", p, p);
    n = 0; s = pNtMapViewOfSection(h, CUR, &q, 0, 0, NULL, &n, 1, 0, PAGE_READONLY);
    if (!s) { *(volatile char *)p = 42; SAY("NtMapViewOfSection/two_views_share", "%d", *(volatile char *)q); }
    region("NtQueryVirtualMemory/mapped_readonly", q, q);
    st("NtUnmapViewOfSection/from_middle", pNtUnmapViewOfSection(CUR, (char *)q + 0x10));
    st("NtUnmapViewOfSection/twice", pNtUnmapViewOfSection(CUR, q));
    q = NULL; n = 0; off.QuadPart = 0x1000; st("NtMapViewOfSection/offset_not_64k", pNtMapViewOfSection(h, CUR, &q, 0, 0, &off, &n, 1, 0, PAGE_READWRITE));
    q = NULL; n = 0x10000; st("NtMapViewOfSection/too_big", pNtMapViewOfSection(h, CUR, &q, 0, 0, NULL, &n, 1, 0, PAGE_READWRITE));
    q = NULL; n = 0; st("NtMapViewOfSection/bad_inherit", pNtMapViewOfSection(h, CUR, &q, 0, 0, NULL, &n, 0, 0, PAGE_READWRITE));
    size.QuadPart = 0x1000;
    if (!pNtCreateSection(&ro, SECTION_ALL_ACCESS, NULL, &size, PAGE_READONLY, SEC_COMMIT, NULL)) {
        q = NULL; n = 0; st("NtMapViewOfSection/write_view_of_readonly", pNtMapViewOfSection(ro, CUR, &q, 0, 0, NULL, &n, 1, 0, PAGE_READWRITE));
        pNtClose(ro);
    }
    pNtUnmapViewOfSection(CUR, p);
    pNtClose(h);
    q = NULL; n = 0; st("NtMapViewOfSection/closed_section", pNtMapViewOfSection(h, CUR, &q, 0, 0, NULL, &n, 1, 0, PAGE_READWRITE));
}

/* 建：内存的 */
static void q_section_create(void)
{
    static const ULONG odd[] = { PAGE_READWRITE | PAGE_GUARD, PAGE_READWRITE | PAGE_NOCACHE, PAGE_READWRITE | PAGE_WRITECOMBINE, PAGE_READONLY | PAGE_READWRITE };
    HANDLE h; ULONG s[8]; unsigned i; LARGE_INTEGER size;

    for (i = 0; i < 8; i++) { s[i] = (ULONG)make_section(&h, SECTION_ALL_ACCESS, 0x1000, view_kinds[i], SEC_COMMIT, NULL); if (!s[i]) pNtClose(h); }
    SAY("NtCreateSection/every_protect", "%08lX %08lX %08lX %08lX %08lX %08lX %08lX %08lX", CODE(s[0]), CODE(s[1]), CODE(s[2]), CODE(s[3]), CODE(s[4]), CODE(s[5]), CODE(s[6]), CODE(s[7]));
    for (i = 0; i < 4; i++) { s[i] = (ULONG)make_section(&h, SECTION_ALL_ACCESS, 0x1000, odd[i], SEC_COMMIT, NULL); if (!s[i]) pNtClose(h); }
    SAY("NtCreateSection/guard_nocache_writecombine_two", "%08lX %08lX %08lX %08lX", CODE(s[0]), CODE(s[1]), CODE(s[2]), CODE(s[3]));
    st("NtCreateSection/reserve_and_commit", make_section(&h, SECTION_ALL_ACCESS, 0x1000, PAGE_READWRITE, SEC_RESERVE | SEC_COMMIT, NULL)); if (h) pNtClose(h);
    st("NtCreateSection/unknown_attribute", make_section(&h, SECTION_ALL_ACCESS, 0x1000, PAGE_READWRITE, SEC_COMMIT | 0x1000, NULL)); if (h) pNtClose(h);
    st("NtCreateSection/sec_image_without_file", make_section(&h, SECTION_ALL_ACCESS, 0x1000, PAGE_READONLY, SEC_IMAGE, NULL)); if (h) pNtClose(h);
    st("NtCreateSection/negative_size", make_section(&h, SECTION_ALL_ACCESS, -0x1000, PAGE_READWRITE, SEC_COMMIT, NULL)); if (h) pNtClose(h);
    size.QuadPart = 0x1000; st("NtCreateSection/null_handle_pointer", pNtCreateSection(NULL, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, NULL));
}

/* 建：文件的 */
static void q_section_file(void)
{
    static const ULONG file_access[] = { GENERIC_READ, GENERIC_WRITE, GENERIC_READ | GENERIC_WRITE, GENERIC_READ | GENERIC_EXECUTE, GENERIC_READ | GENERIC_WRITE | GENERIC_EXECUTE };
    static const char *const access_names[] = { "read", "write", "read_write", "read_execute", "all" };
    HANDLE f, h, pipe, event; unsigned i, k; ULONG s[8]; char *p, *q, *c; NTS r; IOSB io; LARGE_INTEGER at; void *v; SIZE_T n;

    set_file("abcde");
    for (k = 0; k < 5; k++) {
        f = open_file(file_access[k], 1);
        for (i = 0; i < 8; i++) { s[i] = (ULONG)make_section(&h, SECTION_ALL_ACCESS, 0, view_kinds[i], SEC_COMMIT, f); if (!s[i]) pNtClose(h); }
        SAY(name("NtCreateSection/file_", access_names[k]), "%08lX %08lX %08lX %08lX %08lX %08lX %08lX %08lX", CODE(s[0]), CODE(s[1]), CODE(s[2]), CODE(s[3]), CODE(s[4]), CODE(s[5]), CODE(s[6]), CODE(s[7]));
        pNtClose(f);
    }
    /* 大小：不给、比文件小、比文件大 */
    f = open_file(GENERIC_READ | GENERIC_WRITE, 1);
    st("NtCreateSection/file_too_big_readonly", make_section(&h, SECTION_ALL_ACCESS, 9, PAGE_READONLY, SEC_COMMIT, f)); if (h) pNtClose(h);
    st("NtCreateSection/file_too_big_writecopy", make_section(&h, SECTION_ALL_ACCESS, 9, PAGE_WRITECOPY, SEC_COMMIT, f)); if (h) pNtClose(h);
    st("NtCreateSection/file_reserve", make_section(&h, SECTION_ALL_ACCESS, 0, PAGE_READWRITE, SEC_RESERVE, f)); if (h) pNtClose(h);
    r = make_section(&h, SECTION_ALL_ACCESS, 9, PAGE_READWRITE, SEC_COMMIT, f);
    SAY("NtCreateSection/file_grows", "%08lX file=%s", CODE(r), file_text());
    pNtClose(h);
    r = make_section(&h, SECTION_ALL_ACCESS, 2, PAGE_READWRITE, SEC_COMMIT, f);
    p = view(h, PAGE_READWRITE);
    SAY("NtCreateSection/file_smaller", "%08lX seen=%d file=%s", CODE(r), p ? p[4] : -1, file_text());
    if (p) pNtUnmapViewOfSection(CUR, p);
    pNtClose(h);
    /* 同一个文件：视图、普通的写、写时复制互相看不看得见 */
    make_section(&h, SECTION_ALL_ACCESS, 0, PAGE_READWRITE, SEC_COMMIT, f);
    p = view(h, PAGE_READWRITE); c = view(h, PAGE_WRITECOPY);
    v = NULL; n = 0; r = map(h, &v, &n, PAGE_READONLY); q = v;
    if (!p || !c || r) { st("NtMapViewOfSection/file_view", r ? r : -1); return; }
    SAY("NtMapViewOfSection/file_view", "%08lX size=%llx first=%c after=%d last=%d", CODE(r), HEX(n), q[0], q[9], q[0xfff]);
    region("NtQueryVirtualMemory/mapped_file", q, q);
    region("NtQueryVirtualMemory/mapped_writecopy", c, c);
    *(volatile char *)p = 'X';
    SAY("NtMapViewOfSection/file_view_writes_through", "readonly=%c copy=%c file=%s", *(volatile char *)q, *(volatile char *)c, file_text());
    at.QuadPart = 1; pNtWriteFile(f, NULL, NULL, NULL, &io, "YZ", 2, &at, NULL);
    SAY("NtMapViewOfSection/file_write_shows_in_view", "%c%c", *(volatile char *)(q + 1), *(volatile char *)(q + 2));
    *(volatile char *)c = 'C';
    SAY("NtMapViewOfSection/writecopy_is_private", "copy=%c%c readonly=%c file=%s", *(volatile char *)c, *(volatile char *)(c + 1), *(volatile char *)q, file_text());
    /* 句柄都关了，视图还在 */
    pNtClose(h); pNtClose(f);
    *(volatile char *)(p + 3) = 'D';
    SAY("NtMapViewOfSection/outlives_handles", "%c file=%s", *(volatile char *)(q + 3), file_text());
    pNtUnmapViewOfSection(CUR, p); pNtUnmapViewOfSection(CUR, q); pNtUnmapViewOfSection(CUR, c);

    set_file("");
    f = open_file(GENERIC_READ | GENERIC_WRITE, 1);
    st("NtCreateSection/file_empty", make_section(&h, SECTION_ALL_ACCESS, 0, PAGE_READWRITE, SEC_COMMIT, f)); if (h) pNtClose(h);
    r = make_section(&h, SECTION_ALL_ACCESS, 3, PAGE_READWRITE, SEC_COMMIT, f);
    SAY("NtCreateSection/file_empty_with_size", "%08lX file=%s", CODE(r), file_text()); if (h) pNtClose(h);
    pNtClose(f);
    st("NtCreateSection/file_closed", make_section(&h, SECTION_ALL_ACCESS, 0, PAGE_READONLY, SEC_COMMIT, f));
    event = new_handle(); st("NtCreateSection/file_is_an_event", make_section(&h, SECTION_ALL_ACCESS, 0, PAGE_READONLY, SEC_COMMIT, event)); pNtClose(event);
    pipe = open_pipe(); st("NtCreateSection/file_is_a_pipe", make_section(&h, SECTION_ALL_ACCESS, 0x1000, PAGE_READWRITE, SEC_COMMIT, pipe)); pNtClose(pipe); pNtClose(pipe_reader());
}

/* 映射：保护和权限怎么搭配；放在哪、多大 */
static void q_section_map(void)
{
    static const ULONG rights[] = { SECTION_MAP_READ, SECTION_MAP_WRITE, SECTION_MAP_EXECUTE, SECTION_MAP_READ | SECTION_MAP_WRITE, SECTION_QUERY };
    static const char *const right_names[] = { "read", "write", "execute", "read_write", "query" };
    static const ULONG types[] = { MEM_TOP_DOWN, MEM_COMMIT, MEM_RESERVE, 0x4 };
    HANDLE h, event; unsigned i; void *p, *q; SIZE_T n; NTS s; LARGE_INTEGER off; ULONG r[4];

    for (i = 1; i < 8; i++) {
        if (make_section(&h, SECTION_ALL_ACCESS, 0x1000, view_kinds[i], SEC_COMMIT, NULL)) continue;
        every_view(name("NtMapViewOfSection/of_", view_names[i]), h); pNtClose(h);
    }
    for (i = 0; i < 5; i++) {
        if (make_section(&h, rights[i], 0x1000, PAGE_EXECUTE_READWRITE, SEC_COMMIT, NULL)) continue;
        every_view(name("NtMapViewOfSection/handle_", right_names[i]), h); pNtClose(h);
    }

    make_section(&h, SECTION_ALL_ACCESS, 0x21001, PAGE_READWRITE, SEC_COMMIT, NULL);
    p = NULL; n = 1; s = map(h, &p, &n, PAGE_READWRITE); SAY("NtMapViewOfSection/one_byte", "%08lX size=%llx", CODE(s), HEX(n)); pNtUnmapViewOfSection(CUR, p);
    p = NULL; n = 0; off.QuadPart = 0x10000; s = pNtMapViewOfSection(h, CUR, &p, 0, 0, &off, &n, 1, 0, PAGE_READWRITE);
    SAY("NtMapViewOfSection/rest_from_offset", "%08lX size=%llx offset=%llx", CODE(s), HEX(n), HEX(off.QuadPart));
    q = NULL; n = 0; map(h, &q, &n, PAGE_READWRITE);
    ((char *)q)[0x10000] = 9; SAY("NtMapViewOfSection/offset_is_the_right_place", "%d", *(volatile char *)p);
    pNtUnmapViewOfSection(CUR, p); pNtUnmapViewOfSection(CUR, q);
    p = NULL; n = 0x22000; st("NtMapViewOfSection/up_to_the_last_page", s = map(h, &p, &n, PAGE_READWRITE)); if (!s) pNtUnmapViewOfSection(CUR, p);
    p = NULL; n = 0x22001; s = map(h, &p, &n, PAGE_READWRITE); SAY("NtMapViewOfSection/one_byte_too_big", "%08lX at=%d size=%llx", CODE(s), p != NULL, HEX(n));
    p = NULL; n = 0; off.QuadPart = 0x30000; st("NtMapViewOfSection/offset_past_the_end", pNtMapViewOfSection(h, CUR, &p, 0, 0, &off, &n, 1, 0, PAGE_READWRITE));
    p = NULL; n = 0x12001; off.QuadPart = 0x10000; st("NtMapViewOfSection/offset_and_size_past_the_end", pNtMapViewOfSection(h, CUR, &p, 0, 0, &off, &n, 1, 0, PAGE_READWRITE));
    p = NULL; n = 0; off.QuadPart = -0x10000; st("NtMapViewOfSection/negative_offset", pNtMapViewOfSection(h, CUR, &p, 0, 0, &off, &n, 1, 0, PAGE_READWRITE));
    q = take(0x100000, MEM_RESERVE);
    p = (char *)q + 0x10000; n = 0; st("NtMapViewOfSection/taken_address", map(h, &p, &n, PAGE_READWRITE));
    give(q);
    p = (char *)q + 0x11000; n = 0; st("NtMapViewOfSection/address_not_64k", map(h, &p, &n, PAGE_READWRITE));
    p = (char *)q + 0x10000; n = 0; s = map(h, &p, &n, PAGE_READWRITE); SAY("NtMapViewOfSection/address", "%08lX offset=%llx", CODE(s), HEX((char *)p - (char *)q)); if (!s) pNtUnmapViewOfSection(CUR, p);
    p = (void *)(LONG_PTR)-65536; n = 0; st("NtMapViewOfSection/kernel_address", map(h, &p, &n, PAGE_READWRITE));
    p = NULL; n = 0; s = pNtMapViewOfSection(h, CUR, &p, 0x7fffffff, 0, NULL, &n, 1, 0, PAGE_READWRITE);
    SAY("NtMapViewOfSection/zero_bits_mask", "%08lX fits=%d", CODE(s), (ULONG_PTR)p <= 0x7fffffff); if (!s) pNtUnmapViewOfSection(CUR, p);
    p = NULL; n = 0; st("NtMapViewOfSection/zero_bits_21", pNtMapViewOfSection(h, CUR, &p, 21, 0, NULL, &n, 1, 0, PAGE_READWRITE));
    for (i = 0; i < 4; i++) { p = NULL; n = 0; r[i] = (ULONG)pNtMapViewOfSection(h, CUR, &p, 0, 0, NULL, &n, 1, types[i], PAGE_READWRITE); if (!r[i]) pNtUnmapViewOfSection(CUR, p); }
    SAY("NtMapViewOfSection/top_down_commit_reserve_unknown", "%08lX %08lX %08lX %08lX", CODE(r[0]), CODE(r[1]), CODE(r[2]), CODE(r[3]));
    p = NULL; n = 0; st("NtMapViewOfSection/no_protect", map(h, &p, &n, 0));
    p = NULL; n = 0; st("NtMapViewOfSection/guard", s = map(h, &p, &n, PAGE_READWRITE | PAGE_GUARD)); if (!s) pNtUnmapViewOfSection(CUR, p);
    p = NULL; n = 0; st("NtMapViewOfSection/view_unmap", s = pNtMapViewOfSection(h, CUR, &p, 0, 0, NULL, &n, 2, 0, PAGE_READWRITE)); if (!s) pNtUnmapViewOfSection(CUR, p);
    n = 0; st("NtMapViewOfSection/null_base_pointer", map(h, NULL, &n, PAGE_READWRITE));
    p = NULL; st("NtMapViewOfSection/null_size_pointer", map(h, &p, NULL, PAGE_READWRITE));
    event = new_handle(); p = NULL; n = 0; st("NtMapViewOfSection/not_a_section", map(event, &p, &n, PAGE_READWRITE)); pNtClose(event);
    pNtClose(h);
}

/* 视图上的别的操作 */
static void q_section_views(void)
{
    HANDLE h, weak = weaker_handle(CUR, PROCESS_QUERY_LIMITED_INFORMATION), strong = weaker_handle(CUR, PROCESS_VM_OPERATION), event = new_handle();
    char *p, *q; void *at; SIZE_T n; ULONG old; NTS s;

    st("NtUnmapViewOfSection/free_memory", (p = take(0x10000, MEM_RESERVE), give(p), pNtUnmapViewOfSection(CUR, p)));
    p = take(0x10000, MEM_RESERVE | MEM_COMMIT); st("NtUnmapViewOfSection/private_memory", pNtUnmapViewOfSection(CUR, p)); give(p);
    st("NtUnmapViewOfSection/null_address", pNtUnmapViewOfSection(CUR, NULL));
    st("NtUnmapViewOfSection/kernel_address", pNtUnmapViewOfSection(CUR, (void *)(LONG_PTR)-65536));

    make_section(&h, SECTION_ALL_ACCESS, 0x3000, PAGE_READWRITE, SEC_COMMIT, NULL);
    at = NULL; n = 0; st("NtMapViewOfSection/process_handle", pNtMapViewOfSection(h, strong, &at, 0, 0, NULL, &n, 1, 0, PAGE_READWRITE)); p = at;
    at = NULL; n = 0; st("NtMapViewOfSection/process_no_access", pNtMapViewOfSection(h, weak, &at, 0, 0, NULL, &n, 1, 0, PAGE_READWRITE));
    at = NULL; n = 0; st("NtMapViewOfSection/not_a_process", pNtMapViewOfSection(h, event, &at, 0, 0, NULL, &n, 1, 0, PAGE_READWRITE));
    st("NtUnmapViewOfSection/no_access", pNtUnmapViewOfSection(weak, p));
    st("NtUnmapViewOfSection/not_a_process", pNtUnmapViewOfSection(event, p));
    st("NtUnmapViewOfSection/bad_handle", pNtUnmapViewOfSection((HANDLE)(ULONG_PTR)0x7ffffff0, p));
    st("NtUnmapViewOfSection/process_handle", pNtUnmapViewOfSection(strong, p));
    pNtClose(event); pNtClose(weak); pNtClose(strong);

    /* 改视图的保护，释放视图 */
    p = view(h, PAGE_READWRITE); every_protect("NtProtectVirtualMemory/view_readwrite", p);
    at = p + 0x1000; n = 0x1000; s = pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READONLY, &old);
    SAY("NtProtectVirtualMemory/view_one_page", "%08lX old=%lx", CODE(s), (unsigned long)old);
    region("NtQueryVirtualMemory/view_one_page_changed", p + 0x1000, p);
    at = p; n = 0; st("NtFreeVirtualMemory/release_view", pNtFreeVirtualMemory(CUR, &at, &n, MEM_RELEASE));
    at = p; n = 0x1000; st("NtFreeVirtualMemory/decommit_view", pNtFreeVirtualMemory(CUR, &at, &n, MEM_DECOMMIT));
    at = p; n = 0x1000; st("NtAllocateVirtualMemory/commit_view", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READONLY));
    region("NtQueryVirtualMemory/after_commit_view", p, p);
    at = p; n = 0x1000; st("NtAllocateVirtualMemory/reset_view", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_RESET, PAGE_READWRITE));
    pNtUnmapViewOfSection(CUR, p);
    p = view(h, PAGE_READONLY); every_protect("NtProtectVirtualMemory/view_readonly", p); pNtUnmapViewOfSection(CUR, p);
    p = view(h, PAGE_WRITECOPY); every_protect("NtProtectVirtualMemory/view_writecopy", p); pNtUnmapViewOfSection(CUR, p);
    pNtClose(h);
    make_section(&h, SECTION_ALL_ACCESS, 0x1000, PAGE_EXECUTE_READWRITE, SEC_COMMIT, NULL);
    p = view(h, PAGE_READWRITE); every_protect("NtProtectVirtualMemory/view_readwrite_of_execute", p); pNtUnmapViewOfSection(CUR, p);
    p = view(h, PAGE_EXECUTE_READWRITE); every_protect("NtProtectVirtualMemory/view_execute_readwrite", p); pNtUnmapViewOfSection(CUR, p);
    p = view(h, PAGE_EXECUTE_READ); every_protect("NtProtectVirtualMemory/view_execute_read", p); pNtUnmapViewOfSection(CUR, p);
    pNtClose(h);

    /* 先预留的 section：在一个视图里提交，另一个视图也看得到 */
    make_section(&h, SECTION_ALL_ACCESS, 0x20000, PAGE_READWRITE, SEC_RESERVE, NULL);
    p = view(h, PAGE_READWRITE); q = view(h, PAGE_READONLY);
    if (!p || !q) { st("NtMapViewOfSection/reserve_view", -1); return; }
    region("NtQueryVirtualMemory/reserve_view", p, p);
    at = p + 0x1000; n = 0x2000; s = pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE);
    if (!s) p[0x1000] = 5;
    SAY("NtAllocateVirtualMemory/commit_reserve_view", "%08lX other=%d", CODE(s), s ? -1 : *(volatile char *)(q + 0x1000));
    region("NtQueryVirtualMemory/reserve_view_committed", p + 0x1000, p);
    region("NtQueryVirtualMemory/reserve_other_view", q + 0x1000, q);
    region("NtQueryVirtualMemory/reserve_other_view_rest", q + 0x3000, q);
    at = p + 0x1000; n = 0x1000; st("NtFreeVirtualMemory/decommit_reserve_view", pNtFreeVirtualMemory(CUR, &at, &n, MEM_DECOMMIT));
    pNtUnmapViewOfSection(CUR, p); pNtUnmapViewOfSection(CUR, q);
    at = NULL; n = 0; s = pNtMapViewOfSection(h, CUR, &at, 0, 0x5000, NULL, &n, 1, 0, PAGE_READWRITE);
    st("NtMapViewOfSection/commit_size", s);
    if (!s) { region("NtQueryVirtualMemory/reserve_view_with_commit_size", at, at); region("NtQueryVirtualMemory/reserve_new_view", (char *)at + 0x1000, at); pNtUnmapViewOfSection(CUR, at); }
    pNtClose(h);
}

/* 写时复制的页：写过以后算什么保护，再改保护会怎样 */
static void q_section_copy(void)
{
    static const ULONG generic[] = { GENERIC_READ, GENERIC_WRITE, GENERIC_EXECUTE, GENERIC_ALL, MAXIMUM_ALLOWED };
    static const char *const generic_names[] = { "read", "write", "execute", "all", "maximum" };
    HANDLE h; char *p, *q; void *at; SIZE_T n, need; ULONG old, r[5]; unsigned i; NTS s; BYTE buf[32];

    make_section(&h, SECTION_ALL_ACCESS, 0x3000, PAGE_EXECUTE_READWRITE, SEC_COMMIT, NULL);
    p = view(h, PAGE_WRITECOPY); q = view(h, PAGE_READWRITE);
    q[0x1000] = 1; *(volatile char *)(p + 0x1000) = 2;
    region("NtQueryVirtualMemory/writecopy_first_page", p, p);
    region("NtQueryVirtualMemory/writecopy_after_write", p + 0x1000, p);
    at = p + 0x1000; n = 0x1000; old = 0; s = pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READONLY, &old);
    SAY("NtProtectVirtualMemory/written_copy_to_readonly", "%08lX old=%lx", CODE(s), (unsigned long)old);
    at = p + 0x1000; n = 0x1000; st("NtProtectVirtualMemory/written_copy_to_readwrite", pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READWRITE, &old));
    at = p + 0x1000; n = 0x1000; s = pNtProtectVirtualMemory(CUR, &at, &n, PAGE_WRITECOPY, &old);
    SAY("NtProtectVirtualMemory/written_copy_to_writecopy", "%08lX mine=%d other=%d", CODE(s), *(volatile char *)(p + 0x1000), *(volatile char *)(q + 0x1000));
    region("NtQueryVirtualMemory/written_copy_to_writecopy", p + 0x1000, p);
    /* 共享的视图中途改成写时复制，写过，再改回来 */
    at = q; n = 0x1000; pNtProtectVirtualMemory(CUR, &at, &n, PAGE_WRITECOPY, &old);
    at = q; n = 0x1000; pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READWRITE, &old);
    *(volatile char *)q = 3; SAY("NtProtectVirtualMemory/writecopy_and_back_unwritten", "shared=%d", *(volatile char *)p);
    at = q; n = 0x1000; pNtProtectVirtualMemory(CUR, &at, &n, PAGE_WRITECOPY, &old);
    *(volatile char *)q = 4;
    at = q; n = 0x1000; old = 0; s = pNtProtectVirtualMemory(CUR, &at, &n, PAGE_READWRITE, &old);
    *(volatile char *)q = 5; SAY("NtProtectVirtualMemory/writecopy_and_back_written", "%08lX old=%lx shared=%d", CODE(s), (unsigned long)old, *(volatile char *)p);
    pNtUnmapViewOfSection(CUR, p); pNtUnmapViewOfSection(CUR, q);
    p = view(h, PAGE_EXECUTE_WRITECOPY); *(volatile char *)p = 6; region("NtQueryVirtualMemory/execute_writecopy_after_write", p, p); pNtUnmapViewOfSection(CUR, p);
    p = view(h, PAGE_READWRITE | PAGE_GUARD); if (p) { region("NtQueryVirtualMemory/guard_view", p, p); pNtUnmapViewOfSection(CUR, p); }
    /* 系统替程序写，也一样会复制 */
    p = view(h, PAGE_WRITECOPY); q = view(h, PAGE_READONLY);
    need = 0; s = pNtQuerySection(h, 0, p + 0x2000, sizeof(SECTION_BASIC), &need);
    SAY("NtQuerySection/into_writecopy", "%08lX mine=%d other=%d", CODE(s), p[0x2000 + sizeof(void *) + 3], *(volatile char *)(q + 0x2000 + sizeof(void *) + 3));
    st("NtQuerySection/into_readonly", pNtQuerySection(h, 0, q, sizeof(SECTION_BASIC), &need));
    pNtUnmapViewOfSection(CUR, p); pNtUnmapViewOfSection(CUR, q);
    p = view(h, PAGE_READONLY); at = p; n = 0x1000; st("NtAllocateVirtualMemory/commit_view_too_much", pNtAllocateVirtualMemory(CUR, &at, 0, &n, MEM_COMMIT, PAGE_READWRITE)); pNtUnmapViewOfSection(CUR, p);
    pNtClose(h);

    for (i = 0; i < 5; i++) {
        if ((s = make_section(&h, generic[i], 0x1000, PAGE_EXECUTE_READWRITE, SEC_COMMIT, NULL))) { st(name("NtMapViewOfSection/generic_", generic_names[i]), s); r[i] = (ULONG)s; continue; }
        every_view(name("NtMapViewOfSection/generic_", generic_names[i]), h);
        r[i] = (ULONG)pNtQuerySection(h, 0, buf, sizeof(SECTION_BASIC), &need); pNtClose(h);
    }
    SAY("NtQuerySection/generic_rights", "%08lX %08lX %08lX %08lX %08lX", CODE(r[0]), CODE(r[1]), CODE(r[2]), CODE(r[3]), CODE(r[4]));
}

static void section_basic(const char *id, HANDLE h)
{
    SECTION_BASIC b; SIZE_T need = 0; NTS s;
    b.BaseAddress = (void *)(LONG_PTR)-1; b.AllocationAttributes = 0xcccccccc; b.MaximumSize.QuadPart = -1;
    s = pNtQuerySection(h, 0, &b, sizeof(b), &need);
    if (s) { st(id, s); return; }
    SAY(id, "%08lX need_all=%d base=%llx attributes=%lx size=%llx", CODE(s), need == sizeof(b), HEX((ULONG_PTR)b.BaseAddress), (unsigned long)b.AllocationAttributes, HEX(b.MaximumSize.QuadPart));
}

static void q_query_section(void)
{
    HANDLE h = NULL, f; LARGE_INTEGER size; BYTE buf[64]; SIZE_T need; NTS s;

    size.QuadPart = 0x1001;
    if (pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, NULL)) return;
    section_basic("NtQuerySection/commit", h);
    /* 大小不对时 need 写什么不看：32 位的真 Windows 给的是 fffffff8 这种没有意义的数，下面起始地址那两题也一样 */
    st("NtQuerySection/basic_short", pNtQuerySection(h, 0, buf, sizeof(SECTION_BASIC) - 1, &need));
    need = 0; s = pNtQuerySection(h, 0, buf, sizeof(SECTION_BASIC) + 8, &need);
    SAY("NtQuerySection/basic_long", "%08lX need_all=%d", CODE(s), need == sizeof(SECTION_BASIC));
    st("NtQuerySection/null_need", pNtQuerySection(h, 0, buf, sizeof(SECTION_BASIC), NULL));
    st("NtQuerySection/null_buffer", pNtQuerySection(h, 0, NULL, sizeof(SECTION_BASIC), &need));
    st("NtQuerySection/bad_class", pNtQuerySection(h, 0x7fff, buf, sizeof(buf), &need));
    st("NtQuerySection/image_info_of_data_section", pNtQuerySection(h, 1, buf, sizeof(buf), &need));
    pNtClose(h);
    st("NtQuerySection/closed", pNtQuerySection(h, 0, buf, sizeof(SECTION_BASIC), &need));
    h = new_handle(); st("NtQuerySection/not_a_section", pNtQuerySection(h, 0, buf, sizeof(SECTION_BASIC), &need)); pNtClose(h);
    if (!pNtCreateSection(&h, SECTION_MAP_READ, NULL, &size, PAGE_READWRITE, SEC_COMMIT, NULL)) {
        st("NtQuerySection/no_query_access", pNtQuerySection(h, 0, buf, sizeof(SECTION_BASIC), &need)); pNtClose(h);
    }
    if (!pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_RESERVE, NULL)) { section_basic("NtQuerySection/reserve", h); pNtClose(h); }
    set_file("a file of thirty-three characters");
    f = open_file(GENERIC_READ | GENERIC_WRITE, 1);
    if (!pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, NULL, PAGE_READWRITE, SEC_COMMIT, f)) { section_basic("NtQuerySection/file", h); pNtClose(h); }
    size.QuadPart = 5;
    if (!pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, f)) { section_basic("NtQuerySection/file_smaller", h); pNtClose(h); }
    size.QuadPart = 0x2345;
    if (!pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, f)) { section_basic("NtQuerySection/file_grown", h); pNtClose(h); }
    pNtClose(f);
}

/* 四种调用一起答，中间也考了几道虚拟内存的 */
static void q_sections(void)
{
    q_section(); q_section_create(); q_section_file(); q_section_map(); q_section_views(); q_section_copy(); q_query_section();
}
