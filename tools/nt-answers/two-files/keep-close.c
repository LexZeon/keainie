/* SPDX-License-Identifier: MIT
 * 微软 CreateFileW、DuplicateHandle、Handle Inheritance、FILE_DISPOSITION_INFORMATION_EX。
 * 关时删除的文件，在原件或副本上取消、恢复。最后关原件，逐字核对文件。
 * 默认在本进程复制。--inherit 给自己新开的子进程继承。只在新建的目录里出题。库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static DWORD change(HANDLE file, ULONG flags)
{
    IO_STATUS_BLOCK io;
    return flags ? (DWORD)NtSetInformationFile(file, &io, &flags, sizeof flags, 64) : 0;
}

static int second(HANDLE file, ULONG flags, int inherit, DWORD *answer)
{
    if (!inherit) {
        HANDLE copy;
        if (!DuplicateHandle(GetCurrentProcess(), file, GetCurrentProcess(), &copy, 0, FALSE, DUPLICATE_SAME_ACCESS))
            return 0;
        *answer = change(copy, flags);
        return CloseHandle(copy);
    }
    WCHAR self[MAX_PATH], line[MAX_PATH + 96];
    DWORD len = GetModuleFileNameW(NULL, self, MAX_PATH);
    if (!len || len >= MAX_PATH) return 0;
    if (swprintf(line, MAX_PATH + 96, L"\"%ls\" --copy %llu %lu", self, (unsigned long long)(ULONG_PTR)file, flags) < 0)
        return 0;
    STARTUPINFOW start = {0};
    PROCESS_INFORMATION child;
    start.cb = sizeof start;
    if (!CreateProcessW(self, line, NULL, NULL, TRUE, CREATE_NO_WINDOW, NULL, NULL, &start, &child)) return 0;
    CloseHandle(child.hThread);
    int ok = WaitForSingleObject(child.hProcess, 10000) == WAIT_OBJECT_0 && GetExitCodeProcess(child.hProcess, answer);
    CloseHandle(child.hProcess);
    return ok;
}

static int ask(const WCHAR *path, int inherit, ULONG first, ULONG next, ULONG last)
{
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE file = CreateFileW(path, GENERIC_WRITE | DELETE, 7, &sa, CREATE_NEW, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    if (file == INVALID_HANDLE_VALUE) return 0;
    DWORD n, a, b, c;
    int ok = WriteFile(file, "abc", 3, &n, NULL) && n == 3;
    a = change(file, first);
    if (!ok || !second(file, next, inherit, &b)) {
        CloseHandle(file);
        return 0;
    }
    c = change(file, last);
    if (!CloseHandle(file)) return 0;
    HANDLE check = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    DWORD error = check == INVALID_HANDLE_VALUE ? GetLastError() : 0;
    if (!error) {
        char buf[4];
        ok = ReadFile(check, buf, sizeof buf, &n, NULL) && n == 3 && !memcmp(buf, "abc", 3);
        if (!CloseHandle(check) || !ok || !DeleteFileW(path)) return 0;
    }
    printf("KC/%lu_%lu_%lu %08lx,%08lx,%08lx left=%lu\n", first, next, last, a, b, c, error);
    return 1;
}

int main(int argc, char **argv)
{
    if (argc == 4 && !strcmp(argv[1], "--copy")) {
        HANDLE file = (HANDLE)(ULONG_PTR)strtoull(argv[2], NULL, 10);
        DWORD result = change(file, strtoul(argv[3], NULL, 10));
        if (!CloseHandle(file)) return 1;
        ExitProcess(result);
    }
    int inherit = argc == 2 && !strcmp(argv[1], "--inherit");
    if (!inherit && argc != 1) return 2;
    WCHAR dir[48], path[64];
    swprintf(dir, 48, L"keep-close-%lu", GetCurrentProcessId());
    swprintf(path, 64, L"%ls\\doc", dir);
    if (!CreateDirectoryW(dir, NULL)) return 1;
    static const ULONG rows[][3] = {{0,0,0}, {8,0,0}, {0,8,0}, {8,8,0}, {8,9,0}, {0,8,9}, {8,9,8}};
    for (unsigned i = 0; i < sizeof rows / sizeof rows[0]; ++i) {
        if (!ask(path, inherit, rows[i][0], rows[i][1], rows[i][2])) return 1;
    }
    if (!RemoveDirectoryW(dir)) return 1;
    puts("END");
    return 0;
}
