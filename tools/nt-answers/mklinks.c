/* SPDX-License-Identifier: MIT
 * 建符号链接和目录联接（B264）：CreateSymbolicLinkW、FSCTL_SET_REPARSE_POINT、FSCTL_GET_REPARSE_POINT、FSCTL_DELETE_REPARSE_POINT，
 * 建好以后属性、标签、列目录、跟着走、改名、删、复制各答什么。
 * 依据：文档「CreateSymbolicLinkW」「FSCTL_SET_REPARSE_POINT」「FSCTL_GET_REPARSE_POINT」「FSCTL_DELETE_REPARSE_POINT」、
 * [MS-FSCC] 2.1.2「Reparse Point Data Structures」。每行一个答案：Mklinks/<问什么>\t<答案>。路径里自己的工作夹写成 <here>。
 * 只在新建的 mklinks_work 里动。库：-lntdll -lshell32 -ladvapi32 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winternl.h>
#include <shellapi.h>
#include <stdio.h>
#include <stddef.h>

#define SET_IT 0x900A4
#define GET_IT 0x900A8
#define DELETE_IT 0x900AC
#define SYMLINK 0xA000000Cu
#define MOUNT 0xA0000003u
#define ITSELF (FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)

typedef struct { ULONG tag; USHORT length, reserved, sub_at, sub_len, print_at, print_len; } HEAD; /* 联接到这里是名字，符号链接还有 4 个字节的标志 */
static WCHAR here[300], out_text[1200];
static BYTE raw[17000];

static const char *clean(const WCHAR *s, int n)
{
    static char text[4][1400];
    static int turn;
    char *t = text[turn = (turn + 1) & 3];
    int i, k = 0, len = lstrlenW(here);
    if (n < 0) n = lstrlenW(s);
    for (i = 0; i < n && k < 1300;) {
        if (n - i >= len && CompareStringOrdinal(s + i, len, here, len, TRUE) == CSTR_EQUAL) { k += sprintf(t + k, "<here>"); i += len; continue; }
        if (s[i] < 32 || s[i] > 126) k += sprintf(t + k, "{%x}", s[i]); else t[k++] = (char)s[i];
        i++;
    }
    t[k] = 0;
    return t;
}

static void put(const WCHAR *name, const char *text)
{
    DWORD n; HANDLE h = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(h, text, lstrlenA(text), &n, NULL); CloseHandle(h);
}

/* 一个名字现在是什么：属性、列目录给的标签和大小；普通文件再加内容 */
static const char *is(const WCHAR *name)
{
    static char text[4][200]; static int turn;
    char *t = text[turn = (turn + 1) & 3], body[60] = {0};
    WIN32_FIND_DATAW d; DWORD a = GetFileAttributesW(name), n = 0; HANDLE h;
    if (a == INVALID_FILE_ATTRIBUTES) { sprintf(t, "%s=no(%lu)", clean(name, -1), GetLastError()); return t; }
    h = FindFirstFileW(name, &d);
    if (h != INVALID_HANDLE_VALUE) FindClose(h); else d.dwReserved0 = d.nFileSizeLow = d.dwFileAttributes = 0;
    if (a & 0x410) { sprintf(t, "%s=%lx/%lx:%lx", clean(name, -1), a, d.dwFileAttributes, a & 0x400 ? d.dwReserved0 : 0); return t; }
    h = CreateFileW(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h != INVALID_HANDLE_VALUE) { ReadFile(h, body, 40, &n, NULL); CloseHandle(h); }
    sprintf(t, "%s=\"%s\"", clean(name, -1), body);
    return t;
}

/* 经名字打开：读得到什么 */
static const char *via(const WCHAR *name)
{
    static char text[4][200]; static int turn;
    char *t = text[turn = (turn + 1) & 3], body[60] = {0}; DWORD n = 0;
    HANDLE h = CreateFileW(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (h == INVALID_HANDLE_VALUE) { sprintf(t, "%s->%lu", clean(name, -1), GetLastError()); return t; }
    { BY_HANDLE_FILE_INFORMATION b = {0}; GetFileInformationByHandle(h, &b);
      if (b.dwFileAttributes & 0x10) sprintf(t, "%s->folder %lx", clean(name, -1), b.dwFileAttributes);
      else { ReadFile(h, body, 40, &n, NULL); sprintf(t, "%s->\"%s\"", clean(name, -1), body); } }
    CloseHandle(h);
    return t;
}

static NTSTATUS control(HANDLE h, ULONG code, void *in, ULONG in_len, void *out, ULONG room, ULONG *information)
{
    IO_STATUS_BLOCK io; NTSTATUS s;
    io.Information = 0xa5a5; io.Status = 0x5a5a;
    s = NtFsControlFile(h, NULL, NULL, NULL, &io, code, in, in_len, out, room);
    if (information) *information = (ULONG)io.Information;
    return s;
}

static HANDLE itself(const WCHAR *name, DWORD access)
{
    return CreateFileW(name, access, 7, NULL, OPEN_EXISTING, ITSELF, NULL);
}

/* 读回来：标记、数据长、两个名字、标志、名字区里谁在前 */
static void dump(const char *what, const WCHAR *name)
{
    HANDLE h = itself(name, 0); ULONG got = 0; HEAD *r = (HEAD *)raw; NTSTATUS s; BYTE *names;
    memset(raw, 0, sizeof(raw));
    s = control(h, GET_IT, NULL, 0, raw, 16384, &got);
    if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
    if (s) { printf("Mklinks/%s_data\t%08lx\n", what, s); return; }
    names = raw + (r->tag == SYMLINK ? 20 : 16);
    printf("Mklinks/%s_data\t%08lx tag=%lx whole=%d sub=%s print=%s", what, s, r->tag, got == r->length + 8u,
           clean((WCHAR *)(names + r->sub_at), r->sub_len / 2), clean((WCHAR *)(names + r->print_at), r->print_len / 2));
    printf(" flags=%lx first=%s extra=%d\n", r->tag == SYMLINK ? *(ULONG *)(raw + 16) : 0, r->sub_at < r->print_at ? "sub" : "print",
           (int)r->length - (r->tag == SYMLINK ? 12 : 8) - r->sub_len - r->print_len);
}

static ULONG build(ULONG tag, const WCHAR *sub, const WCHAR *print, ULONG flags)
{
    HEAD *r = (HEAD *)raw; ULONG head = tag == SYMLINK ? 20 : 16, sl = lstrlenW(sub) * 2, pl = lstrlenW(print) * 2;
    memset(raw, 0, sizeof(raw));
    r->tag = tag; r->sub_len = (USHORT)sl; r->print_at = (USHORT)(sl + 2); r->print_len = (USHORT)pl;
    if (tag == SYMLINK) *(ULONG *)(raw + 16) = flags;
    memcpy(raw + head, sub, sl); memcpy(raw + head + sl + 2, print, pl);
    r->length = (USHORT)(head - 8 + sl + 2 + pl + 2);
    return r->length + 8;
}

static NTSTATUS junction(const WCHAR *link, const WCHAR *target)
{
    WCHAR sub[600]; HANDLE h; NTSTATUS s; ULONG n;
    wsprintfW(sub, L"\\??\\%s", target);
    CreateDirectoryW(link, NULL);
    h = CreateFileW(link, GENERIC_WRITE, 0, NULL, OPEN_EXISTING, ITSELF, NULL);
    n = build(MOUNT, sub, target, 0);
    s = control(h, SET_IT, raw, n, NULL, 0, NULL);
    CloseHandle(h);
    return s;
}

static const WCHAR *in(const WCHAR *name)
{
    static WCHAR full[4][500]; static int turn;
    WCHAR *t = full[turn = (turn + 1) & 3];
    wsprintfW(t, L"%s\\%s", here, name);
    return t;
}

static void make(const char *what, const WCHAR *link, const WCHAR *target, DWORD flags)
{
    BOOL ok; DWORD e;
    SetLastError(0xdead);
    ok = CreateSymbolicLinkW(link, target, flags); e = GetLastError();
    printf("Mklinks/%s\t%d %lu %s %s\n", what, ok, ok ? 0 : e, is(link), ok ? via(link) : "");
    if (ok) dump(what, link);
}

static void rid(const WCHAR *name)
{
    DWORD a = GetFileAttributesW(name);
    if (a == INVALID_FILE_ATTRIBUTES) return;
    if (a & 0x10) RemoveDirectoryW(name); else DeleteFileW(name);
}

static void symbolic(void)
{
    WCHAR text[600];
    make("file", L"lf", L"F", 2);
    make("folder", L"ld", L"D", 3);
    make("deep", L"D\\up", L"..\\F", 2);
    make("dot", L"ldot", L".\\D\\in", 2);
    make("slashes", L"lsl", L"D/in", 2);
    make("whole", L"lw", in(L"F"), 2);
    make("whole_folder", L"lwd", in(L"D"), 3);
    wsprintfW(text, L"\\\\?\\%s", in(L"F")); make("verbatim", L"lv", text, 2);
    make("rooted", L"lroot", L"\\Windows", 3);
    make("from_drive", L"lcf", L"C:F", 2);
    make("missing", L"lm", L"nothing", 2);
    make("missing_folder", L"lmd", L"nothing", 3);
    make("missing_deep", L"lmm", L"no\\thing", 2);
    make("too_far_up", L"lup", L"..\\..\\..\\..\\..\\..\\..\\..\\..\\..\\..\\..\\Windows", 3);
    make("no_drive", L"lq", L"Q:\\nothing", 2);
    make("share", L"lun", L"\\\\localhost\\nothing\\here", 2);
    make("volume_less", L"lnul", L"NUL", 2);
    make("empty_target", L"lempty", L"", 2);
    make("star", L"lstar", L"a*b", 2);
    make("bar", L"lbar", L"a|b", 2);
    make("stream", L"lstream", L"F:notes", 2);
    make("spaces", L"lspaces", L"F ", 2);
    make("dots", L"ldots", L"F.", 2);
    make("file_to_folder", L"lwrong", L"D", 2);
    make("folder_to_file", L"lwrongd", L"F", 3);
    printf("Mklinks/wrong_kind_below\t%s %s\n", via(L"lwrong\\in"), is(L"lwrong\\in"));
    make("exists", L"F", L"D", 2);
    make("exists_link", L"lf", L"D", 2);
    make("exists_folder", L"E", L"D", 3);
    make("no_parent", L"no\\link", L"F", 2);
    make("flag_4", L"l4", L"F", 6);
    make("trailing", L"ltrail\\", L"D", 3);
    make("bad_name", L"l*x", L"F", 2);
    make("through", L"ld\\made", L"in", 2);
    printf("Mklinks/through_is_there\t%s\n", is(L"D\\made")); rid(L"D\\made");
}

static void show_handle(const char *what, HANDLE h)
{
    FILE_ATTRIBUTE_TAG_INFO t = {0}; BY_HANDLE_FILE_INFORMATION b = {0}; FILE_STANDARD_INFO s = {0}; BOOL ok;
    SetLastError(0); ok = GetFileInformationByHandleEx(h, FileAttributeTagInfo, &t, sizeof(t));
    printf("Mklinks/%s_handle\t%lu %lx %lx", what, ok ? 0 : GetLastError(), t.FileAttributes, t.ReparseTag);
    ok = GetFileInformationByHandle(h, &b); GetFileInformationByHandleEx(h, FileStandardInfo, &s, sizeof(s));
    printf(" %d %lx size=%lu links=%lu std=%d:%lu:%d\n", ok, b.dwFileAttributes, b.nFileSizeLow, b.nNumberOfLinks, s.Directory, s.NumberOfLinks, s.DeletePending);
}

static ULONG told;
static NTSTATUS set_on(const WCHAR *name, DWORD access, DWORD flags, ULONG n)
{
    HANDLE h = CreateFileW(name, access, 7, NULL, OPEN_EXISTING, flags, NULL); NTSTATUS s;
    if (h == INVALID_HANDLE_VALUE) return -(NTSTATUS)GetLastError();
    told = 0; s = control(h, SET_IT, raw, n, NULL, 0, &told); CloseHandle(h);
    return s;
}

static void mounts(void)
{
    WCHAR text[600]; NTSTATUS s; HANDLE h, other; ULONG n; ULONG got; BYTE head[24] = {0}; WIN32_FIND_DATAW d;
    /* 平常的联接 */
    s = junction(L"j", in(L"D"));
    printf("Mklinks/junction\t%08lx %s %s %s\n", s, is(L"j"), via(L"j"), via(L"j\\in")); dump("junction", L"j");
    h = FindFirstFileW(L"j\\*", &d); n = 0;
    if (h != INVALID_HANDLE_VALUE) { do n++; while (FindNextFileW(h, &d)); FindClose(h); }
    printf("Mklinks/junction_list\t%lu\n", n);
    h = CreateFileW(L"j\\in", GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    n = GetFinalPathNameByHandleW(h, out_text, 600, 0); CloseHandle(h);
    printf("Mklinks/junction_final\t%s\n", clean(out_text, n));
    h = itself(L"j", 0); n = GetFinalPathNameByHandleW(h, out_text, 600, 0); show_handle("junction", h); CloseHandle(h);
    printf("Mklinks/junction_itself_final\t%s\n", clean(out_text, n));
    /* 种种目标 */
    s = junction(L"jm", in(L"nothing")); printf("Mklinks/junction_missing\t%08lx %s %s %s\n", s, is(L"jm"), via(L"jm"), via(L"jm\\x")); dump("junction_missing", L"jm");
    s = junction(L"jf", in(L"F")); printf("Mklinks/junction_to_file\t%08lx %s %s\n", s, is(L"jf"), via(L"jf"));
    s = junction(L"jq", L"Q:\\nothing"); printf("Mklinks/junction_no_drive\t%08lx %s %s\n", s, is(L"jq"), via(L"jq")); dump("junction_no_drive", L"jq");
    s = junction(L"jr", L"C:\\"); printf("Mklinks/junction_root\t%08lx %s %s\n", s, is(L"jr"), via(L"jr"));
    wsprintfW(text, L"%s\\", in(L"D")); s = junction(L"js", text); printf("Mklinks/junction_slash\t%08lx %s %s\n", s, is(L"js"), via(L"js\\in")); dump("junction_slash", L"js");
    s = junction(L"jj", in(L"j")); printf("Mklinks/junction_to_junction\t%08lx %s\n", s, via(L"jj\\in"));
    s = junction(L"jl", in(L"jl")); printf("Mklinks/junction_to_itself\t%08lx %s %s\n", s, is(L"jl"), via(L"jl"));
    s = junction(L"D\\back", in(L"D")); printf("Mklinks/junction_to_parent\t%08lx %s\n", s, via(L"D\\back\\back\\back\\in")); rid(L"D\\back");
    /* 自己拼的数据 */
#define TRY(what, name, call) do { CreateDirectoryW(name, NULL); n = call; s = set_on(name, GENERIC_WRITE, ITSELF, n); \
        printf("Mklinks/set_" what "\t%08lx %lx %s\n", s, s ? 0 : told, is(name)); if (!s) dump("set_" what, name); rid(name); } while (0)
    wsprintfW(text, L"\\??\\%s", in(L"D"));
    TRY("no_print", L"t", build(MOUNT, text, L"", 0));
    TRY("plain_path", L"t", build(MOUNT, in(L"D"), in(L"D"), 0));
    TRY("relative", L"t", build(MOUNT, L"D", L"D", 0));
    TRY("empty", L"t", build(MOUNT, L"", L"", 0));
    TRY("folder_symlink", L"t", build(SYMLINK, L"D", L"D", 1));
    TRY("symlink_no_print", L"t", build(SYMLINK, L"D", L"", 1));
    TRY("symlink_no_sub", L"t", build(SYMLINK, L"", L"D", 1));
    TRY("symlink_not_relative", L"t", build(SYMLINK, L"D", L"D", 0));
    TRY("symlink_flags_2", L"t", build(SYMLINK, L"D", L"D", 2));
    TRY("symlink_print_differs", L"t", build(SYMLINK, L"D", L"elsewhere", 1));
    TRY("tag_0", L"t", build(0, text, L"", 0));
    TRY("tag_1", L"t", build(1, text, L"", 0));
    TRY("tag_other_vendor", L"t", build(0x1234, text, L"", 0));
    TRY("tag_ms", L"t", build(0x80000099, text, L"", 0));
    TRY("tag_wsl", L"t", (build(0xA000001D, L"", L"", 0), raw[4] = 5, raw[8] = 2, raw[9] = raw[10] = raw[11] = 0, raw[12] = 'D', 13));
    TRY("short", L"t", (build(MOUNT, text, L"", 0), 7));
    TRY("head_only", L"t", (build(MOUNT, text, L"", 0), 8));
    TRY("one_less", L"t", build(MOUNT, text, L"", 0) - 1);
    TRY("one_more", L"t", build(MOUNT, text, L"", 0) + 1);
    TRY("sub_past_end", L"t", (n = build(MOUNT, text, L"", 0), ((HEAD *)raw)->sub_len = 4000, n));
    TRY("odd", L"t", (n = build(MOUNT, text, L"", 0), ((HEAD *)raw)->sub_len -= 1, n));
    TRY("reserved", L"t", (n = build(MOUNT, text, L"", 0), ((HEAD *)raw)->reserved = 7, n));
    /* 谁能设、设在什么上 */
    CreateDirectoryW(L"full", NULL); put(L"full\\x", "x");
    n = build(MOUNT, text, L"", 0);
    printf("Mklinks/set_on_full\t%08lx %s\n", set_on(L"full", GENERIC_WRITE, ITSELF, n), is(L"full"));
    CreateDirectoryW(L"full\\sub", NULL); DeleteFileW(L"full\\x");
    printf("Mklinks/set_on_folder_in\t%08lx %s\n", set_on(L"full", GENERIC_WRITE, ITSELF, n), is(L"full"));
    RemoveDirectoryW(L"full\\sub"); RemoveDirectoryW(L"full");
    put(L"some", "some"); put(L"none", "");
    printf("Mklinks/set_mount_on_file\t%08lx %s\n", set_on(L"none", GENERIC_WRITE, ITSELF, n), is(L"none"));
    CreateDirectoryW(L"t", NULL);
    printf("Mklinks/set_read_only_handle\t%08lx\n", set_on(L"t", GENERIC_READ, ITSELF, n));
    printf("Mklinks/set_no_access\t%08lx\n", set_on(L"t", 0, ITSELF, n));
    s = set_on(L"t", FILE_WRITE_ATTRIBUTES, ITSELF, n); printf("Mklinks/set_write_attributes\t%08lx %s\n", s, is(L"t")); rid(L"t"); CreateDirectoryW(L"t", NULL);
    s = set_on(L"t", FILE_WRITE_EA, ITSELF, n); printf("Mklinks/set_write_ea\t%08lx %s\n", s, is(L"t")); rid(L"t"); CreateDirectoryW(L"t", NULL);
    s = set_on(L"t", FILE_ADD_FILE, ITSELF, n); printf("Mklinks/set_add_file\t%08lx %s\n", s, is(L"t")); rid(L"t"); CreateDirectoryW(L"t", NULL);
    s = set_on(L"t", GENERIC_WRITE, FILE_FLAG_BACKUP_SEMANTICS, n); printf("Mklinks/set_without_flag\t%08lx %s\n", s, is(L"t")); rid(L"t");
    n = build(SYMLINK, L"F", L"F", 1);
    s = set_on(L"some", GENERIC_WRITE, ITSELF, n); printf("Mklinks/set_on_data\t%08lx %s %s\n", s, is(L"some"), via(L"some"));
    h = itself(L"some", GENERIC_READ); if (h != INVALID_HANDLE_VALUE) { char b[20] = {0}; DWORD g = 0; ReadFile(h, b, 10, &g, NULL); show_handle("set_on_data", h); printf("Mklinks/set_on_data_read\t%lu \"%s\"\n", g, b); CloseHandle(h); }
    s = set_on(L"none", GENERIC_WRITE, ITSELF, n); printf("Mklinks/set_on_empty_file\t%08lx %s %s\n", s, is(L"none"), via(L"none"));
    rid(L"none"); rid(L"some");
    /* 已经是了再设 */
    CreateDirectoryW(L"t", NULL); s = junction(L"t", in(L"D"));
    s = junction(L"t", in(L"E")); printf("Mklinks/set_again\t%08lx %s %s\n", s, is(L"t"), via(L"t\\in")); dump("set_again", L"t");
    n = build(SYMLINK, L"D", L"D", 1); printf("Mklinks/set_other_tag\t%08lx\n", set_on(L"t", GENERIC_WRITE, ITSELF, n)); dump("set_other_tag", L"t");
    /* 设的时候别的句柄开着；设完、去掉以后原来的句柄 */
    CreateDirectoryW(L"u", NULL); other = itself(L"u", GENERIC_READ);
    h = itself(L"u", GENERIC_READ | GENERIC_WRITE | DELETE);
    n = build(MOUNT, text, L"", 0); got = 0; s = control(h, SET_IT, raw, n, NULL, 0, &got);
    printf("Mklinks/live_set\t%08lx %lx %lx\n", s, got, GetFileAttributesW(L"u")); show_handle("live_set", h); show_handle("live_set_other", other);
    n = GetFinalPathNameByHandleW(h, out_text, 600, 0); printf("Mklinks/live_final\t%s\n", clean(out_text, n));
    { FILETIME t = {0, 0x01d00000}, r; BOOL ok = SetFileTime(h, NULL, NULL, &t); GetFileTime(h, NULL, NULL, &r); WIN32_FILE_ATTRIBUTE_DATA a = {0}; GetFileAttributesExW(L"u", GetFileExInfoStandard, &a);
      printf("Mklinks/live_times\t%d %lx %lx\n", ok, r.dwHighDateTime, a.ftLastWriteTime.dwHighDateTime); }
    { ULONG g = 0; s = control(h, GET_IT, NULL, 0, raw, 16384, &g); printf("Mklinks/live_get\t%08lx %d\n", s, g > 40); }
    /* 去掉：头要对得上 */
#define DEL(what, tag, len, size) do { *(ULONG *)head = tag; head[4] = len; got = 0; s = control(h, DELETE_IT, head, size, NULL, 0, &got); \
        printf("Mklinks/delete_" what "\t%08lx %lx %lx\n", s, s ? 0 : got, GetFileAttributesW(L"u")); } while (0)
    DEL("wrong_tag", SYMLINK, 0, 8);
    DEL("with_length", MOUNT, 4, 8);
    DEL("with_length_12", MOUNT, 4, 12);
    DEL("short", MOUNT, 0, 7);
    DEL("tag_0", 0, 0, 8);
    DEL("long", MOUNT, 0, 24);
    DEL("right", MOUNT, 0, 8);
    show_handle("deleted", h); show_handle("deleted_other", other);
    DEL("again", MOUNT, 0, 8);
    CloseHandle(other); CloseHandle(h);
    put(L"u\\x", "x"); printf("Mklinks/deleted_is_a_folder\t%s\n", is(L"u\\x")); DeleteFileW(L"u\\x"); RemoveDirectoryW(L"u");
    CreateSymbolicLinkW(L"u", L"F", 2); h = itself(L"u", GENERIC_WRITE); DEL("file_link", SYMLINK, 0, 8); CloseHandle(h); DeleteFileW(L"u");
    printf("Mklinks/delete_file_link_target\t%s\n", is(L"F"));
    /* 读：给的地方不够 */
    h = itself(L"j", 0);
#define GET(size) do { memset(raw, 0, 64); got = 0; s = control(h, GET_IT, NULL, 0, raw, size, &got); printf("Mklinks/get_%d\t%08lx %lx\n", size, s, got); } while (0)
    GET(0); GET(7); GET(16); GET(24); GET(25); GET(26); GET(27); GET(28); GET(30);
    CloseHandle(h); h = itself(L"lw", 0);
#undef GET
#define GET(size) do { got = 0; s = control(h, GET_IT, NULL, 0, raw, size, &got); printf("Mklinks/get_link_%d\t%08lx %lx\n", size, s, got); } while (0)
    GET(0); GET(24); GET(27); GET(28); GET(30);
    CloseHandle(h);
    h = itself(L"D", 0); s = control(h, GET_IT, NULL, 0, raw, 1000, NULL); printf("Mklinks/get_plain\t%08lx\n", s); CloseHandle(h);
}

static void moving(void)
{
    BOOL ok; SHFILEOPSTRUCTW op = {0}; WCHAR text[600]; HANDLE h; DWORD n;
    CreateDirectoryW(L"away", NULL);
    ok = MoveFileW(L"j", L"away\\j2"); printf("Mklinks/move_junction\t%d %lu %s %s\n", ok, ok ? 0 : GetLastError(), via(L"away\\j2\\in"), is(L"D\\in")); dump("move_junction", L"away\\j2");
    MoveFileW(L"away\\j2", L"j");
    ok = MoveFileW(L"lf", L"away\\lf"); printf("Mklinks/move_relative\t%d %s %s\n", ok, is(L"away\\lf"), via(L"away\\lf"));
    put(L"away\\F", "away"); printf("Mklinks/move_relative_there\t%s\n", via(L"away\\lf")); MoveFileW(L"away\\lf", L"lf");
    ok = MoveFileExW(L"lf", L"away\\F", MOVEFILE_REPLACE_EXISTING); printf("Mklinks/move_onto_file\t%d %s %s\n", ok, is(L"away\\F"), via(L"F")); rid(L"away\\F");
    CreateSymbolicLinkW(L"lf", L"F", 2);
    ok = MoveFileW(L"D", L"D9"); printf("Mklinks/move_target\t%d %s %s\n", ok, is(L"j"), via(L"j\\in")); MoveFileW(L"D9", L"D");
    /* 复制 */
    ok = CopyFileW(L"lf", L"copied", FALSE); printf("Mklinks/copy_link\t%d %lu %s\n", ok, ok ? 0 : GetLastError(), is(L"copied")); rid(L"copied");
    ok = CopyFileExW(L"lf", L"copied", NULL, NULL, NULL, COPY_FILE_COPY_SYMLINK); printf("Mklinks/copy_link_itself\t%d %lu %s\n", ok, ok ? 0 : GetLastError(), is(L"copied")); dump("copy_link_itself", L"copied"); rid(L"copied");
    ok = CopyFileExW(L"lm", L"copied", NULL, NULL, NULL, 0); printf("Mklinks/copy_broken\t%d %lu\n", ok, ok ? 0 : GetLastError());
    ok = CopyFileExW(L"lm", L"copied", NULL, NULL, NULL, COPY_FILE_COPY_SYMLINK); printf("Mklinks/copy_broken_itself\t%d %lu %s\n", ok, ok ? 0 : GetLastError(), is(L"copied")); rid(L"copied");
    ok = CopyFileW(L"j", L"copied", FALSE); printf("Mklinks/copy_junction\t%d %lu\n", ok, ok ? 0 : GetLastError());
    ok = CreateDirectoryExW(L"j", L"copied", NULL); printf("Mklinks/directory_ex\t%d %lu %s\n", ok, ok ? 0 : GetLastError(), is(L"copied")); dump("directory_ex", L"copied"); rid(L"copied");
    ok = CreateHardLinkW(L"copied", L"lf", NULL); printf("Mklinks/hard_link\t%d %lu %s\n", ok, ok ? 0 : GetLastError(), is(L"copied")); rid(L"copied");
    /* 链接上写：写到那头 */
    h = CreateFileW(L"lf", GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL); WriteFile(h, "new", 3, &n, NULL); CloseHandle(h);
    printf("Mklinks/overwrite_through\t%s %s\n", is(L"lf"), is(L"F")); put(L"F", "file");
    h = CreateFileW(L"lmd", GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL); printf("Mklinks/new_at_folder_link\t%lu\n", h == INVALID_HANDLE_VALUE ? GetLastError() : 0); if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
    ok = CreateDirectoryW(L"lmd", NULL); printf("Mklinks/directory_at_broken\t%d %lu\n", ok, ok ? 0 : GetLastError());
    ok = CreateDirectoryW(L"jm", NULL); printf("Mklinks/directory_at_broken_junction\t%d %lu\n", ok, ok ? 0 : GetLastError());
    ok = CreateDirectoryW(L"jm\\x", NULL); printf("Mklinks/directory_below_broken\t%d %lu\n", ok, ok ? 0 : GetLastError());
    CreateDirectoryW(L"away\\e", NULL); junction(L"away\\k", in(L"D"));
    ok = MoveFileExW(L"away\\e", L"away\\k", MOVEFILE_REPLACE_EXISTING); printf("Mklinks/move_onto_junction\t%d %lu %s\n", ok, ok ? 0 : GetLastError(), is(L"away\\k"));
    h = CreateFileW(L"away\\k", DELETE, 7, NULL, OPEN_EXISTING, ITSELF | FILE_FLAG_DELETE_ON_CLOSE, NULL); CloseHandle(h); printf("Mklinks/junction_on_close\t%s %s\n", is(L"away\\k"), is(L"D\\in")); RemoveDirectoryW(L"away\\e");
    junction(L"away\\k", in(L"D")); SetFileAttributesW(L"away\\k", FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_READONLY); printf("Mklinks/junction_attributes\t%s %s\n", is(L"away\\k"), is(L"D"));
    ok = RemoveDirectoryW(L"away\\k"); printf("Mklinks/junction_read_only_delete\t%d %lu\n", ok, ok ? 0 : GetLastError()); SetFileAttributesW(L"away\\k", 0x80); RemoveDirectoryW(L"away\\k");
    /* 删 */
#define GONE(what, name, call) do { ok = call; n = ok ? 0 : GetLastError(); printf("Mklinks/" what "\t%d %lu %s\n", ok, n, is(name)); } while (0)
    GONE("delete_junction_as_file", L"j", DeleteFileW(L"j"));
    GONE("delete_folder_link_as_file", L"ld", DeleteFileW(L"ld"));
    GONE("delete_file_link_as_folder", L"lf", RemoveDirectoryW(L"lf"));
    GONE("delete_broken_folder_as_file", L"lmd", DeleteFileW(L"lmd"));
    GONE("delete_broken_file_as_folder", L"lm", RemoveDirectoryW(L"lm"));
    GONE("delete_broken_folder", L"lmd", RemoveDirectoryW(L"lmd"));
    GONE("delete_broken_junction", L"jm", RemoveDirectoryW(L"jm"));
    GONE("delete_wrong_kind", L"lwrong", DeleteFileW(L"lwrong"));
    GONE("delete_wrong_kind_folder", L"lwrongd", RemoveDirectoryW(L"lwrongd"));
    GONE("delete_folder_link", L"ld", RemoveDirectoryW(L"ld"));
    GONE("delete_junction", L"j", RemoveDirectoryW(L"j"));
    printf("Mklinks/target_after\t%s %s\n", is(L"D\\in"), is(L"F"));
    /* 整棵删：里头的联接、链接只删自己 */
#define TREE() do { CreateDirectoryW(L"tree", NULL); CreateDirectoryW(L"tree\\a", NULL); put(L"tree\\a\\f", "f"); junction(L"tree\\a\\j", in(L"D")); CreateSymbolicLinkW(L"tree\\ld", in(L"D"), 3); CreateSymbolicLinkW(L"tree\\lf", in(L"F"), 2); junction(L"tree\\jm", in(L"nothing")); } while (0)
#define AFTER(what, code) printf("Mklinks/" what "\t%d %s %s %s\n", (int)(code), is(L"tree"), is(L"D\\in"), is(L"F"))
    TREE(); n = system("rd /s /q tree"); AFTER("rd_s", n);
    TREE(); n = system("del /s /q tree > nul"); AFTER("del_s", n); system("rd /s /q tree");
    TREE(); wsprintfW(text, L"%s", in(L"tree")); text[lstrlenW(text) + 1] = 0; op.wFunc = FO_DELETE; op.pFrom = text; op.fFlags = FOF_NO_UI;
    n = SHFileOperationW(&op); AFTER("shell_delete", n);
    system("rd /s /q tree 2> nul"); TREE(); n = system("rd /s /q tree\\a\\j"); AFTER("rd_s_junction", n); printf("Mklinks/rd_s_junction_left\t%s\n", is(L"tree\\a\\j")); system("rd /s /q tree 2> nul");
    n = system("mklink /J mj D > nul"); printf("Mklinks/cmd_j\t%lu %s %s\n", n, is(L"mj"), via(L"mj\\in")); dump("cmd_j", L"mj");
    n = system("mklink /D md D > nul"); printf("Mklinks/cmd_d\t%lu %s %s\n", n, is(L"md"), via(L"md\\in")); dump("cmd_d", L"md");
    n = system("mklink mf F > nul"); printf("Mklinks/cmd_f\t%lu %s %s\n", n, is(L"mf"), via(L"mf")); dump("cmd_f", L"mf");
    n = system("mklink /J mjm no\\thing > nul"); printf("Mklinks/cmd_j_missing\t%lu %s\n", n, is(L"mjm")); dump("cmd_j_missing", L"mjm");
    n = system("mklink mf D > nul 2> nul"); printf("Mklinks/cmd_exists\t%lu %s\n", n, is(L"mf"));
    n = system("xcopy /e /i /q mj xj > nul"); printf("Mklinks/xcopy_junction\t%lu %s %s\n", n, is(L"xj"), is(L"xj\\in"));
    system("rd mj"); system("rd md"); system("del mf"); system("rd mjm"); system("rd /s /q xj 2> nul");
    printf("Mklinks/cmd_removed\t%s %s %s %s %s\n", is(L"mj"), is(L"md"), is(L"mf"), is(L"D\\in"), is(L"F"));
}

int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    GetCurrentDirectoryW(200, here); lstrcatW(here, L"\\mklinks_work");
    if (!CreateDirectoryW(here, NULL) || !SetCurrentDirectoryW(here)) return 1;
    CreateDirectoryW(L"D", NULL); CreateDirectoryW(L"E", NULL); put(L"D\\in", "inner"); put(L"F", "file");
    symbolic(); mounts(); moving();
    SetCurrentDirectoryW(L".."); system("rd /s /q mklinks_work");
    return 0;
}
