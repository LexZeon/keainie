/* SPDX-License-Identifier: MIT
 * 据 Server 2025 的 Rename/folder_over_file_3、SV/other_open_name_covered。
 * 目录盖文件时，分别不开、开着正名写、开着另一个硬链接名写。只用独占新建的空目录。
 * 在 NTFS 空目录里用 MinGW-w64 编译，链接 -lntdll。
 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

static DWORD put(HANDLE file, char c)
{
    DWORD n = 0;
    if (!WriteFile(file, &c, 1, &n, NULL)) return GetLastError();
    return n == 1 ? ERROR_SUCCESS : ERROR_WRITE_FAULT;
}

/* 收本轮创建的名字。D 为目录，- 为没有，其他为文件首字节。 */
static char take(const WCHAR *path)
{
    DWORD attr = GetFileAttributesW(path);
    if (attr == INVALID_FILE_ATTRIBUTES) return GetLastError() == ERROR_FILE_NOT_FOUND ? '-' : '?';
    if (attr & FILE_ATTRIBUTE_DIRECTORY) return RemoveDirectoryW(path) ? 'D' : '?';
    HANDLE f = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return '?';
    char c;
    DWORD n = 0;
    BOOL ok = ReadFile(f, &c, 1, &n, NULL);
    return CloseHandle(f) && ok && n == 1 && DeleteFileW(path) ? c : '?';
}

static int run(int how, int alias, int writer, int after)
{
    if (!CreateDirectoryW(L"src", NULL)) return 2;
    HANDLE f = CreateFileW(L"doc", GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (f == INVALID_HANDLE_VALUE || put(f, 'o') || !CloseHandle(f)) return 3;
    if (alias && !CreateHardLinkW(L"other", L"doc", NULL)) return 4;

    HANDLE folder = CreateFileW(L"src", DELETE | SYNCHRONIZE | GENERIC_READ, 7, NULL,
                                OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (folder == INVALID_HANDLE_VALUE) return 5;
    HANDLE old = NULL;
    if (writer) {
        old = CreateFileW(writer == 1 ? L"doc" : L"other", GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
        if (old == INVALID_HANDLE_VALUE) return 6;
    }
    struct { ULONG flags; HANDLE root; ULONG length; WCHAR path[MAX_PATH + 4]; } to = {0};
    IO_STATUS_BLOCK io;
    memset(&io, 0x55, sizeof io);
    lstrcpyW(to.path, L"\\??\\");
    DWORD n = GetFullPathNameW(L"doc", MAX_PATH, to.path + 4, NULL);
    if (!n || n >= MAX_PATH) return 7;
    to.length = (n + 4) * sizeof(WCHAR);
    to.flags = how == 2 ? 3 : 1;

    DWORD write_error = 0;
    if (writer && !after) write_error = put(old, 'n');
    ULONG status = (ULONG)NtSetInformationFile(folder, &io, &to, sizeof to, how ? 65 : 10);
    if (writer && after) write_error = put(old, 'n');
    if ((writer && !CloseHandle(old)) || !CloseHandle(folder)) return 8;
    char s = take(L"src"), d = take(L"doc"), a = take(L"other");
    printf("folder-writer/%d%d%d%d %08lx io=%08lx:%08lx write=%lu left=%c%c%c\n",
           how, alias, writer, after, status, (ULONG)io.Status, (ULONG)io.Information, write_error, s, d, a);
    return s == '?' || d == '?' || a == '?' ? 9 : 0;
}

int main(void)
{
    if (!CreateDirectoryW(L"folder-writer", NULL) || !SetCurrentDirectoryW(L"folder-writer")) return 1;
    for (int how = 0; how < 3; ++how)
        for (int alias = 0; alias <= 1; ++alias)
            for (int writer = 0; writer <= 1 + alias; ++writer)
                for (int after = 0; after <= (writer != 0); ++after) {
                    int rc = run(how, alias, writer, after);
                    if (rc) return rc;
                }
    return SetCurrentDirectoryW(L"..") && RemoveDirectoryW(L"folder-writer") ? 0 : 10;
}
