/* SPDX-License-Identifier: MIT
 * 据微软 NtQueryDirectoryFile、FILE_NAMES_INFORMATION 和 q_listdir.h 的 c63_chain。
 * 名字最后一个字是 U+4E2D。差一个字节、刚够时，问写到哪、有没有交出第二条、续查从哪开始。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

typedef NTSTATUS (NTAPI *List)(HANDLE, HANDLE, PIO_APC_ROUTINE, void *, IO_STATUS_BLOCK *,
                               void *, ULONG, ULONG, BOOLEAN, UNICODE_STRING *, BOOLEAN);

static int page(List list, ULONG cls, ULONG fixed, ULONG room)
{
    HANDLE dir = CreateFileW(L"Keainie-listpage", FILE_LIST_DIRECTORY, 7, NULL, OPEN_EXISTING,
                             FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (dir == INVALID_HANDLE_VALUE) return 1;
    WCHAR text[] = L"K*";
    UNICODE_STRING mask = {4, sizeof text, text};
    union { ULONGLONG align; BYTE b[512]; } buf;
    IO_STATUS_BLOCK io;
    for (int i = 0; i < 2; ++i) {
        ULONG length = i ? sizeof buf.b : room;
        memset(buf.b, 0xa5, sizeof buf.b);
        memset(&io, 0xa5, sizeof io);
        NTSTATUS s = list(dir, NULL, NULL, NULL, &io, buf.b, length, cls, FALSE, i ? NULL : &mask, FALSE);
        ULONG step, name, touched = sizeof buf.b;
        memcpy(&step, buf.b, sizeof step);
        memcpy(&name, buf.b + (cls == 12 ? 8 : 60), sizeof name);
        while (touched && buf.b[touched - 1] == 0xa5) --touched;
        int first = !memcmp(buf.b + fixed, L"K1", 4) ? 1 : !memcmp(buf.b + fixed, L"K2", 4) ? 2 : 0;
        printf("ListPage/%lu_%lu_%d\t%08lx info=%lx touched=%lu step=%lu name=%lu first=%d lo=%d hi=%d\n",
               cls, room, i, (ULONG)s, (ULONG)io.Information, touched, step, name, first,
               buf.b[fixed + 4] == 0x2d, buf.b[fixed + 5] == 0x4e);
    }
    return !CloseHandle(dir);
}

int main(void)
{
    List list = (List)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryDirectoryFile");
    if (!list || !CreateDirectoryW(L"Keainie-listpage", NULL)) return 2;
    const WCHAR *paths[] = {L"Keainie-listpage\\K1\x4e2d", L"Keainie-listpage\\K2\x4e2d"};
    int result = 0, made = 0;
    while (made < 2) {
        HANDLE f = CreateFileW(paths[made], GENERIC_WRITE, 0, NULL, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, NULL);
        if (f == INVALID_HANDLE_VALUE) { result = 1; break; }
        ++made;
        if (!CloseHandle(f)) { result = 1; break; }
    }
    if (!result) {
        for (ULONG i = 0; i < 2; ++i) {
            ULONG cls = i ? 63 : 12, fixed = i ? 114 : 12;
            ULONG one = fixed + 6, both = ((one + 7) & ~7ul) + one;
            result |= page(list, cls, fixed, one - 1);
            result |= page(list, cls, fixed, one);
            result |= page(list, cls, fixed, both - 1);
            result |= page(list, cls, fixed, both);
        }
    }
    while (made) if (!DeleteFileW(paths[--made])) result = 1;
    if (!RemoveDirectoryW(L"Keainie-listpage")) result = 1;
    return result;
}
