/* SPDX-License-Identifier: MIT
 * 微软 FILE_RENAME_INFORMATION、FILE_LINK_INFORMATION 的 FileNameLength 按字节计。
 * 末尾半个 WCHAR 会不会把原有的短名字换掉？第 10、11、65、72 类各问一遍。
 * 只在本次新建的临时目录里做。库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

typedef struct { ULONG flags; HANDLE root; ULONG length; WCHAR name[32769]; } Target;

static HANDLE make(const WCHAR *path, char value)
{
    DWORD n = 0;
    HANDLE f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE | DELETE, 7, NULL, CREATE_NEW, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return f;
    if (WriteFile(f, &value, 1, &n, NULL) && n == 1) return f;
    CloseHandle(f);
    DeleteFileW(path);
    return INVALID_HANDLE_VALUE;
}

static char contents(const WCHAR *path)
{
    DWORD n = 0;
    char c = '?';
    HANDLE f = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? '-' : '?';
    if (!ReadFile(f, &c, 1, &n, NULL) || n != 1) c = '?';
    CloseHandle(f);
    return c;
}

static BOOL remove_if_present(const WCHAR *path)
{
    return DeleteFileW(path) || GetLastError() == ERROR_FILE_NOT_FOUND;
}

static BOOL ask(ULONG kind, const char *which, ULONG bytes, ULONG room)
{
    static Target target;
    IO_STATUS_BLOCK io;
    NTSTATUS status;
    HANDLE a = make(L"from", 'A'), b;
    if (a == INVALID_HANDLE_VALUE) return FALSE;
    b = make(L"to", 'B');
    if (b == INVALID_HANDLE_VALUE) {
        CloseHandle(a);
        DeleteFileW(L"from");
        return FALSE;
    }
    CloseHandle(b);
    memset(&io, 0x55, sizeof(io));
    target.flags = 1;
    target.length = bytes;
    wmemset(target.name, L'X', sizeof(target.name) / sizeof(WCHAR));
    target.name[0] = L't';
    target.name[1] = L'o';
    status = NtSetInformationFile(a, &io, &target, (ULONG)offsetof(Target, name) + room, (FILE_INFORMATION_CLASS)kind);
    CloseHandle(a);
    printf("NameLen/%lu_%s\t%08lx io=%08lx:%lx from=%c to=%c toX=%c\n",
           kind, which, (ULONG)status, (ULONG)io.Status, (ULONG)io.Information,
           contents(L"from"), contents(L"to"), contents(L"toX"));
    return remove_if_present(L"from") && remove_if_present(L"to") && remove_if_present(L"toX");
}

int main(void)
{
    const ULONG classes[] = {10, 11, 65, 72};
    WCHAR temp[MAX_PATH], dir[MAX_PATH], original[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, temp);
    BOOL ok = TRUE;
    if (!n || n > MAX_PATH - 40) return 1;
    n = GetCurrentDirectoryW(MAX_PATH, original);
    if (!n || n >= MAX_PATH) return 1;
    if (swprintf(dir, MAX_PATH, L"%lsnamelen-%lu-%lu", temp, GetCurrentProcessId(), GetTickCount()) < 0 ||
        !CreateDirectoryW(dir, NULL)) return 1;
    if (!SetCurrentDirectoryW(dir)) { RemoveDirectoryW(dir); return 1; }
    for (unsigned i = 0; ok && i < sizeof(classes) / sizeof(*classes); i++) {
        ULONG k = classes[i];
        ok = ask(k, "whole", 4, 4) && ask(k, "spare", 4, 5) && ask(k, "half", 5, 6) &&
             ask(k, "short", 6, 4) && ask(k, "max", 65534, 65534) && ask(k, "over", 65536, 65536);
    }
    if (!SetCurrentDirectoryW(original) || !RemoveDirectoryW(dir)) ok = FALSE;
    printf("NameLen/clean\t%d\n", !ok);
    return !ok;
}
