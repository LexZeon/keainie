/* SPDX-License-Identifier: MIT
 * T-289，第五十二批。整卷 q_dispose 后，独立的文件。无循环等待。
 * 公开文档 FILE_BASIC_INFORMATION、FILE_INFORMATION_CLASS、ZwSetInformationFile、NtCreateFile、
 * SetFileAttributesW、SetFileTime、File Attribute Constants、DeleteFileW。题中不输出绝对时间或路径。
 * 时间槽顺序 C A W X = 创建、访问、写入、元数据变更。四位掩码低位在前，取值是十六进制。
 * same 与第一次读回相同，mark 为本题的目标时间，minus 为读到 -1。读不成不给掩码。 */
struct bi_value { LONGLONG time[4]; ULONG attr, padding; LONGLONG extra; };
typedef char bi_size_check[(offsetof(struct bi_value, extra) == 40 && sizeof(struct bi_value) == 48) ? 1 : -1];
enum bi_kind {
    bi_time, bi_minus, bi_zero, bi_write, bi_minus_write, bi_read, bi_minus_read,
    bi_attr, bi_folder, bi_right, bi_ro_open, bi_ro_delete, bi_ro_move,
    bi_new, bi_existing, bi_win_attr, bi_win_time, bi_win_minus
};
struct bi_case { const char *id; enum bi_kind kind; ULONG v, len; };
static const struct bi_case bi_cases[] = {
    { "NtSetInformationFile/basic_zero", bi_zero, 0, 40 },
    { "NtSetInformationFile/basic_creation", bi_time, 0, 40 },
    { "NtSetInformationFile/basic_access", bi_time, 1, 40 },
    { "NtSetInformationFile/basic_write", bi_time, 2, 40 },
    { "NtSetInformationFile/basic_change", bi_time, 3, 40 },
    { "NtSetInformationFile/basic_creation_minus", bi_minus, 0, 40 },
    { "NtSetInformationFile/basic_access_minus", bi_minus, 1, 40 },
    { "NtSetInformationFile/basic_write_minus", bi_minus, 2, 40 },
    { "NtSetInformationFile/basic_change_minus", bi_minus, 3, 40 },
    { "NtSetInformationFile/basic_zero_then_read", bi_read, 0, 40 },
    { "NtSetInformationFile/basic_minus_then_read", bi_minus_read, 1, 40 },
    { "NtSetInformationFile/basic_zero_then_write", bi_write, 0, 40 },
    { "NtSetInformationFile/basic_nomtime_then_write", bi_minus_write, 2, 40 },
    { "NtSetInformationFile/basic_nochange_then_write", bi_minus_write, 3, 40 },
    { "NtSetInformationFile/basic_readonly", bi_attr, 1, 40 },
    { "NtSetInformationFile/basic_hidden", bi_attr, 2, 40 },
    { "NtSetInformationFile/basic_system", bi_attr, 4, 40 },
    { "NtSetInformationFile/basic_archive", bi_attr, 0x20, 40 },
    { "NtSetInformationFile/basic_normal", bi_attr, 0x80, 40 },
    { "NtSetInformationFile/basic_keep_attrs", bi_attr, 0, 40 },
    { "NtSetInformationFile/basic_hidden_normal", bi_attr, 0x82, 40 },
    { "NtSetInformationFile/basic_dir_on_file", bi_attr, 0x10, 40 },
    { "NtSetInformationFile/basic_dir_on_dir", bi_folder, 0x10, 40 },
    { "NtSetInformationFile/basic_hidden_dir", bi_folder, 2, 40 },
    { "NtSetInformationFile/basic_wa_only", bi_right, FILE_WRITE_ATTRIBUTES, 40 },
    { "NtSetInformationFile/basic_ra_only", bi_right, FILE_READ_ATTRIBUTES, 40 },
    { "NtSetInformationFile/basic_sync_only", bi_right, SYNCHRONIZE, 40 },
    { "NtSetInformationFile/basic_short", bi_attr, 2, 39 },
    { "NtSetInformationFile/basic_long", bi_attr, 2, 48 },
    { "NtOpenFile/basic_readonly_write_data", bi_ro_open, 0, 0 },
    { "NtSetInformationFile/basic_via_delete_readonly", bi_ro_delete, 0, 0 },
    { "NtSetInformationFile/basic_rename_readonly", bi_ro_move, 0, 0 },
    { "NtCreateFile/basic_new_readonly", bi_new, 1, 0 },
    { "NtCreateFile/basic_new_hidden", bi_new, 2, 0 },
    { "NtCreateFile/basic_open_readonly", bi_existing, 1, 0 },
    { "NtCreateFile/basic_open_hidden", bi_existing, 2, 0 },
    { "NtSetInformationFile/basic_via_attr_hidden", bi_win_attr, 2, 0 },
    { "NtSetInformationFile/basic_via_attr_normal", bi_win_attr, 0x80, 0 },
    { "NtSetInformationFile/basic_via_time_write", bi_win_time, 2, 0 },
    { "NtSetInformationFile/basic_via_time_minus", bi_win_minus, 2, 0 },
};

static LONGLONG bi_mark(unsigned i)
{
    return 132537600000000000LL + i * 864000000000LL;
}
static int bi_query(HANDLE h, struct bi_value *v)
{
    IOSB io; NTS s;
    memset(v, 0, sizeof(*v));
    io.Information = 0;
    s = pNtQueryInformationFile(h, &io, v, 40, 4);
    if (s || io.Information != 40) {
        printf(" query=%08lX len=%llu", CODE(s), HEX(io.Information));
        return 0;
    }
    return 1;
}
static void bi_show(const char *label, HANDLE h, const struct bi_value *before)
{
    struct bi_value v; unsigned i, same = 0, mark = 0, minus = 0;
    printf(" %s", label);
    if (!bi_query(h, &v)) return;
    printf("=%lx", (unsigned long)v.attr);
    if (!before) return;
    for (i = 0; i < 4; i++) {
        if (v.time[i] == before->time[i]) same |= 1u << i;
        if (v.time[i] == bi_mark(i)) mark |= 1u << i;
        if (v.time[i] == -1) minus |= 1u << i;
    }
    printf(" same=%x mark=%x minus=%x", same, mark, minus);
}

static HANDLE bi_open(OATTR *o, ULONG access, ULONG opts, NTS *s)
{
    HANDLE h = NULL; IOSB io;
    *s = pNtOpenFile(&h, access, o, &io, 7, opts);
    return *s < 0 ? NULL : h;
}

/* 初值与目标相隔整年量级，避免用两次「现在」是否恰巧相等判断更新。 */
static int bi_seed(OATTR *o)
{
    NTS s; HANDLE h; IOSB io; struct bi_value v = {0}; unsigned i; DWORD count = 0;
    h = bi_open(o, FILE_WRITE_ATTRIBUTES | FILE_WRITE_DATA | SYNCHRONIZE, FILE_SYNC, &s);
    if (!h) return 0;
    if (!WriteFile(h, "A", 1, &count, NULL) || count != 1) { pNtClose(h); return 0; }
    for (i = 0; i < 4; ++i) v.time[i] = bi_mark(i) - 365LL * 864000000000LL;
    s = pNtSetInformationFile(h, &io, &v, 40, 4);
    pNtClose(h);
    if (s) printf("seed_set=%08lX ", CODE(s));
    return 1;
}

static void bi_closed(OATTR *o, const struct bi_value *before)
{
    NTS s; HANDLE h = bi_open(o, FILE_READ_ATTRIBUTES | SYNCHRONIZE, FILE_SYNC, &s);
    if (h) { bi_show("closed", h, before); pNtClose(h); }
    else printf(" reopen=%08lX", CODE(s));
}

/* 时间和属性分开问。时间设后立即查、同句柄 I/O 后再查、全关后重开查。 */
static void bi_set(const struct bi_case *c, OATTR *o)
{
    NTS s; HANDLE h; IOSB io; struct bi_value v = {0}, before;
    int clock_case = c->kind <= bi_minus_read || c->kind == bi_win_time || c->kind == bi_win_minus;
    int reading = c->kind == bi_read || c->kind == bi_minus_read;
    int writing = c->kind == bi_write || c->kind == bi_minus_write || c->kind == bi_win_minus;
    ULONG access = SYNCHRONIZE | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES;
    if (clock_case && !bi_seed(o)) { printf("setup=seed"); return; }
    if (reading) access |= FILE_READ_DATA;
    if (writing) access |= FILE_WRITE_DATA;
    h = bi_open(o, FILE_READ_ATTRIBUTES | SYNCHRONIZE, FILE_SYNC, &s);
    if (!h) { printf("setup=open status=%08lX", CODE(s)); return; }
    if (!bi_query(h, &before)) { pNtClose(h); return; }
    pNtClose(h);
    printf("before=%lx", (unsigned long)before.attr);
    if (clock_case) {
        unsigned i, seed = 0;
        for (i = 0; i < 4; ++i) if (before.time[i] == bi_mark(i) - 365LL * 864000000000LL) seed |= 1u << i;
        printf(" seed=%x", seed);
    }
    h = bi_open(o, access, FILE_SYNC, &s);
    if (!h) { printf(" setup=target status=%08lX", CODE(s)); return; }
    if (c->kind == bi_win_time || c->kind == bi_win_minus) {
        FILETIME ft; LONGLONG val = c->kind == bi_win_time ? bi_mark(2) : -1;
        BOOL ok; DWORD err;
        memcpy(&ft, &val, sizeof(ft));
        ok = SetFileTime(h, NULL, NULL, &ft); err = ok ? 0 : GetLastError();
        printf(" win=%d error=%lu", !!ok, (unsigned long)err);
        s = ok ? 0 : -1;
    } else {
        if (c->kind == bi_time) v.time[c->v] = bi_mark(c->v);
        if (c->kind == bi_minus || c->kind == bi_minus_read || c->kind == bi_minus_write) v.time[c->v] = -1;
        if (c->kind == bi_attr || c->kind == bi_folder) v.attr = c->v;
        io.u.Status = (NTS)0xa5a5a5a5; io.Information = 0xa5a5;
        s = pNtSetInformationFile(h, &io, &v, c->len, 4);
        printf(" set=%08lX io=%08lX info=%llx", CODE(s), CODE(io.u.Status), HEX(io.Information));
    }
    bi_show("now", h, clock_case ? &before : NULL);
    if (!s && (reading || writing)) {
        DWORD count = 0; BYTE byte = 0;
        BOOL ok = reading ? ReadFile(h, &byte, 1, &count, NULL) : WriteFile(h, "B", 1, &count, NULL);
        printf(" data=%d", ok && count == 1);
        bi_show("after", h, &before);
    }
    pNtClose(h);
    bi_closed(o, clock_case ? &before : NULL);
}

/* 不暗加 SYNCHRONIZE，设置句柄不承担回读。各题有独立的长寿命存储，不等待 pending。 */
static void bi_rights(unsigned i, OATTR *o)
{
    static struct { IOSB io; struct bi_value v; } jobs[sizeof(bi_cases) / sizeof(bi_cases[0])];
    IOSB *io = &jobs[i].io;
    NTS s; HANDLE h = bi_open(o, bi_cases[i].v, 0, &s);
    printf("open=%08lX", CODE(s));
    if (!h) return;
    io->u.Status = (NTS)0xa5a5a5a5; io->Information = 0xa5a5;
    jobs[i].v.attr = FILE_ATTRIBUTE_HIDDEN;
    s = pNtSetInformationFile(h, io, &jobs[i].v, 40, 4);
    printf(" set=%08lX", CODE(s));
    if (s == 0x103) { pNtClose(h); printf(" skip=pending"); return; }
    printf(" io=%08lX info=%llx", CODE(io->u.Status), HEX(io->Information));
    pNtClose(h);
    bi_closed(o, NULL);
}

static void bi_cleanup(const WCHAR *leaf, int folder)
{
    WCHAR path[MAX_PATH * 3];
    swprintf(path, MAX_PATH * 3, L"%ls%ls", dir, leaf);
    if (!SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL)) {
        struct fi_name n; NTS s; IOSB io; struct bi_value v = {0};
        HANDLE h = bi_open(fi_path(&n, leaf), FILE_WRITE_ATTRIBUTES | SYNCHRONIZE, FILE_SYNC, &s);
        if (h) {
            v.attr = FILE_ATTRIBUTE_NORMAL;
            pNtSetInformationFile(h, &io, &v, 40, 4);
            pNtClose(h);
        }
    }
    if (!(folder ? RemoveDirectoryW(path) : DeleteFileW(path))) printf(" cleanup=0");
}

static void bi_one(unsigned i)
{
    const struct bi_case *c = &bi_cases[i];
    struct fi_name n; WCHAR leaf[24], dest[24], path[MAX_PATH * 3];
    int folder = c->kind == bi_folder;
    int ro = c->kind == bi_ro_open || c->kind == bi_ro_delete || c->kind == bi_ro_move;
    ULONG initial = ro ? FILE_ATTRIBUTE_READONLY : 0;
    HANDLE h = NULL; NTS s; IOSB io; OATTR *o; struct bi_value b;
    int moved = 0;
    io.Information = 0xa5a5;
    printf("%s\t", c->id);
    if (!dir[0] || swprintf(leaf, 24, L"\\bi%02u.dat", i) < 0 ||
        swprintf(dest, 24, L"\\bm%02u.dat", i) < 0 ||
        swprintf(path, MAX_PATH * 3, L"%ls%ls", dir, leaf) < 0) {
        printf("setup=path\n"); return;
    }
    o = fi_path(&n, leaf);
    if (c->kind == bi_new) initial = c->v;
    if ((c->kind == bi_attr && (c->v == 0 || c->v == 0x20 || c->v == 0x80)) ||
        (c->kind == bi_win_attr && c->v == 0x80)) initial = FILE_ATTRIBUTE_HIDDEN;
    s = pNtCreateFile(&h, FILE_READ_ATTRIBUTES | SYNCHRONIZE, o, &io, NULL, initial, 7,
                      FILE_CREATE_, FILE_SYNC | (folder ? FILE_DIRECTORY : FILE_NON_DIRECTORY), NULL, 0);
    if (s < 0 || !h) {
        printf("%s=%08lX\n", c->kind == bi_new ? "create" : "setup_new", CODE(s));
        return;
    }
    if (c->kind == bi_new) {
        printf("create=%08lX info=%llx", CODE(s), HEX(io.Information));
        bi_show("now", h, NULL); pNtClose(h);
        bi_closed(o, NULL);
        goto done;
    }
    if (ro || c->kind == bi_existing || c->kind == bi_win_attr) {
        if (!bi_query(h, &b)) { pNtClose(h); goto done; }
        printf("before=%lx", (unsigned long)b.attr);
        if (ro && !(b.attr & FILE_ATTRIBUTE_READONLY)) {
            printf(" setup=not_readonly"); pNtClose(h); goto done;
        }
    }
    pNtClose(h); h = NULL;
    if (c->kind == bi_right) {
        bi_rights(i, o);
    } else if (c->kind == bi_existing) {
        io.Information = 0xa5a5;
        s = pNtCreateFile(&h, FILE_READ_ATTRIBUTES | SYNCHRONIZE, o, &io, NULL, c->v,
                          7, FILE_OPEN_, FILE_SYNC | FILE_NON_DIRECTORY, NULL, 0);
        printf(" open=%08lX", CODE(s));
        if (s >= 0 && h) {
            printf(" info=%llx", HEX(io.Information));
            bi_show("now", h, NULL);
            pNtClose(h);
        }
        bi_closed(o, NULL);
    } else if (c->kind == bi_ro_open || c->kind == bi_ro_move) {
        h = bi_open(o, (c->kind == bi_ro_move ? DELETE : FILE_WRITE_DATA) | SYNCHRONIZE,
                    FILE_SYNC | FILE_NON_DIRECTORY, &s);
        printf(" open=%08lX", CODE(s));
        if (h && c->kind == bi_ro_move) {
            ULONG_PTR info;
            s = fi_rename(h, 0, dest, 1, 0, &info);
            printf(" rename=%08lX info=%llx", CODE(s), HEX(info));
            moved = !s;
        }
        if (h) pNtClose(h);
        if (c->kind == bi_ro_move) printf(" old=%d new=%d", fi_there(leaf), fi_there(dest));
        bi_closed(fi_path(&n, moved ? dest : leaf), NULL);
    } else if (c->kind == bi_ro_delete || c->kind == bi_win_attr) {
        BOOL ok = c->kind == bi_ro_delete ? DeleteFileW(path) : SetFileAttributesW(path, c->v);
        DWORD err = ok ? 0 : GetLastError();
        printf(" win=%d error=%lu", !!ok, (unsigned long)err);
        if (c->kind == bi_ro_delete && ok) { printf("\n"); return; }
        bi_closed(o, NULL);
    } else {
        bi_set(c, o);
    }
done:
    bi_cleanup(moved ? dest : leaf, folder);
    printf("\n");
}

static void q_basic(void)
{
    unsigned i;
    for (i = 0; i < sizeof(bi_cases) / sizeof(bi_cases[0]); ++i) bi_one(i);
}
