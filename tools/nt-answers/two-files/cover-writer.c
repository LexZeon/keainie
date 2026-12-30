/* SPDX-License-Identifier: MIT
 * 据 Server 2025 的 SV/writing_7_posix、other_open_name_covered、link2_ex_open_target_posix。
 * 文件的另一个硬链接上开着写句柄，换正名和删另名的次序会不会影响写入？
 * 在 NTFS 空目录用 MinGW-w64 编译，链接 -lntdll。只收独占新建的目录里的文件。
 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

static DWORD write_byte(HANDLE f, char c)
{
    DWORD n = 0;
    if (!WriteFile(f, &c, 1, &n, NULL)) return GetLastError();
    return n == 1 ? ERROR_SUCCESS : ERROR_WRITE_FAULT;
}

static BOOL put(const WCHAR *name, char c)
{
    HANDLE f = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return FALSE;
    DWORD error = write_byte(f, c);
    return CloseHandle(f) && !error;
}

static HANDLE open_file(const WCHAR *name, DWORD access)
{
    return CreateFileW(name, access, 7, NULL, OPEN_EXISTING, 0, NULL);
}

static char read_byte(HANDLE f)
{
    DWORD n = 0;
    char c;
    if (SetFilePointer(f, 0, NULL, FILE_BEGIN) != 0) return '?';
    return ReadFile(f, &c, 1, &n, NULL) && n == 1 ? c : '?';
}

static char take(const WCHAR *name)
{
    HANDLE f = open_file(name, GENERIC_READ);
    if (f == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? '-' : '?';
    char c = read_byte(f);
    return CloseHandle(f) && DeleteFileW(name) ? c : '?';
}

static ULONG remove_alias(void)
{
    HANDLE f = open_file(L"other", DELETE);
    if (f == INVALID_HANDLE_VALUE) return 0xffffffff;
    ULONG flags = 3;
    IO_STATUS_BLOCK io;
    ULONG status = (ULONG)NtSetInformationFile(f, &io, &flags, sizeof flags, 64);
    return CloseHandle(f) ? status : 0xfffffffe;
}

static int run(int link, int posix, int alias, int order)
{
    if (!CreateDirectoryW(L"cover-writer", NULL) || !SetCurrentDirectoryW(L"cover-writer")) return 1;
    if (!put(L"src", 'S') || !put(L"doc", 'D') || !CreateHardLinkW(L"other", L"doc", NULL)) return 2;
    HANDLE dir = CreateFileW(L".", FILE_LIST_DIRECTORY | FILE_ADD_FILE, 7, NULL, OPEN_EXISTING,
                             FILE_FLAG_BACKUP_SEMANTICS, NULL);
    HANDLE src = open_file(L"src", GENERIC_READ | DELETE);
    HANDLE old = open_file(alias ? L"other" : L"doc", GENERIC_READ | GENERIC_WRITE);
    if (dir == INVALID_HANDLE_VALUE || src == INVALID_HANDLE_VALUE || old == INVALID_HANDLE_VALUE) return 3;
    struct { ULONG flags; HANDLE root; ULONG length; WCHAR name[4]; } to = {0};
    to.root = dir;
    to.flags = posix ? 3 : 1;
    to.length = 3 * sizeof(WCHAR);
    lstrcpyW(to.name, L"doc");
    IO_STATUS_BLOCK io;
    ULONG removed = order == 1 ? remove_alias() : 0;
    ULONG result = (ULONG)NtSetInformationFile(src, &io, &to, sizeof to, link ? 72 : 65);
    if (order == 2) removed = remove_alias();
    DWORD error = write_byte(old, 'W');
    char read = read_byte(old);
    if (!CloseHandle(old) || !CloseHandle(src) || !CloseHandle(dir)) return 4;
    char s = take(L"src"), d = take(L"doc"), o = take(L"other");
    printf("cover-writer/%d%d%d%d remove=%08lx cover=%08lx write=%lu read=%c left=%c%c%c\n",
           link, posix, alias, order, removed, result, error, read, s, d, o);
    if (s == '?' || d == '?' || o == '?') return 5;
    return SetCurrentDirectoryW(L"..") && RemoveDirectoryW(L"cover-writer") ? 0 : 6;
}

int main(void)
{
    for (int i = 0; i < 8; ++i)
        for (int order = 0; order < 3; ++order) {
            int rc = run(i >> 2, (i >> 1) & 1, i & 1, order);
            if (rc) return rc;
        }
    return 0;
}
