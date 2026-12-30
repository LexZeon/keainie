/* SPDX-License-Identifier: MIT
 * 据微软 CreateFileW、File Access Rights Constants、FILE_RENAME_INFORMATION。
 * 补 q_share.h 没问的目录权限位，再问 rename.c 的 folder_over_open_folder_3 不许共享删除时怎样。
 * 只用自己新建的空目录。库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stddef.h>
#include <stdio.h>
#include <wchar.h>

static HANDLE folder(const WCHAR *path, DWORD access, DWORD share)
{
    return CreateFileW(path, access, share, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
}

static DWORD try_open(const WCHAR *path, DWORD access)
{
    HANDLE h = folder(path, access, 7);
    if (h == INVALID_HANDLE_VALUE) return GetLastError();
    CloseHandle(h);
    return 0;
}

static int replace(const WCHAR *a, const WCHAR *b, DWORD share)
{
    struct target { ULONG flags; HANDLE root; ULONG length; WCHAR name[MAX_PATH + 4]; } to = {0};
    IO_STATUS_BLOCK io;
    HANDLE src = folder(a, DELETE | SYNCHRONIZE, 7);
    if (src == INVALID_HANDLE_VALUE) return 0;
    HANDLE held = folder(b, GENERIC_READ, share);
    if (held == INVALID_HANDLE_VALUE) { CloseHandle(src); return 0; }
    to.flags = 3;
    swprintf(to.name, MAX_PATH + 4, L"\\??\\%ls", b);
    to.length = (ULONG)(wcslen(to.name) * sizeof(WCHAR));
    memset(&io, 0x55, sizeof(io));
    NTSTATUS status = NtSetInformationFile(src, &io, &to, offsetof(struct target, name) + to.length,
                                            (FILE_INFORMATION_CLASS)65);
    CloseHandle(held);
    CloseHandle(src);
    printf("DirShare/rename_%lu\t%08lx io=%08lx src=%d dst=%d\n", share, (ULONG)status, (ULONG)io.Status,
           GetFileAttributesW(a) != INVALID_FILE_ATTRIBUTES, GetFileAttributesW(b) != INVALID_FILE_ATTRIBUTES);
    return 1;
}

int main(void)
{
    WCHAR temp[MAX_PATH], root[MAX_PATH], a[MAX_PATH], b[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, temp);
    if (!n || n > MAX_PATH - 40) return 1;
    swprintf(root, MAX_PATH, L"%lsdirshare-%lu", temp, GetCurrentProcessId());
    swprintf(a, MAX_PATH, L"%ls\\a", root);
    swprintf(b, MAX_PATH, L"%ls\\b", root);
    if (!CreateDirectoryW(root, NULL)) return 1;
    if (!CreateDirectoryW(b, NULL)) { RemoveDirectoryW(root); return 1; }
    int ok = 1;
    const DWORD access[] = {FILE_LIST_DIRECTORY, FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_TRAVERSE,
                            FILE_DELETE_CHILD, FILE_READ_ATTRIBUTES, DELETE};
    for (DWORD share = 0; ok && share <= 7; share++) {
        HANDLE held = folder(b, FILE_LIST_DIRECTORY, share);
        if (held == INVALID_HANDLE_VALUE) { ok = 0; break; }
        for (size_t i = 0; i < sizeof(access) / sizeof(*access); i++)
            printf("DirShare/open_%lu_%lx\t%lu\n", share, access[i], try_open(b, access[i]));
        CloseHandle(held);
    }
    for (DWORD share = 3; ok && share <= 7; share += 4) {
        if (!CreateDirectoryW(a, NULL)) { ok = 0; break; }
        ok = replace(a, b, share);
        if (!RemoveDirectoryW(a) && GetLastError() != ERROR_FILE_NOT_FOUND) ok = 0;
    }
    if (!RemoveDirectoryW(b)) ok = 0;
    return RemoveDirectoryW(root) && ok ? 0 : 1;
}
