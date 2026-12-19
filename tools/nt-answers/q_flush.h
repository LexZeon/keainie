/* SPDX-License-Identifier: MIT
 * T-280。只在 probe.c 整卷 q_share() 之后问。借 q_shm.h 的 shm_new 和 q_section.h 的 make_section。
 * 公开文档 ZwFlushVirtualMemory、IO_STATUS_BLOCK、ZwMapViewOfSection、ZwUnmapViewOfSection。
 * 每题一个 32 KiB 文件和一个同样大的 section。view 是映射的长度，start 和 bytes 是给刷新的范围。
 * 信息用十六进制（和 shm_file 一样），回写的视图内偏移和长度用十进制。绝不打印地址。 */
/* flush_null_io：写过、不给 IO_STATUS_BLOCK；flush_kernel32：写过、经 kernel32 的 FlushViewOfFile（v5-23，Wine 的 kernelbase 第 4 个参数给 0） */
enum flush_kind { flush_gone, flush_ro, flush_clean, flush_dirty, flush_null_io, flush_kernel32 };
struct flush_case {
    const char *id;
    const WCHAR *leaf;
    enum flush_kind kind;
    SIZE_T view, start, bytes;
};

static const struct flush_case flush_cases[] = {
    { "NtFlushVirtualMemory/flush_unmapped",    L"fm01.dat", flush_gone,  0x8000, 0,      0x8000 },
    { "NtFlushVirtualMemory/flush_readonly",    L"fm02.dat", flush_ro,    0x8000, 0,      0x8000 },
    { "NtFlushVirtualMemory/flush_unwritten",   L"fm03.dat", flush_clean, 0x8000, 0,      0x8000 },
    { "NtFlushVirtualMemory/flush_whole",       L"fm04.dat", flush_dirty, 0x8000, 0,      0x8000 },
    { "NtFlushVirtualMemory/flush_part",        L"fm05.dat", flush_dirty, 0x8000, 0x2000, 0x1000 },
    { "NtFlushVirtualMemory/flush_two_bytes",   L"fm06.dat", flush_dirty, 0x8000, 0x1fff, 2      },
    { "NtFlushVirtualMemory/flush_short_view",  L"fm07.dat", flush_dirty, 0x4000, 0,      0x4000 },
    { "NtFlushVirtualMemory/flush_zero",        L"fm08.dat", flush_dirty, 0x8000, 0,      0      },
    { "NtFlushVirtualMemory/flush_zero_inside", L"fm09.dat", flush_dirty, 0x8000, 0x2000, 0      },
    { "NtFlushVirtualMemory/flush_zero_short",  L"fm10.dat", flush_dirty, 0x4000, 0x1000, 0      },
    { "NtFlushVirtualMemory/flush_null_io",     L"fm11.dat", flush_null_io, 0x8000, 0x2000, 0x1000 },
    { "NtFlushVirtualMemory/flush_kernel32",    L"fm12.dat", flush_kernel32, 0x8000, 0x2000, 0x1000 },
};

typedef NTS (NTAPI *flush_proc_t)(HANDLE, void **, SIZE_T *, IOSB *);

static void flush_one(const struct flush_case *c, flush_proc_t proc)
{
    WCHAR path[MAX_PATH * 3]; HANDLE file, section = NULL;
    void *base = NULL, *addr; ULONG_PTR origin, off; NTS s; IOSB io;
    SIZE_T view_size = c->view, size = c->bytes;
    ULONG protect = c->kind == flush_ro ? PAGE_READONLY : PAGE_READWRITE;
    if (!proc) { SAY(c->id, "missing"); return; }
    file = shm_new(path, c->leaf, shm_length);
    if (file == INVALID_HANDLE_VALUE) { SAY(c->id, "setup=file"); return; }
    s = make_section(&section, SECTION_MAP_READ | SECTION_MAP_WRITE, shm_length, PAGE_READWRITE, SEC_COMMIT, file);
    if (s < 0 || !section) {
        SAY(c->id, "setup=section status=%08lX", CODE(s));
        section = NULL;
        goto done;
    }
    s = pNtMapViewOfSection(section, CUR, &base, 0, 0, NULL, &view_size, 2, 0, protect);
    if (s < 0 || !base) {
        SAY(c->id, "setup=map status=%08lX", CODE(s));
        base = NULL;
        goto done;
    }
    if (view_size != c->view || c->start >= view_size || size > view_size - c->start) {
        SAY(c->id, "setup=range view=%llu", HEX(view_size));
        goto done;
    }
    origin = (ULONG_PTR)base;
    if (c->kind == flush_dirty || c->kind == flush_null_io || c->kind == flush_kernel32) {
        volatile BYTE *v = (volatile BYTE *)base;
        v[c->start] = 0x39;
        if (size == 2) v[c->start + 1] = 0x6c;
    }
    if (c->kind == flush_gone) {
        s = pNtUnmapViewOfSection(CUR, base);
        if (s < 0) { SAY(c->id, "setup=unmap status=%08lX", CODE(s)); goto done; }
        base = NULL; /* 不再访问原视图。在再次分配之前立即提问。 */
    }
    addr = (void *)(origin + c->start);
    if (c->kind == flush_kernel32) {
        BOOL ok;
        SetLastError(0);
        ok = FlushViewOfFile(addr, size);
        SAY(c->id, "ok=%d error=%lu", ok ? 1 : 0, (unsigned long)GetLastError());
        goto done;
    }
    io.u.Status = (NTS)0xa5a5a5a5;
    io.Information = 0xa5a5;
    s = proc(CUR, &addr, &size, c->kind == flush_null_io ? NULL : &io);
    off = (ULONG_PTR)addr - origin;
    SAY(c->id, "%08lX io=%08lX info=%llx offset=%lld size=%llu",
        CODE(s), CODE(io.u.Status), HEX(io.Information), off < view_size ? (long long)off : -1LL, HEX(size));
done:
    if (base) pNtUnmapViewOfSection(CUR, base);
    if (section) pNtClose(section);
    CloseHandle(file);
    DeleteFileW(path);
}

static void q_flush(void)
{
    flush_proc_t proc = (void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtFlushVirtualMemory");
    unsigned i;
    for (i = 0; i < sizeof(flush_cases) / sizeof(flush_cases[0]); ++i)
        flush_one(&flush_cases[i], proc);
}
