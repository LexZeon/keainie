/* SPDX-License-Identifier: MIT
 * fclasses.c 的 query_28 只有长度。照 FILE_COMPRESSION_INFO、FILE_STANDARD_INFO，
 * 比较压缩大小、文件尾和分配量。只在空目录新建一个关时删的普通文件。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

int main(void)
{
    typedef NTSTATUS (NTAPI *Query)(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, ULONG);
    Query query = (Query)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryInformationFile");
    if (!query) return 2;
    HANDLE file = CreateFileW(L"query28.tmp", GENERIC_READ | GENERIC_WRITE | DELETE, 7, NULL,
                              CREATE_NEW, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    if (file == INVALID_HANDLE_VALUE) return 3;
    const DWORD lengths[] = {0, 1000, 4097};
    static const BYTE data[4097];
    DWORD total = 0;
    int result = 0;
    for (unsigned i = 0; i < sizeof lengths / sizeof lengths[0]; i++) {
        DWORD put = 0, add = lengths[i] - total;
        FILE_STANDARD_INFO standard;
        if ((add && (!WriteFile(file, data, add, &put, NULL) || put != add)) ||
            !GetFileInformationByHandleEx(file, FileStandardInfo, &standard, sizeof standard)) {
            result = 4;
            break;
        }
        total += add;
        IO_STATUS_BLOCK io = {0};
        FILE_COMPRESSION_INFO info, win;
        memset(&info, 0xa5, sizeof info);
        memset(&win, 0xa5, sizeof win);
        NTSTATUS s = query(file, &io, &info, sizeof info, 28);
        BOOL ok = GetFileInformationByHandleEx(file, FileCompressionInfo, &win, sizeof win);
        printf("size=%lld alloc=%lld status=%08lx bytes=%lu win=%lu",
               standard.EndOfFile.QuadPart, standard.AllocationSize.QuadPart, (ULONG)s,
               (ULONG)io.Information, ok ? 0UL : GetLastError());
        if (!s) printf(" compressed=%lld format=%u shifts=%u,%u,%u same=%d", info.CompressedFileSize.QuadPart,
                       info.CompressionFormat, info.CompressionUnitShift, info.ChunkShift, info.ClusterShift,
                       ok && !memcmp(&info, &win, sizeof info));
        puts("");
    }
    return CloseHandle(file) ? result : 5;
}
