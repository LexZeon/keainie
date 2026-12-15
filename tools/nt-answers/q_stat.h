/* SPDX-License-Identifier: MIT
 * 按句柄查文件的其余几类和卷的名字、文件系统（ADR 0294）。真游戏乙在底座上停在这里：GetFileInformationByHandle 先查
 * NtQueryInformationFile 第 68 类（FileStatInformation），再查 NtQueryVolumeInformationFile 第 1 类（卷序列号）。
 * 文档「FILE_INFORMATION_CLASS enumeration (wdm.h)」「FILE_STAT_INFORMATION」「FILE_INTERNAL_INFORMATION」「FILE_EA_INFORMATION」
 * 「FILE_ACCESS_INFORMATION」「FILE_MODE_INFORMATION」「FILE_ALIGNMENT_INFORMATION」「FILE_ALL_INFORMATION」
 * 「FILE_ATTRIBUTE_TAG_INFORMATION」「FILE_ID_INFORMATION」「FILE_NETWORK_OPEN_INFORMATION」「FILE_FS_VOLUME_INFORMATION」
 * 「FILE_FS_ATTRIBUTE_INFORMATION」「GetFileInformationByHandle」「GetFileInformationByHandleEx」「GetVolumeInformationByHandleW」。
 * 只在整卷里问，放在 q_alert 后面（建、删自己的 stat.dat、stat2.dat、stat3.dat）。文件号、时间、卷序列号、卷名每台机器不一样，
 * 只问和别的类、别的调用答的一不一样。 */

struct sf_stat { LONGLONG id, time[4], alloc, eof; ULONG attributes, tag, links, access; };
typedef char sf_stat_size[sizeof(struct sf_stat) == 72 ? 1 : -1];
struct sf_basic { LONGLONG time[4]; ULONG attributes, pad; };
struct sf_standard { LONGLONG alloc, eof; ULONG links; BOOLEAN delete_pending, directory; USHORT pad; };
/* 文档「FILE_ALL_INFORMATION」：基本 40、标准 24、内部 8、扩展属性 4、权限 4、位置 8、打开方式 4、对齐 4、名字（长度 4 再是名字） */
#define SF_ALL_NAME 96

static NTS (NTAPI *pNtQueryFullAttributesFile_)(OATTR *, void *);

/* 按字节取（不按类型指针读，免得 -Wstrict-aliasing） */
static ULONG sf_u32(const void *at, unsigned off) { ULONG v; memcpy(&v, (const char *)at + off, 4); return v; }
static LONGLONG sf_u64(const void *at, unsigned off) { LONGLONG v; memcpy(&v, (const char *)at + off, 8); return v; }
/* 前 n 个字节都还是 a5（没写）。只看第一个字节不行：写进去的文件号、时间的低字节碰巧是 a5 的机会有 1/256，
   main 上的 answers 就碰上过一次，两遍答得不一样（ADR 0294「后来」） */
static int sf_untouched(const void *at, unsigned n)
{
    const unsigned char *b = at; unsigned i;
    for (i = 0; i < n; i++) if (b[i] != 0xa5) return 0;
    return 1;
}

/* 查一次：先把 256 个字节填成 a5，IOSB 也填 */
static NTS sf_query(HANDLE h, ULONG cls, void *buf, ULONG len, IOSB *io)
{
    memset(buf, 0xa5, 256);
    io->u.Status = (NTS)0xa5a5a5a5; io->Information = 0xa5a5;
    return pNtQueryInformationFile(h, io, buf, len, cls);
}
static NTS sf_volume(HANDLE h, ULONG cls, void *buf, ULONG len, IOSB *io)
{
    memset(buf, 0xa5, 256);
    io->u.Status = (NTS)0xa5a5a5a5; io->Information = 0xa5a5;
    return pNtQueryVolumeInformationFile(h, io, buf, len, (int)cls);
}
/* 开文件不自动加同步打开（看打开方式那几道题要）：access 原样给 */
static HANDLE sf_open(const WCHAR *leaf, ULONG access, ULONG options)
{
    struct fi_name n; IOSB io; HANDLE h = NULL;
    return pNtCreateFile(&h, access, fi_path(&n, leaf), &io, NULL, 0, 7, FILE_OPEN_, options, NULL, 0) ? NULL : h;
}

/* 每一类的长度题：正好、少 1、多 8、只准同步的句柄、没有读属性的句柄、文件夹 */
struct sf_size { const char *name; ULONG cls, size; };
static const struct sf_size sf_sizes[] = {
    { "internal", 6, 8 }, { "ea", 7, 4 }, { "access", 8, 4 }, { "mode", 16, 4 }, { "alignment", 17, 4 },
    { "network", 34, 56 }, { "tag", 35, 8 }, { "id", 59, 24 }, { "stat", 68, 72 },
};

static void sf_sizes_ask(HANDLE h, HANDLE sync_only, HANDLE data_only)
{
    LONGLONG b[32]; IOSB io; NTS s; unsigned i; char id[96];
    for (i = 0; i < sizeof(sf_sizes) / sizeof(sf_sizes[0]); i++) {
        const struct sf_size *c = &sf_sizes[i];
        unsigned char *p = (unsigned char *)b;
        s = sf_query(h, c->cls, b, c->size, &io);
        snprintf(id, sizeof(id), "NtQueryInformationFile/%s_exact", c->name);
        SAY(id, "%08lX io=%08lX info=%llx after=%d", CODE(s), CODE(io.u.Status), HEX(io.Information), p[c->size] == 0xa5);
        s = sf_query(h, c->cls, b, c->size - 1, &io);
        snprintf(id, sizeof(id), "NtQueryInformationFile/%s_short", c->name);
        SAY(id, "%08lX io_untouched=%d untouched=%d", CODE(s), io.u.Status == (NTS)0xa5a5a5a5, sf_untouched(p, c->size - 1));
        s = sf_query(h, c->cls, b, c->size + 8, &io);
        snprintf(id, sizeof(id), "NtQueryInformationFile/%s_long", c->name);
        SAY(id, "%08lX info=%llx after=%d", CODE(s), HEX(io.Information), p[c->size] == 0xa5);
        s = sf_query(sync_only, c->cls, b, c->size, &io);
        snprintf(id, sizeof(id), "NtQueryInformationFile/%s_sync_only", c->name);
        SAY(id, "%08lX untouched=%d", CODE(s), sf_untouched(p, c->size));
        s = sf_query(data_only, c->cls, b, c->size, &io);
        snprintf(id, sizeof(id), "NtQueryInformationFile/%s_read_data_only", c->name);
        SAY(id, "%08lX untouched=%d", CODE(s), sf_untouched(p, c->size));
    }
}

static void q_stat(void)
{
    HANDLE h, h2, other, folder, sync_only, data_only, x;
    LONGLONG b[32], c[32], d[32]; IOSB io; NTS s; char buf[4];
    struct sf_stat st_; struct sf_basic basic; struct sf_standard standard; LONGLONG internal = 0;
    unsigned char *p = (unsigned char *)b;
    struct fi_name n;

    pNtQueryFullAttributesFile_ = (void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryFullAttributesFile");
    fi_write(L"\\stat.dat", "01234567");
    fi_write(L"\\stat2.dat", "abc");
    h = fi_open(L"\\stat.dat", FILE_READ_DATA | FILE_READ_ATTRIBUTES, 0);
    h2 = fi_open(L"\\stat.dat", FILE_READ_ATTRIBUTES, 0);
    other = fi_open(L"\\stat2.dat", FILE_READ_ATTRIBUTES, 0);
    folder = fi_open(L"", FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY, FILE_DIRECTORY);
    sync_only = fi_open(L"\\stat.dat", 0, 0);
    data_only = fi_open(L"\\stat.dat", FILE_READ_DATA, 0);
    if (!h || !h2 || !other || !folder || !sync_only || !data_only) { SAY("NtQueryInformationFile/stat_open", "failed"); return; }
    pNtReadFile(h, NULL, NULL, NULL, &io, buf, 3, NULL, NULL);

    sf_sizes_ask(h, sync_only, data_only);

    /* 第 68 类：和第 6、4、5 类比；文件夹；只准读属性的句柄看到的权限；只读属性的文件 */
    sf_query(h, 6, b, 8, &io); internal = b[0];
    sf_query(h, 4, b, 40, &io); memcpy(&basic, b, sizeof(basic));
    sf_query(h, 5, b, 24, &io); memcpy(&standard, b, sizeof(standard));
    s = sf_query(h, 68, b, 72, &io); memcpy(&st_, b, sizeof(st_));
    SAY("NtQueryInformationFile/stat_file", "%08lX id_internal=%d times_basic=%d alloc_standard=%d eof=%llx attributes=%lx tag=%lx links=%lu access=%lx",
        CODE(s), st_.id == internal, !memcmp(st_.time, basic.time, 32), st_.alloc == standard.alloc, HEX(st_.eof),
        (unsigned long)st_.attributes, (unsigned long)st_.tag, (unsigned long)st_.links, (unsigned long)st_.access);
    s = sf_query(h2, 68, b, 72, &io); memcpy(&st_, b, sizeof(st_));
    SAY("NtQueryInformationFile/stat_read_attributes_only", "%08lX access=%lx", CODE(s), (unsigned long)st_.access);
    sf_query(folder, 6, b, 8, &io); internal = b[0];
    sf_query(folder, 4, b, 40, &io); memcpy(&basic, b, sizeof(basic));
    sf_query(folder, 5, b, 24, &io); memcpy(&standard, b, sizeof(standard));
    s = sf_query(folder, 68, b, 72, &io); memcpy(&st_, b, sizeof(st_));
    SAY("NtQueryInformationFile/stat_folder", "%08lX id_internal=%d times_basic=%d alloc_standard=%d eof_standard=%d attributes=%lx tag=%lx links=%lu access=%lx",
        CODE(s), st_.id == internal, !memcmp(st_.time, basic.time, 32), st_.alloc == standard.alloc, st_.eof == standard.eof,
        (unsigned long)st_.attributes, (unsigned long)st_.tag, (unsigned long)st_.links, (unsigned long)st_.access);
    fi_write(L"\\stat3.dat", "r");
    {
        WCHAR path[MAX_PATH * 3];
        swprintf(path, MAX_PATH * 3, L"%ls\\stat3.dat", dir);
        SetFileAttributesW(path, FILE_ATTRIBUTE_READONLY);
        x = fi_open(L"\\stat3.dat", FILE_READ_ATTRIBUTES, 0);
        if (x) {
            s = sf_query(x, 68, b, 72, &io); memcpy(&st_, b, sizeof(st_));
            SAY("NtQueryInformationFile/stat_readonly_file", "%08lX attributes=%lx access=%lx", CODE(s), (unsigned long)st_.attributes, (unsigned long)st_.access);
            pNtClose(x);
        }
        SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
        DeleteFileW(path);
    }

    /* 第 6 类：同一个文件另一个句柄一样，别的文件不一样 */
    sf_query(h, 6, b, 8, &io); sf_query(h2, 6, c, 8, &io); sf_query(other, 6, d, 8, &io);
    SAY("NtQueryInformationFile/internal_file", "nonzero=%d same_other_handle=%d differs_other_file=%d", b[0] != 0, b[0] == c[0], b[0] != d[0]);
    sf_query(folder, 6, c, 8, &io);
    SAY("NtQueryInformationFile/internal_folder", "nonzero=%d differs_file=%d", c[0] != 0, b[0] != c[0]);

    /* 第 7 类 */
    s = sf_query(h, 7, b, 4, &io);
    SAY("NtQueryInformationFile/ea_file", "%08lX size=%lx", CODE(s), (unsigned long)sf_u32(b, 0));
    s = sf_query(folder, 7, b, 4, &io);
    SAY("NtQueryInformationFile/ea_folder", "%08lX size=%lx", CODE(s), (unsigned long)sf_u32(b, 0));

    /* 第 8 类：各种要的权限开出来的句柄，再复制一个只准读属性的 */
    {
        static const struct { const char *name; ULONG access; } wants[] = {
            { "read_data_attributes", FILE_READ_DATA | FILE_READ_ATTRIBUTES | SYNCHRONIZE },
            { "generic_read", GENERIC_READ | SYNCHRONIZE }, { "generic_all", GENERIC_ALL | SYNCHRONIZE }, { "maximum", MAXIMUM_ALLOWED | SYNCHRONIZE },
            { "read_attributes", FILE_READ_ATTRIBUTES | SYNCHRONIZE }, { "generic_write", GENERIC_WRITE | SYNCHRONIZE },
        };
        unsigned i; char line[400]; int at = 0; HANDLE dup = NULL;
        for (i = 0; i < sizeof(wants) / sizeof(wants[0]); i++) {
            ULONG got = 0xa5a5a5a5;
            x = sf_open(L"\\stat.dat", wants[i].access, FILE_SYNC);
            if (x && !sf_query(x, 8, b, 4, &io)) got = sf_u32(b, 0);
            if (x) pNtClose(x);
            at += snprintf(line + at, sizeof(line) - at, "%s%s=%lx", i ? " " : "", wants[i].name, (unsigned long)got);
        }
        SAY("NtQueryInformationFile/access_values", "%s", line);
        s = pNtDuplicateObject(CUR, h, CUR, &dup, FILE_READ_ATTRIBUTES, 0, 0);
        if (!s && !sf_query(dup, 8, b, 4, &io)) SAY("NtQueryInformationFile/access_duplicated", "%lx", (unsigned long)sf_u32(b, 0));
        else SAY("NtQueryInformationFile/access_duplicated", "%08lX", CODE(s));
        if (dup) pNtClose(dup);
    }

    /* 第 16 类：打开时给的几种方式 */
    {
        static const struct { const char *name; ULONG options; } ways[] = {
            { "none", 0 }, { "nonalert", 0x20 }, { "alert", 0x10 }, { "sequential", 0x24 }, { "write_through", 0x22 },
            { "no_buffering", 0x28 }, { "random", 0x820 }, { "non_directory", 0x60 }, { "open_reparse", 0x200020 },
        };
        unsigned i; char line[400]; int at = 0;
        for (i = 0; i < sizeof(ways) / sizeof(ways[0]); i++) {
            ULONG got = 0xa5a5a5a5;
            x = sf_open(L"\\stat.dat", FILE_READ_DATA | FILE_READ_ATTRIBUTES | SYNCHRONIZE, ways[i].options);
            if (x && !sf_query(x, 16, b, 4, &io)) got = sf_u32(b, 0);
            if (x) pNtClose(x);
            at += snprintf(line + at, sizeof(line) - at, "%s%s=%lx", i ? " " : "", ways[i].name, (unsigned long)got);
        }
        SAY("NtQueryInformationFile/mode_values", "%s", line);
        fi_write(L"\\stat3.dat", "d");
        x = sf_open(L"\\stat3.dat", DELETE | SYNCHRONIZE | FILE_READ_ATTRIBUTES, 0x1020);
        s = x ? sf_query(x, 16, b, 4, &io) : 1;
        SAY("NtQueryInformationFile/mode_delete_on_close", "%08lX mode=%lx", CODE(s), (unsigned long)sf_u32(b, 0));
        if (x) pNtClose(x);
        fi_remove(L"\\stat3.dat");
    }

    /* 第 17 类 */
    {
        ULONG file = 0xa5a5a5a5, nobuf = 0xa5a5a5a5, fold = 0xa5a5a5a5;
        if (!sf_query(h, 17, b, 4, &io)) file = sf_u32(b, 0);
        x = sf_open(L"\\stat.dat", FILE_READ_DATA | SYNCHRONIZE, 0x28);
        if (x && !sf_query(x, 17, b, 4, &io)) nobuf = sf_u32(b, 0);
        if (x) pNtClose(x);
        if (!sf_query(folder, 17, b, 4, &io)) fold = sf_u32(b, 0);
        /* 答几跟底下的盘走（第二版：GitHub 上有的机器答 1、有的答 3），只比三处一不一样、是不是 2 的幂减 1；值打成只给人看的 info_ 行 */
        SAY("NtQueryInformationFile/alignment_values", "same=%d mask=%d", file == nobuf && file == fold, (file & (file + 1)) == 0 && file < 0x200);
        SAY("info_alignment", "file=%lx no_buffering=%lx folder=%lx", (unsigned long)file, (unsigned long)nobuf, (unsigned long)fold);
    }

    /* 第 34 类：和按名字查的全部属性比 */
    s = sf_query(h, 34, b, 56, &io);
    memset(c, 0x5a, 64);
    pNtQueryFullAttributesFile_(fi_path(&n, L"\\stat.dat"), c);
    SAY("NtQueryInformationFile/network_file", "%08lX same_as_full=%d alloc_covers=%d eof=%llx attributes=%lx tail=%lx", CODE(s), !memcmp(b, c, 52),
        b[4] >= b[5], HEX(b[5]), (unsigned long)sf_u32(b, 48), (unsigned long)sf_u32(b, 52));
    s = sf_query(folder, 34, b, 56, &io);
    memset(c, 0x5a, 64);
    pNtQueryFullAttributesFile_(fi_path(&n, L""), c);
    SAY("NtQueryInformationFile/network_folder", "%08lX same_as_full=%d attributes=%lx", CODE(s), !memcmp(b, c, 52), (unsigned long)sf_u32(b, 48));

    /* 第 35 类 */
    s = sf_query(h, 35, b, 8, &io);
    SAY("NtQueryInformationFile/tag_file", "%08lX attributes=%lx tag=%lx", CODE(s), (unsigned long)sf_u32(b, 0), (unsigned long)sf_u32(b, 4));
    s = sf_query(folder, 35, b, 8, &io);
    SAY("NtQueryInformationFile/tag_folder", "%08lX attributes=%lx tag=%lx", CODE(s), (unsigned long)sf_u32(b, 0), (unsigned long)sf_u32(b, 4));

    /* 第 59 类：卷序列号和第 1 类比，文件号的低 8 个字节和第 6 类比 */
    {
        ULONG serial = 0; LONGLONG idn;
        if (!sf_volume(h, 1, c, 64, &io)) serial = sf_u32(c, 8);
        sf_query(h, 6, d, 8, &io); idn = d[0];
        s = sf_query(h, 59, b, 24, &io);
        SAY("NtQueryInformationFile/id_file", "%08lX serial_volume=%d serial_high_set=%d low_internal=%d high=%llx", CODE(s),
            (ULONG)b[0] == serial, (b[0] >> 32) != 0, b[1] == idn, HEX(b[2]));
        sf_query(folder, 6, d, 8, &io); idn = d[0];
        s = sf_query(folder, 59, b, 24, &io);
        SAY("NtQueryInformationFile/id_folder", "%08lX serial_volume=%d low_internal=%d high=%llx", CODE(s), (ULONG)b[0] == serial, b[1] == idn, HEX(b[2]));
    }

    /* 第 18 类：各个长度，再和各类比 */
    {
        static const ULONG lens[] = { 95, 96, 100, 104 };
        ULONG name_len, i; char id[96];
        sf_query(h, 9, c, 256, &io); name_len = sf_u32(c, 0);
        for (i = 0; i < sizeof(lens) / sizeof(lens[0]); i++) {
            s = sf_query(h, 18, b, lens[i], &io);
            snprintf(id, sizeof(id), "NtQueryInformationFile/all_%lu", (unsigned long)lens[i]);
            SAY(id, "%08lX io=%08lX info=%llx name_len_ok=%d first=%d after=%d", CODE(s), CODE(io.u.Status), HEX(io.Information),
                sf_u32(p, SF_ALL_NAME) == name_len, !sf_untouched(p, 8), p[lens[i]] == 0xa5);
        }
        s = sf_query(h, 18, b, SF_ALL_NAME + 4 + name_len, &io);
        SAY("NtQueryInformationFile/all_exact", "%08lX info_fits=%d after=%d", CODE(s), io.Information == SF_ALL_NAME + 4 + name_len,
            p[SF_ALL_NAME + 4 + name_len] == 0xa5);
        s = sf_query(h, 18, b, 4 + name_len + SF_ALL_NAME - 2, &io);
        SAY("NtQueryInformationFile/all_one_short", "%08lX io=%08lX info_fits=%d name_part=%d", CODE(s), CODE(io.u.Status),
            io.Information == SF_ALL_NAME + 4 + name_len - 2, !memcmp(p + SF_ALL_NAME + 4, (char *)c + 4, name_len - 2));
        {
            ULONG mode, align, access; LONGLONG e[8], internal_id; int same_basic, same_standard;
            sf_query(h, 16, d, 4, &io); mode = sf_u32(d, 0);
            sf_query(h, 17, d, 4, &io); align = sf_u32(d, 0);
            sf_query(h, 8, d, 4, &io); access = sf_u32(d, 0);
            sf_query(h, 6, d, 8, &io); internal_id = d[0];
            sf_query(h, 4, d, 40, &io);
            sf_query(h, 5, e, 24, &io);
            s = sf_query(h, 18, b, 256, &io);
            same_basic = !memcmp(p, d, 36);
            same_standard = !memcmp(p + 40, e, 22);
            SAY("NtQueryInformationFile/all_fields", "%08lX basic=%d standard=%d internal=%d ea=%lx access=%d position=%llx mode=%d alignment=%d name=%d",
                CODE(s), same_basic, same_standard, sf_u64(p, 64) == internal_id, (unsigned long)sf_u32(p, 72),
                sf_u32(p, 76) == access, HEX(sf_u64(p, 80)), sf_u32(p, 88) == mode, sf_u32(p, 92) == align,
                !memcmp(p + SF_ALL_NAME, c, 4 + name_len));
        }
        s = sf_query(h2, 18, b, 256, &io);
        SAY("NtQueryInformationFile/all_read_attributes_only", "%08lX io=%08lX", CODE(s), CODE(io.u.Status));
        s = sf_query(sync_only, 18, b, 256, &io);
        SAY("NtQueryInformationFile/all_sync_only", "%08lX untouched=%d", CODE(s), sf_untouched(p, 104));
        s = sf_query(folder, 18, b, 256, &io);
        SAY("NtQueryInformationFile/all_folder", "%08lX position=%llx name_len_ok=%d", CODE(s), HEX(sf_u64(p, 80)), sf_u32(p, SF_ALL_NAME) > 0);
    }

    /* 第 70、71 类（Linux 子系统的 stat、分不分大小写）在 NTFS 上 */
    s = sf_query(h, 70, b, 256, &io);
    SAY("NtQueryInformationFile/statlx_file", "%08lX", CODE(s));
    s = sf_query(folder, 71, b, 256, &io);
    SAY("NtQueryInformationFile/case_folder", "%08lX flags=%lx", CODE(s), (unsigned long)sf_u32(b, 0));

    /* 卷的第 1 类：长度；序列号、卷名和 GetVolumeInformationByHandleW 比 */
    {
        /* 卷名每台机器不一样：答什么、写多少照卷名长度算（放得下答 0，放不下答 80000005、写到放得下为止），只打对不对 */
        static const ULONG lens[] = { 17, 23, 24, 128 };
        WCHAR label[MAX_PATH + 1] = { 0 }, fs[MAX_PATH + 1] = { 0 }; DWORD serial = 0, max = 0, flags = 0; BOOL ok; ULONG i; char id[96];
        ok = GetVolumeInformationByHandleW(h, label, MAX_PATH + 1, &serial, &max, &flags, fs, MAX_PATH + 1);
        for (i = 0; i < sizeof(lens) / sizeof(lens[0]); i++) {
            ULONG got_len, label_bytes = (ULONG)wcslen(label) * 2, whole = 18 + label_bytes, room;
            s = sf_volume(h, 1, b, lens[i], &io);
            got_len = sf_u32(b, 12);
            room = lens[i] > 18 ? lens[i] - 18 : 0;
            snprintf(id, sizeof(id), "NtQueryVolumeInformationFile/volume_%lu", (unsigned long)lens[i]);
            if (lens[i] < 24) {
                SAY(id, "%08lX io_untouched=%d untouched=%d", CODE(s), io.u.Status == (NTS)0xa5a5a5a5, sf_untouched(p, lens[i]));
                continue;
            }
            SAY(id, "status_ok=%d io_ok=%d info_ok=%d serial_ok=%d label_len_ok=%d objects=%x creation_set=%d label_ok=%d",
                (ULONG)s == (lens[i] >= whole ? 0 : 0x80000005UL), io.u.Status == s, io.Information == (lens[i] >= whole ? whole : lens[i]),
                ok && sf_u32(b, 8) == serial, got_len == label_bytes, p[16], b[0] != 0 && b[0] != (LONGLONG)0xa5a5a5a5a5a5a5a5ULL,
                !memcmp(p + 18, label, room < label_bytes ? room : label_bytes));
        }
        s = sf_volume(sync_only, 1, b, 128, &io);
        SAY("NtQueryVolumeInformationFile/volume_sync_only", "%08lX", CODE(s));
        s = sf_volume(folder, 1, c, 128, &io);
        sf_volume(h, 1, b, 128, &io);
        SAY("NtQueryVolumeInformationFile/volume_folder", "%08lX same_as_file=%d", CODE(s), !memcmp(b, c, 18 + sf_u32(b, 12)));

        /* 卷的第 5 类：长度、文件系统的名字和最长的一段名字，属性和 GetVolumeInformationByHandleW 比 */
        {
            static const ULONG alens[] = { 11, 12, 16, 20, 64 };
            for (i = 0; i < sizeof(alens) / sizeof(alens[0]); i++) {
                ULONG nlen;
                s = sf_volume(h, 5, b, alens[i], &io);
                nlen = sf_u32(b, 8);
                snprintf(id, sizeof(id), "NtQueryVolumeInformationFile/attribute_%lu", (unsigned long)alens[i]);
                SAY(id, "%08lX io=%08lX info=%llx flags_ok=%d max=%lx name_len=%lx name=%.*ls", CODE(s), CODE(io.u.Status), HEX(io.Information),
                    ok && sf_u32(b, 0) == flags, (unsigned long)sf_u32(b, 4), (unsigned long)nlen,
                    nlen <= 40 && alens[i] >= 12 ? (int)((alens[i] - 12 < nlen ? alens[i] - 12 : nlen) / 2) : 0, (WCHAR *)(p + 12));
            }
            /* 属性位跟系统版本走（第二版：2022 答 3E706FF、2025 答 3E72EFF），只比 kernel32 拿到的一不一样；值打成 info_ 行 */
            sf_volume(h, 5, b, 64, &io);
            SAY("NtQueryVolumeInformationFile/attribute_flags", "ok=%d max=%lu fs=%ls same_as_kernel32=%d", ok, (unsigned long)max, fs, sf_u32(b, 0) == flags);
            SAY("info_file_system_flags", "%lx", (unsigned long)sf_u32(b, 0));
        }
    }

    /* Win32 这一层：GetFileInformationByHandle、GetFileInformationByHandleEx 的文件号 */
    {
        BY_HANDLE_FILE_INFORMATION bh; FILE_ID_INFO fid; BOOL ok; LONGLONG idn; ULONG serial = 0;
        sf_query(h, 6, d, 8, &io); idn = d[0];
        if (!sf_volume(h, 1, c, 64, &io)) serial = sf_u32(c, 8);
        sf_query(h, 4, d, 40, &io); memcpy(&basic, d, sizeof(basic));
        memset(&bh, 0xa5, sizeof(bh));
        ok = GetFileInformationByHandle(h, &bh);
        SAY("FileByHandle/info", "ok=%d attributes=%lx links=%lu index_internal=%d serial_volume=%d size=%lx%08lx times_basic=%d", ok,
            (unsigned long)bh.dwFileAttributes, (unsigned long)bh.nNumberOfLinks,
            ((ULONGLONG)bh.nFileIndexHigh << 32 | bh.nFileIndexLow) == (ULONGLONG)idn, bh.dwVolumeSerialNumber == serial,
            (unsigned long)bh.nFileSizeHigh, (unsigned long)bh.nFileSizeLow, !memcmp(&bh.ftCreationTime, &basic.time[0], 8) &&
            !memcmp(&bh.ftLastAccessTime, &basic.time[1], 8) && !memcmp(&bh.ftLastWriteTime, &basic.time[2], 8));
        memset(&fid, 0xa5, sizeof(fid));
        ok = GetFileInformationByHandleEx(h, FileIdInfo, &fid, sizeof(fid));
        sf_query(h, 59, b, 24, &io);
        SAY("FileByHandle/ex_id", "ok=%d same_as_nt=%d", ok, !memcmp(&fid, b, 24));
        SetLastError(0);
        ok = GetFileInformationByHandle(sync_only, &bh);
        SAY("FileByHandle/info_sync_only", "ok=%d error=%lu", ok, ok ? 0 : (unsigned long)GetLastError());
    }

    pNtClose(h); pNtClose(h2); pNtClose(other); pNtClose(folder); pNtClose(sync_only); pNtClose(data_only);
    fi_remove(L"\\stat.dat");
    fi_remove(L"\\stat2.dat");
}
