/* SPDX-License-Identifier: MIT
 * 微软 FILE_STANDARD_LINK_INFORMATION、FILE_STANDARD_INFORMATION、FILE_DISPOSITION_INFORMATION_EX。
 * 用同一把句柄问第 5、54 类。只动新建目录里的两个名字，不打印路径和文件号。库：-lntdll */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static void ask(const char *tag, HANDLE file, ULONG room)
{
    union { ULONGLONG align; BYTE bytes[32]; } out;
    IO_STATUS_BLOCK io;
    ULONG visible, total, links, access = 0;
    NTSTATUS rights = NtQueryInformationFile(file, &io, &access, 4, (FILE_INFORMATION_CLASS)8);
    memset(&out, 0xa5, sizeof(out));
    NTSTATUS basic = NtQueryInformationFile(file, &io, &out, 24, (FILE_INFORMATION_CLASS)5);
    memcpy(&links, out.bytes + 16, 4);
    printf("LinkCount/%s\taccess=%08lx:%lx five=%08lx:%lu,%u,%u", tag, (ULONG)rights, access,
           (ULONG)basic, links, out.bytes[20], out.bytes[21]);
    memset(&out, 0xa5, sizeof(out));
    memset(&io, 0x55, sizeof(io));
    NTSTATUS status = NtQueryInformationFile(file, &io, &out, room, (FILE_INFORMATION_CLASS)54);
    memcpy(&visible, out.bytes, 4);
    memcpy(&total, out.bytes + 4, 4);
    int spare = 1;
    for (ULONG i = status ? 0 : 12; i < sizeof(out); ++i)
        if (out.bytes[i] != 0xa5) spare = 0;
    printf(" room=%lu s=%08lx io=%08lx:%lx fields=%lu,%lu,%u,%u pad=%02x%02x spare=%d\n",
           room, (ULONG)status, (ULONG)io.Status, (ULONG)io.Information, visible, total,
           out.bytes[8], out.bytes[9], out.bytes[10], out.bytes[11], spare);
}

static BOOL mark(const char *tag, HANDLE file, ULONG flags)
{
    IO_STATUS_BLOCK io;
    NTSTATUS s = NtSetInformationFile(file, &io, &flags, sizeof(flags), (FILE_INFORMATION_CLASS)64);
    printf("LinkCount/%s\tset=%08lx\n", tag, (ULONG)s);
    return !s;
}

static BOOL probe(const WCHAR *dir, const WCHAR *first, const WCHAR *other)
{
    HANDLE r, w, a, b, h;
    BOOL done = FALSE, linked = FALSE;
    if (!CreatePipe(&r, &w, NULL, 4096)) return FALSE;
    ask("pipe", r, 12);
    CloseHandle(w);
    CloseHandle(r);
    a = CreateFileW(first, GENERIC_READ | GENERIC_WRITE | DELETE, 7, NULL, CREATE_NEW, 0, NULL);
    if (a == INVALID_HANDLE_VALUE) return FALSE;
    b = INVALID_HANDLE_VALUE;
    ask("short", a, 11);
    ask("one", a, 12);
    ask("long", a, 13);
    h = CreateFileW(dir, GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (h == INVALID_HANDLE_VALUE) goto finish;
    ask("folder", h, 32);
    CloseHandle(h);
    /* DuplicateHandle、q_stat.h 的 access_duplicated。按第 8 类核准复制后的权限。 */
    HANDLE self = GetCurrentProcess();
    if (!DuplicateHandle(self, a, self, &h, SYNCHRONIZE, FALSE, 0)) goto finish;
    ask("sync", h, 12);
    CloseHandle(h);
    if (!DuplicateHandle(self, a, self, &h, FILE_READ_ATTRIBUTES, FALSE, 0)) goto finish;
    ask("attributes", h, 12);
    CloseHandle(h);
    if (!DuplicateHandle(self, a, self, &h, FILE_READ_DATA | SYNCHRONIZE, FALSE, 0)) goto finish;
    ask("data", h, 12);
    CloseHandle(h);
    linked = CreateHardLinkW(other, first, NULL);
    if (!linked) goto finish;
    b = CreateFileW(other, GENERIC_READ | DELETE, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (b == INVALID_HANDLE_VALUE) goto finish;
    ask("pair_a", a, 12);
    ask("pair_b", b, 12);
    if (!mark("delete", a, 1)) goto finish;
    ask("pending_a", a, 12);
    ask("pending_b", b, 12);
    if (!mark("cancel", a, 0)) goto finish;
    ask("again_a", a, 12);
    ask("again_b", b, 12);
    if (!mark("posix", a, 3)) goto finish;
    ask("posix_a", a, 12);
    ask("posix_b", b, 12);
    CloseHandle(a);
    a = INVALID_HANDLE_VALUE;
    ask("left", b, 12);
    if (!mark("last", b, 1)) goto finish;
    ask("last_pending", b, 12);
    done = TRUE;
finish:
    if (a != INVALID_HANDLE_VALUE) CloseHandle(a);
    if (b != INVALID_HANDLE_VALUE) CloseHandle(b);
    DeleteFileW(first);
    if (linked) DeleteFileW(other);
    return done;
}

int main(void)
{
    WCHAR temp[MAX_PATH], dir[MAX_PATH], first[MAX_PATH], other[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, temp);
    if (!n || n > MAX_PATH - 64) return 1;
    if (swprintf(dir, MAX_PATH, L"%lslinks-%lu-%lu", temp, GetCurrentProcessId(), GetTickCount()) < 0 ||
        swprintf(first, MAX_PATH, L"%ls\\a", dir) < 0 || swprintf(other, MAX_PATH, L"%ls\\b", dir) < 0 ||
        !CreateDirectoryW(dir, NULL)) return 1;
    BOOL done = probe(dir, first, other);
    if (!RemoveDirectoryW(dir)) return 3;
    return done ? 0 : 2;
}
