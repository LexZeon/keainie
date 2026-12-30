/* SPDX-License-Identifier: MIT
 * 微软 FILE_INFORMATION_CLASS 的 FileIsRemoteDeviceInformation。fclasses.c 问过长度，
 * 这里看第一个字节、状态块和实际权限。只读打开给定的文件和目录，不打印路径。库：-lntdll -municode */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

static void ask(const char *tag, HANDLE file, ULONG room)
{
    IO_STATUS_BLOCK io;
    ULONG access = 0;
    NTSTATUS rights = NtQueryInformationFile(file, &io, &access, sizeof(access), (FILE_INFORMATION_CLASS)8);
    union { ULONG64 align; BYTE bytes[16]; } out;
    memset(&out, 0xa5, sizeof(out));
    memset(&io, 0x55, sizeof(io));
    NTSTATUS status = NtQueryInformationFile(file, &io, &out, room, (FILE_INFORMATION_CLASS)51);
    int spare = 1;
    for (ULONG i = 1; i < sizeof(out); ++i)
        if (out.bytes[i] != 0xa5) spare = 0;
    printf("Remote/%s\taccess=%08lx:%lx room=%lu s=%08lx io=%08lx:%lx first=%02x spare=%d\n",
           tag, (ULONG)rights, access, room, (ULONG)status, (ULONG)io.Status,
           (ULONG)io.Information, out.bytes[0], spare);
}

static BOOL probe(const char *tag, const WCHAR *path, DWORD flags)
{
    HANDLE file = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, flags, NULL);
    if (file == INVALID_HANDLE_VALUE) {
        printf("Remote/%s\topen=%lu\n", tag, GetLastError());
        return FALSE;
    }
    ask(tag, file, 0);
    ask(tag, file, 1);
    ask(tag, file, 8);
    CloseHandle(file);
    return TRUE;
}

int wmain(int argc, WCHAR **argv)
{
    if (argc != 3 && argc != 4) return 1;
    if (!probe("file", argv[1], 0) || !probe("folder", argv[2], FILE_FLAG_BACKUP_SEMANTICS)) return 2;
    if (argc == 4 && !probe("link", argv[3], FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)) return 3;
    /* q_stat.h 的 access_duplicated。用第 8 类核对副本的权限，避免打开时自动加的读属性位。 */
    HANDLE self = GetCurrentProcess(), copy;
    HANDLE file = CreateFileW(argv[1], GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return 4;
    static const struct { const char *tag; DWORD access; } cases[] = {
        {"sync", SYNCHRONIZE}, {"attributes", FILE_READ_ATTRIBUTES}, {"data", FILE_READ_DATA | SYNCHRONIZE}
    };
    for (size_t i = 0; i < sizeof(cases) / sizeof(cases[0]); ++i) {
        if (!DuplicateHandle(self, file, self, &copy, cases[i].access, FALSE, 0)) {
            printf("Remote/%s\tduplicate=%lu\n", cases[i].tag, GetLastError());
            CloseHandle(file);
            return 5;
        }
        ask(cases[i].tag, copy, 1);
        CloseHandle(copy);
    }
    CloseHandle(file);
    HANDLE r, w;
    if (!CreatePipe(&r, &w, NULL, 4096)) return 6;
    ask("pipe", r, 1);
    CloseHandle(w);
    CloseHandle(r);
    return 0;
}
