/* SPDX-License-Identifier: MIT
 * 真程序要的文件信息（ADR 0241，Lua、SQLite 在底座上停在这里）：按名字查全部属性（NtQueryFullAttributesFile）、
 * 按句柄查基本信息（NtQueryInformationFile 第 4 类）、改名（NtSetInformationFile 第 10 类）。只在整卷里问。
 * 文档「NtQueryFullAttributesFile」「FILE_NETWORK_OPEN_INFORMATION」（建立、访问、写、改动 4 个时间，分配量、文件尾，各 8 字节，
 * 再是 4 字节的属性）、「FILE_BASIC_INFORMATION」、「FILE_RENAME_INFORMATION」（64 位：替换不替换在 0、根在 8、名字的字节数在 16、
 * 名字在 20）、「ZwSetInformationFile」。时间每台机器不一样，只问和 NtQueryAttributesFile 答的一不一样。 */

static NTS (NTAPI *pNtQueryFullAttributesFile)(OATTR *, void *);

struct fi_name { USTR u; OATTR o; WCHAR text[MAX_PATH * 3]; };
/* 测试文件夹（w.txt 所在的）里的 leaf，从 \??\ 写起；leaf 是空的就是文件夹自己 */
static OATTR *fi_path(struct fi_name *n, const WCHAR *leaf)
{
    swprintf(n->text, MAX_PATH * 3, L"\\??\\%ls%ls", dir, leaf);
    ustr(&n->u, n->text); oattr(&n->o, NULL, &n->u);
    return &n->o;
}
static int fi_there(const WCHAR *leaf) { struct fi_name n; LONGLONG b[6]; return !pNtQueryAttributesFile(fi_path(&n, leaf), b); }
static HANDLE fi_open(const WCHAR *leaf, ULONG access, ULONG options)
{
    struct fi_name n; IOSB io; HANDLE h = NULL;
    return pNtCreateFile(&h, access | SYNCHRONIZE, fi_path(&n, leaf), &io, NULL, 0, 7, FILE_OPEN_, FILE_SYNC | options, NULL, 0) ? NULL : h;
}
static void fi_write(const WCHAR *leaf, const char *text)
{
    WCHAR p[MAX_PATH * 3]; DWORD n; HANDLE f;
    swprintf(p, MAX_PATH * 3, L"%ls%ls", dir, leaf);
    f = CreateFileW(p, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, text, (DWORD)strlen(text), &n, NULL); CloseHandle(f);
}
static const char *fi_text(const WCHAR *leaf)
{
    static char text[64]; WCHAR p[MAX_PATH * 3]; DWORD n = 0; HANDLE f;
    swprintf(p, MAX_PATH * 3, L"%ls%ls", dir, leaf);
    f = CreateFileW(p, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return "-";
    ReadFile(f, text, sizeof(text) - 1, &n, NULL); CloseHandle(f);
    text[n] = 0; return text;
}
static void fi_remove(const WCHAR *leaf)
{
    WCHAR p[MAX_PATH * 3];
    swprintf(p, MAX_PATH * 3, L"%ls%ls", dir, leaf);
    if (!DeleteFileW(p)) RemoveDirectoryW(p);
}

/* 按名字查全部属性：成功时打分配量、文件尾、属性、属性后面 4 个字节，建立和写的时间跟 NtQueryAttributesFile 的一不一样 */
static void fi_full(const char *id, const WCHAR *leaf)
{
    struct fi_name n; LONGLONG b[8], a[6]; NTS s; int i, same;
    for (i = 0; i < 8; i++) b[i] = ATTR_UNTOUCHED;
    s = pNtQueryFullAttributesFile(fi_path(&n, leaf), b);
    if (s) { SAY(id, "%08lX untouched=%d", CODE(s), b[0] == ATTR_UNTOUCHED && b[6] == ATTR_UNTOUCHED); return; }
    same = !pNtQueryAttributesFile(fi_path(&n, leaf), a) && a[0] == b[0] && a[2] == b[2];
    SAY(id, "%08lX alloc=%llx eof=%llx attributes=%lx after=%lx same_times=%d tail=%d", CODE(s), HEX(b[4]), HEX(b[5]),
        (unsigned long)(b[6] & 0xffffffff), (unsigned long)((unsigned long long)b[6] >> 32), same, b[7] == ATTR_UNTOUCHED);
}

/* 按句柄查基本信息（第 4 类），给 len 个字节：打 Information、属性、属性后面 4 个字节、第 40 个字节以后动没动，时间和按名字查的一不一样 */
static void fi_basic(const char *id, HANDLE h, const WCHAR *leaf, ULONG len)
{
    struct fi_name n; LONGLONG b[7], a[6]; IOSB io; NTS s; int i, same;
    for (i = 0; i < 7; i++) b[i] = ATTR_UNTOUCHED;
    io.Information = 0xa5a5;
    s = pNtQueryInformationFile(h, &io, b, len, 4);
    if (s) { SAY(id, "%08lX untouched=%d", CODE(s), b[0] == ATTR_UNTOUCHED && b[4] == ATTR_UNTOUCHED); return; }
    same = !pNtQueryAttributesFile(fi_path(&n, leaf), a) && a[0] == b[0] && a[2] == b[2];
    SAY(id, "%08lX info=%llx attributes=%lx after=%lx same_times=%d tail=%d", CODE(s), HEX(io.Information),
        (unsigned long)(b[4] & 0xffffffff), (unsigned long)((unsigned long long)b[4] >> 32), same, b[5] == ATTR_UNTOUCHED);
}

/* 改名（第 10 类）。full 为真时名字是测试文件夹里的 target、从 \\??\\ 写起，不然就照 target 原样。给的长度：how 是 0 时
 * 名字前面的（64 位 20 字节，32 位 12）加名字的字节数，1 时名字前面的少 4 个字节，2 时名字前面的多 4 个字节（比名字短） */
struct fi_rename_info { ULONG flags; HANDLE root; ULONG bytes; WCHAR name[MAX_PATH * 3]; };
static NTS fi_rename(HANDLE h, ULONG replace, const WCHAR *target, int full, int how, ULONG_PTR *info)
{
    struct fi_rename_info r; IOSB io; NTS s; ULONG at = (ULONG)offsetof(struct fi_rename_info, name);
    memset(&r, 0, sizeof(r)); r.flags = replace;
    if (full) swprintf(r.name, MAX_PATH * 3, L"\\??\\%ls%ls", dir, target); else wcscpy(r.name, target);
    r.bytes = (ULONG)wcslen(r.name) * 2;
    io.Information = 0xa5a5;
    s = pNtSetInformationFile(h, &io, &r, how == 1 ? at - 4 : how == 2 ? at + 4 : at + r.bytes, 10);
    if (info) *info = s ? 0xa5a5 : io.Information;
    return s;
}

static void q_fileinfo(void)
{
    HANDLE h, other; NTS s; ULONG_PTR info; struct fi_name n;

    pNtQueryFullAttributesFile = (void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryFullAttributesFile");
    if (!pNtQueryFullAttributesFile) { SAY("NtQueryFullAttributesFile/there", "0"); return; }
    fi_remove(L"\\r1.txt"); fi_remove(L"\\r2.txt"); fi_remove(L"\\fi_sub"); fi_remove(L"\\fi_sub2");

    /* 按名字查全部属性：8 个字节的文件、文件夹、没有的、文件夹没有的、放答案的地方是空的 */
    set_file("abcdefgh");
    fi_full("NtQueryFullAttributesFile/file", L"\\w.txt");
    fi_full("NtQueryFullAttributesFile/folder", L"");
    fi_full("NtQueryFullAttributesFile/missing", L"\\none.txt");
    fi_full("NtQueryFullAttributesFile/missing_folder", L"\\none\\b.txt");
    st("NtQueryFullAttributesFile/null_buffer", pNtQueryFullAttributesFile(fi_path(&n, L"\\w.txt"), NULL));

    /* 按句柄查基本信息：文件、文件夹、少一个字节、多给 8 个字节、打开时没要读属性的权限 */
    h = fi_open(L"\\w.txt", FILE_READ_ATTRIBUTES, FILE_NON_DIRECTORY);
    fi_basic("NtQueryInformationFile/basic_file", h, L"\\w.txt", 40);
    fi_basic("NtQueryInformationFile/basic_short", h, L"\\w.txt", 39);
    fi_basic("NtQueryInformationFile/basic_long", h, L"\\w.txt", 48);
    pNtClose(h);
    h = fi_open(L"", FILE_READ_ATTRIBUTES, FILE_DIRECTORY);
    fi_basic("NtQueryInformationFile/basic_folder", h, L"", 40);
    pNtClose(h);
    h = fi_open(L"\\w.txt", FILE_READ_DATA, FILE_NON_DIRECTORY);
    fi_basic("NtQueryInformationFile/basic_without_read_attributes", h, L"\\w.txt", 40);
    pNtClose(h);

    /* 改名：照常改、名字只有一段、目标已经有了替不替换、目标开着、没有删除权限、长度不够、名字比给的长、目标文件夹没有、
     * 目标是文件夹、只改大小写、改文件夹的名字 */
    set_file("abc");
    h = fi_open(L"\\w.txt", DELETE, FILE_NON_DIRECTORY);
    s = fi_rename(h, 0, L"\\r1.txt", 1, 0, &info);
    SAY("NtSetInformationFile/rename", "%08lX info=%llx old=%d new=%d text=%s", CODE(s), HEX(info), fi_there(L"\\w.txt"), fi_there(L"\\r1.txt"), fi_text(L"\\r1.txt"));
    pNtClose(h);
    SAY("NtSetInformationFile/rename_after_close", "old=%d new=%d", fi_there(L"\\w.txt"), fi_there(L"\\r1.txt"));

    set_file("abc");
    h = fi_open(L"\\w.txt", DELETE, FILE_NON_DIRECTORY);
    s = fi_rename(h, 0, L"r2.txt", 0, 0, &info);
    SAY("NtSetInformationFile/rename_simple_name", "%08lX info=%llx old=%d new=%d", CODE(s), HEX(info), fi_there(L"\\w.txt"), fi_there(L"\\r2.txt"));
    pNtClose(h);

    set_file("abc"); fi_write(L"\\r1.txt", "xyz");
    h = fi_open(L"\\w.txt", DELETE, FILE_NON_DIRECTORY);
    s = fi_rename(h, 0, L"\\r1.txt", 1, 0, &info);
    SAY("NtSetInformationFile/rename_exists", "%08lX info=%llx old=%d text=%s", CODE(s), HEX(info), fi_there(L"\\w.txt"), fi_text(L"\\r1.txt"));
    s = fi_rename(h, 1, L"\\r1.txt", 1, 0, &info);
    SAY("NtSetInformationFile/rename_exists_replace", "%08lX info=%llx old=%d text=%s", CODE(s), HEX(info), fi_there(L"\\w.txt"), fi_text(L"\\r1.txt"));
    pNtClose(h);

    set_file("abc"); fi_write(L"\\r1.txt", "xyz");
    other = fi_open(L"\\r1.txt", FILE_READ_DATA, FILE_NON_DIRECTORY);
    h = fi_open(L"\\w.txt", DELETE, FILE_NON_DIRECTORY);
    s = fi_rename(h, 1, L"\\r1.txt", 1, 0, &info);
    SAY("NtSetInformationFile/rename_replace_open", "%08lX old=%d text=%s", CODE(s), fi_there(L"\\w.txt"), fi_text(L"\\r1.txt"));
    pNtClose(h); pNtClose(other);

    set_file("abc"); fi_remove(L"\\r1.txt");
    h = fi_open(L"\\w.txt", FILE_READ_DATA, FILE_NON_DIRECTORY);
    s = fi_rename(h, 0, L"\\r1.txt", 1, 0, &info);
    SAY("NtSetInformationFile/rename_without_delete", "%08lX old=%d new=%d", CODE(s), fi_there(L"\\w.txt"), fi_there(L"\\r1.txt"));
    pNtClose(h);

    /* 上一题改成了的话这里摆回来，下面几题都从「有 w.txt、没有 r1.txt」开始 */
    set_file("abc"); fi_remove(L"\\r1.txt");
    h = fi_open(L"\\w.txt", DELETE, FILE_NON_DIRECTORY);
    s = fi_rename(h, 0, L"\\r1.txt", 1, 1, &info);
    SAY("NtSetInformationFile/rename_short", "%08lX old=%d new=%d", CODE(s), fi_there(L"\\w.txt"), fi_there(L"\\r1.txt"));
    s = fi_rename(h, 0, L"\\r1.txt", 1, 2, &info);
    SAY("NtSetInformationFile/rename_name_past_length", "%08lX old=%d new=%d", CODE(s), fi_there(L"\\w.txt"), fi_there(L"\\r1.txt"));
    s = fi_rename(h, 0, L"\\none\\r1.txt", 1, 0, &info);
    SAY("NtSetInformationFile/rename_missing_folder", "%08lX old=%d", CODE(s), fi_there(L"\\w.txt"));
    CreateDirectoryW(fi_path(&n, L"\\fi_sub")->ObjectName->Buffer + 4, NULL);
    s = fi_rename(h, 1, L"\\fi_sub", 1, 0, &info);
    SAY("NtSetInformationFile/rename_over_folder", "%08lX old=%d", CODE(s), fi_there(L"\\w.txt"));
    s = fi_rename(h, 0, L"\\W.TXT", 1, 0, &info);
    SAY("NtSetInformationFile/rename_case_only", "%08lX info=%llx there=%d", CODE(s), HEX(info), fi_there(L"\\w.txt"));
    pNtClose(h);

    h = fi_open(L"\\fi_sub", DELETE, FILE_DIRECTORY);
    s = fi_rename(h, 0, L"\\fi_sub2", 1, 0, &info);
    SAY("NtSetInformationFile/rename_folder", "%08lX info=%llx old=%d new=%d", CODE(s), HEX(info), fi_there(L"\\fi_sub"), fi_there(L"\\fi_sub2"));
    pNtClose(h);

    fi_remove(L"\\W.TXT"); fi_remove(L"\\r1.txt"); fi_remove(L"\\r2.txt"); fi_remove(L"\\fi_sub"); fi_remove(L"\\fi_sub2");
}
