/* SPDX-License-Identifier: MIT
 * Server 2025 的 Swap/rename_across、hard_link 和 Rename/open_1。
 * 目标按目录句柄给，先把目录改名，再在原处建同名目录。两份 doc 各自打开或设删除，
 * 是同一文件的两个硬链接时也一样问。只在 NTFS 空目录跑，链接 -lntdll。
 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

static BOOL put(const WCHAR *name, char value)
{
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    DWORD n = 0;
    if (h == INVALID_HANDLE_VALUE) return FALSE;
    BOOL ok = WriteFile(h, &value, 1, &n, NULL);
    return CloseHandle(h) && ok && n == 1;
}

static char first(HANDLE file)
{
    DWORD n = 0;
    char c;
    return ReadFile(file, &c, 1, &n, NULL) && n == 1 ? c : '?';
}

static char take(const WCHAR *path)
{
    HANDLE h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? '-' : '?';
    char c = first(h);
    return CloseHandle(h) && DeleteFileW(path) ? c : '?';
}

static ULONG mark(HANDLE held, BOOLEAN yes)
{
    IO_STATUS_BLOCK io;
    return (ULONG)NtSetInformationFile(held, &io, &yes, sizeof yes, 13);
}

static int run(int link, int alias, int other, int pending, int posix)
{
    const WCHAR *a = L"moved\\doc", *b = L"dst\\doc";
    if (!CreateDirectoryW(L"dst", NULL) || !put(L"tmp", 'T') || !put(b, 'A')) return 2;
    HANDLE dir = CreateFileW(L"dst", FILE_LIST_DIRECTORY | FILE_ADD_FILE, 7, NULL, OPEN_EXISTING,
                             FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (dir == INVALID_HANDLE_VALUE || !MoveFileExW(L"dst", L"moved", 0) ||
        !CreateDirectoryW(L"dst", NULL) || !(alias ? CreateHardLinkW(b, a, NULL) : put(b, 'B'))) return 3;
    HANDLE src = CreateFileW(L"tmp", DELETE | GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    HANDLE held = CreateFileW(other ? b : a, GENERIC_READ | DELETE, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (src == INVALID_HANDLE_VALUE || held == INVALID_HANDLE_VALUE) return 4;
    struct { ULONG flags; HANDLE root; ULONG length; WCHAR name[4]; } to = {0};
    IO_STATUS_BLOCK io;
    to.flags = posix ? 3 : 1;
    to.root = dir;
    to.length = 3 * sizeof(WCHAR);
    lstrcpyW(to.name, L"doc");
    memset(&io, 0xa5, sizeof io);
    ULONG set = pending ? mark(held, TRUE) : 0;
    ULONG result = (ULONG)NtSetInformationFile(src, &io, &to, sizeof to, link ? 72 : 65);
    char read = first(held);
    ULONG cancel = pending ? mark(held, FALSE) : 0;
    if (!CloseHandle(held) || !CloseHandle(src) || !CloseHandle(dir)) return 5;
    char t = take(L"tmp");
    char x = take(a);
    char y = take(b);
    printf("cover/%d%d%d%d%d set=%08lx replace=%08lx io=%08lx read=%c cancel=%08lx left=%c%c%c\n",
           link, alias, other, pending, posix, set, result, (ULONG)io.Status, read, cancel, t, x, y);
    if (t == '?' || x == '?' || y == '?' || !RemoveDirectoryW(L"dst") || !RemoveDirectoryW(L"moved")) return 6;
    return 0;
}

int main(void)
{
    if (!CreateDirectoryW(L"cover-check", NULL) || !SetCurrentDirectoryW(L"cover-check")) return 1;
    for (int i = 0; i < 32; ++i) {
        int error = run(i >> 4, (i >> 3) & 1, (i >> 2) & 1, (i >> 1) & 1, i & 1);
        if (error) return error;
    }
    return SetCurrentDirectoryW(L"..") && RemoveDirectoryW(L"cover-check") ? 0 : 7;
}
