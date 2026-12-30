/* SPDX-License-Identifier: MIT
 * fclasses.c 的 volume_5 只记状态和 Information。另看文件系统名写到哪一字节、
 * 拒绝时状态块动没动、文件与目录是否相同。只查询，不设卷，不打印名字、标识或容量。-municode */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

typedef NTSTATUS (NTAPI *query_volume)(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, ULONG);
typedef union { ULONG64 align; BYTE b[256]; } block;

static int probe(query_volume query, const WCHAR *path, int index)
{
    HANDLE h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (h == INVALID_HANDLE_VALUE) {
        printf("Vol/%d open=%lu\n", index, GetLastError());
        return 3;
    }
    IO_STATUS_BLOCK io;
    block full, cut;
    memset(&full, 0, sizeof(full));
    NTSTATUS s = query(h, &io, full.b, sizeof(full), 5);
    if (s || io.Information < 12 || io.Information > sizeof(full)) {
        printf("Vol/%d full=%08lx\n", index, (ULONG)s);
        CloseHandle(h);
        return 4;
    }
    ULONG total = (ULONG)io.Information;
    for (ULONG n = 15; n <= 21; ++n) {
        memset(&cut, 0xa5, sizeof(cut));
        memset(&io, 0x55, sizeof(io));
        s = query(h, &io, cut.b, n, 5);
        ULONG name, end = n < total ? n : total;
        memcpy(&name, cut.b + 8, sizeof(name));
        int same = !memcmp(cut.b + 12, full.b + 12, end - 12);
        int spare = 1;
        for (ULONG i = n < 16 ? 0 : end; i < sizeof(cut); ++i)
            if (cut.b[i] != 0xa5) spare = 0;
        printf("Vol/%d/5/%lu s=%08lx io=%08lx/%lx bytes=%lx same=%d spare=%d\n",
               index, n, (ULONG)s, (ULONG)io.Status, (ULONG)io.Information, name, same, spare);
    }
    /* FileFsDriverPathInformation 给空名。第 14 类延伸到原卷没问的长度。 */
    static const ULONG cases[][2] = {
        {6,48}, {8,64}, {9,11}, {9,12}, {10,4}, {11,28}, {12,4}, {13,16},
        {14,81}, {14,95}, {14,96}, {14,128}, {15,16}
    };
    for (size_t i = 0; i < sizeof(cases) / sizeof(cases[0]); ++i) {
        ULONG c = cases[i][0], n = cases[i][1];
        memset(&cut, 0, sizeof(cut));
        memset(&io, 0x55, sizeof(io));
        s = query(h, &io, cut.b, n, c);
        int changed = 0;
        for (ULONG j = 0; j < sizeof(cut); ++j)
            if (cut.b[j]) changed = 1;
        printf("Vol/%d/%lu/%lu s=%08lx io=%08lx/%lx changed=%d\n",
               index, c, n, (ULONG)s, (ULONG)io.Status, (ULONG)io.Information, changed);
    }
    CloseHandle(h);
    return 0;
}

int wmain(int argc, WCHAR **argv)
{
    if (argc != 3) return 1;
    query_volume query = (void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryVolumeInformationFile");
    if (!query) return 2;
    int first = probe(query, argv[1], 0);
    return first ? first : probe(query, argv[2], 1);
}
