/* SPDX-License-Identifier: MIT
 * Server 2025 的 Rename/then_rename_old。旧句柄指的名字已被换下，
 * 有另一个硬链接、只改大小写、目标也有新稿时分别怎么办？
 * 在 NTFS 空目录用 MinGW-w64 编译，链接 -lntdll。只动本题新建目录。
 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

static ULONG move(HANDLE file, const WCHAR *name, int extended, ULONG flags)
{
    struct { ULONG flags; HANDLE base; ULONG length; WCHAR path[MAX_PATH + 4]; } r = {0};
    IO_STATUS_BLOCK io;
    lstrcpyW(r.path, L"\\??\\");
    DWORD n = GetFullPathNameW(name, MAX_PATH, r.path + 4, NULL);
    if (!n || n >= MAX_PATH) return 0xffffffff;
    r.length = (n + 4) * sizeof(WCHAR);
    r.flags = flags;
    return (ULONG)NtSetInformationFile(file, &io, &r, sizeof(r), extended ? 65 : 10);
}

static BOOL put(const WCHAR *name, char ch)
{
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return FALSE;
    DWORD n = 0;
    BOOL ok = WriteFile(h, &ch, 1, &n, NULL);
    return CloseHandle(h) && ok && n == 1;
}

static char take(const WCHAR *name)
{
    HANDLE h = CreateFileW(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? '-' : '?';
    DWORD n = 0;
    char ch;
    BOOL ok = ReadFile(h, &ch, 1, &n, NULL);
    if (!CloseHandle(h) || !ok || n != 1 || !DeleteFileW(name)) return '?';
    return ch;
}

static int run(int extended, int alias, int close_delete, int which)
{
    if (!put(L"tmp", 'A') || !put(L"incoming", 'B') || (which == 2 && !put(L"doc", 'C')) ||
        (alias && !CreateHardLinkW(L"alias", L"tmp", NULL))) return 2;
    HANDLE old = CreateFileW(L"tmp", GENERIC_READ | DELETE, 7, NULL, OPEN_EXISTING,
                             close_delete ? FILE_FLAG_DELETE_ON_CLOSE : 0, NULL);
    HANDLE fresh = CreateFileW(L"incoming", DELETE, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (old == INVALID_HANDLE_VALUE || fresh == INVALID_HANDLE_VALUE) return 3;
    ULONG replaced = move(fresh, L"tmp", 1, 3);
    if (!CloseHandle(fresh)) return 4;
    ULONG first = 0xffffffff, again = 0xffffffff;
    if (!replaced) {
        first = move(old, which == 1 ? L"Tmp" : L"doc", extended, 0);
        again = move(old, L"last", extended, 0);
    }
    if (!CloseHandle(old)) return 5;
    WIN32_FIND_DATAW found;
    HANDLE search = FindFirstFileW(L"tmp", &found);
    char initial = '-';
    if (search != INVALID_HANDLE_VALUE) {
        initial = (char)found.cFileName[0];
        FindClose(search);
    }
    const WCHAR *paths[] = {L"tmp", L"incoming", L"doc", L"alias", L"last"};
    char left[6] = {0};
    for (int i = 0; i < 5; ++i) {
        left[i] = take(paths[i]);
        if (left[i] == '?') return 6;
    }
    printf("source/%d%d%d%d replace=%08lx first=%08lx again=%08lx initial=%c left=%s\n",
           extended, alias, close_delete, which, replaced, first, again, initial, left);
    return 0;
}

int main(void)
{
    if (!CreateDirectoryW(L"rename-source", NULL) || !SetCurrentDirectoryW(L"rename-source")) return 1;
    for (int extended = 0; extended < 2; ++extended)
        for (int alias = 0; alias < 2; ++alias)
            for (int close_delete = 0; close_delete < 2; ++close_delete)
                for (int which = 0; which < 3; ++which) {
                    int error = run(extended, alias, close_delete, which);
                    if (error) return error;
                }
    return SetCurrentDirectoryW(L"..") && RemoveDirectoryW(L"rename-source") ? 0 : 7;
}
