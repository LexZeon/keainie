/* SPDX-License-Identifier: MIT
 * 第五十六批（ADR 0256，Claude 出的题）：两个名字各设删除、第 72 类 FileLinkInformationEx、第 9 类的边界。整卷 q_hardlink 后。
 * 只在本轮试卷建的新目录内建新文件、文件夹，单次，不等不重试。
 * 公开依据 FILE_LINK_INFORMATION（Flags：1 替换、2 POSIX、8 不继承存储保留区、0x40 忽略只读）、FILE_DISPOSITION_INFORMATION、
 * FILE_DISPOSITION_INFORMATION_EX、FILE_NAME_INFORMATION、ZwQueryInformationFile、FILE_STANDARD_INFORMATION。
 * lk 为建链接 状态；oa/ob 为经 x/y 打开 状态；sa/sb 为设删除 状态:IOSB状态:Information；la/lb 为第 5 类 状态:链接数:正在删；
 * x/y 为按名查属性；set 为第 72 类 状态:IOSB状态:Information；rb 为经开着的 B 读到的首字节；
 * q 为第 9 类 状态:IOSB状态:Information（是 4 加全名的长度打 all），len 为名字长度那一格（是全名的长度打 full），name 为和「目录去掉盘符 + 名字」比：same 一样、part:k 前 k 个字一样、
 * 不一样给最后一段；mx/my 为最后读到的首字节（没有是 -）。所有 NT 数值为十六进制。 */

/* ---- 一、两个名字各开一个，各设删除 ---- */
enum l2_two { l2_cancel, l2_both_a, l2_both_b, l2_seen, l2_posix_y };
struct l2_two_case { const char *id; enum l2_two op; };
static const struct l2_two_case l2_two_cases[] = {
    /* 经 x 设删除，经 y 设不删：取消得了 x 的吗 */
    { "NtSetInformationFile/link2_y_cancels_x", l2_cancel },
    /* 两个名字都设删除，先关 x 的、先关 y 的 */
    { "NtSetInformationFile/link2_both_close_x_first", l2_both_a },
    { "NtSetInformationFile/link2_both_close_y_first", l2_both_b },
    /* 只经 y 设删除：经 x 开的看得到吗 */
    { "NtSetInformationFile/link2_y_seen_from_x", l2_seen },
    /* 经 y 照 POSIX 删（第 64 类 3）：y 马上没，x 的链接数 */
    { "NtSetInformationFile/link2_posix_y", l2_posix_y },
};

static void l2_names(WCHAR *x, WCHAR *y, const char *kind, unsigned i)
{
    swprintf(x, 24, L"\\l2%hsx%02u.dat", kind, i);
    swprintf(y, 24, L"\\l2%hsy%02u.dat", kind, i);
}

/* 用只有同步权限的句柄建链接（第 11 类，第五十五批答过：能建） */
static int l2_link(const WCHAR *from, const WCHAR *to)
{
    struct fi_rename_info r; IOSB io; HANDLE h = NULL; NTS s;
    ULONG at = (ULONG)offsetof(struct fi_rename_info, name);
    struct fi_name n;
    s = pNtCreateFile(&h, SYNCHRONIZE, fi_path(&n, from), &io, NULL, 0, 7, FILE_OPEN_, FILE_SYNC | FILE_NON_DIRECTORY, NULL, 0);
    if (s < 0 || !h) { printf(" lk=open:%08lX", CODE(s)); return 0; }
    memset(&r, 0, sizeof(r));
    swprintf(r.name, MAX_PATH * 3, L"\\??\\%ls%ls", dir, to);
    r.bytes = (ULONG)wcslen(r.name) * 2;
    s = pNtSetInformationFile(h, &io, &r, at + r.bytes, 11);
    pNtClose(h);
    printf(" lk=%08lX", CODE(s));
    return !s;
}

static void l2_snap(const char *label, const WCHAR *x, const WCHAR *y)
{
    printf(" %s[x=%08lX y=%08lX]", label, CODE(dp_held(x)), CODE(dp_held(y)));
}

static void l2_cleanup(const WCHAR *x, const WCHAR *y)
{
    WCHAR path[MAX_PATH * 3];
    const WCHAR *files[] = { x, y };
    unsigned k;
    for (k = 0; k < 2; ++k) {
        swprintf(path, MAX_PATH * 3, L"%ls%ls", dir, files[k]);
        SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
        if (!DeleteFileW(path) && GetLastError() != ERROR_FILE_NOT_FOUND) printf(" cleanup=%u:%lu", k, GetLastError());
    }
}

static void l2_two_one(unsigned i)
{
    const struct l2_two_case *c = &l2_two_cases[i];
    WCHAR x[24], y[24];
    HANDLE a = NULL, b = NULL;
    ULONG access = DELETE | FILE_READ_ATTRIBUTES | SYNCHRONIZE;
    l2_names(x, y, "t", i);
    printf("%s\tnew", c->id);
    if (!dir[0]) { printf(" setup=dir\n"); return; }
    if (!lk_create(x, 'X', 0) || !l2_link(x, y)) goto done;
    if (!(a = lk_open(x, access, 0, "oa")) || !(b = lk_open(y, access, 0, "ob"))) goto done;
    switch (c->op) {
    case l2_cancel: d2_set(a, "sa", 13, 1, 1); d2_set(b, "sb", 13, 1, 0); break;
    case l2_both_a: case l2_both_b: d2_set(a, "sa", 13, 1, 1); d2_set(b, "sb", 13, 1, 1); break;
    case l2_seen: d2_set(b, "sb", 13, 1, 1); break;
    case l2_posix_y: d2_set(b, "sb", 64, 4, 3); break;
    }
    lk_links("la", a); lk_links("lb", b);
    l2_snap("set", x, y);
    if (c->op == l2_both_b || c->op == l2_posix_y) {
        lk_close(&b, "cb"); l2_snap("afterB", x, y);
        lk_close(&a, "ca");
    } else {
        lk_close(&a, "ca"); l2_snap("afterA", x, y);
        lk_close(&b, "cb");
    }
    l2_snap("last", x, y);
    printf(" mx=%c my=%c", lk_marker(x), lk_marker(y));
done:
    lk_close(&b, "endB"); lk_close(&a, "endA");
    l2_cleanup(x, y);
    printf("\n");
}

/* ---- 二、第 72 类 FileLinkInformationEx 的 Flags ---- */
enum l2_target { l2_none, l2_exists, l2_open, l2_readonly };
struct l2_ex_case { const char *id; ULONG flags; enum l2_target target; int cut; };
static const struct l2_ex_case l2_ex_cases[] = {
    { "NtSetInformationFile/link2_ex_none", 0, l2_none, 0 },
    { "NtSetInformationFile/link2_ex_exists", 0, l2_exists, 0 },
    { "NtSetInformationFile/link2_ex_replace", 1, l2_exists, 0 },
    /* POSIX：替换时目标开着也行（文档），开着的句柄还读得到原来的 */
    { "NtSetInformationFile/link2_ex_open_target_replace", 1, l2_open, 0 },
    { "NtSetInformationFile/link2_ex_open_target_posix", 3, l2_open, 0 },
    { "NtSetInformationFile/link2_ex_posix_without_replace", 2, l2_exists, 0 },
    /* 目标只读：只替换、再加忽略只读 */
    { "NtSetInformationFile/link2_ex_readonly_target", 1, l2_readonly, 0 },
    { "NtSetInformationFile/link2_ex_ignore_readonly", 0x41, l2_readonly, 0 },
    /* 不继承存储保留区（不要别的权限）、文档里没有的位、长度比头还短 */
    { "NtSetInformationFile/link2_ex_suppress_reserve", 8, l2_none, 0 },
    { "NtSetInformationFile/link2_ex_unknown_flag", 0x200, l2_none, 0 },
    { "NtSetInformationFile/link2_ex_short", 0, l2_none, 1 },
};

static void l2_ex_one(unsigned i)
{
    const struct l2_ex_case *c = &l2_ex_cases[i];
    WCHAR x[24], y[24];
    struct fi_rename_info r; IOSB io;
    HANDLE a = NULL, b = NULL; NTS s;
    ULONG at = (ULONG)offsetof(struct fi_rename_info, name);
    l2_names(x, y, "e", i);
    printf("%s\tnew", c->id);
    if (!dir[0]) { printf(" setup=dir\n"); return; }
    if (!lk_create(x, 'X', 0)) goto done;
    if (c->target != l2_none && !lk_create(y, 'Y', 0)) goto done;
    if (c->target == l2_readonly) {
        WCHAR path[MAX_PATH * 3];
        swprintf(path, MAX_PATH * 3, L"%ls%ls", dir, y);
        if (!SetFileAttributesW(path, FILE_ATTRIBUTE_READONLY)) { printf(" setup=readonly:%lu", GetLastError()); goto done; }
    }
    if (c->target == l2_open && !(b = lk_open(y, FILE_READ_DATA | SYNCHRONIZE, 0, "ob"))) goto done;
    if (!(a = lk_open(x, SYNCHRONIZE, 0, "oa"))) goto done;

    memset(&r, 0, sizeof(r)); r.flags = c->flags;
    swprintf(r.name, MAX_PATH * 3, L"\\??\\%ls%ls", dir, y);
    r.bytes = (ULONG)wcslen(r.name) * 2;
    io.u.Status = (NTS)0xa5a5a5a5; io.Information = 0xa5a5;
    s = pNtSetInformationFile(a, &io, &r, c->cut ? at - 4 : at + r.bytes, 72);
    printf(" set=%08lX:%08lX:%llx", CODE(s), CODE(io.u.Status), HEX(io.Information));
    printf(" x=%08lX y=%08lX", CODE(dp_held(x)), CODE(dp_held(y)));
    if (b) {
        char val = 0; DWORD n = 0; LARGE_INTEGER zero; zero.QuadPart = 0;
        BOOL ok = SetFilePointerEx(b, zero, NULL, FILE_BEGIN) && ReadFile(b, &val, 1, &n, NULL);
        printf(" rb=%c", ok && n == 1 && (val == 'X' || val == 'Y') ? val : '?');
    }
    if (!s) lk_look_y(y);
    lk_close(&b, "cb");
    lk_close(&a, "ca");
    printf(" mx=%c my=%c", lk_marker(x), lk_marker(y));
done:
    lk_close(&b, "endB"); lk_close(&a, "endA");
    l2_cleanup(x, y);
    printf("\n");
}

/* ---- 三、第 9 类（FileNameInformation）的边界 ---- */
enum nm_what { nm_file, nm_folder, nm_root, nm_case };
struct nm_case { const char *id; enum nm_what what; ULONG access, room; };
static const struct nm_case nm_cases[] = {
    /* 放名字的地方：够、只够长度那一格、长度加 2 个字、长度加 3 个字（单数字节） */
    { "NtQueryInformationFile/name_whole", nm_file, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 0 },
    { "NtQueryInformationFile/name_room_4", nm_file, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 4 },
    { "NtQueryInformationFile/name_room_8", nm_file, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 8 },
    { "NtQueryInformationFile/name_room_11", nm_file, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 11 },
    { "NtQueryInformationFile/name_room_3", nm_file, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 3 },
    /* 只有同步权限的句柄 */
    { "NtQueryInformationFile/name_sync_only", nm_file, SYNCHRONIZE, 0 },
    /* 文件夹、盘的根 */
    { "NtQueryInformationFile/name_folder", nm_folder, FILE_LIST_DIRECTORY | SYNCHRONIZE, 0 },
    { "NtQueryInformationFile/name_root", nm_root, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 0 },
    /* 建的时候小写，用大写打开：答哪种写法 */
    { "NtQueryInformationFile/name_open_case", nm_case, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 0 },
};

static void nm_one(unsigned i)
{
    const struct nm_case *c = &nm_cases[i];
    WCHAR leaf[24], upper[24], expect[MAX_PATH * 3];
    struct { ULONG bytes; WCHAR name[MAX_PATH * 3]; } got;
    struct fi_name n; IOSB io; HANDLE h = NULL; NTS s;
    ULONG room = c->room ? c->room : (ULONG)sizeof(got) - sizeof(WCHAR);
    unsigned k;
    swprintf(leaf, 24, c->what == nm_folder ? L"\\nmd%02u" : L"\\nmx%02u.dat", i);
    printf("%s\tnew", c->id);
    if (!dir[0]) { printf(" setup=dir\n"); return; }
    if (c->what == nm_root) {
        /* 试卷目录所在的盘的根：「X:」去掉，只剩「\」 */
        WCHAR root[8];
        swprintf(root, 8, L"%lc:\\", dir[0]);
        swprintf(n.text, MAX_PATH * 3, L"\\??\\%ls", root);
        ustr(&n.u, n.text); oattr(&n.o, NULL, &n.u);
        s = pNtCreateFile(&h, c->access, &n.o, &io, NULL, 0, 7, FILE_OPEN_, FILE_SYNC | FILE_DIRECTORY, NULL, 0);
        wcscpy(expect, L"\\");
    } else {
        if (!lk_create(leaf, 'X', c->what == nm_folder)) goto done;
        wcscpy(upper, leaf);
        if (c->what == nm_case)
            for (k = 0; upper[k]; ++k) if (upper[k] >= L'a' && upper[k] <= L'z') upper[k] = (WCHAR)(upper[k] - 32);
        s = pNtCreateFile(&h, c->access, fi_path(&n, upper), &io, NULL, 0, 7, FILE_OPEN_,
                          FILE_SYNC | (c->what == nm_folder ? FILE_DIRECTORY : FILE_NON_DIRECTORY), NULL, 0);
        swprintf(expect, MAX_PATH * 3, L"%ls%ls", dir + 2, leaf);
    }
    printf(" open=%08lX", CODE(s));
    if (s < 0 || !h) goto done;
    memset(&got, 0xa5, sizeof(got));
    io.u.Status = (NTS)0xa5a5a5a5; io.Information = 0xa5a5;
    s = pNtQueryInformationFile(h, &io, &got, room, 9);
    /* 名字的长度跟着试卷目录（里面有进程号）变：和应有的比，一样打 full（长度那一格）、all（Information 是 4 加全名） */
    {
        ULONG full_bytes = (ULONG)wcslen(expect) * 2;
        printf(" q=%08lX:%08lX:", CODE(s), CODE(io.u.Status));
        if (io.Information == 4 + full_bytes) printf("all"); else printf("%llx", HEX(io.Information));
        if (got.bytes == full_bytes) printf(" len=full"); else printf(" len=%lx", (unsigned long)got.bytes);
    }
    if (s >= 0 && got.bytes != 0xa5a5a5a5) {
        /* 写了几个字：给的地方减去长度那一格，和名字的长度，取小的 */
        ULONG have = (room > 4 ? room - 4 : 0) / 2, want = got.bytes / 2, full = (ULONG)wcslen(expect), same = 0;
        if (have > want) have = want;
        if (have >= MAX_PATH * 3) have = MAX_PATH * 3 - 1;
        while (same < have && same < full && got.name[same] == expect[same]) ++same;
        if (same == have && want == full && have == want) printf(" name=same");
        else if (same == have && want == full) printf(" name=part:%lu after=%04x", (unsigned long)have, (unsigned)got.name[have]);
        else {
            const WCHAR *last;
            got.name[have] = 0;
            last = wcsrchr(got.name, L'\\');
            printf(" name=diff:%lu:%lu:%ls", (unsigned long)same, (unsigned long)want, last ? last : got.name);
        }
    }
done:
    if (h) pNtClose(h);
    if (c->what != nm_root) {
        WCHAR path[MAX_PATH * 3];
        swprintf(path, MAX_PATH * 3, L"%ls%ls", dir, leaf);
        if (c->what == nm_folder ? !RemoveDirectoryW(path) : !DeleteFileW(path))
            if (GetLastError() != ERROR_FILE_NOT_FOUND) printf(" cleanup=%lu", GetLastError());
    }
    printf("\n");
}

static void q_hardlink2(void)
{
    unsigned i;
    for (i = 0; i < sizeof(l2_two_cases) / sizeof(l2_two_cases[0]); ++i) l2_two_one(i);
    for (i = 0; i < sizeof(l2_ex_cases) / sizeof(l2_ex_cases[0]); ++i) l2_ex_one(i);
    for (i = 0; i < sizeof(nm_cases) / sizeof(nm_cases[0]); ++i) nm_one(i);
}
