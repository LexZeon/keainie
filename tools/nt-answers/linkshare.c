/* SPDX-License-Identifier: MIT
 * 按微软 FILE_LINK_INFORMATION、CreateFileW 和 q_hardlink2.h 的问法，目标共享读写，
 * 加不加共享删除，分别测第 11 类、72 类替换和 72 类 POSIX 替换。只碰本次新建的目录。库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stddef.h>
#include <stdio.h>
#include <wchar.h>

typedef struct { ULONG flags; HANDLE root; ULONG bytes; WCHAR name[MAX_PATH + 4]; } Target;

static BOOL put(const WCHAR *path, char c)
{
    DWORD n = 0;
    HANDLE h = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_NEW, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return FALSE;
    BOOL ok = WriteFile(h, &c, 1, &n, NULL) && n == 1;
    if (!CloseHandle(h)) ok = FALSE;
    if (!ok) DeleteFileW(path);
    return ok;
}

static char read_one(HANDLE h)
{
    char c;
    DWORD n = 0;
    return ReadFile(h, &c, 1, &n, NULL) && n == 1 && (c == 'X' || c == 'Y') ? c : '?';
}

static char marker(const WCHAR *path)
{
    HANDLE h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? '-' : '?';
    char c = read_one(h);
    return CloseHandle(h) ? c : '?';
}

static BOOL ask(const WCHAR *x, const WCHAR *y, ULONG kind, ULONG flags, DWORD share)
{
    Target to = {0};
    IO_STATUS_BLOCK io;
    int len = swprintf(to.name, MAX_PATH + 4, L"\\??\\%ls", y);
    if (len <= 0 || len >= MAX_PATH + 4 || !put(x, 'X')) return FALSE;
    if (!put(y, 'Y')) { DeleteFileW(x); return FALSE; }
    to.flags = flags;
    to.bytes = (ULONG)len * sizeof(WCHAR);
    HANDLE b = CreateFileW(y, FILE_READ_DATA | SYNCHRONIZE, share, NULL, OPEN_EXISTING, 0, NULL);
    HANDLE a = CreateFileW(x, SYNCHRONIZE, 7, NULL, OPEN_EXISTING, 0, NULL);
    BOOL ok = a != INVALID_HANDLE_VALUE && b != INVALID_HANDLE_VALUE;
    if (ok) {
        io.Status = (NTSTATUS)0xa5a5a5a5;
        io.Information = 0xa5a5;
        NTSTATUS s = NtSetInformationFile(a, &io, &to, (ULONG)offsetof(Target, name) + to.bytes,
                                          (FILE_INFORMATION_CLASS)kind);
        printf("LinkShare/%lu_%lu_%lu\t%08lx io=%08lx:%llx held=%c", kind, flags, share,
               (ULONG)s, (ULONG)io.Status, (unsigned long long)io.Information, read_one(b));
    }
    if (b != INVALID_HANDLE_VALUE && !CloseHandle(b)) ok = FALSE;
    if (a != INVALID_HANDLE_VALUE && !CloseHandle(a)) ok = FALSE;
    if (ok) printf(" x=%c y=%c\n", marker(x), marker(y));
    if (!DeleteFileW(x) && GetLastError() != ERROR_FILE_NOT_FOUND) ok = FALSE;
    if (!DeleteFileW(y) && GetLastError() != ERROR_FILE_NOT_FOUND) ok = FALSE;
    return ok;
}

int main(void)
{
    WCHAR temp[MAX_PATH], dir[MAX_PATH], x[MAX_PATH], y[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, temp);
    if (n < 3 || n > MAX_PATH - 50 || temp[1] != L':') return 1;
    if (swprintf(dir, MAX_PATH, L"%lslinkshare-%lu-%lu", temp, GetCurrentProcessId(), GetTickCount()) < 0 ||
        swprintf(x, MAX_PATH, L"%ls\\x", dir) < 0 || swprintf(y, MAX_PATH, L"%ls\\y", dir) < 0 ||
        !CreateDirectoryW(dir, NULL)) return 1;
    BOOL ok = TRUE;
    for (DWORD share = 3; ok && share <= 7; share += 4)
        ok = ask(x, y, 11, 1, share) && ask(x, y, 72, 1, share) && ask(x, y, 72, 3, share);
    if (!RemoveDirectoryW(dir)) ok = FALSE;
    return ok ? 0 : 2;
}
