/* SPDX-License-Identifier: MIT
 * 第五十三批（T-291）。整卷 q_basic 后。只在本轮试卷建的新目录内创建新文件，单次，不等不重试。
 * 公开依据 FILE_DISPOSITION_INFORMATION(_EX)、FILE_STANDARD_INFORMATION、FILE_RENAME_INFORMATION、
 * NtCreateFile、CreateHardLinkW、ZwCreateSection、ZwMapViewOfSection、DuplicateHandle。
 * 观察点按发生顺序记。x/y 为按名查，ox/oy 为重开，a/b 为第 5 类 状态:长度:链接数:待删。
 * 每次设记 状态:IOSB状态:Information。所有 NT 数值为十六进制。 */
enum d2_op { d2_mix, d2_cross, d2_source, d2_target, d2_link, d2_map, d2_flag };
struct d2_case { const char *id; enum d2_op op; unsigned v, mode; };
static const struct d2_case d2_cases[] = {
    /* A 设 1/0，mode=1 先关 B。B 是打开时带 FILE_DELETE_ON_CLOSE 的独立打开。 */
    { "NtSetInformationFile/dispose2_doc_set_a", d2_mix, 1, 0 },
    { "NtSetInformationFile/dispose2_doc_set_b", d2_mix, 1, 1 },
    { "NtSetInformationFile/dispose2_doc_clear_a", d2_mix, 0, 0 },
    { "NtSetInformationFile/dispose2_doc_clear_b", d2_mix, 0, 1 },
    /* v=1 表示取消后再设 1，mode=1 表示 B 复制 A。 */
    { "NtSetInformationFile/dispose2_cancel", d2_cross, 0, 0 },
    { "NtSetInformationFile/dispose2_cancel_reset", d2_cross, 1, 0 },
    { "NtSetInformationFile/dispose2_dup_cancel", d2_cross, 0, 1 },
    { "NtSetInformationFile/dispose2_dup_cancel_reset", d2_cross, 1, 1 },
    /* 源 x 待删，mode=1 由另一个打开 B 改名。目标 y 待删时，v=替换，mode=整路径。 */
    { "NtSetInformationFile/dispose2_rename_self", d2_source, 0, 0 },
    { "NtSetInformationFile/dispose2_rename_other", d2_source, 0, 1 },
    { "NtSetInformationFile/dispose2_target_simple", d2_target, 0, 0 },
    { "NtSetInformationFile/dispose2_target_simple_replace", d2_target, 1, 0 },
    { "NtSetInformationFile/dispose2_target_full", d2_target, 0, 1 },
    { "NtSetInformationFile/dispose2_target_full_replace", d2_target, 1, 1 },
    /* 两个名字，v=1 为普通第 13 类，v=3 为第 64 类 POSIX。mode=1 先关 B。 */
    { "NtSetInformationFile/dispose2_link_a", d2_link, 1, 0 },
    { "NtSetInformationFile/dispose2_link_b", d2_link, 1, 1 },
    { "NtSetInformationFile/dispose2_link_posix_a", d2_link, 3, 0 },
    { "NtSetInformationFile/dispose2_link_posix_b", d2_link, 3, 1 },
    /* v=0 表示第 13 类 1，其他值直接传第 64 类。mode 依次为只留 section、二者、只留视图。 */
    { "NtSetInformationFile/dispose2_sec", d2_map, 0, 0 },
    { "NtSetInformationFile/dispose2_sec_view", d2_map, 0, 1 },
    { "NtSetInformationFile/dispose2_view", d2_map, 0, 2 },
    { "NtSetInformationFile/dispose2_ex_sec", d2_map, 1, 0 },
    { "NtSetInformationFile/dispose2_ex_sec_view", d2_map, 1, 1 },
    { "NtSetInformationFile/dispose2_ex_view", d2_map, 1, 2 },
    { "NtSetInformationFile/dispose2_posix_sec", d2_map, 3, 0 },
    { "NtSetInformationFile/dispose2_posix_sec_view", d2_map, 3, 1 },
    { "NtSetInformationFile/dispose2_posix_view", d2_map, 3, 2 },
    /* 两种位宽均按小端处理。第 13 类首字节 0，余三字节均为 1。 */
    { "NtSetInformationFile/dispose2_len4_tail", d2_flag, 0x01010100, 13 },
    { "NtSetInformationFile/dispose2_ex_2", d2_flag, 2, 64 },
    { "NtSetInformationFile/dispose2_ex_4", d2_flag, 4, 64 },
    { "NtSetInformationFile/dispose2_ex_8", d2_flag, 8, 64 },
    { "NtSetInformationFile/dispose2_ex_9", d2_flag, 9, 64 },
};

struct d2_std { LONGLONG alloc, eof; ULONG links; BYTE pending, folder, pad[2]; };
typedef char d2_check[(sizeof(struct d2_std) == 24 && offsetof(struct d2_std, pending) == 20) ? 1 : -1];
struct d2_file { WCHAR leaf[24], path[MAX_PATH * 3]; int ours; };
struct d2_state {
    struct d2_file x, y;
    HANDLE a, b, sec;
    void *view;
    int names, link;
};

static int d2_name(struct d2_file *f, unsigned i, WCHAR which)
{
    return dir[0] && swprintf(f->leaf, 24, L"\\d2%lc%02u.dat", (wint_t)which, i) > 0 &&
           swprintf(f->path, MAX_PATH * 3, L"%ls%ls", dir, f->leaf) > 0;
}

static int d2_close(HANDLE *h, const char *label)
{
    NTS s;
    if (!*h) return 1;
    s = pNtClose(*h); *h = NULL;
    printf(" %s=%08lX", label, CODE(s));
    return !s;
}

static int d2_create(struct d2_file *f, char marker)
{
    struct fi_name n; IOSB io; HANDLE h = NULL; DWORD done = 0; BOOL ok;
    NTS s = pNtCreateFile(&h, FILE_WRITE_DATA | SYNCHRONIZE, fi_path(&n, f->leaf), &io, NULL,
                          0, 7, FILE_CREATE_, FILE_SYNC | FILE_NON_DIRECTORY, NULL, 0);
    if (s < 0 || !h) { printf(" setup=create_%c:%08lX", marker, CODE(s)); return 0; }
    f->ours = 1;
    ok = WriteFile(h, &marker, 1, &done, NULL);
    s = pNtClose(h);
    if (!ok || done != 1 || s) { printf(" setup=seed_%c", marker); return 0; }
    return 1;
}

static int d2_open(struct d2_file *f, HANDLE *h, ULONG opts, int mapping, const char *who)
{
    struct fi_name n; IOSB io; HANDLE tmp = NULL;
    ULONG access = DELETE | FILE_READ_ATTRIBUTES | SYNCHRONIZE;
    NTS s;
    if (mapping) access |= FILE_READ_DATA;
    s = pNtCreateFile(&tmp, access, fi_path(&n, f->leaf), &io, NULL, 0, 7, FILE_OPEN_,
                      FILE_SYNC | FILE_NON_DIRECTORY | opts, NULL, 0);
    printf(" %s=%08lX", who, CODE(s));
    if (s < 0 || !tmp) { printf(" setup=%s", who); return 0; }
    *h = tmp;
    return 1;
}

static void d2_info(const char *tag, HANDLE h)
{
    struct d2_std a; IOSB io; NTS s;
    if (!h) return;
    memset(&a, 0xa5, sizeof(a)); io.Information = 0xa5a5;
    s = pNtQueryInformationFile(h, &io, &a, sizeof(a), 5);
    printf(" %s=%08lX:%llx", tag, CODE(s), HEX(io.Information));
    if (!s && io.Information == sizeof(a)) printf(":%lx:%x", (unsigned long)a.links, (unsigned)a.pending);
}

static void d2_snap(const struct d2_state *f, const char *when)
{
    printf(" [%s x=%08lX", when, CODE(dp_held(f->x.leaf)));
    if (f->names) printf(" y=%08lX", CODE(dp_held(f->y.leaf)));
    d2_info("a", f->a); d2_info("b", f->b);
    if (f->link) {
        /* 仅打开观察句柄并立即关，不把额外打开带到下一个观察点。 */
        printf(" ox=%08lX", CODE(dp_again(f->x.leaf)));
        printf(" oy=%08lX", CODE(dp_again(f->y.leaf)));
    }
    printf("]");
}

static int d2_set(HANDLE h, const char *label, ULONG cls, ULONG len, ULONG v)
{
    IOSB io; NTS s;
    io.u.Status = (NTS)0xa5a5a5a5; io.Information = 0xa5a5;
    s = pNtSetInformationFile(h, &io, &v, len, cls);
    printf(" %s=%08lX:%08lX:%llx", label, CODE(s), CODE(io.u.Status), HEX(io.Information));
    return !s;
}

static void d2_pair(struct d2_state *f, int b_first)
{
    if (b_first) {
        d2_close(&f->b, "cb"); d2_snap(f, "afterB");
        d2_close(&f->a, "ca");
    } else {
        d2_close(&f->a, "ca"); d2_snap(f, "afterA");
        d2_close(&f->b, "cb");
    }
    d2_snap(f, "last");
}

static void d2_cancel_case(struct d2_state *f, const struct d2_case *c)
{
    int set = d2_set(f->a, "posix", 64, 4, 3);
    d2_snap(f, "afterPosix");
    if (set) {
        d2_set(f->b, "clear", 13, 1, 0);
        d2_snap(f, "afterClear");
        if (c->v) {
            d2_set(f->b, "reset", 13, 1, 1);
            d2_snap(f, "afterReset");
        }
    } else printf(" skip=clear");
    d2_pair(f, 0);
}

static void d2_rename_case(struct d2_state *f, const struct d2_case *c)
{
    int target = c->op == d2_target;
    int full = !target || c->mode;
    int pending = d2_set(target ? f->b : f->a, "set", 13, 1, 1);
    d2_snap(f, "beforeRename");
    if (pending) {
        ULONG_PTR info;
        HANDLE h = (!target && c->mode) ? f->b : f->a;
        NTS s = fi_rename(h, c->v, full ? f->y.leaf : f->y.leaf + 1, full, 0, &info);
        printf(" rename=%08lX:%llx", CODE(s), HEX(info));
        if (!s) { f->x.ours = 0; f->y.ours = 1; }
        d2_snap(f, "afterRename");
    } else printf(" skip=rename");
    if (f->b) d2_pair(f, 0);
    else { d2_close(&f->a, "ca"); d2_snap(f, "last"); }
}

static void d2_unmap(struct d2_state *f)
{
    NTS s = pNtUnmapViewOfSection(CUR, f->view);
    f->view = NULL;
    printf(" unmap=%08lX", CODE(s));
}

static void d2_section_case(struct d2_state *f, const struct d2_case *c)
{
    HANDLE sec = NULL;
    NTS s = pNtCreateSection(&sec, SECTION_MAP_READ | SECTION_QUERY, NULL, NULL, PAGE_READONLY, SEC_COMMIT, f->a);
    if (s < 0 || !sec) { printf(" setup=section:%08lX", CODE(s)); return; }
    f->sec = sec;
    if (c->mode) {
        void *view = NULL; SIZE_T n = 0;
        s = pNtMapViewOfSection(sec, CUR, &view, 0, 0, NULL, &n, 1, 0, PAGE_READONLY);
        if (s < 0 || !view) { printf(" setup=map:%08lX", CODE(s)); return; }
        f->view = view;
        if (c->mode == 2 && !d2_close(&f->sec, "earlyCs")) { printf(" setup=closeSection"); return; }
    }
    d2_snap(f, "mapped");
    if (c->v) d2_set(f->a, "set", 64, 4, c->v);
    else d2_set(f->a, "set", 13, 1, 1);
    d2_snap(f, "held");
    d2_close(&f->a, "ca"); d2_snap(f, "afterA");
    if (f->view) { d2_unmap(f); d2_snap(f, "afterView"); }
    if (f->sec) { d2_close(&f->sec, "cs"); d2_snap(f, "afterSec"); }
}

typedef BOOL (WINAPI *d2_hardlink_fn)(LPCWSTR, LPCWSTR, LPSECURITY_ATTRIBUTES);
static int d2_make_link(struct d2_state *f)
{
    d2_hardlink_fn make = (d2_hardlink_fn)(void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "CreateHardLinkW");
    if (!make) { printf(" setup=noLinkApi"); return 0; }
    if (!make(f->y.path, f->x.path, NULL)) {
        DWORD err = GetLastError();
        printf(" setup=link:%lu", (unsigned long)err);
        return 0;
    }
    f->y.ours = 1;
    return 1;
}

/* 只在最后一次观察之后看幸存的名字指向 X 还是 Y。 */
static char d2_marker(const struct d2_file *f)
{
    DWORD n = 0; char val = 0; BOOL ok;
    HANDLE h;
    if (!f->ours || dp_held(f->leaf)) return '-';
    h = CreateFileW(f->path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return '?';
    ok = ReadFile(h, &val, 1, &n, NULL); CloseHandle(h);
    return ok && n == 1 && (val == 'X' || val == 'Y') ? val : '?';
}
static void d2_remove(const struct d2_file *f, char which)
{
    if (f->ours && !DeleteFileW(f->path)) {
        DWORD err = GetLastError();
        if (err != ERROR_FILE_NOT_FOUND) printf(" cleanup=%c:%lu", which, (unsigned long)err);
    }
}

static void d2_one(unsigned i, int *no_link)
{
    struct d2_state f = {0};
    const struct d2_case *c = &d2_cases[i];
    int target = c->op == d2_target;
    int use_b = c->op == d2_mix || c->op == d2_cross || c->op == d2_link ||
                target || (c->op == d2_source && c->mode);
    f.link = c->op == d2_link;
    f.names = f.link || target || c->op == d2_source;
    printf("%s\tnew", c->id);
    if (f.link && *no_link) { printf(" setup=linkGroupStopped\n"); return; }
    if (!d2_name(&f.x, i, L'x') || !d2_name(&f.y, i, L'y')) { printf(" setup=path\n"); return; }
    if (!d2_create(&f.x, 'X')) goto done;
    if (target && !d2_create(&f.y, 'Y')) goto done;
    if (f.link && !d2_make_link(&f)) { *no_link = 1; goto done; }
    if (!d2_open(&f.x, &f.a, 0, c->op == d2_map, "oa")) goto done;
    if (c->op == d2_mix) d2_snap(&f, "beforeB");
    if (c->op == d2_cross && c->mode) {
        HANDLE b = NULL;
        NTS s = pNtDuplicateObject(CUR, f.a, CUR, &b, 0, 0, DUPLICATE_SAME_ACCESS);
        printf(" dup=%08lX", CODE(s));
        if (s < 0 || !b) { printf(" setup=dup"); goto done; }
        f.b = b;
    } else if (use_b && !d2_open((target || f.link) ? &f.y : &f.x, &f.b,
                                c->op == d2_mix ? NC_DELETE_ON_CLOSE : 0, 0, "ob")) goto done;
    d2_snap(&f, "start");
    switch (c->op) {
    case d2_mix:
        d2_set(f.a, "set", 13, 1, c->v);
        d2_snap(&f, "held"); d2_pair(&f, c->mode); break;
    case d2_cross:
        d2_cancel_case(&f, c); break;
    case d2_source: case d2_target:
        d2_rename_case(&f, c); break;
    case d2_link:
        if (c->v == 3) d2_set(f.a, "set", 64, 4, 3);
        else d2_set(f.a, "set", 13, 1, 1);
        d2_snap(&f, "held"); d2_pair(&f, c->mode); break;
    case d2_map:
        d2_section_case(&f, c); break;
    case d2_flag:
        d2_set(f.a, "set", c->mode, 4, c->v);
        d2_snap(&f, "held"); d2_close(&f.a, "ca"); d2_snap(&f, "last"); break;
    }
    if (f.names) {
        printf(" mx=%c", d2_marker(&f.x));
        printf(" my=%c", d2_marker(&f.y));
    }
done:
    if (f.view) d2_unmap(&f);
    d2_close(&f.sec, "endSec"); d2_close(&f.b, "endB"); d2_close(&f.a, "endA");
    d2_remove(&f.y, 'y'); d2_remove(&f.x, 'x');
    printf("\n");
}

static void q_dispose2(void)
{
    unsigned i; int no_link = 0;
    for (i = 0; i < sizeof(d2_cases) / sizeof(d2_cases[0]); ++i) d2_one(i, &no_link);
}
