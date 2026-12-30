/* SPDX-License-Identifier: MIT
 * 据 Server 2025 的 Linkroot/whole_delete_file_link、below_delete_mid 和 Swap/open。
 * 先开过旧目标，换链接后再按名清空或关时删除，动了哪一份？新旧是硬链接时删哪个名？
 * 只在新建的目录里做。需要已经允许非管理员创建符号链接，MinGW-w64 链接 -lntdll。
 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

static BOOL put(const WCHAR *path, char byte)
{
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    DWORD n = 0;
    BOOL ok = WriteFile(file, &byte, 1, &n, NULL);
    return CloseHandle(file) && ok && n == 1;
}

static char first(const WCHAR *path)
{
    HANDLE file = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? '-' : '?';
    DWORD n = 0;
    char byte;
    BOOL ok = ReadFile(file, &byte, 1, &n, NULL);
    return CloseHandle(file) && ok ? (n ? byte : '0') : '?';
}

static BOOL drop(const WCHAR *path)
{
    return DeleteFileW(path) || GetLastError() == ERROR_FILE_NOT_FOUND;
}

static BOOL point(int middle, int next)
{
    const WCHAR *target = middle ? (next ? L"B" : L"A") : (next ? L"B\\doc" : L"A\\doc");
    /* 微软 CreateSymbolicLinkW 的允许非管理员创建标志。 */
    if (CreateSymbolicLinkW(L"via", target, 2 | (middle ? SYMBOLIC_LINK_FLAG_DIRECTORY : 0))) return TRUE;
    fprintf(stderr, "CreateSymbolicLinkW %lu\n", GetLastError());
    return FALSE;
}

static BOOL unlink_via(int middle)
{
    return middle ? RemoveDirectoryW(L"via") : DeleteFileW(L"via");
}

static BOOL ask(HANDLE root, int middle, int alias, ULONG mode, int remove)
{
    const WCHAR *via = middle ? L"via\\doc" : L"via";
    if (!put(L"A\\doc", 'A')) return FALSE;
    if (alias ? !CreateHardLinkW(L"B\\doc", L"A\\doc", NULL) : !put(L"B\\doc", 'B')) return FALSE;
    if (!point(middle, 0) || first(via) != 'A' || !unlink_via(middle) || !point(middle, 1)) return FALSE;

    WCHAR full[512] = L"\\??\\";
    DWORD n = GetFullPathNameW(via, 508, full + 4, NULL);
    if (!n || n >= 508) return FALSE;
    UNICODE_STRING name;
    OBJECT_ATTRIBUTES attrs;
    IO_STATUS_BLOCK io;
    HANDLE file = NULL;
    RtlInitUnicodeString(&name, root ? via : full);
    InitializeObjectAttributes(&attrs, &name, OBJ_CASE_INSENSITIVE, root, NULL);
    ULONG access = GENERIC_WRITE | SYNCHRONIZE | (remove ? DELETE : 0);
    ULONG flags = FILE_NON_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT | (remove ? FILE_DELETE_ON_CLOSE : 0);
    NTSTATUS status = NtCreateFile(&file, access, &attrs, &io, NULL, FILE_ATTRIBUTE_NORMAL,
                                   7, mode, flags, NULL, 0);
    printf("redirect/%d%d%d%lu%d\tstatus=%08lx", root != NULL, middle, alias, mode, remove, (ULONG)status);
    if (!status) {
        printf(" info=%lu", (ULONG)io.Information);
        if (!CloseHandle(file)) return FALSE;
    }
    char a = first(L"A\\doc"), b = first(L"B\\doc");
    DWORD bits = GetFileAttributesW(L"via");
    printf(" A=%c B=%c link=%d\n", a, b, bits != INVALID_FILE_ATTRIBUTES && !!(bits & FILE_ATTRIBUTE_REPARSE_POINT));
    return a != '?' && b != '?' && unlink_via(middle) && drop(L"A\\doc") && drop(L"B\\doc");
}

int main(void)
{
    if (!CreateDirectoryW(L"redirect-work", NULL) || !SetCurrentDirectoryW(L"redirect-work")
        || !CreateDirectoryW(L"A", NULL) || !CreateDirectoryW(L"B", NULL)) return 2;
    HANDLE dir = CreateFileW(L".", FILE_LIST_DIRECTORY | FILE_TRAVERSE, 7, NULL, OPEN_EXISTING,
                             FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (dir == INVALID_HANDLE_VALUE) return 3;
    for (int relative = 0; relative < 2; ++relative)
        for (int middle = 0; middle < 2; ++middle)
            for (int alias = 0; alias < 2; ++alias)
                for (int action = 0; action < 3; ++action)
                    if (!ask(relative ? dir : NULL, middle, alias,
                             action == 2 ? FILE_OPEN : FILE_OVERWRITE, action != 0)) return 4;
    return CloseHandle(dir) && RemoveDirectoryW(L"A") && RemoveDirectoryW(L"B")
        && SetCurrentDirectoryW(L"..") && RemoveDirectoryW(L"redirect-work") ? 0 : 5;
}
