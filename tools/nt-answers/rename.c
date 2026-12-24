/* SPDX-License-Identifier: MIT
 * 照 POSIX 改名（NtSetInformationFile 第 65 类，文档「FILE_RENAME_INFORMATION」的 Flags）：目标不在、在、开着、映射着、只读、是文件夹、
 * 正在删，各种 Flags 怎么答。Rust、Go 的标准库、git 改名先用它，说不支持才换老的。
 * 每行一个答案：Rename/<题>\t<答的状态> io=<写进 IO_STATUS_BLOCK 的> a=<原来的名字还在不在> b=<目标的内容> …开着的目标句柄读到什么、几个名字、是不是正在删。
 * 库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

typedef struct { union { BOOLEAN replace; ULONG flags; } u; HANDLE root; ULONG length; WCHAR name[260]; } To;
enum { REPLACE = 1, POSIX = 2, NO_PIN = 4, READ_ONLY = 0x40 };
static WCHAR folder[MAX_PATH];

static WCHAR *at(const WCHAR *name) { static WCHAR all[4][MAX_PATH]; static int n; WCHAR *p = all[n++ & 3]; lstrcpyW(p, folder); lstrcatW(p, name); return p; }
static void put(const WCHAR *name, const char *text)
{
    DWORD n;
    HANDLE f = CreateFileW(at(name), GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, text, strlen(text), &n, NULL);
    CloseHandle(f);
}
static const char *read_all(HANDLE f)
{
    static char text[4][32]; static int k; char *p = text[k++ & 3]; DWORD n = 0; OVERLAPPED o;
    memset(&o, 0, sizeof(o)); memset(p, 0, 32);
    if (!ReadFile(f, p, 20, &n, &o)) sprintf(p, "e%lu", GetLastError());
    return p;
}
static const char *holds(const WCHAR *name)
{
    DWORD a = GetFileAttributesW(at(name)); const char *text; HANDLE f;
    if (a == INVALID_FILE_ATTRIBUTES) return GetLastError() == 2 ? "没有" : "看不了";
    if (a & FILE_ATTRIBUTE_DIRECTORY) return "文件夹";
    f = CreateFileW(at(name), GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return "开不了";
    text = read_all(f); CloseHandle(f); return text;
}
static void clear(void)
{
    static const WCHAR *const all[] = {L"a", L"b", L"c", L"d\\x"}; int i;
    for (i = 0; i < 4; i++) { SetFileAttributesW(at(all[i]), FILE_ATTRIBUTE_NORMAL); DeleteFileW(at(all[i])); }
    RemoveDirectoryW(at(L"a")); RemoveDirectoryW(at(L"b")); RemoveDirectoryW(at(L"d"));
}
static HANDLE open_it(const WCHAR *name, DWORD access, DWORD share)
{
    return CreateFileW(at(name), access, share, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
}
/* 把 f 改名成 b；`target` 是开着的目标（没有就是 NULL） */
static void go(const char *what, HANDLE f, ULONG class, ULONG flags, ULONG length, const WCHAR *name, HANDLE target)
{
    To to; IO_STATUS_BLOCK io; NTSTATUS st; WCHAR full[MAX_PATH + 8] = L"\\??\\"; BY_HANDLE_FILE_INFORMATION info; FILE_STANDARD_INFO s;
    memset(&to, 0, sizeof(to)); memset(&io, 0x55, sizeof(io));
    lstrcatW(full, at(name));
    to.u.flags = flags; to.length = 2 * lstrlenW(full); lstrcpyW(to.name, full);
    st = NtSetInformationFile(f, &io, &to, length ? length : FIELD_OFFSET(To, name) + to.length + 2, class);
    printf("Rename/%s\t%08lx", what, st);
    if (io.Status == 0x55555555) printf(" io=没写"); else printf(" io=%lx:%lx", io.Status, (ULONG)io.Information);
    printf(" a=%s b=%s", holds(L"a"), holds(L"b"));
    if (target) {
        printf(" 开着的=%s", GetFileInformationByHandle(target, &info) && info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY ? "文件夹" : read_all(target));
        if (GetFileInformationByHandleEx(target, FileStandardInfo, &s, sizeof(s))) printf(" 名字%lu 删%d", s.NumberOfLinks, s.DeletePending);
        else printf(" e%lu", GetLastError());
        CloseHandle(target);
        printf(" 关了以后 b=%s", holds(L"b"));
    }
    puts(""); fflush(stdout);
    CloseHandle(f);
}
static HANDLE source(void) { return open_it(L"a", DELETE | SYNCHRONIZE | GENERIC_READ, 7); }
static void both(void) { clear(); put(L"a", "aaa"); put(L"b", "bbb"); }

int main(void)
{
    static const struct { const char *name; ULONG flags; } how[] = {{"0", 0}, {"1", 1}, {"2", 2}, {"3", 3}, {"40", 0x40}, {"41", 0x41}, {"43", 0x43}};
    char what[80]; unsigned i; HANDLE t, m; void *view;
    WCHAR temp[MAX_PATH];
    GetTempPathW(MAX_PATH, temp);
    wsprintfW(folder, L"%srename-%lu\\", temp, GetCurrentProcessId());
    CreateDirectoryW(folder, NULL);
#define EACH for (i = 0; i < sizeof(how) / sizeof(*how); i++)
#define NAMED(text) (sprintf(what, "%s_%s", text, how[i].name), what)
    EACH { clear(); put(L"a", "aaa"); go(NAMED("none"), source(), 65, how[i].flags, 0, L"b", NULL); }
    EACH { both(); go(NAMED("there"), source(), 65, how[i].flags, 0, L"b", NULL); }
    EACH { both(); t = open_it(L"b", GENERIC_READ, 7); go(NAMED("open"), source(), 65, how[i].flags, 0, L"b", t); }
    EACH { both(); t = open_it(L"b", GENERIC_READ, 3); go(NAMED("open_no_delete"), source(), 65, how[i].flags, 0, L"b", t); }
    EACH { both(); SetFileAttributesW(at(L"b"), FILE_ATTRIBUTE_READONLY); go(NAMED("readonly"), source(), 65, how[i].flags, 0, L"b", NULL); }
    both(); SetFileAttributesW(at(L"b"), FILE_ATTRIBUTE_READONLY); t = open_it(L"b", GENERIC_READ, 7); go("readonly_open_3", source(), 65, 3, 0, L"b", t);
    both(); SetFileAttributesW(at(L"b"), FILE_ATTRIBUTE_READONLY); t = open_it(L"b", GENERIC_READ, 7); go("readonly_open_43", source(), 65, 0x43, 0, L"b", t);
    both(); SetFileAttributesW(at(L"a"), FILE_ATTRIBUTE_READONLY); go("source_readonly_3", source(), 65, 3, 0, L"b", NULL);
    /* 映射着的目标 */
    both(); t = open_it(L"b", GENERIC_READ, 7); m = CreateFileMappingW(t, NULL, PAGE_READONLY, 0, 0, NULL); view = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
    go("mapped_3", source(), 65, 3, 0, L"b", t);
    printf("Rename/mapped_still\t%.3s\n", (char *)view); UnmapViewOfFile(view); CloseHandle(m);
    /* 文件夹 */
    EACH { clear(); put(L"a", "aaa"); CreateDirectoryW(at(L"b"), NULL); go(NAMED("over_folder"), source(), 65, how[i].flags, 0, L"b", NULL); }
    EACH { clear(); CreateDirectoryW(at(L"a"), NULL); CreateDirectoryW(at(L"b"), NULL); go(NAMED("folder_over_folder"), source(), 65, how[i].flags, 0, L"b", NULL); }
    clear(); CreateDirectoryW(at(L"a"), NULL); CreateDirectoryW(at(L"b"), NULL); t = open_it(L"b", GENERIC_READ, 7); go("folder_over_open_folder_3", source(), 65, 3, 0, L"b", t);
    clear(); CreateDirectoryW(at(L"a"), NULL); CreateDirectoryW(at(L"d"), NULL); put(L"d\\x", "x"); go("folder_over_full_folder_3", source(), 65, 3, 0, L"d", NULL);
    clear(); CreateDirectoryW(at(L"a"), NULL); put(L"b", "bbb"); go("folder_over_file_3", source(), 65, 3, 0, L"b", NULL);
    clear(); CreateDirectoryW(at(L"a"), NULL); go("folder_none_3", source(), 65, 3, 0, L"b", NULL);
    /* 目标正在删 */
    both(); t = open_it(L"b", GENERIC_READ | DELETE, 7); { FILE_DISPOSITION_INFO d = {TRUE}; SetFileInformationByHandle(t, FileDispositionInfo, &d, sizeof(d)); }
    go("dying_3", source(), 65, 3, 0, L"b", t);
    /* 自己 */
    clear(); put(L"a", "aaa"); go("self_0", source(), 65, 0, 0, L"a", NULL);
    clear(); put(L"a", "aaa"); go("self_3", source(), 65, 3, 0, L"a", NULL);
    clear(); put(L"a", "aaa"); go("self_case_3", source(), 65, 3, 0, L"A", NULL);
    clear(); put(L"a", "aaa"); CreateHardLinkW(at(L"b"), at(L"a"), NULL); go("other_name_3", source(), 65, 3, 0, L"b", NULL);
    /* 别的位 */
    {
        static const ULONG bits[] = {4, 8, 0x10, 0x20, 0x80, 0x100, 0x180, 0x200, 0x400, 0x80000000};
        for (i = 0; i < 10; i++) { clear(); put(L"a", "aaa"); sprintf(what, "bit_%lx", bits[i]); go(what, source(), 65, bits[i], 0, L"b", NULL); }
        for (i = 0; i < 10; i++) { both(); sprintf(what, "bit_%lx_there_3", bits[i]); go(what, source(), 65, bits[i] | 3, 0, L"b", NULL); }
    }
    both(); go("bit_200_missing_folder", source(), 65, 0x203, 0, L"none\\b", NULL);
    /* 第 10 类只看一个字节 */
    both(); t = open_it(L"b", GENERIC_READ, 7); go("old_3_open", source(), 10, 3, 0, L"b", t);
    both(); go("old_2", source(), 10, 2, 0, L"b", NULL);
    both(); go("old_100", source(), 10, 0x100, 0, L"b", NULL);
    /* 长度、权限 */
    both(); go("length_23", source(), 65, 3, 23, L"b", NULL);
    both(); go("length_24", source(), 65, 3, 24, L"b", NULL);
    both(); go("no_delete_right", open_it(L"a", GENERIC_READ, 7), 65, 3, 0, L"b", NULL);
    /* 源还有别的句柄开着 */
    both(); t = open_it(L"a", GENERIC_READ, 7); go("source_open_3", source(), 65, 3, 0, L"b", t);
    /* 换掉以后：开着的老的还能写、能查名字，再照 POSIX 改一次名 */
    both(); t = open_it(L"b", GENERIC_READ | GENERIC_WRITE | DELETE, 7);
    { HANDLE a = source(); DWORD n; HANDLE again; DuplicateHandle(GetCurrentProcess(), t, GetCurrentProcess(), &again, 0, FALSE, DUPLICATE_SAME_ACCESS); go("then", a, 65, 3, 0, L"b", t);
      printf("Rename/then_write\t%d %s\n", WriteFile(again, "zz", 2, &n, NULL), read_all(again)); go("then_rename_old", again, 65, 3, 0, L"c", NULL); printf("Rename/then_c\t%s\n", holds(L"c")); }
    clear();
    RemoveDirectoryW(folder);
    return 0;
}
