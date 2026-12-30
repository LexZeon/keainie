/* SPDX-License-Identifier: MIT
 * Server 2025 的 SV/that_open_name_covered、other_open_name_covered 和 Rename/open_1。
 * 把两个硬链接名用各自的句柄对调一次或两次，再关掉一个，问覆盖跟着哪个名字。
 * 仅在 NTFS 空目录跑，链接 -lntdll。每轮都新建目录，只收本轮创建的文件。
 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

static BOOL put(const WCHAR *name, char c)
{
    DWORD written = 0;
    HANDLE f = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return FALSE;
    BOOL ok = WriteFile(f, &c, 1, &written, NULL);
    return CloseHandle(f) && ok && written == 1;
}

static HANDLE opened(const WCHAR *name)
{
    return CreateFileW(name, GENERIC_READ | DELETE, 7, NULL, OPEN_EXISTING, 0, NULL);
}

static char first(HANDLE f)
{
    char c;
    DWORD n = 0;
    return ReadFile(f, &c, 1, &n, NULL) && n == 1 ? c : '?';
}

static char collect(const WCHAR *name)
{
    HANDLE f = opened(name);
    if (f == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? '-' : '?';
    char c = first(f);
    return CloseHandle(f) && DeleteFileW(name) ? c : '?';
}

static ULONG change(HANDLE file, HANDLE dir, const WCHAR *name, ULONG flags, int link)
{
    struct { ULONG flags; HANDLE root; ULONG bytes; WCHAR name[8]; } to = {0};
    IO_STATUS_BLOCK io;
    to.flags = flags;
    to.root = dir;
    to.bytes = lstrlenW(name) * sizeof(WCHAR);
    lstrcpyW(to.name, name);
    return (ULONG)NtSetInformationFile(file, &io, &to, sizeof to, link ? 72 : 65);
}

static ULONG mark(HANDLE file, BOOLEAN pending)
{
    IO_STATUS_BLOCK io;
    return (ULONG)NtSetInformationFile(file, &io, &pending, sizeof pending, 13);
}

static int run(int twice, int keep, int pending, int link, int posix)
{
    if (!CreateDirectoryW(L"cover-alias", NULL) || !SetCurrentDirectoryW(L"cover-alias")) return 1;
    if (!put(L"tmp", 'T') || !put(L"doc", 'D') || !CreateHardLinkW(L"other", L"doc", NULL)) return 2;
    HANDLE dir = CreateFileW(L".", FILE_LIST_DIRECTORY | FILE_ADD_FILE, 7, NULL, OPEN_EXISTING,
                             FILE_FLAG_BACKUP_SEMANTICS, NULL);
    HANDLE names[] = {opened(L"doc"), opened(L"other")};
    HANDLE src = opened(L"tmp");
    if (dir == INVALID_HANDLE_VALUE || src == INVALID_HANDLE_VALUE ||
        names[0] == INVALID_HANDLE_VALUE || names[1] == INVALID_HANDLE_VALUE) return 3;
    printf("alias/%d%d%d%d%d", twice, keep, pending, link, posix);
    ULONG status = 0;
    for (int i = 0; i <= twice && !status; ++i) {
        status = change(names[i], dir, L"spare", 0, 0);
        printf(" move=%08lx", status);
        if (status) break;
        status = change(names[1-i], dir, L"doc", 0, 0);
        printf(",%08lx", status);
        if (status) break;
        status = change(names[i], dir, L"other", 0, 0);
        printf(",%08lx", status);
    }
    if (!CloseHandle(names[1-keep])) return 4;
    HANDLE held = names[keep];
    if (!status) {
        ULONG set = pending ? mark(held, TRUE) : 0;
        ULONG result = change(src, dir, L"doc", posix ? 3 : 1, link);
        char c = first(held);
        ULONG cancel = pending && !set ? mark(held, FALSE) : 0;
        printf(" set=%08lx replace=%08lx read=%c cancel=%08lx", set, result, c, cancel);
    }
    if (!CloseHandle(held) || !CloseHandle(src) || !CloseHandle(dir)) return 5;
    char t = collect(L"tmp");
    char d = collect(L"doc");
    char o = collect(L"other");
    char s = collect(L"spare");
    printf(" left=%c%c%c%c\n", t, d, o, s);
    if (t == '?' || d == '?' || o == '?' || s == '?') return 6;
    return SetCurrentDirectoryW(L"..") && RemoveDirectoryW(L"cover-alias") ? 0 : 7;
}

int main(void)
{
    for (int n = 0; n < 32; ++n) {
        int rc = run(n >> 4, (n >> 3) & 1, (n >> 2) & 1, (n >> 1) & 1, n & 1);
        if (rc) return rc;
    }
    return 0;
}
