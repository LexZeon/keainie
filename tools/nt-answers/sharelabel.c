/* SPDX-License-Identifier: MIT
 * q_stat.h 的 volume_folder、fclasses.c 的 volume_1。给同一卷的根、目录和文件，
 * 只读打开，核对卷名和序列号，另看短答的末字节。只报相等与否，不打印名字或序列号。-municode */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

typedef NTSTATUS (NTAPI *query_volume)(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, ULONG);
typedef union { ULONG64 align; BYTE b[1024]; } block;

static int probe(query_volume query, const WCHAR *path, int index, block *root)
{
    HANDLE h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (h == INVALID_HANDLE_VALUE) {
        printf("Label/%d open=%lu\n", index, GetLastError());
        return 3;
    }
    IO_STATUS_BLOCK io;
    block full, cut;
    memset(&full, 0xa5, sizeof(full));
    NTSTATUS s = query(h, &io, full.b, sizeof(full), 1);
    if (s || io.Information < 18 || io.Information > sizeof(full)) {
        printf("Label/%d query=%08lx\n", index, (ULONG)s);
        CloseHandle(h);
        return 4;
    }
    ULONG total = (ULONG)io.Information, bytes, serial;
    memcpy(&bytes, full.b + 12, 4);
    memcpy(&serial, full.b + 8, 4);
    if (bytes != total - 18 || (bytes & 1)) {
        CloseHandle(h);
        return 5;
    }
    if (!index) *root = full;
    WCHAR label[512] = {0};
    DWORD volume = 0;
    BY_HANDLE_FILE_INFORMATION info;
    BOOL named = GetVolumeInformationByHandleW(h, label, 512, &volume, NULL, NULL, NULL, 0);
    BOOL stat = GetFileInformationByHandle(h, &info);
    int same = !memcmp(full.b, root->b, total);
    int match = named && volume == serial && wcslen(label) * 2 == bytes && !memcmp(label, full.b + 18, bytes);
    int number = stat && info.dwVolumeSerialNumber == serial;
    printf("Label/%d bytes=%lu same=%d by_handle=%d stat=%d\n", index, bytes, same, match, number);
    int failed = !same || !match || !number;
    for (ULONG n = 24; n <= 32; ++n) {
        memset(&cut, 0xa5, sizeof(cut));
        memset(&io, 0x55, sizeof(io));
        s = query(h, &io, cut.b, n, 1);
        ULONG used = n < total ? n : total;
        int equal = !memcmp(cut.b, full.b, used);
        int spare = 1;
        for (ULONG i = used; i < sizeof(cut); ++i) if (cut.b[i] != 0xa5) spare = 0;
        printf("Label/%d n=%lu s=%08lx io=%08lx/%lu equal=%d spare=%d\n",
               index, n, (ULONG)s, (ULONG)io.Status, (ULONG)io.Information, equal, spare);
        if ((ULONG)s != (n < total ? 0x80000005UL : 0) || io.Status != s ||
            io.Information != used || !equal || !spare) failed = 1;
    }
    CloseHandle(h);
    return failed ? 6 : 0;
}

int wmain(int argc, WCHAR **argv)
{
    if (argc != 4) return 1;
    query_volume query = (void *)GetProcAddress(GetModuleHandleA("ntdll"), "NtQueryVolumeInformationFile");
    if (!query) return 2;
    block root;
    int result = 0;
    for (int i = 0; i < 3; ++i) {
        int r = probe(query, argv[i + 1], i, &root);
        if (r && r != 6) return r;
        if (r) result = r;
    }
    return result;
}
