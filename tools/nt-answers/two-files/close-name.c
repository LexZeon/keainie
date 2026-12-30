/* SPDX-License-Identifier: MIT
 * 据 Server 2025 的 SV/own_on_close_link_over、own_open_deleted_other_moved_in。
 * 只要删除和同步权限，原句柄还没关，另一个句柄能否把新稿或另一硬链接改到原名？
 * 在空的 NTFS 目录跑，只动自己新建的子目录。MinGW-w64 链接 -lntdll。
 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

static BOOL put(const WCHAR *name, char byte)
{
    HANDLE f = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return FALSE;
    DWORD n = 0;
    BOOL wrote = WriteFile(f, &byte, 1, &n, NULL);
    return CloseHandle(f) && wrote && n == 1;
}

/* 收尾时同时记内容和还剩几个名字。 */
static BOOL collect(const WCHAR *name)
{
    HANDLE f = CreateFileW(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) {
        if (GetLastError() != ERROR_FILE_NOT_FOUND) return FALSE;
        printf(" -");
        return TRUE;
    }
    BY_HANDLE_FILE_INFORMATION info;
    DWORD n = 0;
    char c;
    BOOL ok = GetFileInformationByHandle(f, &info) && ReadFile(f, &c, 1, &n, NULL);
    if (!CloseHandle(f) || !ok || n != 1) return FALSE;
    printf(" %c%lu", c, info.nNumberOfLinks);
    return TRUE;
}

static BOOL ask(int mode, int same, int posix, int attrs)
{
    if (!CreateDirectoryW(L"close-name", NULL) || !SetCurrentDirectoryW(L"close-name")) return FALSE;
    if (!put(L"doc", 'D')) return FALSE;
    if (same ? !CreateHardLinkW(L"next", L"doc", NULL) : !put(L"next", 'N')) return FALSE;
    HANDLE dir = CreateFileW(L".", FILE_LIST_DIRECTORY | FILE_TRAVERSE | FILE_ADD_FILE, 7, NULL,
                             OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    HANDLE next = CreateFileW(L"next", DELETE, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (dir == INVALID_HANDLE_VALUE || next == INVALID_HANDLE_VALUE) return FALSE;
    UNICODE_STRING name;
    OBJECT_ATTRIBUTES oa;
    IO_STATUS_BLOCK io;
    HANDLE doc = NULL;
    RtlInitUnicodeString(&name, L"doc");
    InitializeObjectAttributes(&oa, &name, OBJ_CASE_INSENSITIVE, dir, NULL);
    ULONG access = DELETE | SYNCHRONIZE | (attrs ? FILE_READ_ATTRIBUTES : 0);
    ULONG options = FILE_NON_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT;
    if (mode == 0) options |= FILE_DELETE_ON_CLOSE;
    NTSTATUS status = NtCreateFile(&doc, access, &oa, &io, NULL, FILE_ATTRIBUTE_NORMAL, 7, FILE_OPEN, options, NULL, 0);
    printf("close-name/%d%d%d%d\topen=%08lx", mode, same, posix, attrs, (ULONG)status);
    if (!status) {
        if (mode) {
            ULONG flags = mode == 1 ? 1 : 3;
            status = NtSetInformationFile(doc, &io, &flags, sizeof flags, 64);
            printf(" mark=%08lx", (ULONG)status);
        }
        if (!status) {
            struct { ULONG flags; HANDLE root; ULONG bytes; WCHAR name[4]; } to = {0};
            to.flags = posix ? 3 : 1;
            to.root = dir;
            to.bytes = name.Length;
            lstrcpyW(to.name, L"doc");
            status = NtSetInformationFile(next, &io, &to, sizeof to, 65);
            printf(" move=%08lx", (ULONG)status);
        }
        if (!CloseHandle(next) || !CloseHandle(doc)) return FALSE;
    } else if (!CloseHandle(next)) {
        return FALSE;
    }
    if (!CloseHandle(dir)) return FALSE;
    if (!collect(L"doc") || !collect(L"next")) return FALSE;
    puts("");
    if (!DeleteFileW(L"doc") && GetLastError() != ERROR_FILE_NOT_FOUND) return FALSE;
    if (!DeleteFileW(L"next") && GetLastError() != ERROR_FILE_NOT_FOUND) return FALSE;
    return SetCurrentDirectoryW(L"..") && RemoveDirectoryW(L"close-name");
}

int main(void)
{
    for (int i = 0; i < 24; ++i)
        if (!ask(i >> 3, (i >> 2) & 1, (i >> 1) & 1, i & 1)) return 1;
    return 0;
}
