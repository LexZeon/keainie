// SPDX-License-Identifier: MIT
// 微软 FindFirstFileNameW、FindNextFileNameW、FindClose。待真机答。
// 在一次性 NTFS 工作目录里建两个名字指同一文件，只报名字种类、长度和状态。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>

static void result(const char *tag, BOOL ok, DWORD error, DWORD size, const WCHAR *name)
{
    const WCHAR *tail = ok ? wcsrchr(name, L'\\') : NULL;
    const WCHAR *leaf = tail ? tail + 1 : name;
    printf("%s %d %lu %lu %u %d %d\n", tag, ok, error, size, ok ? (unsigned)wcslen(name) : 0,
           ok && name[0] == L'\\', !ok ? 0 : !wcsicmp(leaf, L"a.bin") ? 1 : !wcsicmp(leaf, L"b.bin") ? 2 : 3);
}

static void query(const WCHAR *path, DWORD size)
{
    WCHAR name[1024] = {0};
    SetLastError(0xdead);
    HANDLE enumeration = FindFirstFileNameW(path, 0, &size, name);
    result("first", enumeration != INVALID_HANDLE_VALUE, GetLastError(), size, name);
    if (enumeration == INVALID_HANDLE_VALUE) return;
    for (int i = 0; i < 3; ++i)
    {
        size = i ? 1024 : 1;
        SetLastError(0xdead);
        BOOL ok = FindNextFileNameW(enumeration, &size, name);
        DWORD error = GetLastError();
        result("next", ok, error, size, name);
        if (!ok && error != ERROR_MORE_DATA) break;
    }
    printf("close %d\n", FindClose(enumeration));
}

int main(void)
{
    WCHAR dir[64], path[80], link[80];
    swprintf(dir, 64, L"stubhard-%lu-%lu", GetCurrentProcessId(), GetTickCount());
    swprintf(path, 80, L"%ls\\a.bin", dir);
    swprintf(link, 80, L"%ls\\b.bin", dir);
    if (!CreateDirectoryW(dir, NULL)) return 1;
    HANDLE file = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, NULL);
    if (file == INVALID_HANDLE_VALUE) { RemoveDirectoryW(dir); return 2; }
    CloseHandle(file);
    query(path, 1);
    query(path, 1024);
    BOOL linked = CreateHardLinkW(link, path, NULL);
    if (linked)
    {
        query(link, 1024);
        DeleteFileW(link);
    }
    DeleteFileW(path);
    RemoveDirectoryW(dir);
    return linked ? 0 : 3;
}
