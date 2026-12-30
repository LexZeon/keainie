// SPDX-License-Identifier: MIT
// 微软 FindFirstStreamW、FindNextStreamW、FindClose。只测普通文件的默认流和空目录。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>

static void check(const WCHAR *path, DWORD size)
{
    WIN32_FIND_STREAM_DATA data;
    HANDLE h = FindFirstStreamW(path, FindStreamInfoStandard, &data, 0);
    if (h == INVALID_HANDLE_VALUE)
    {
        printf("first/%lu error=%lu\n", size, GetLastError());
        return;
    }
    printf("first/%lu %d\n", size, !wcscmp(data.cStreamName, L"::$DATA") && data.StreamSize.QuadPart == size);
    printf("next/%lu %d\n", size, !FindNextStreamW(h, &data) && GetLastError() == ERROR_HANDLE_EOF);
    printf("close/%lu %d\n", size, FindClose(h));
}

int main(void)
{
    WCHAR dir[80], path[100];
    WIN32_FIND_STREAM_DATA data;
    HANDLE file, h;
    DWORD written;
    swprintf(dir, 80, L"streams-%lu-%lu", GetCurrentProcessId(), GetTickCount());
    swprintf(path, 100, L"%ls\\file", dir);
    if (!CreateDirectoryW(dir, NULL)) return 1;
    h = FindFirstStreamW(dir, FindStreamInfoStandard, &data, 0);
    printf("empty-dir %d\n", h == INVALID_HANDLE_VALUE && GetLastError() == ERROR_HANDLE_EOF);
    if (h != INVALID_HANDLE_VALUE) FindClose(h);
    h = FindFirstStreamW(path, FindStreamInfoStandard, &data, 0);
    printf("missing %d\n", h == INVALID_HANDLE_VALUE && GetLastError() == ERROR_FILE_NOT_FOUND);
    if (h != INVALID_HANDLE_VALUE) FindClose(h);
    file = CreateFileW(path, GENERIC_WRITE, FILE_SHARE_READ, NULL, CREATE_NEW, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) { RemoveDirectoryW(dir); return 2; }
    check(path, 0);
    if (WriteFile(file, "xyz", 3, &written, NULL) && written == 3)
    {
        CloseHandle(file);
        check(path, 3);
    }
    else CloseHandle(file);
    DeleteFileW(path);
    RemoveDirectoryW(dir);
    return 0;
}
