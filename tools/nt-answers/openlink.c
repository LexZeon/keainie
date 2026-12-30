/* SPDX-License-Identifier: MIT
 * 微软 FILE_LINK_INFORMATION、FILE_RENAME_INFORMATION、CreateFileW。
 * 对照 rename.c 和 q_hardlink2.h，问开着目标但没给 FILE_SHARE_DELETE 时，第 72 类和第 65 类是否相同。
 * 只在自己新建的临时目录里做。每行是类、标志、共享方式、返回值、两头的内容、旧句柄读到的和关闭后留下的。
 * 库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stddef.h>
#include <stdio.h>
#include <wchar.h>

typedef struct { ULONG flags; HANDLE root; ULONG length; WCHAR name[MAX_PATH + 4]; } Target;

static int put(const WCHAR *path, char value)
{
    DWORD n = 0;
    HANDLE h = CreateFileW(path, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return 0;
    int ok = WriteFile(h, &value, 1, &n, NULL) && n == 1;
    return CloseHandle(h) && ok;
}

static char read_one(HANDLE h)
{
    char value;
    DWORD n;
    return ReadFile(h, &value, 1, &n, NULL) && n == 1 ? value : '?';
}

static char content(const WCHAR *path)
{
    HANDLE h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? '-' : '?';
    char value = read_one(h);
    CloseHandle(h);
    return value;
}

static int ask(const WCHAR *src, const WCHAR *doc, ULONG cls, ULONG flags, DWORD share)
{
    if (!put(src, 'N') || !put(doc, 'O')) return 0;
    HANDLE from = CreateFileW(src, DELETE | SYNCHRONIZE, 7, NULL, OPEN_EXISTING, 0, NULL);
    HANDLE held = CreateFileW(doc, GENERIC_READ, share, NULL, OPEN_EXISTING, 0, NULL);
    if (from == INVALID_HANDLE_VALUE || held == INVALID_HANDLE_VALUE) {
        if (from != INVALID_HANDLE_VALUE) CloseHandle(from);
        if (held != INVALID_HANDLE_VALUE) CloseHandle(held);
        return 0;
    }
    Target to = {0};
    IO_STATUS_BLOCK io;
    memset(&io, 0x55, sizeof(io));
    to.flags = flags;
    wcscpy(to.name, L"\\??\\");
    wcscat(to.name, doc);
    to.length = (ULONG)(wcslen(to.name) * sizeof(WCHAR));
    NTSTATUS status = NtSetInformationFile(from, &io, &to, offsetof(Target, name) + to.length,
                                            (FILE_INFORMATION_CLASS)cls);
    char a = content(src), b = content(doc), old = read_one(held);
    CloseHandle(held);
    CloseHandle(from);
    char after = content(doc);
    printf("OpenLink/%lu_%lu_%lu\t%08lx io=%08lx src=%c doc=%c held=%c after=%c\n",
           cls, flags, share, (ULONG)status, (ULONG)io.Status, a, b, old, after);
    if (!DeleteFileW(src) && GetLastError() != ERROR_FILE_NOT_FOUND) return 0;
    return DeleteFileW(doc) && a != '?' && b != '?' && old != '?' && after != '?';
}

int main(void)
{
    WCHAR temp[MAX_PATH], folder[MAX_PATH], src[MAX_PATH], doc[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, temp);
    if (!n || n > MAX_PATH - 40) return 1;
    swprintf(folder, MAX_PATH, L"%lsopenlink-%lu", temp, GetCurrentProcessId());
    swprintf(src, MAX_PATH, L"%ls\\src", folder);
    swprintf(doc, MAX_PATH, L"%ls\\doc", folder);
    if (!CreateDirectoryW(folder, NULL)) return 1;
    int ok = 1;
    for (ULONG cls = 65; ok && cls <= 72; cls += 7)
        for (ULONG flags = 1; ok && flags <= 3; flags += 2)
            for (DWORD share = 3; ok && share <= 7; share += 4)
                ok = ask(src, doc, cls, flags, share);
    if (!ok) {
        DeleteFileW(src);
        DeleteFileW(doc);
    }
    return RemoveDirectoryW(folder) && ok ? 0 : 1;
}
