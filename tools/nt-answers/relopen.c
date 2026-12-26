/* SPDX-License-Identifier: MIT
 * 照一个开着的文件夹开相对的名字：OBJECT_ATTRIBUTES 的 RootDirectory（文档「NtCreateFile」）。递归列文件夹、删整棵树的程序都这么开。
 * 每行一个答案：Relopen/<问什么>\t<状态> <IOSB 说做了什么> <开到的是谁>
 * 文件夹的样子：root\{f.txt, sub\{deep\{g.txt}, h.txt}} */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

#define NT(result, name, ...) typedef result(NTAPI *name##_t)(__VA_ARGS__); static name##_t p##name
NT(NTSTATUS, NtCreateFile, HANDLE *, ULONG, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, LARGE_INTEGER *, ULONG, ULONG, ULONG, ULONG, void *, ULONG);
NT(NTSTATUS, NtOpenFile, HANDLE *, ULONG, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, ULONG, ULONG);
NT(NTSTATUS, NtQueryAttributesFile, OBJECT_ATTRIBUTES *, void *);
NT(NTSTATUS, NtQueryFullAttributesFile, OBJECT_ATTRIBUTES *, void *);
NT(NTSTATUS, NtDeleteFile, OBJECT_ATTRIBUTES *);
NT(NTSTATUS, NtQueryInformationFile, HANDLE, IO_STATUS_BLOCK *, void *, ULONG, int);
NT(NTSTATUS, NtSetInformationFile, HANDLE, IO_STATUS_BLOCK *, void *, ULONG, int);
NT(NTSTATUS, NtOpenDirectoryObject, HANDLE *, ULONG, OBJECT_ATTRIBUTES *);

static WCHAR here[300];

static OBJECT_ATTRIBUTES *of(HANDLE root, const WCHAR *name)
{
    static OBJECT_ATTRIBUTES o;
    static UNICODE_STRING u;
    u.Buffer = (WCHAR *)name;
    u.Length = name ? lstrlenW(name) * 2 : 0;
    u.MaximumLength = u.Length;
    InitializeObjectAttributes(&o, name ? &u : NULL, OBJ_CASE_INSENSITIVE, root, NULL);
    return &o;
}

/* 开到的是谁：完整的名字去掉前面这个文件夹 */
static void who(HANDLE h)
{
    struct { ULONG n; WCHAR name[400]; } info = {0};
    IO_STATUS_BLOCK io;
    WCHAR *at;
    if (pNtQueryInformationFile(h, &io, &info, sizeof(info) - 2, 9)) { printf(" ?"); return; }
    info.name[info.n / 2] = 0;
    at = wcsstr(info.name, here + 2);
    if (at) at += lstrlenW(here + 2); else at = info.name;
    printf(" %ls", at);
}

static void done(const char *what, NTSTATUS s, IO_STATUS_BLOCK *io, HANDLE h)
{
    printf("Relopen/%s\t%08lx", what, (ULONG)s);
    if (!s) { printf(" %lu", (ULONG)io->Information); who(h); CloseHandle(h); }
    printf("\n");
}

static void open(const char *what, HANDLE root, const WCHAR *name, ULONG options)
{
    IO_STATUS_BLOCK io = {0};
    HANDLE h = NULL;
    char text[100];
    NTSTATUS s = pNtCreateFile(&h, FILE_READ_ATTRIBUTES | SYNCHRONIZE, of(root, name), &io, NULL, 0, 7, FILE_OPEN, options | FILE_SYNCHRONOUS_IO_NONALERT, NULL, 0);
    done(what, s, &io, h);
    s = pNtOpenFile(&h, FILE_READ_ATTRIBUTES | SYNCHRONIZE, of(root, name), &io, 7, options | FILE_SYNCHRONOUS_IO_NONALERT);
    sprintf(text, "%s/NtOpenFile", what);
    done(text, s, &io, h);
}

static void make(const char *what, HANDLE root, const WCHAR *name, ULONG disposition, ULONG options)
{
    IO_STATUS_BLOCK io = {0};
    HANDLE h = NULL;
    NTSTATUS s = pNtCreateFile(&h, GENERIC_WRITE | FILE_READ_ATTRIBUTES | SYNCHRONIZE, of(root, name), &io, NULL, 0, 7, disposition, options | FILE_SYNCHRONOUS_IO_NONALERT, NULL, 0);
    done(what, s, &io, h);
}

static void about(const char *what, HANDLE root, const WCHAR *name)
{
    ULONG info[20] = {0};
    NTSTATUS s = pNtQueryAttributesFile(of(root, name), info);
    printf("Relopen/attributes_%s\t%08lx %lx", what, (ULONG)s, s ? 0 : info[8] & 0x10);
    s = pNtQueryFullAttributesFile(of(root, name), info);
    printf(" %08lx %lx\n", (ULONG)s, s ? 0 : info[12] & 0x10);
}

static HANDLE folder(const WCHAR *name, ULONG access)
{
    return CreateFileW(name, access, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
}

static void put(const WCHAR *name) { CloseHandle(CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL)); }

static void rename_to(const char *what, const WCHAR *from, HANDLE root, const WCHAR *to)
{
    struct { ULONG replace; ULONG pad; HANDLE root; ULONG n; WCHAR name[100]; } wide = {0};
    IO_STATUS_BLOCK io;
    HANDLE h = CreateFileW(from, DELETE | SYNCHRONIZE | FILE_READ_ATTRIBUTES, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    ULONG size = sizeof(void *) == 8 ? 20 : 12;
    BYTE *b = (BYTE *)&wide;
    NTSTATUS s;
    if (sizeof(void *) == 8) { wide.root = root; wide.n = lstrlenW(to) * 2; memcpy(wide.name, to, wide.n); }
    else { *(HANDLE *)(b + 4) = root; *(ULONG *)(b + 8) = lstrlenW(to) * 2; memcpy(b + 12, to, lstrlenW(to) * 2); }
    s = pNtSetInformationFile(h, &io, &wide, size + lstrlenW(to) * 2 + 2, 10);
    printf("Relopen/rename_%s\t%08lx", what, (ULONG)s);
    who(h);
    printf("\n");
    CloseHandle(h);
}

int main(void)
{
    HMODULE nt = GetModuleHandleA("ntdll.dll");
    HANDLE root, narrow, file, event, gone, dos = NULL, pipe;
    WCHAR full[400];
    NTSTATUS s;
#define GET(name) p##name = (name##_t)GetProcAddress(nt, #name)
    GET(NtCreateFile); GET(NtOpenFile); GET(NtQueryAttributesFile); GET(NtQueryFullAttributesFile);
    GET(NtDeleteFile); GET(NtQueryInformationFile); GET(NtSetInformationFile); GET(NtOpenDirectoryObject);
    setvbuf(stdout, NULL, _IONBF, 0);
    GetCurrentDirectoryW(300, here);
    lstrcatW(here, L"\\relopen_work");
    CreateDirectoryW(here, NULL);
    SetCurrentDirectoryW(here);
    CreateDirectoryW(L"root", NULL); CreateDirectoryW(L"root\\sub", NULL); CreateDirectoryW(L"root\\sub\\deep", NULL);
    put(L"root\\f.txt"); put(L"root\\sub\\h.txt"); put(L"root\\sub\\deep\\g.txt"); put(L"outside.txt");

    root = folder(L"root", FILE_LIST_DIRECTORY | SYNCHRONIZE);
    open("folder", root, L"sub", FILE_DIRECTORY_FILE);
    open("folder_any", root, L"sub", 0);
    open("folder_as_file", root, L"sub", FILE_NON_DIRECTORY_FILE);
    open("folder_other_case", root, L"SUB", FILE_DIRECTORY_FILE);
    open("folder_slash", root, L"sub\\", FILE_DIRECTORY_FILE);
    open("folder_two_slashes", root, L"sub\\\\deep", FILE_DIRECTORY_FILE);
    open("deep", root, L"sub\\deep", FILE_DIRECTORY_FILE);
    open("file", root, L"f.txt", FILE_NON_DIRECTORY_FILE);
    open("file_as_folder", root, L"f.txt", FILE_DIRECTORY_FILE);
    open("file_slash", root, L"f.txt\\", 0);
    open("deep_file", root, L"sub\\deep\\g.txt", 0);
    open("under_a_file", root, L"f.txt\\x", 0);
    open("missing", root, L"nope", 0);
    open("missing_below", root, L"nope\\x", 0);
    open("empty", root, L"", 0);
    open("no_name", root, NULL, 0);
    open("leading_slash", root, L"\\sub", 0);
    open("only_slash", root, L"\\", 0);
    open("dot", root, L".", 0);
    open("dot_dot", root, L"..", 0);
    open("up_and_out", root, L"..\\outside.txt", 0);
    open("dot_sub", root, L".\\sub", 0);
    open("dot_inside", root, L"sub\\.\\deep", 0);
    open("dot_dot_inside", root, L"sub\\..\\f.txt", 0);
    open("star", root, L"s*b", 0);
    open("trailing_space", root, L"sub ", 0);
    lstrcpyW(full, L"\\??\\"); lstrcatW(full, here); lstrcatW(full, L"\\root\\sub");
    open("whole_name", root, full, 0);
    lstrcpyW(full + lstrlenW(full) - 3, L".\\sub"); open("no_root_dot_inside", NULL, full, 0);
    lstrcpyW(full + lstrlenW(full) - 5, L"sub"); open("no_root", NULL, full, 0);
    open("drive_name", root, L"C:\\Windows", 0);

    make("create_file", root, L"new.txt", FILE_CREATE, FILE_NON_DIRECTORY_FILE);
    make("create_file_again", root, L"new.txt", FILE_CREATE, FILE_NON_DIRECTORY_FILE);
    make("create_folder", root, L"newdir", FILE_CREATE, FILE_DIRECTORY_FILE);
    make("create_below", root, L"sub\\deep\\new.txt", FILE_OPEN_IF, 0);
    make("create_below_missing", root, L"nope\\new.txt", FILE_OPEN_IF, 0);
    make("overwrite", root, L"new.txt", FILE_OVERWRITE_IF, 0);
    make("supersede", root, L"new.txt", FILE_SUPERSEDE, 0);
    make("create_empty_name", root, L"", FILE_OPEN_IF, 0);

    about("folder", root, L"sub"); about("file", root, L"f.txt"); about("missing", root, L"nope"); about("empty", root, L"");
    printf("Relopen/delete_file\t%08lx", (ULONG)pNtDeleteFile(of(root, L"new.txt")));
    printf(" 还在 %d\n", GetFileAttributesW(L"root\\new.txt") != INVALID_FILE_ATTRIBUTES);
    printf("Relopen/delete_missing\t%08lx\n", (ULONG)pNtDeleteFile(of(root, L"nope")));

    narrow = folder(L"root", SYNCHRONIZE);
    open("root_only_synchronize", narrow, L"sub", 0);
    CloseHandle(narrow);
    file = CreateFileW(L"root\\f.txt", GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    open("on_a_file", file, L"x", 0);
    open("on_a_file_empty", file, L"", 0);
    open("on_a_file_empty_as_folder", file, L"", FILE_DIRECTORY_FILE);
    CloseHandle(file);
    event = CreateEventW(NULL, 0, 0, NULL);
    open("on_an_event", event, L"sub", 0);
    CloseHandle(event);
    open("on_nothing", (HANDLE)0x12344, L"sub", 0);
    open("on_this_process", GetCurrentProcess(), L"sub", 0);
    s = pNtOpenDirectoryObject(&dos, 3, of(NULL, L"\\??"));
    printf("Relopen/open_dos_devices\t%08lx\n", (ULONG)s);
    open("on_dos_devices", dos, full + 4, 0);
    CreatePipe(&pipe, &file, NULL, 0);
    open("on_a_pipe", pipe, L"x", 0);

    /* 文件夹改了名、删了以后，手里的还能不能用 */
    MoveFileW(L"root\\sub", L"root\\moved");
    gone = folder(L"root\\moved", FILE_LIST_DIRECTORY | SYNCHRONIZE);
    MoveFileW(L"root\\moved", L"root\\sub");
    open("after_the_root_was_renamed", gone, L"deep", 0);
    CloseHandle(gone);
    CreateDirectoryW(L"root\\short", NULL);
    gone = folder(L"root\\short", FILE_LIST_DIRECTORY | SYNCHRONIZE);
    RemoveDirectoryW(L"root\\short");
    open("after_the_root_was_deleted", gone, L"x", 0);
    make("make_in_a_deleted_root", gone, L"x", FILE_CREATE, 0);
    CloseHandle(gone);

    rename_to("into_root", L"outside.txt", root, L"inside.txt");
    rename_to("into_root_below", L"root\\inside.txt", root, L"sub\\inside.txt");
    rename_to("no_root", L"root\\sub\\inside.txt", NULL, L"beside.txt");
    CloseHandle(root);

    DeleteFileW(L"root\\sub\\beside.txt"); DeleteFileW(L"root\\sub\\inside.txt"); DeleteFileW(L"root\\inside.txt"); DeleteFileW(L"outside.txt");
    DeleteFileW(L"root\\sub\\deep\\g.txt"); DeleteFileW(L"root\\sub\\deep\\new.txt"); DeleteFileW(L"root\\sub\\h.txt"); DeleteFileW(L"root\\f.txt"); DeleteFileW(L"root\\new.txt");
    RemoveDirectoryW(L"root\\newdir"); RemoveDirectoryW(L"root\\sub\\deep"); RemoveDirectoryW(L"root\\sub"); RemoveDirectoryW(L"root");
    SetCurrentDirectoryW(L"..");
    printf("Relopen/clean\t%d\n", RemoveDirectoryW(here));
    return 0;
}
