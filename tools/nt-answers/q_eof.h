/* SPDX-License-Identifier: MIT
 * 改文件尾、分配大小（ADR 0243，SQLite 的 WAL 停在这里：SetEndOfFile 走 NtSetInformationFile 第 20 类）。
 * 文档「NtSetInformationFile」「FILE_END_OF_FILE_INFORMATION」「FILE_ALLOCATION_INFORMATION」「SetEndOfFile」
 * （比现在短就截掉，比现在长就补，补的部分读出来是 0；文件有映射的视图时不许截到视图以内）。
 * 只在整卷里问，放在 q_lock 后面（建、删自己的 eof.dat）。分配量跟着簇大小变，不打数，只打它装不装得下文件尾。 */

static HANDLE ef_watch; /* 只看的句柄：另开一个，查文件尾 */

/* 设一次（第几类、值、给多长），打状态、IOSB、设完以后的文件尾（另一个句柄看）、分配量装不装得下、这个句柄的位置 */
static void ef_say(const char *id, HANDLE h, ULONG cls, LONGLONG v, ULONG len, IOSB *iosb)
{
    IOSB io, q; LONGLONG b[2], std[3], pos = -1; NTS s;
    b[0] = v; b[1] = 0;
    io.u.Status = (NTS)0xa5a5a5a5; io.Information = 0xa5a5;
    s = pNtSetInformationFile(h, iosb ? iosb : &io, b, len, cls);
    memset(std, 0xa5, sizeof(std));
    pNtQueryInformationFile(ef_watch, &q, std, 24, 5);
    if (pNtQueryInformationFile(h, &q, &pos, 8, 14)) pos = -1;
    SAY(id, "%08lX io=%08lX info=%llx eof=%llx alloc_covers=%d at=%llx", CODE(s), CODE(io.u.Status), HEX(io.Information),
        HEX(std[1]), std[0] >= std[1], HEX(pos));
}
/* 从 at 起读 n 个字节，0 写成 '.'，读不到的不写 */
static const char *ef_bytes(HANDLE h, LONGLONG at, ULONG n)
{
    static char text[40]; char b[32]; IOSB io; LARGE_INTEGER o; ULONG i, got;
    o.QuadPart = at; memset(b, 0, sizeof(b));
    if (pNtReadFile(h, NULL, NULL, NULL, &io, b, n, &o, NULL)) return "-";
    got = (ULONG)io.Information;
    for (i = 0; i < got && i < 32; i++) text[i] = b[i] ? b[i] : '.';
    text[i] = 0;
    return text;
}
/* 摆回 16 个字节的「0123456789abcdef」 */
static void ef_reset(HANDLE h)
{
    IOSB io; LONGLONG e = 16; LARGE_INTEGER o;
    o.QuadPart = 0;
    pNtSetInformationFile(h, &io, &e, 8, 20);
    pNtWriteFile(h, NULL, NULL, NULL, &io, "0123456789abcdef", 16, &o, NULL);
}
static void ef_at(HANDLE h, LONGLONG at) { IOSB io; pNtSetInformationFile(h, &io, &at, 8, 14); }

static void q_eof(void)
{
    HANDLE h, x, sec = NULL; void *view = NULL; SIZE_T n = 0; NTS s;
    fi_write(L"\\eof.dat", "0123456789abcdef");
    h = fi_open(L"\\eof.dat", FILE_READ_DATA | FILE_WRITE_DATA, 0);
    ef_watch = fi_open(L"\\eof.dat", FILE_READ_ATTRIBUTES, 0);
    if (!h || !ef_watch) { SAY("NtSetInformationFile/eof_open", "failed"); return; }

    /* 第 20 类：变长（补的读出来是什么）、变短（位置变不变）、一样长、0 */
    ef_at(h, 3);
    ef_say("NtSetInformationFile/eof_grow", h, 20, 32, 8, NULL);
    SAY("NtSetInformationFile/eof_grow_bytes", "%s", ef_bytes(h, 12, 12));
    ef_at(h, 10);
    ef_say("NtSetInformationFile/eof_shrink", h, 20, 4, 8, NULL);
    SAY("NtSetInformationFile/eof_shrink_bytes", "%s", ef_bytes(h, 0, 16));
    ef_say("NtSetInformationFile/eof_same", h, 20, 4, 8, NULL);
    ef_say("NtSetInformationFile/eof_zero", h, 20, 0, 8, NULL);
    ef_reset(h);
    /* 给的长度：短了、长了；值：负的、很大（1 PiB，没有这么大的盘）、最大 */
    ef_say("NtSetInformationFile/eof_short_length", h, 20, 4, 7, NULL);
    ef_say("NtSetInformationFile/eof_long_length", h, 20, 8, 16, NULL);
    ef_reset(h);
    ef_say("NtSetInformationFile/eof_negative", h, 20, -1, 8, NULL);
    ef_say("NtSetInformationFile/eof_huge", h, 20, 1LL << 50, 8, NULL);
    ef_say("NtSetInformationFile/eof_max", h, 20, 0x7fffffffffffffffLL, 8, NULL);
    ef_reset(h);
    st("NtSetInformationFile/eof_null_iosb", pNtSetInformationFile(h, NULL, &(LONGLONG){8}, 8, 20));
    ef_reset(h);
    /* 权限：只读、只追加、只写属性；文件夹 */
    x = fi_open(L"\\eof.dat", FILE_READ_DATA, 0);
    if (x) { ef_say("NtSetInformationFile/eof_read_only", x, 20, 8, 8, NULL); pNtClose(x); }
    ef_reset(h);
    x = fi_open(L"\\eof.dat", FILE_APPEND_DATA, 0);
    if (x) { ef_say("NtSetInformationFile/eof_append_only", x, 20, 8, 8, NULL); pNtClose(x); }
    ef_reset(h);
    x = fi_open(L"\\eof.dat", FILE_WRITE_ATTRIBUTES, 0);
    if (x) { ef_say("NtSetInformationFile/eof_write_attributes_only", x, 20, 8, 8, NULL); pNtClose(x); }
    ef_reset(h);
    x = fi_open(L"", FILE_LIST_DIRECTORY | FILE_ADD_FILE, FILE_DIRECTORY);
    if (x) {
        LONGLONG e = 8; IOSB io;
        io.u.Status = (NTS)0xa5a5a5a5; io.Information = 0xa5a5;
        s = pNtSetInformationFile(x, &io, &e, 8, 20);
        SAY("NtSetInformationFile/eof_folder", "%08lX io=%08lX", CODE(s), CODE(io.u.Status));
        pNtClose(x);
    }

    /* 映射着的：截到视图以内、变长；只剩 section 没有视图；section 关了 */
    s = pNtCreateSection(&sec, SECTION_MAP_READ | SECTION_MAP_WRITE | SECTION_QUERY, NULL, NULL, PAGE_READWRITE, SEC_COMMIT, h);
    if (!s) s = pNtMapViewOfSection(sec, CUR, &view, 0, 0, NULL, &n, 1, 0, PAGE_READWRITE);
    if (!s) {
        ef_say("NtSetInformationFile/eof_mapped_shrink", h, 20, 4, 8, NULL);
        ef_say("NtSetInformationFile/eof_mapped_grow", h, 20, 8192, 8, NULL);
        ef_say("NtSetInformationFile/eof_mapped_shrink_back", h, 20, 16, 8, NULL);
        ef_say("NtSetInformationFile/alloc_mapped_shrink", h, 19, 4, 8, NULL);
        pNtUnmapViewOfSection(CUR, view);
        ef_say("NtSetInformationFile/eof_section_no_view_shrink", h, 20, 4, 8, NULL);
        ef_reset(h);
    } else SAY("NtSetInformationFile/eof_mapped", "no_view %08lX", CODE(s));
    if (sec) pNtClose(sec);
    ef_say("NtSetInformationFile/eof_section_closed_shrink", h, 20, 4, 8, NULL);
    ef_reset(h);
    /* section 只有 16 个字节（视图一页）时，文件先变长到 64 KB，再截到 32 KB（截的地方在视图以外）：看规矩是「有 section 就不许截」还是「不许截到视图以内」 */
    sec = NULL; view = NULL; n = 0;
    s = pNtCreateSection(&sec, SECTION_MAP_READ | SECTION_MAP_WRITE | SECTION_QUERY, NULL, NULL, PAGE_READWRITE, SEC_COMMIT, h);
    if (!s) s = pNtMapViewOfSection(sec, CUR, &view, 0, 0, NULL, &n, 1, 0, PAGE_READWRITE);
    if (!s) {
        ef_say("NtSetInformationFile/eof_section_grow_far", h, 20, 0x10000, 8, NULL);
        ef_say("NtSetInformationFile/eof_section_shrink_outside_view", h, 20, 0x8000, 8, NULL);
        pNtUnmapViewOfSection(CUR, view);
    } else SAY("NtSetInformationFile/eof_section_far", "no_view %08lX", CODE(s));
    if (sec) pNtClose(sec);
    ef_reset(h);
    /* 比盘上剩的多 1 GB：NTFS 变长要先占盘（只打状态，不打剩多少） */
    {
        ULARGE_INTEGER free_bytes;
        if (GetDiskFreeSpaceExW(dir, &free_bytes, NULL, NULL))
            ef_say("NtSetInformationFile/eof_beyond_free_space", h, 20, (LONGLONG)(free_bytes.QuadPart + (1ULL << 30)), 8, NULL);
        ef_reset(h);
    }

    /* 第 19 类：分配量比文件尾小（文件尾跟着变吗）、变大（文件尾不变）、0；只读的；给的长度短了 */
    ef_say("NtSetInformationFile/alloc_shrink_below_eof", h, 19, 4, 8, NULL);
    SAY("NtSetInformationFile/alloc_shrink_bytes", "%s", ef_bytes(h, 0, 16));
    ef_reset(h);
    ef_say("NtSetInformationFile/alloc_grow", h, 19, 65536, 8, NULL);
    ef_say("NtSetInformationFile/alloc_zero", h, 19, 0, 8, NULL);
    ef_reset(h);
    ef_say("NtSetInformationFile/alloc_short_length", h, 19, 4, 7, NULL);
    x = fi_open(L"\\eof.dat", FILE_READ_DATA, 0);
    if (x) { ef_say("NtSetInformationFile/alloc_read_only", x, 19, 4, 8, NULL); pNtClose(x); }

    pNtClose(ef_watch);
    pNtClose(h);
    fi_remove(L"\\eof.dat");
}
