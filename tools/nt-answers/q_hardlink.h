/* SPDX-License-Identifier: MIT
 * 第五十五批（ADR 0254，Claude 出的题）。整卷 q_dispose2 后。只在本轮试卷建的新目录内建新文件、文件夹，单次，不等不重试。
 * 公开依据 FILE_LINK_INFORMATION、ZwSetInformationFile、FILE_STANDARD_INFORMATION、FILE_NAME_INFORMATION、CreateHardLinkW。
 * oa/ob 为打开 状态；set 为第 11 类 状态:IOSB状态:Information；x/y/z 为按名查属性；
 * ly 为经 y 新开句柄查第 5 类 状态:链接数，ny 为它查第 9 类 状态:最后一段名字；la 为经 A 查第 5 类（A 有读属性权限时）；
 * mx/my/mz 为最后读到的首字节（没有是 -）。所有 NT 数值为十六进制。 */
enum lk_op { lk_plain, lk_exists, lk_open_target, lk_pending, lk_self, lk_folder, lk_short, lk_nodir, lk_rename };
struct lk_case { const char *id; enum lk_op op; ULONG access, replace; int simple; };
static const struct lk_case lk_cases[] = {
    /* 源句柄要什么权限：只有同步（Wine 的 CreateHardLinkW 这么开）、加读属性；只给名字时在源所在的文件夹里建 */
    { "NtSetInformationFile/link_sync", lk_plain, SYNCHRONIZE, 0, 0 },
    { "NtSetInformationFile/link_read_attr", lk_plain, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 0, 0 },
    { "NtSetInformationFile/link_simple_name", lk_plain, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 0, 1 },
    /* 目标已经有了：不替换、替换；替换时目标开着、目标正在删 */
    { "NtSetInformationFile/link_exists", lk_exists, SYNCHRONIZE, 0, 0 },
    { "NtSetInformationFile/link_exists_replace", lk_exists, SYNCHRONIZE, 1, 0 },
    { "NtSetInformationFile/link_open_target_replace", lk_open_target, SYNCHRONIZE, 1, 0 },
    { "NtSetInformationFile/link_pending_target_replace", lk_pending, SYNCHRONIZE, 1, 0 },
    /* 链接到自己的名字、源是文件夹、长度比头还短、目标文件夹没有 */
    { "NtSetInformationFile/link_self", lk_self, SYNCHRONIZE, 0, 0 },
    { "NtSetInformationFile/link_self_replace", lk_self, SYNCHRONIZE, 1, 0 },
    { "NtSetInformationFile/link_folder", lk_folder, SYNCHRONIZE, 0, 0 },
    { "NtSetInformationFile/link_short", lk_short, SYNCHRONIZE, 0, 0 },
    { "NtSetInformationFile/link_no_folder", lk_nodir, SYNCHRONIZE, 0, 0 },
    /* 建了链接，再经 x 打开的 A 改名成 z：改的是 x 这个名字，y 不动 */
    { "NtSetInformationFile/link_then_rename", lk_rename, DELETE | FILE_READ_ATTRIBUTES | SYNCHRONIZE, 0, 0 },
};

struct lk_names { WCHAR x[24], y[24], z[24], d[24], none[40]; };

static void lk_make_names(struct lk_names *n, unsigned i)
{
    swprintf(n->x, 24, L"\\lkx%02u.dat", i);
    swprintf(n->y, 24, L"\\lky%02u.dat", i);
    swprintf(n->z, 24, L"\\lkz%02u.dat", i);
    swprintf(n->d, 24, L"\\lkd%02u", i);
    swprintf(n->none, 40, L"\\lknone%02u\\lky%02u.dat", i, i);
}

static int lk_create(const WCHAR *leaf, char marker, int folder)
{
    struct fi_name n; IOSB io; HANDLE h = NULL; DWORD done = 0; BOOL ok = TRUE;
    NTS s = pNtCreateFile(&h, (folder ? FILE_LIST_DIRECTORY : FILE_WRITE_DATA) | SYNCHRONIZE, fi_path(&n, leaf), &io,
                          NULL, 0, 7, FILE_CREATE_, FILE_SYNC | (folder ? FILE_DIRECTORY : FILE_NON_DIRECTORY), NULL, 0);
    if (s < 0 || !h) { printf(" setup=create:%08lX", CODE(s)); return 0; }
    if (!folder) ok = WriteFile(h, &marker, 1, &done, NULL) && done == 1;
    s = pNtClose(h);
    if (!ok || s) { printf(" setup=seed"); return 0; }
    return 1;
}

static HANDLE lk_open(const WCHAR *leaf, ULONG access, int folder, const char *label)
{
    struct fi_name n; IOSB io; HANDLE h = NULL;
    NTS s = pNtCreateFile(&h, access, fi_path(&n, leaf), &io, NULL, 0, 7, FILE_OPEN_,
                          FILE_SYNC | (folder ? FILE_DIRECTORY : FILE_NON_DIRECTORY), NULL, 0);
    printf(" %s=%08lX", label, CODE(s));
    return s < 0 ? NULL : h;
}

static void lk_links(const char *label, HANDLE h)
{
    struct d2_std a; IOSB io; NTS s;
    memset(&a, 0xa5, sizeof(a));
    s = pNtQueryInformationFile(h, &io, &a, sizeof(a), 5);
    printf(" %s=%08lX", label, CODE(s));
    if (!s) printf(":%lx:%x", (unsigned long)a.links, (unsigned)a.pending);
}

/* 经 y 新开一个只读属性的句柄：第 5 类的链接数、第 9 类名字的最后一段 */
static void lk_look_y(const WCHAR *leaf)
{
    struct fi_name n; IOSB io; HANDLE h = NULL;
    struct { ULONG bytes; WCHAR name[MAX_PATH * 3]; } name;
    const WCHAR *last; NTS s;
    s = pNtCreateFile(&h, FILE_READ_ATTRIBUTES | SYNCHRONIZE, fi_path(&n, leaf), &io, NULL, 0, 7, FILE_OPEN_, FILE_SYNC, NULL, 0);
    if (s < 0 || !h) { printf(" ly=%08lX", CODE(s)); return; }
    lk_links("ly", h);
    memset(&name, 0, sizeof(name));
    s = pNtQueryInformationFile(h, &io, &name, sizeof(name) - sizeof(WCHAR), 9);
    printf(" ny=%08lX", CODE(s));
    if (!s) {
        last = wcsrchr(name.name, L'\\');
        printf(":%ls", last ? last + 1 : name.name);
    }
    pNtClose(h);
}

static char lk_marker(const WCHAR *leaf)
{
    WCHAR path[MAX_PATH * 3]; DWORD n = 0; char val = 0; BOOL ok; HANDLE h;
    swprintf(path, MAX_PATH * 3, L"%ls%ls", dir, leaf);
    h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return '-';
    ok = ReadFile(h, &val, 1, &n, NULL); CloseHandle(h);
    return ok && n == 1 && (val == 'X' || val == 'Y') ? val : '?';
}

static void lk_close(HANDLE *h, const char *label)
{
    if (!*h) return;
    printf(" %s=%08lX", label, CODE(pNtClose(*h)));
    *h = NULL;
}

static void lk_one(unsigned i)
{
    const struct lk_case *c = &lk_cases[i];
    struct lk_names n; struct fi_rename_info r; IOSB io;
    HANDLE a = NULL, b = NULL; NTS s;
    ULONG at = (ULONG)offsetof(struct fi_rename_info, name);
    const WCHAR *source, *target;
    int folder = c->op == lk_folder;
    lk_make_names(&n, i);
    printf("%s\tnew", c->id);
    if (!dir[0]) { printf(" setup=dir\n"); return; }
    source = folder ? n.d : n.x;
    target = c->op == lk_self ? n.x : c->op == lk_nodir ? n.none : n.y;
    if (!lk_create(source, 'X', folder)) goto done;
    if ((c->op == lk_exists || c->op == lk_open_target || c->op == lk_pending) && !lk_create(n.y, 'Y', 0)) goto done;
    if (!(a = lk_open(source, c->access, folder, "oa"))) goto done;
    if (c->op == lk_open_target && !(b = lk_open(n.y, FILE_READ_DATA | SYNCHRONIZE, 0, "ob"))) goto done;
    if (c->op == lk_pending) {
        BYTE one = 1;
        if (!(b = lk_open(n.y, DELETE | SYNCHRONIZE, 0, "ob"))) goto done;
        printf(" pend=%08lX", CODE(pNtSetInformationFile(b, &io, &one, 1, 13)));
    }

    memset(&r, 0, sizeof(r)); r.flags = c->replace;
    if (c->simple) wcscpy(r.name, target + 1); else swprintf(r.name, MAX_PATH * 3, L"\\??\\%ls%ls", dir, target);
    r.bytes = (ULONG)wcslen(r.name) * 2;
    io.u.Status = (NTS)0xa5a5a5a5; io.Information = 0xa5a5;
    s = pNtSetInformationFile(a, &io, &r, c->op == lk_short ? at - 4 : at + r.bytes, 11);
    printf(" set=%08lX:%08lX:%llx", CODE(s), CODE(io.u.Status), HEX(io.Information));

    printf(" x=%08lX y=%08lX", CODE(dp_held(source)), CODE(dp_held(n.y)));
    if (!s && c->op != lk_self) lk_look_y(n.y);
    if (c->access & FILE_READ_ATTRIBUTES) lk_links("la", a);
    if (c->op == lk_rename && !s) {
        ULONG_PTR info;
        s = fi_rename(a, 0, n.z, 1, 0, &info);
        printf(" ren=%08lX:%llx x=%08lX y=%08lX z=%08lX", CODE(s), HEX(info), CODE(dp_held(n.x)), CODE(dp_held(n.y)),
               CODE(dp_held(n.z)));
        lk_links("la", a);
        lk_look_y(n.y);
    }
    lk_close(&b, "cb");
    lk_close(&a, "ca");
    if (!folder) printf(" mx=%c my=%c mz=%c", lk_marker(n.x), lk_marker(n.y), lk_marker(n.z));
done:
    lk_close(&b, "endB"); lk_close(&a, "endA");
    {
        WCHAR path[MAX_PATH * 3];
        const WCHAR *files[] = { n.x, n.y, n.z };
        unsigned k;
        for (k = 0; k < 3; ++k) {
            swprintf(path, MAX_PATH * 3, L"%ls%ls", dir, files[k]);
            if (!DeleteFileW(path) && GetLastError() != ERROR_FILE_NOT_FOUND) printf(" cleanup=%u:%lu", k, GetLastError());
        }
        swprintf(path, MAX_PATH * 3, L"%ls%ls", dir, n.d);
        if (folder && !RemoveDirectoryW(path)) printf(" cleanup=d:%lu", GetLastError());
    }
    printf("\n");
}

static void q_hardlink(void)
{
    unsigned i;
    for (i = 0; i < sizeof(lk_cases) / sizeof(lk_cases[0]); ++i) lk_one(i);
}
