/* SPDX-License-Identifier: MIT
 * 设成「关掉时删除」（第五十一批）：NtSetInformationFile 第 13 类（FILE_DISPOSITION_INFORMATION，一个字节的 DeleteFile）
 * 和第 64 类（FILE_DISPOSITION_INFORMATION_EX，4 字节的 Flags：DELETE 1、POSIX_SEMANTICS 2、ON_CLOSE 8、
 * IGNORE_READONLY_ATTRIBUTE 0x10）。Wine 的 RemoveDirectoryW 走第 13 类，底座上删不掉文件夹就是缺这个。
 * 文档「ZwSetInformationFile」「FILE_DISPOSITION_INFORMATION」「FILE_DISPOSITION_INFORMATION_EX」「NtCreateFile」。只在整卷里问。
 * 每道题用新的文件或文件夹：建好关上，再照题目要的权限打开、设一次（或两次），然后问
 * held：开着的时候按名字查（NtQueryAttributesFile），again：开着的时候按名字再开一次，
 * mid：另外还开着一个句柄时，先关设的那个以后查（没有另一个句柄的题打 -），gone：全关了以后查。 */
#define DP_DELETE 0x10000
#define DP_READONLY 0x1 /* FILE_ATTRIBUTE_READONLY */

struct dp_case {
    const char *id;
    const WCHAR *leaf;
    int folder, child, readonly, other, delete_on_close, closed;
    ULONG access, cls, len, value, value2; /* value2 是 ~0 的不设第二次 */
};

static const struct dp_case dp_cases[] = {
    { "NtSetInformationFile/dispose_file", L"\\dp01.dat", 0, 0, 0, 0, 0, 0, DP_DELETE, 13, 1, 1, ~0u },
    { "NtSetInformationFile/dispose_false", L"\\dp02.dat", 0, 0, 0, 0, 0, 0, DP_DELETE, 13, 1, 0, ~0u },
    { "NtSetInformationFile/dispose_undo", L"\\dp03.dat", 0, 0, 0, 0, 0, 0, DP_DELETE, 13, 1, 1, 0 },
    { "NtSetInformationFile/dispose_len0", L"\\dp04.dat", 0, 0, 0, 0, 0, 0, DP_DELETE, 13, 0, 1, ~0u },
    { "NtSetInformationFile/dispose_len4", L"\\dp05.dat", 0, 0, 0, 0, 0, 0, DP_DELETE, 13, 4, 1, ~0u },
    { "NtSetInformationFile/dispose_no_delete_access", L"\\dp06.dat", 0, 0, 0, 0, 0, 0, 0x80, 13, 1, 1, ~0u },
    { "NtSetInformationFile/dispose_readonly", L"\\dp07.dat", 0, 0, 1, 0, 0, 0, DP_DELETE, 13, 1, 1, ~0u },
    { "NtSetInformationFile/dispose_other_open", L"\\dp08.dat", 0, 0, 0, 1, 0, 0, DP_DELETE, 13, 1, 1, ~0u },
    { "NtSetInformationFile/dispose_folder", L"\\dp09.dir", 1, 0, 0, 0, 0, 0, DP_DELETE, 13, 1, 1, ~0u },
    { "NtSetInformationFile/dispose_folder_not_empty", L"\\dp10.dir", 1, 1, 0, 0, 0, 0, DP_DELETE, 13, 1, 1, ~0u },
    { "NtSetInformationFile/dispose_folder_list_only", L"\\dp11.dir", 1, 0, 0, 0, 0, 0, 0x1, 13, 1, 1, ~0u },
    { "NtSetInformationFile/dispose_on_close_then_false", L"\\dp12.dat", 0, 0, 0, 0, 1, 0, DP_DELETE, 13, 1, 0, ~0u },
    { "NtSetInformationFile/dispose_closed_handle", L"\\dp13.dat", 0, 0, 0, 0, 0, 1, DP_DELETE, 13, 1, 1, ~0u },
    { "NtSetInformationFile/dispose_ex_delete", L"\\dp14.dat", 0, 0, 0, 0, 0, 0, DP_DELETE, 64, 4, 1, ~0u },
    { "NtSetInformationFile/dispose_ex_zero", L"\\dp15.dat", 0, 0, 0, 0, 0, 0, DP_DELETE, 64, 4, 0, ~0u },
    { "NtSetInformationFile/dispose_ex_posix", L"\\dp16.dat", 0, 0, 0, 1, 0, 0, DP_DELETE, 64, 4, 3, ~0u },
    { "NtSetInformationFile/dispose_ex_ignore_readonly", L"\\dp17.dat", 0, 0, 1, 0, 0, 0, DP_DELETE, 64, 4, 0x11, ~0u },
    { "NtSetInformationFile/dispose_ex_short", L"\\dp18.dat", 0, 0, 0, 0, 0, 0, DP_DELETE, 64, 1, 1, ~0u },
};

static NTS dp_set(HANDLE h, IOSB *io, ULONG cls, ULONG len, ULONG value)
{
    DECLSPEC_ALIGN(8) BYTE b[8] = {0};
    if (cls == 13) b[0] = (BYTE)value; else memcpy(b, &value, 4);
    io->u.Status = (NTS)0xa5a5a5a5; io->Information = 0xa5a5;
    return pNtSetInformationFile(h, io, b, len, cls);
}

static NTS dp_again(const WCHAR *leaf)
{
    struct fi_name n; IOSB io; HANDLE h = NULL;
    NTS s = pNtCreateFile(&h, FILE_READ_ATTRIBUTES | SYNCHRONIZE, fi_path(&n, leaf), &io, NULL, 0, 7, FILE_OPEN_, FILE_SYNC, NULL, 0);
    if (s >= 0 && h) pNtClose(h);
    return s;
}

static NTS dp_held(const WCHAR *leaf) { struct fi_name n; LONGLONG b[6]; return pNtQueryAttributesFile(fi_path(&n, leaf), b); }

static void dp_one(const struct dp_case *c)
{
    struct fi_name n; IOSB io; HANDLE h = NULL, other = NULL, child = NULL;
    WCHAR path[MAX_PATH * 3], sub[MAX_PATH * 3];
    char mid[16] = "-";
    NTS s, held, again, gone;
    ULONG kind = c->folder ? FILE_DIRECTORY : FILE_NON_DIRECTORY;
    swprintf(path, MAX_PATH * 3, L"%ls%ls", dir, c->leaf);
    swprintf(sub, MAX_PATH * 3, L"%ls\\c.dat", c->leaf);
    s = pNtCreateFile(&h, (c->folder ? 0x1 : 0x2) | SYNCHRONIZE, fi_path(&n, c->leaf), &io, NULL,
                      c->readonly ? DP_READONLY : 0, 7, FILE_CREATE_, FILE_SYNC | kind, NULL, 0);
    if (s < 0 || !h) { SAY(c->id, "setup=new status=%08lX", CODE(s)); return; }
    pNtClose(h); h = NULL;
    if (c->child) {
        s = pNtCreateFile(&child, 0x2 | SYNCHRONIZE, fi_path(&n, sub), &io, NULL, 0, 7, FILE_CREATE_, FILE_SYNC | FILE_NON_DIRECTORY, NULL, 0);
        if (s < 0 || !child) { SAY(c->id, "setup=child status=%08lX", CODE(s)); goto done; }
        pNtClose(child);
    }
    if (c->other) {
        s = pNtCreateFile(&other, FILE_READ_ATTRIBUTES | SYNCHRONIZE, fi_path(&n, c->leaf), &io, NULL, 0, 7, FILE_OPEN_, FILE_SYNC, NULL, 0);
        if (s < 0 || !other) { SAY(c->id, "setup=other status=%08lX", CODE(s)); other = NULL; goto done; }
    }
    s = pNtCreateFile(&h, c->access | SYNCHRONIZE, fi_path(&n, c->leaf), &io, NULL, 0, 7, FILE_OPEN_,
                      FILE_SYNC | kind | (c->delete_on_close ? NC_DELETE_ON_CLOSE : 0), NULL, 0);
    if (s < 0 || !h) { SAY(c->id, "setup=open status=%08lX", CODE(s)); h = NULL; goto done; }
    if (c->closed) { pNtClose(h); }
    s = dp_set(h, &io, c->cls, c->len, c->value);
    if (c->value2 != ~0u && s >= 0) s = dp_set(h, &io, c->cls, c->len, c->value2);
    if (c->closed) h = NULL;
    held = dp_held(c->leaf);
    again = dp_again(c->leaf);
    if (h) { pNtClose(h); h = NULL; }
    if (other) {
        snprintf(mid, sizeof(mid), "%08lX", CODE(dp_held(c->leaf)));
        pNtClose(other); other = NULL;
    }
    gone = dp_held(c->leaf);
    SAY(c->id, "%08lX io=%08lX info=%llx held=%08lX again=%08lX mid=%s gone=%08lX",
        CODE(s), CODE(io.u.Status), HEX(io.Information), CODE(held), CODE(again), mid, CODE(gone));
done:
    if (h) pNtClose(h);
    if (other) pNtClose(other);
    SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
    if (c->child) fi_remove(sub);
    fi_remove(c->leaf);
}

static void q_dispose(void)
{
    unsigned i;
    for (i = 0; i < sizeof(dp_cases) / sizeof(dp_cases[0]); ++i)
        dp_one(&dp_cases[i]);
}
