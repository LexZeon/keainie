/* SPDX-License-Identifier: MIT
 * 共享方式（ADR 0245）：一个文件已经开着，再开一次让不让（C0000043 STATUS_SHARING_VIOLATION）。
 * 文档「NtCreateFile」（ShareAccess 的 FILE_SHARE_READ、FILE_SHARE_WRITE、FILE_SHARE_DELETE）、「Using Share Access」
 * （FILE_READ_DATA、FILE_EXECUTE 算读，FILE_WRITE_DATA、FILE_APPEND_DATA 算写，DELETE 算删；只要属性、同步这些的打开不算）、
 * 「NtDuplicateObject」「NtCreateSection」「FILE_RENAME_INFORMATION」。Codex 暂停了（X-124），题是自己出的。
 * 每道题：先开一次（access1、share1），再开一次（access2、share2），答第二次的状态；把两个都关了以后再照第二次开一次。
 * 只在整卷里问，放在 q_xproc 后面（另一个进程拿着的一道借它的子进程）。不打时间、句柄、路径。 */

#define SH_R 1
#define SH_W 2
#define SH_D 4
#define SH_ALL 7
#define AC_R 0x1        /* FILE_READ_DATA */
#define AC_W 0x2        /* FILE_WRITE_DATA */
#define AC_APPEND 0x4   /* FILE_APPEND_DATA */
#define AC_EXEC 0x20    /* FILE_EXECUTE */
#define AC_RATTR 0x80   /* FILE_READ_ATTRIBUTES */
#define AC_WATTR 0x100  /* FILE_WRITE_ATTRIBUTES */
#define AC_DELETE 0x10000
#define AC_RCTL 0x20000 /* READ_CONTROL */

struct share_case { const char *id; ULONG a1, s1, a2, s2; };

static const struct share_case share_cases[] = {
    { "NtCreateFile/share_read_then_read", AC_R, SH_R, AC_R, SH_R },
    { "NtCreateFile/share_read_then_write", AC_R, SH_R, AC_W, SH_ALL },
    { "NtCreateFile/share_read_then_read_sharing_less", AC_R, SH_ALL, AC_R, SH_R },
    { "NtCreateFile/share_none_then_read", AC_R, 0, AC_R, SH_ALL },
    { "NtCreateFile/share_writer_then_reader_sharing_read", AC_W, SH_ALL, AC_R, SH_R },
    { "NtCreateFile/share_writer_then_reader_sharing_rw", AC_W, SH_ALL, AC_R, SH_R | SH_W },
    { "NtCreateFile/share_append_counts_as_write", AC_R, SH_R, AC_APPEND, SH_ALL },
    { "NtCreateFile/share_execute_counts_as_read", AC_W, SH_W, AC_EXEC, SH_ALL },
    { "NtCreateFile/share_attributes_then_rw", AC_RATTR, 0, AC_R | AC_W, 0 },
    { "NtCreateFile/share_none_then_attributes", AC_R | AC_W, 0, AC_RATTR, 0 },
    { "NtCreateFile/share_none_then_write_attributes", AC_R | AC_W, 0, AC_WATTR, 0 },
    { "NtCreateFile/share_none_then_read_control", AC_R | AC_W, 0, AC_RCTL, 0 },
    { "NtCreateFile/share_delete_then_read", AC_DELETE, SH_ALL, AC_R, SH_R | SH_W },
    { "NtCreateFile/share_read_then_delete", AC_R, SH_R | SH_W, AC_DELETE, SH_ALL },
    { "NtCreateFile/share_all_then_delete", AC_R, SH_ALL, AC_DELETE, SH_ALL },
    { "NtCreateFile/share_delete_only_none_then_read", AC_DELETE, 0, AC_R, SH_ALL },
    { "NtCreateFile/share_none_then_delete_only", AC_R, 0, AC_DELETE, SH_ALL },
    { "NtCreateFile/share_rw_both", AC_R | AC_W, SH_R | SH_W, AC_R | AC_W, SH_R | SH_W },
};

static NTS share_open(HANDLE *h, ULONG access, ULONG share, ULONG disposition)
{
    struct fi_name n; IOSB io;
    *h = NULL;
    return pNtCreateFile(h, access | SYNCHRONIZE, fi_path(&n, L"\\share.dat"), &io, NULL, 0, share, disposition, FILE_SYNC, NULL, 0);
}

static void share_one(const struct share_case *c)
{
    HANDLE a, b; NTS s1, s2, s3;
    fi_write(L"\\share.dat", "0123456789abcdef");
    s1 = share_open(&a, c->a1, c->s1, FILE_OPEN_);
    s2 = s1 ? s1 : share_open(&b, c->a2, c->s2, FILE_OPEN_);
    if (!s1 && b) pNtClose(b);
    if (a) pNtClose(a);
    s3 = share_open(&b, c->a2, c->s2, FILE_OPEN_);
    if (b) pNtClose(b);
    SAY(c->id, "first=%08lX second=%08lX after_close=%08lX", CODE(s1), CODE(s2), CODE(s3));
    fi_remove(L"\\share.dat");
}

/* 第一次只许读，第二次用覆盖、取代的方式开（要写）：答状态和文件还剩几个字节 */
static void share_disposition(const char *id, ULONG disposition)
{
    HANDLE a, b; NTS s;
    fi_write(L"\\share.dat", "0123456789abcdef");
    share_open(&a, AC_R, SH_R, FILE_OPEN_);
    s = share_open(&b, AC_W, SH_ALL, disposition);
    if (b) pNtClose(b);
    if (a) pNtClose(a);
    SAY(id, "%08lX text=%s", CODE(s), fi_text(L"\\share.dat"));
    fi_remove(L"\\share.dat");
}

/* T-282。NtCreateFile、NtOpenFile、File Access Rights Constants。
 * access 给 0 的那一侧最终只要 SYNCHRONIZE。目录只用 NtOpenFile，始终带 FILE_DIRECTORY_FILE。
 * 每行独立新建文件或空目录。重试同一第二次打开，区分双开与单次就打不开。 */
static NTS share_again(OATTR *o, int folder, int create, ULONG access, ULONG share, HANDLE *h)
{
    IOSB io;
    *h = NULL;
    if (create)
        return pNtCreateFile(h, access | SYNCHRONIZE, o, &io, NULL, 0, share, FILE_OPEN_, FILE_SYNC, NULL, 0);
    return pNtOpenFile(h, access | SYNCHRONIZE, o, &io, share, FILE_SYNC | (folder ? OPEN_DIR : 0));
}

static void share_pair(const struct share_case *c, int folder, int create)
{
    struct fi_name n; OATTR *o = fi_path(&n, folder ? L"\\share282.dir" : L"\\share282.dat");
    HANDLE a = NULL, b = NULL; IOSB io; NTS first, second, retry;
    first = pNtCreateFile(&a, SYNCHRONIZE | (folder ? OPEN_LIST : AC_R), o, &io, NULL, 0, SH_ALL,
                          FILE_CREATE_, FILE_SYNC | (folder ? OPEN_DIR : FILE_NON_DIRECTORY), NULL, 0);
    if (first < 0 || !a) { SAY(c->id, "setup=new status=%08lX", CODE(first)); return; }
    pNtClose(a);
    first = share_again(o, folder, create, c->a1, c->s1, &a);
    if (first < 0 || !a) {
        SAY(c->id, "setup=first status=%08lX", CODE(first));
    } else {
        second = share_again(o, folder, create, c->a2, c->s2, &b);
        if (second >= 0 && b) pNtClose(b);
        pNtClose(a);
        retry = share_again(o, folder, create, c->a2, c->s2, &b);
        if (retry >= 0 && b) pNtClose(b);
        SAY(c->id, "first=%08lX second=%08lX after_close=%08lX", CODE(first), CODE(second), CODE(retry));
    }
    fi_remove(folder ? L"\\share282.dir" : L"\\share282.dat");
}

/* 只有第一次的共享删除位不同。第二次关了先按名字查，第一次也关了再查并重开读标记。 */
static void share_delete_close(const char *id, ULONG sharing)
{
    WCHAR path[MAX_PATH * 3]; HANDLE a, b = NULL; IOSB io; struct fi_name n;
    OATTR *o = fi_path(&n, L"\\doc282.dat");
    LONGLONG attr[6]; NTS first, second, held, last, retry;
    char sample[sizeof(shm_seed)] = {0}; DWORD got = 0; int kept = -1;
    a = shm_new(path, L"doc282.dat", sizeof(shm_seed));
    if (a == INVALID_HANDLE_VALUE) { SAY(id, "setup=file"); return; }
    CloseHandle(a);
    first = share_again(o, 0, 1, AC_R, sharing, &a);
    if (first < 0 || !a) { SAY(id, "setup=first status=%08lX", CODE(first)); goto done; }
    second = pNtCreateFile(&b, AC_DELETE | SYNCHRONIZE, o, &io, NULL, 0, SH_ALL,
                           FILE_OPEN_, FILE_SYNC | NC_DELETE_ON_CLOSE, NULL, 0);
    if (second >= 0 && b) pNtClose(b);
    held = pNtQueryAttributesFile(o, attr);
    pNtClose(a);
    last = pNtQueryAttributesFile(o, attr);
    retry = share_again(o, 0, 0, AC_R, SH_ALL, &b);
    if (retry >= 0 && b) {
        if (ReadFile(b, sample, sizeof(sample), &got, NULL))
            kept = got == sizeof(sample) && !memcmp(sample, shm_seed, sizeof(sample));
        pNtClose(b);
    }
    SAY(id, "first=%08lX second=%08lX held=%08lX last=%08lX reopen=%08lX marker=%d",
        CODE(first), CODE(second), CODE(held), CODE(last), CODE(retry), kept);
done:
    DeleteFileW(path);
}

static void share_more(void)
{
    static const struct share_case sync_create[] = {
        { "NtCreateFile/share_none_then_sync", AC_R | AC_W, 0, 0, 0 },
        { "NtCreateFile/share_none_then_sync_all", AC_R | AC_W, 0, 0, SH_ALL },
        { "NtCreateFile/share_sync_then_rw", 0, 0, AC_R | AC_W, 0 },
    };
    static const struct share_case sync_open[] = {
        { "NtOpenFile/share_none_then_sync", AC_R | AC_W, 0, 0, 0 },
        { "NtOpenFile/share_none_then_sync_all", AC_R | AC_W, 0, 0, SH_ALL },
        { "NtOpenFile/share_sync_then_rw", 0, 0, AC_R | AC_W, 0 },
    };
    static const struct share_case dirs[] = {
        { "NtOpenFile/share_dir_none_list", OPEN_LIST, 0, OPEN_LIST, SH_ALL },
        { "NtOpenFile/share_dir_read_list", OPEN_LIST, SH_R, OPEN_LIST, SH_ALL },
        { "NtOpenFile/share_dir_list_none", OPEN_LIST, SH_ALL, OPEN_LIST, 0 },
        { "NtOpenFile/share_dir_both_list", OPEN_LIST, SH_ALL, OPEN_LIST, SH_ALL },
        { "NtOpenFile/share_dir_read_add", OPEN_LIST, SH_R, FILE_ADD_FILE, SH_ALL },
        { "NtOpenFile/share_dir_all_add", OPEN_LIST, SH_ALL, FILE_ADD_FILE, SH_ALL },
        { "NtOpenFile/share_dir_add_read", FILE_ADD_FILE, SH_ALL, OPEN_LIST, SH_R },
        { "NtOpenFile/share_dir_add_all", FILE_ADD_FILE, SH_ALL, OPEN_LIST, SH_ALL },
        { "NtOpenFile/share_dir_rw_delete", OPEN_LIST, SH_R | SH_W, AC_DELETE, SH_ALL },
        { "NtOpenFile/share_dir_all_delete", OPEN_LIST, SH_ALL, AC_DELETE, SH_ALL },
        { "NtOpenFile/share_dir_none_sync", OPEN_LIST, 0, 0, 0 },
        { "NtOpenFile/share_dir_sync_list", 0, 0, OPEN_LIST, 0 },
    };
    size_t i;
    share_delete_close("NtCreateFile/share_no_delete_on_close", SH_R | SH_W);
    share_delete_close("NtCreateFile/share_all_delete_on_close", SH_ALL);
    for (i = 0; i < sizeof(sync_create) / sizeof(sync_create[0]); i++) share_pair(&sync_create[i], 0, 1);
    for (i = 0; i < sizeof(sync_open) / sizeof(sync_open[0]); i++) share_pair(&sync_open[i], 0, 0);
    for (i = 0; i < sizeof(dirs) / sizeof(dirs[0]); i++) share_pair(&dirs[i], 1, 0);
}

static void q_share(void)
{
    HANDLE a, b, d, sec; NTS s, s2; size_t i; struct fi_name n; LONGLONG attr[6]; ULONG_PTR info;
    if (!lk_load()) return;
    for (i = 0; i < sizeof(share_cases) / sizeof(share_cases[0]); i++) share_one(&share_cases[i]);
    share_disposition("NtCreateFile/share_read_then_overwrite", FILE_OVERWRITE_);
    share_disposition("NtCreateFile/share_read_then_supersede", FILE_SUPERSEDE_);

    /* 复制的句柄是同一个文件对象：原来的关了，共享方式还在 */
    fi_write(L"\\share.dat", "0123456789abcdef");
    share_open(&a, AC_R, SH_R, FILE_OPEN_);
    d = NULL; s = pNtDuplicateObject(CUR, a, CUR, &d, 0, 0, DUPLICATE_SAME_ACCESS);
    if (a) pNtClose(a);
    s2 = share_open(&b, AC_W, SH_ALL, FILE_OPEN_);
    if (b) pNtClose(b);
    if (d) pNtClose(d);
    SAY("NtCreateFile/share_kept_by_duplicate", "dup=%08lX second=%08lX", CODE(s), CODE(s2));

    /* 句柄关了、section 还在：共享方式还算不算 */
    share_open(&a, AC_R | AC_W, 0, FILE_OPEN_);
    sec = NULL; s = a ? make_section(&sec, SECTION_MAP_READ, 0, PAGE_READONLY, SEC_COMMIT, a) : 0x7400;
    if (a) pNtClose(a);
    s2 = share_open(&b, AC_R, SH_ALL, FILE_OPEN_);
    if (b) pNtClose(b);
    if (sec) pNtClose(sec);
    SAY("NtCreateFile/share_after_handle_closed_section_open", "section=%08lX second=%08lX", CODE(s), CODE(s2));

    /* 不许共享地开着：按名字查属性照样行 */
    share_open(&a, AC_R | AC_W, 0, FILE_OPEN_);
    s = pNtQueryAttributesFile(fi_path(&n, L"\\share.dat"), attr);
    if (a) pNtClose(a);
    SAY("NtQueryAttributesFile/while_share_none", "%08lX", CODE(s));

    /* 改名盖掉一个开着的文件：开着的那个许删和不许删 */
    for (i = 0; i < 2; i++) {
        fi_write(L"\\share_src.dat", "new");
        share_open(&a, AC_R, i ? SH_R | SH_W : SH_ALL, FILE_OPEN_);
        b = fi_open(L"\\share_src.dat", AC_DELETE, 0);
        s = b ? fi_rename(b, 1, L"\\share.dat", 1, 0, &info) : 0x7401;
        if (b) pNtClose(b);
        if (a) pNtClose(a);
        SAY(i ? "NtSetInformationFile/share_rename_over_open_no_delete" : "NtSetInformationFile/share_rename_over_open_share_all",
            "%08lX src=%d text=%s", CODE(s), fi_there(L"\\share_src.dat"), fi_text(L"\\share.dat"));
        fi_remove(L"\\share_src.dat");
        fi_write(L"\\share.dat", "0123456789abcdef");
    }
    fi_remove(L"\\share.dat");

    /* 另一个进程只许读地开着（ADR 0244 的子进程，3 号）：这里要写就不行 */
    xproc_one("NtCreateFile/other_process_share_read", 3);
    share_more();
}
