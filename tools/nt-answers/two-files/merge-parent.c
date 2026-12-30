/* SPDX-License-Identifier: MIT
 * 据 rename.c 的 other_name_3、q_hardlink.h 的 link_then_rename 和微软 CreateFileW。
 * 合并两个硬链接名，尝试搬走目标目录，再从原句柄或原目标句柄改名、关时删。
 * 在空的 NTFS 临时目录运行。只在自己独占新建的目录操作。库：-lntdll。
 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

static ULONG move(HANDLE file, const WCHAR *path, int extended)
{
    struct { ULONG flags; HANDLE root; ULONG length; WCHAR name[MAX_PATH + 4]; } to = {0};
    IO_STATUS_BLOCK io;
    lstrcpyW(to.name, L"\\??\\");
    DWORD n = GetFullPathNameW(path, MAX_PATH, to.name + 4, NULL);
    if (!n || n >= MAX_PATH) return 0xffffffff;
    to.length = (n + 4) * sizeof(WCHAR);
    to.flags = extended ? 3 : 1;
    return (ULONG)NtSetInformationFile(file, &io, &to, sizeof(to), extended ? 65 : 10);
}

static int put(const WCHAR *name, char ch)
{
    DWORD n = 0;
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return 0;
    BOOL ok = WriteFile(h, &ch, 1, &n, NULL);
    return CloseHandle(h) && ok && n == 1;
}

static char read_one(const WCHAR *name)
{
    DWORD n = 0;
    char ch;
    HANDLE h = CreateFileW(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) {
        DWORD e = GetLastError();
        return e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND ? '-' : '?';
    }
    BOOL ok = ReadFile(h, &ch, 1, &n, NULL);
    return CloseHandle(h) && ok && n == 1 ? ch : '?';
}

static HANDLE open_name(const WCHAR *name, int remove_on_close)
{
    return CreateFileW(name, DELETE | GENERIC_READ, 7, NULL, OPEN_EXISTING,
                       remove_on_close ? FILE_FLAG_DELETE_ON_CLOSE : 0, NULL);
}

static int run(int extended, int same, int action)
{
    static const WCHAR *names[] = {L"tmp", L"dst\\doc", L"moved\\doc", L"other\\doc", L"alias", L"next"};
    char left[7] = {0};
    if (!CreateDirectoryW(L"dst", NULL) || !CreateDirectoryW(L"other", NULL) || !put(names[0], 'A') ||
        !CreateHardLinkW(names[1], names[0], NULL) || !CreateHardLinkW(names[4], names[0], NULL) ||
        !(same ? CreateHardLinkW(names[3], names[0], NULL) : put(names[3], 'B'))) return 2;

    HANDLE src = open_name(names[0], action == 2 || action == 3);
    HANDLE dst = action == 0 || action == 2 ? NULL : open_name(names[1], action == 4);
    if (src == INVALID_HANDLE_VALUE || dst == INVALID_HANDLE_VALUE) return 3;
    ULONG first = move(src, names[1], extended), again = 0xffffffff;
    DWORD shift = MoveFileExW(L"dst", L"moved", 0) ? 0 : GetLastError();
    DWORD swap = 0xffffffff;
    if (!shift) swap = MoveFileExW(L"other", L"dst", 0) ? 0 : GetLastError();
    if (!first && action < 2) again = move(dst ? dst : src, names[5], extended);
    if (dst && !CloseHandle(dst)) return 4;
    if (!CloseHandle(src)) return 5;
    for (int i = 0; i < 6; ++i) left[i] = read_one(names[i]);
    printf("merge/%d%d%d first=%08lx shift=%lu swap=%08lx again=%08lx left=%s\n",
           extended, same, action, first, shift, swap, again, left);
    for (int i = 0; i < 6; ++i)
        if (left[i] != '-' && !DeleteFileW(names[i])) return 6;
    if ((!shift && !RemoveDirectoryW(L"moved")) || (swap && !RemoveDirectoryW(L"other")) ||
        ((shift || !swap) && !RemoveDirectoryW(L"dst"))) return 7;
    return 0;
}

int main(void)
{
    if (!CreateDirectoryW(L"merge-parent", NULL) || !SetCurrentDirectoryW(L"merge-parent")) return 1;
    for (int extended = 0; extended <= 1; ++extended)
        for (int same = 0; same <= 1; ++same)
            for (int action = 0; action < 5; ++action) {
                int error = run(extended, same, action);
                if (error) return error;
            }
    return SetCurrentDirectoryW(L"..") && RemoveDirectoryW(L"merge-parent") ? 0 : 8;
}
