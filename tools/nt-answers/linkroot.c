/* SPDX-License-Identifier: MIT
 * 照开着的文件夹开、删、改名，碰上符号链接：句柄开的是链接自己、路上有链接、名字就是链接；OBJ_DONT_REPARSE（一段链接都不许经过，
 * 文档「OBJECT_ATTRIBUTES」）；NtDeleteFile 给的是链接；ReOpenFile 链接自己。
 * 每行一个答案：Linkroot/<问什么>\t<状态> <那些文件现在的样子>。
 * 链接有的就用现成的（底座上由 linkroot.links 先摆好），没有的自己建：root\{D\{in}, E\{}, T, F, R（只读）}，
 * LD→D、LE→E、LT→T、LF→F、LR→R、LN→没有的、LL→自己；once0、once1→F，删链接自己的只用一回（底座上补不回来） */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

#define NT(result, name, ...) typedef result(NTAPI *name##_t)(__VA_ARGS__); static name##_t p##name
NT(NTSTATUS, NtCreateFile, HANDLE *, ULONG, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, LARGE_INTEGER *, ULONG, ULONG, ULONG, ULONG, void *, ULONG);
NT(NTSTATUS, NtOpenFile, HANDLE *, ULONG, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, ULONG, ULONG);
NT(NTSTATUS, NtQueryAttributesFile, OBJECT_ATTRIBUTES *, void *);
NT(NTSTATUS, NtQueryFullAttributesFile, OBJECT_ATTRIBUTES *, void *);
NT(NTSTATUS, NtDeleteFile, OBJECT_ATTRIBUTES *);
NT(NTSTATUS, NtSetInformationFile, HANDLE, IO_STATUS_BLOCK *, void *, ULONG, int);
typedef HANDLE(WINAPI *ReOpenFile_t)(HANDLE, DWORD, DWORD, DWORD);
static ReOpenFile_t pReOpenFile;

#define ITSELF 0x200000     /* FILE_OPEN_REPARSE_POINT */
#define DONT 0x1000         /* OBJ_DONT_REPARSE */
static WCHAR here[300];

static OBJECT_ATTRIBUTES *of(HANDLE root, const WCHAR *name, ULONG more)
{
    static OBJECT_ATTRIBUTES o;
    static UNICODE_STRING u;
    static WCHAR full[600];
    if (!root) { wsprintfW(full, L"\\??\\%s\\%s", here, name); name = full; }
    u.Buffer = (WCHAR *)name;
    u.Length = u.MaximumLength = lstrlenW(name) * 2;
    InitializeObjectAttributes(&o, &u, OBJ_CASE_INSENSITIVE | more, root, NULL);
    return &o;
}

static void put(const WCHAR *name, const char *text)
{
    DWORD n;
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(h, text, lstrlenA(text), &n, NULL);
    CloseHandle(h);
}

/* 都摆回开头的样子；少了的链接才建 */
static void set_up(void)
{
    static const struct { const WCHAR *link, *to; DWORD folder; } links[] = {
        {L"LD", L"D", 1}, {L"LE", L"E", 1}, {L"LT", L"T", 0}, {L"LF", L"F", 0}, {L"LR", L"R", 0}, {L"LN", L"nothing", 0}, {L"LL", L"LL", 0},
        {L"once0", L"F", 0}, {L"once1", L"F", 0}};
    int i;
    CreateDirectoryW(L"D", NULL); CreateDirectoryW(L"E", NULL);
    DeleteFileW(L"D\\made"); RemoveDirectoryW(L"D\\made"); DeleteFileW(L"D\\moved"); DeleteFileW(L"nothing"); DeleteFileW(L"moved");
    put(L"D\\in", "inner"); put(L"T", "target"); put(L"F", "file"); put(L"src", "source");
    SetFileAttributesW(L"R", 0x80); put(L"R", "read only"); SetFileAttributesW(L"R", 1);
    for (i = 0; i < 9; i++)
        if (GetFileAttributesW(links[i].link) == INVALID_FILE_ATTRIBUTES) CreateSymbolicLinkW(links[i].link, links[i].to, links[i].folder | 2);
}

/* 一个名字现在是什么：没有、文件夹、链接、几个字节的内容 */
static void look(const WCHAR *name)
{
    DWORD a = GetFileAttributesW(name), n = 0;
    char text[40] = {0};
    HANDLE h;
    printf(" %ls=", name);
    if (a == INVALID_FILE_ATTRIBUTES) { printf("no"); return; }
    if (a & FILE_ATTRIBUTE_REPARSE_POINT) { printf("link"); return; }
    if (a & FILE_ATTRIBUTE_DIRECTORY) { printf("folder"); return; }
    h = CreateFileW(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) { printf("?%lu", GetLastError()); return; }
    ReadFile(h, text, 30, &n, NULL);
    CloseHandle(h);
    printf("\"%s\"", text);
}

static void after(const char *what, NTSTATUS s, const WCHAR *a, const WCHAR *b, const WCHAR *c)
{
    printf("Linkroot/%s\t%08lx", what, (ULONG)s);
    if (a) look(a);
    if (b) look(b);
    if (c) look(c);
    printf("\n");
    set_up();
}

static NTSTATUS create(HANDLE root, const WCHAR *name, ULONG more, ULONG access, ULONG disposition, ULONG options)
{
    IO_STATUS_BLOCK io;
    HANDLE h = NULL;
    NTSTATUS s = pNtCreateFile(&h, access | SYNCHRONIZE, of(root, name, more), &io, NULL, 0x80, 7, disposition, options | FILE_SYNCHRONOUS_IO_NONALERT, NULL, 0);
    if (!s) CloseHandle(h);
    return s;
}

static NTSTATUS plain_open(HANDLE root, const WCHAR *name, ULONG more, ULONG access, ULONG options)
{
    IO_STATUS_BLOCK io;
    HANDLE h = NULL;
    NTSTATUS s = pNtOpenFile(&h, access | SYNCHRONIZE, of(root, name, more), &io, 7, options | FILE_SYNCHRONOUS_IO_NONALERT);
    if (!s) CloseHandle(h);
    return s;
}

static void about(const char *what, HANDLE root, const WCHAR *name, ULONG more)
{
    ULONG info[20] = {0};
    NTSTATUS s = pNtQueryAttributesFile(of(root, name, more), info);
    printf("Linkroot/%s_attributes\t%08lx %lx", what, (ULONG)s, s ? 0 : info[8] & 0x410);
    s = pNtQueryFullAttributesFile(of(root, name, more), info);
    printf(" %08lx %lx\n", (ULONG)s, s ? 0 : info[12] & 0x410);
}

/* 第 10 类改名、第 11 类建硬链接：src 挪到、多一个名字在 root 的 to */
static NTSTATUS name_to(int class, HANDLE root, const WCHAR *to, BOOL replace)
{
    ULONG size = sizeof(void *) == 8 ? 20 : 12, n = lstrlenW(to) * 2;
    BYTE b[300] = {0};
    WCHAR full[600];
    IO_STATUS_BLOCK io;
    NTSTATUS s;
    HANDLE h = CreateFileW(L"src", DELETE | SYNCHRONIZE | FILE_READ_ATTRIBUTES, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (!root) { wsprintfW(full, L"\\??\\%s\\%s", here, to); to = full; n = lstrlenW(to) * 2; }
    b[0] = (BYTE)replace;
    *(HANDLE *)(b + sizeof(void *)) = root;
    *(ULONG *)(b + 2 * sizeof(void *)) = n;
    memcpy(b + size, to, n);
    s = pNtSetInformationFile(h, &io, b, size + n + 2, class);
    CloseHandle(h);
    return s;
}

static HANDLE open(const WCHAR *name, DWORD access, DWORD flags)
{
    return CreateFileW(name, access, 7, NULL, OPEN_EXISTING, flags | FILE_FLAG_BACKUP_SEMANTICS, NULL);
}

static void reopen(const char *what, const WCHAR *link, DWORD access, DWORD flags, BOOL write, const WCHAR *there)
{
    HANDLE h = open(link, GENERIC_READ, FILE_FLAG_OPEN_REPARSE_POINT), again;
    DWORD error, n;
    SetLastError(0);
    again = pReOpenFile(h, access, 7, flags);
    error = again == INVALID_HANDLE_VALUE ? GetLastError() : 0;
    if (write && !error) WriteFile(again, "BAD", 3, &n, NULL);
    if (!error) CloseHandle(again);
    CloseHandle(h);
    after(what, (NTSTATUS)error, there, link, NULL);
}

int main(void)
{
    HMODULE nt = GetModuleHandleA("ntdll.dll");
    HANDLE root, link, file, followed;
    HANDLE roots[2];
    char what[80];
    int i;
#define GET(name) p##name = (name##_t)GetProcAddress(nt, #name)
    GET(NtCreateFile); GET(NtOpenFile); GET(NtQueryAttributesFile); GET(NtQueryFullAttributesFile); GET(NtDeleteFile); GET(NtSetInformationFile);
    pReOpenFile = (ReOpenFile_t)GetProcAddress(GetModuleHandleA("kernel32.dll"), "ReOpenFile");
    setvbuf(stdout, NULL, _IONBF, 0);
    GetCurrentDirectoryW(300, here);
    lstrcatW(here, L"\\linkroot_work");
    CreateDirectoryW(here, NULL);
    SetCurrentDirectoryW(here);
    set_up();
    root = open(here, GENERIC_READ, 0);

    /* 句柄开的是链接自己：里面什么都没有，不跟到那头去 */
    link = open(L"LD", GENERIC_READ | DELETE, FILE_FLAG_OPEN_REPARSE_POINT);
    after("itself_open", create(link, L"in", 0, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
    after("itself_NtOpenFile", plain_open(link, L"in", 0, GENERIC_READ, 0), NULL, NULL, NULL);
    after("itself_open_missing", create(link, L"nope", 0, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
    after("itself_open_itself", create(link, L"in", 0, GENERIC_READ, FILE_OPEN, ITSELF), NULL, NULL, NULL);
    after("itself_open_dont", create(link, L"in", DONT, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
    after("itself_make", create(link, L"made", 0, GENERIC_WRITE, FILE_CREATE, 0), L"D\\made", NULL, NULL);
    after("itself_make_folder", create(link, L"made", 0, GENERIC_READ, FILE_CREATE, FILE_DIRECTORY_FILE), L"D\\made", NULL, NULL);
    after("itself_overwrite", create(link, L"in", 0, GENERIC_WRITE, FILE_OVERWRITE_IF, 0), L"D\\in", NULL, NULL);
    after("itself_delete_on_close", create(link, L"in", 0, DELETE, FILE_OPEN, FILE_DELETE_ON_CLOSE), L"D\\in", NULL, NULL);
    after("itself_NtDeleteFile", pNtDeleteFile(of(link, L"in", 0)), L"D\\in", NULL, NULL);
    after("itself_leading_slash", create(link, L"\\in", 0, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
    after("itself_dot_dot", create(link, L"..", 0, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
    about("itself_below", link, L"in", 0);
    after("itself_rename_into", name_to(10, link, L"moved", FALSE), L"D\\moved", L"src", NULL);
    after("itself_link_into", name_to(11, link, L"moved", FALSE), L"D\\moved", L"src", NULL);
    /* 空名字说的是它自己 */
    after("itself_empty", create(link, L"", 0, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
    after("itself_empty_NtOpenFile", plain_open(link, L"", 0, GENERIC_READ, 0), NULL, NULL, NULL);
    after("itself_empty_itself", create(link, L"", 0, GENERIC_READ, FILE_OPEN, ITSELF), NULL, NULL, NULL);
    after("itself_empty_dont", create(link, L"", DONT, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
    after("itself_empty_dont_itself", create(link, L"", DONT, GENERIC_READ, FILE_OPEN, ITSELF), NULL, NULL, NULL);
    after("itself_empty_as_file", create(link, L"", 0, GENERIC_READ, FILE_OPEN, ITSELF | FILE_NON_DIRECTORY_FILE), NULL, NULL, NULL);
    after("itself_empty_open_if", create(link, L"", 0, GENERIC_READ, FILE_OPEN_IF, 0), NULL, NULL, NULL);
    after("itself_empty_NtDeleteFile", pNtDeleteFile(of(link, L"", 0)), L"LD", L"D", NULL);
    about("itself_empty", link, L"", 0);
    CloseHandle(link);
    /* 指着文件的链接自己 */
    link = open(L"LT", GENERIC_READ | DELETE, FILE_FLAG_OPEN_REPARSE_POINT);
    after("file_link_open", create(link, L"x", 0, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
    after("file_link_make", create(link, L"x", 0, GENERIC_WRITE, FILE_CREATE, 0), NULL, NULL, NULL);
    after("file_link_empty", create(link, L"", 0, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
    after("file_link_empty_itself", create(link, L"", 0, GENERIC_READ, FILE_OPEN, ITSELF), NULL, NULL, NULL);
    after("file_link_empty_overwrite", create(link, L"", 0, GENERIC_WRITE, FILE_OVERWRITE, 0), L"T", L"LT", NULL);
    after("file_link_empty_NtDeleteFile", pNtDeleteFile(of(link, L"", 0)), L"T", L"LT", NULL);
    about("file_link_empty", link, L"", 0);
    CloseHandle(link);
    reopen("reopen_read", L"LT", GENERIC_READ, 0, FALSE, L"T");
    reopen("reopen_write", L"LT", GENERIC_WRITE, 0, TRUE, L"T");
    reopen("reopen_delete", L"LF", DELETE, FILE_FLAG_DELETE_ON_CLOSE, FALSE, L"F");
    reopen("reopen_folder", L"LE", GENERIC_READ, FILE_FLAG_BACKUP_SEMANTICS, FALSE, L"E");
    reopen("reopen_itself", L"LT", GENERIC_READ, FILE_FLAG_OPEN_REPARSE_POINT, FALSE, L"T");

    /* 跟过去开的句柄就是那头的文件夹 */
    followed = open(L"LD", GENERIC_READ, 0);
    after("followed_open", create(followed, L"in", 0, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
    after("followed_make", create(followed, L"made", DONT, GENERIC_WRITE, FILE_CREATE, 0), L"D\\made", NULL, NULL);
    after("followed_empty", create(followed, L"", DONT, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
    CloseHandle(followed);

    /* 路上、最后是链接，许经过和不许经过；照句柄的、从根写起的 */
    roots[0] = root; roots[1] = NULL;
    for (i = 0; i < 2; i++) {
#define ASK(id, s, a, b, c) (sprintf(what, "%s_%s", i ? "whole" : "below", id), after(what, s, a, b, c))
        HANDLE from = roots[i];
        ASK("plain", create(from, L"T", 0, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
        ASK("plain_dont", create(from, L"T", DONT, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
        ASK("plain_dont_NtOpenFile", plain_open(from, L"D\\in", DONT, GENERIC_READ, 0), NULL, NULL, NULL);
        ASK("plain_dont_missing", create(from, L"D\\nope", DONT, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
        ASK("plain_dont_no_folder", create(from, L"nope\\x", DONT, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
        ASK("plain_dont_make", create(from, L"D\\made", DONT, GENERIC_WRITE, FILE_CREATE, 0), L"D\\made", NULL, NULL);
        ASK("mid", create(from, L"LD\\in", 0, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
        ASK("mid_make", create(from, L"LD\\made", 0, GENERIC_WRITE, FILE_CREATE, 0), L"D\\made", NULL, NULL);
        ASK("mid_dont", create(from, L"LD\\in", DONT, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
        ASK("mid_dont_NtOpenFile", plain_open(from, L"LD\\in", DONT, GENERIC_READ, 0), NULL, NULL, NULL);
        ASK("mid_dont_itself", create(from, L"LD\\in", DONT, GENERIC_READ, FILE_OPEN, ITSELF), NULL, NULL, NULL);
        ASK("mid_dont_missing", create(from, L"LD\\nope", DONT, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
        ASK("mid_dont_make", create(from, L"LD\\made", DONT, GENERIC_WRITE, FILE_CREATE, 0), L"D\\made", NULL, NULL);
        ASK("mid_dont_delete", create(from, L"LD\\in", DONT, DELETE, FILE_OPEN, FILE_DELETE_ON_CLOSE), L"D\\in", NULL, NULL);
        ASK("mid_file_dont", create(from, L"LT\\x", DONT, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
        ASK("mid_file", create(from, L"LT\\x", 0, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
        ASK("mid_broken_dont", create(from, L"LN\\x", DONT, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
        ASK("last_dont", create(from, L"LT", DONT, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
        ASK("last_dont_itself", create(from, L"LT", DONT, GENERIC_READ, FILE_OPEN, ITSELF), NULL, NULL, NULL);
        ASK("last_dont_overwrite", create(from, L"LT", DONT, GENERIC_WRITE, FILE_OVERWRITE_IF, 0), L"T", L"LT", NULL);
        ASK("last_dont_create", create(from, L"LT", DONT, GENERIC_WRITE, FILE_CREATE, 0), L"T", L"LT", NULL);
        ASK("last_dont_folder", create(from, L"LD", DONT, GENERIC_READ, FILE_OPEN, FILE_DIRECTORY_FILE), NULL, NULL, NULL);
        ASK("last_dont_slash", create(from, L"LD\\", DONT, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
        ASK("last_dont_slash_itself", create(from, L"LD\\", DONT, GENERIC_READ, FILE_OPEN, ITSELF), NULL, NULL, NULL);
        ASK("last_dont_broken", create(from, L"LN", DONT, GENERIC_WRITE, FILE_OPEN_IF, 0), L"LN", L"nothing", NULL);
        ASK("last_dont_loop", create(from, L"LL", DONT, GENERIC_READ, FILE_OPEN, 0), NULL, NULL, NULL);
        ASK("last_dont_delete_itself", create(from, i ? L"once1" : L"once0", DONT, DELETE, FILE_OPEN, FILE_DELETE_ON_CLOSE | ITSELF), L"F", NULL, NULL);
        sprintf(what, "%s_mid", i ? "whole" : "below"); about(what, from, L"LD\\in", 0);
        sprintf(what, "%s_mid_dont", i ? "whole" : "below"); about(what, from, L"LD\\in", DONT);
        sprintf(what, "%s_last", i ? "whole" : "below"); about(what, from, L"LD", 0);
        sprintf(what, "%s_last_dont", i ? "whole" : "below"); about(what, from, L"LD", DONT);
        sprintf(what, "%s_plain_dont", i ? "whole" : "below"); about(what, from, L"D\\in", DONT);
        /* NtDeleteFile：没有 FILE_OPEN_REPARSE_POINT，照平常的打开跟过去 */
        ASK("delete_file_link", pNtDeleteFile(of(from, L"LF", 0)), L"F", L"LF", NULL);
        ASK("delete_empty_folder_link", pNtDeleteFile(of(from, L"LE", 0)), L"E", L"LE", NULL);
        ASK("delete_folder_link", pNtDeleteFile(of(from, L"LD", 0)), L"D", L"D\\in", L"LD");
        ASK("delete_folder_link_slash", pNtDeleteFile(of(from, L"LE\\", 0)), L"E", L"LE", NULL);
        ASK("delete_broken_link", pNtDeleteFile(of(from, L"LN", 0)), L"LN", NULL, NULL);
        ASK("delete_loop", pNtDeleteFile(of(from, L"LL", 0)), L"LL", NULL, NULL);
        ASK("delete_read_only_link", pNtDeleteFile(of(from, L"LR", 0)), L"R", L"LR", NULL);
        ASK("delete_read_only", pNtDeleteFile(of(from, L"R", 0)), L"R", L"LR", NULL);
        ASK("delete_mid", pNtDeleteFile(of(from, L"LD\\in", 0)), L"D\\in", NULL, NULL);
        ASK("delete_mid_dont", pNtDeleteFile(of(from, L"LD\\in", DONT)), L"D\\in", NULL, NULL);
        ASK("delete_last_dont", pNtDeleteFile(of(from, L"LF", DONT)), L"F", L"LF", NULL);
        ASK("delete_plain_dont", pNtDeleteFile(of(from, L"F", DONT)), L"F", L"LF", NULL);
        /* 改名、建硬链接的目标 */
        ASK("rename_mid", name_to(10, from, L"LD\\moved", FALSE), L"D\\moved", L"src", NULL);
        ASK("rename_over_link", name_to(10, from, L"LT", FALSE), L"T", L"LT", L"src");
        ASK("link_mid", name_to(11, from, L"LD\\moved", FALSE), L"D\\moved", L"src", NULL);
        ASK("link_over_link", name_to(11, from, L"LT", FALSE), L"T", L"LT", L"src");
    }
    /* 根是文件 */
    file = open(L"T", GENERIC_READ, 0);
    after("file_make", create(file, L"x", 0, GENERIC_WRITE, FILE_CREATE, 0), NULL, NULL, NULL);
    after("file_NtDeleteFile", pNtDeleteFile(of(file, L"x", 0)), NULL, NULL, NULL);
    after("file_rename_into", name_to(10, file, L"moved", FALSE), L"src", NULL, NULL);
    after("file_link_into", name_to(11, file, L"moved", FALSE), L"src", NULL, NULL);
    about("file_below", file, L"x", 0);
    CloseHandle(file);
    CloseHandle(root);
    return 0;
}
