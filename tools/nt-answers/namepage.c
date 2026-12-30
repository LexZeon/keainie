/* SPDX-License-Identifier: MIT
 * NtQueryInformationFile、q_stat.h 的 all_104 和 fclasses.c 的 query_9、query_48。
 * 名字的缓冲区后半在自己的只读页上，问系统检查的是哪一段。只报状态和长度，不打印路径。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

typedef NTSTATUS (NTAPI *Query)(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, ULONG);

static void ask(Query query, HANDLE file, ULONG cls, const char *which, BYTE *end, ULONG room, ULONG length)
{
    BYTE *buf = end - room;
    IO_STATUS_BLOCK io;
    memset(&io, 0xa5, sizeof io);
    memset(buf, 0xa5, room);
    NTSTATUS status = query(file, &io, buf, length, cls);
    ULONG changed = 0;
    for (ULONG i = 0; i < room; ++i) changed += buf[i] != 0xa5;
    printf("NamePage/%lu_%s\t%08lx io=%08lx info=%lx changed=%d\n", cls, which, (ULONG)status,
           (ULONG)io.Status, (ULONG)io.Information, changed != 0);
}

int main(void)
{
    Query query = (Query)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryInformationFile");
    SYSTEM_INFO sys;
    GetSystemInfo(&sys);
    ULONG page = sys.dwPageSize;
    if (!query || page < 4096) return 2;
    BYTE *mem = VirtualAlloc(NULL, 2 * page, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    DWORD old;
    if (!mem || !VirtualProtect(mem + page, page, PAGE_READONLY, &old)) return 2;
    HANDLE file = CreateFileW(L"Keainie-namepage.tmp", GENERIC_READ | DELETE, 0, NULL, CREATE_NEW,
                              FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE, NULL);
    if (file == INVALID_HANDLE_VALUE) return 2;
    static const ULONG classes[] = {9, 18, 48};
    int result = 0;
    for (unsigned i = 0; i < sizeof classes / sizeof classes[0]; ++i) {
        IO_STATUS_BLOCK io = {0};
        ULONG cls = classes[i], head = cls == 18 ? 104 : 8;
        NTSTATUS status = query(file, &io, mem, page, cls);
        ULONG full = (ULONG)io.Information;
        if (status || full <= head || full > page - 16) {
            printf("NamePage/%lu_skip\t%08lx\n", cls, (ULONG)status);
            result = 1;
            continue;
        }
        ULONG fit = (full + 7) & ~7ul;
        ask(query, file, cls, "short", mem + page, head, head);
        ask(query, file, cls, "split", mem + page, head, full);
        ask(query, file, cls, "exact", mem + page, fit, full);
        ask(query, file, cls, "extra", mem + page, fit, fit + 8);
    }
    if (!CloseHandle(file)) result = 1;
    if (!VirtualFree(mem, 0, MEM_RELEASE)) result = 1;
    return result;
}
