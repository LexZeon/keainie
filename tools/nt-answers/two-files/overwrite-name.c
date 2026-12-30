/* SPDX-License-Identifier: MIT
 * 据 Server 2025 的 Swap/open 和 NtCreateFile/overwrite_empties。
 * 先拿目录句柄，目录改成备份名后，按该句柄和从上层按原名覆盖各动哪一份？
 * 两份同名文件也试硬链接。只在新建的目录里动手，MinGW-w64 链接 -lntdll。
 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

static BOOL put(const WCHAR *path, char byte)
{
    HANDLE h = CreateFileW(path, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return FALSE;
    DWORD n = 0;
    BOOL ok = WriteFile(h, &byte, 1, &n, NULL);
    return CloseHandle(h) && ok && n == 1;
}

static char first(const WCHAR *path)
{
    HANDLE h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? '-' : '?';
    DWORD n = 0;
    char byte;
    BOOL ok = ReadFile(h, &byte, 1, &n, NULL);
    return CloseHandle(h) && ok ? (n ? byte : '0') : '?';
}

static BOOL drop_file(const WCHAR *path)
{
    return DeleteFileW(path) || GetLastError() == ERROR_FILE_NOT_FOUND;
}

static HANDLE folder(const WCHAR *name)
{
    return CreateFileW(name, FILE_LIST_DIRECTORY | FILE_TRAVERSE, 7, NULL, OPEN_EXISTING,
                       FILE_FLAG_BACKUP_SEMANTICS, NULL);
}

static BOOL ask(int relative, int same, ULONG mode, int remove)
{
    if (!CreateDirectoryW(L"slot", NULL) || !put(L"slot\\doc", 'A')) return FALSE;
    HANDLE parent = folder(L"."), dir = folder(L"slot");
    if (parent == INVALID_HANDLE_VALUE || dir == INVALID_HANDLE_VALUE) return FALSE;
    DWORD move = MoveFileW(L"slot", L"saved") ? 0 : GetLastError();
    printf("overwrite-name/%d%d%lu%d\tmove=%lu", relative, same, mode, remove, move);
    if (!move) {
        if (!CreateDirectoryW(L"slot", NULL)) return FALSE;
        if (same ? !CreateHardLinkW(L"slot\\doc", L"saved\\doc", NULL) : !put(L"slot\\doc", 'B')) return FALSE;
        UNICODE_STRING path;
        OBJECT_ATTRIBUTES attrs;
        IO_STATUS_BLOCK io;
        HANDLE file = NULL;
        RtlInitUnicodeString(&path, relative ? L"doc" : L"slot\\doc");
        InitializeObjectAttributes(&attrs, &path, OBJ_CASE_INSENSITIVE, relative ? dir : parent, NULL);
        ULONG access = GENERIC_WRITE | SYNCHRONIZE;
        if (mode == FILE_SUPERSEDE || remove) access |= DELETE;
        ULONG options = FILE_NON_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT;
        if (remove) options |= FILE_DELETE_ON_CLOSE;
        NTSTATUS s = NtCreateFile(&file, access, &attrs, &io, NULL, FILE_ATTRIBUTE_NORMAL,
                                  7, mode, options, NULL, 0);
        printf(" status=%08lx", (ULONG)s);
        if (!s) {
            printf(" info=%lu", (ULONG)io.Information);
            if (!CloseHandle(file)) return FALSE;
        }
    }
    if (!CloseHandle(dir) || !CloseHandle(parent)) return FALSE;
    if (move) {
        puts("");
    } else {
        char slot = first(L"slot\\doc"), saved = first(L"saved\\doc");
        printf(" slot=%c saved=%c\n", slot, saved);
        if (slot == '?' || saved == '?' || !drop_file(L"saved\\doc") || !RemoveDirectoryW(L"saved")) return FALSE;
    }
    return drop_file(L"slot\\doc") && RemoveDirectoryW(L"slot");
}

int main(void)
{
    static const ULONG modes[] = {FILE_OVERWRITE, FILE_OVERWRITE_IF, FILE_SUPERSEDE};
    if (!CreateDirectoryW(L"overwrite-work", NULL) || !SetCurrentDirectoryW(L"overwrite-work")) return 2;
    for (int relative = 0; relative < 2; ++relative)
        for (int same = 0; same < 2; ++same)
            for (int i = 0; i < 3; ++i)
                for (int remove = 0; remove < 2; ++remove)
                    if (!ask(relative, same, modes[i], remove)) return 3;
    return SetCurrentDirectoryW(L"..") && RemoveDirectoryW(L"overwrite-work") ? 0 : 4;
}
