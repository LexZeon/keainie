// SPDX-License-Identifier: MIT
// 微软 FILE_INFO_BY_HANDLE_CLASS，fclasses.c 第 48、71 类。只读本次临时目录。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

int main(void)
{
    WCHAR path[80];
    HANDLE h;
    IO_STATUS_BLOCK io;
    DWORD a[512], b[512];
    swprintf(path, 80, L"fileinfo-%lu-%lu", GetCurrentProcessId(), GetTickCount());
    if (!CreateDirectoryW(path, NULL)) return 1;
    h = CreateFileW(path, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (h == INVALID_HANDLE_VALUE) { RemoveDirectoryW(path); return 2; }
    printf("file/normalized %d\n", !NtQueryInformationFile(h, &io, a, sizeof(a), (FILE_INFORMATION_CLASS)48)
           && GetFileInformationByHandleEx(h, (FILE_INFO_BY_HANDLE_CLASS)24, b, sizeof(b))
           && a[0] && a[0] < sizeof(a)-4 && !memcmp(a, b, a[0]+4));
    printf("file/case %d\n", !NtQueryInformationFile(h, &io, a, 4, (FILE_INFORMATION_CLASS)71)
           && GetFileInformationByHandleEx(h, (FILE_INFO_BY_HANDLE_CLASS)23, b, 4) && a[0] == b[0]);
    printf("file/short %d\n", !GetFileInformationByHandleEx(h, (FILE_INFO_BY_HANDLE_CLASS)23, b, 3)
           && GetLastError() != ERROR_CALL_NOT_IMPLEMENTED);
    CloseHandle(h);
    RemoveDirectoryW(path);
    return 0;
}
