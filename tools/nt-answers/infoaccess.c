// SPDX-License-Identifier: MIT
// 查文件、查卷的每一类信息，句柄只有一种权限时答什么。普通文件、文件夹、符号链接本身都问。
// 用公开的 NtCreateFile、NtQueryInformationFile、NtQueryVolumeInformationFile（微软文档），只看状态，不看内容。
// 依据：文档「NtQueryInformationFile」说几类要 FILE_READ_ATTRIBUTES，别的没写全，所以整类问。
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

typedef NTSTATUS(NTAPI *create_t)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, LARGE_INTEGER *, ULONG, ULONG, ULONG, ULONG, void *, ULONG);
typedef NTSTATUS(NTAPI *query_t)(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, ULONG);
static create_t create;
static query_t query, volume;

static NTSTATUS got[7][100];

static void ask_all(HANDLE file, query_t ask, int last, NTSTATUS *into)
{
    static ULONGLONG room[512];
    for (int class = 0; class <= last; class++) {
        IO_STATUS_BLOCK io = {0};
        memset(room, 0, sizeof room);
        into[class] = ask(file, &io, room, sizeof room, class);
    }
}

int main(void)
{
    static const struct { const char *name; ACCESS_MASK mask; } rights[] = {
        {"sync", SYNCHRONIZE}, {"attributes", SYNCHRONIZE | FILE_READ_ATTRIBUTES}, {"data", SYNCHRONIZE | FILE_READ_DATA},
        {"ea", SYNCHRONIZE | FILE_READ_EA}, {"write", SYNCHRONIZE | FILE_WRITE_DATA}, {"control", SYNCHRONIZE | READ_CONTROL},
        {"delete", SYNCHRONIZE | DELETE},
    };
    static const struct { const char *name; const WCHAR *path; ULONG options; } things[] = {
        {"file", L"infoaccess.d\\f.txt", FILE_NON_DIRECTORY_FILE}, {"folder", L"infoaccess.d\\d", FILE_DIRECTORY_FILE},
        {"link", L"infoaccess.d\\lf", FILE_OPEN_REPARSE_POINT}, {"dirlink", L"infoaccess.d\\ld", FILE_OPEN_REPARSE_POINT},
    };
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    WCHAR here[MAX_PATH], full[MAX_PATH + 40];
    HANDLE f;
    DWORD n;
    create = (create_t)(void *)GetProcAddress(nt, "NtCreateFile");
    query = (query_t)(void *)GetProcAddress(nt, "NtQueryInformationFile");
    volume = (query_t)(void *)GetProcAddress(nt, "NtQueryVolumeInformationFile");
    GetCurrentDirectoryW(MAX_PATH, here);
    CreateDirectoryW(L"infoaccess.d", NULL);
    CreateDirectoryW(L"infoaccess.d\\d", NULL);
    f = CreateFileW(L"infoaccess.d\\f.txt", GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, "hello", 5, &n, NULL);
    CloseHandle(f);
    printf("Infoaccess/links\t%d %d\n", CreateSymbolicLinkW(L"infoaccess.d\\lf", L"f.txt", 2), CreateSymbolicLinkW(L"infoaccess.d\\ld", L"d", 3));
    for (unsigned t = 0; t < sizeof things / sizeof *things; t++)
        for (int kind = 0; kind < 2; kind++) { /* 文件的 0 到 82 类，卷的 0 到 16 类 */
            int last = kind ? 16 : 82;
            for (unsigned r = 0; r < sizeof rights / sizeof *rights; r++) {
                UNICODE_STRING name;
                OBJECT_ATTRIBUTES at;
                IO_STATUS_BLOCK io;
                swprintf(full, MAX_PATH + 40, L"\\??\\%ls\\%ls", here, things[t].path);
                RtlInitUnicodeString(&name, full);
                InitializeObjectAttributes(&at, &name, OBJ_CASE_INSENSITIVE, NULL, NULL);
                if (create(&f, rights[r].mask, &at, &io, NULL, 0, 7, FILE_OPEN, things[t].options | FILE_SYNCHRONOUS_IO_NONALERT, NULL, 0)) {
                    for (int class = 0; class <= last; class++) got[r][class] = -1;
                    continue;
                }
                ask_all(f, kind ? volume : query, last, got[r]);
                CloseHandle(f);
            }
            for (int class = 0; class <= last; class++) {
                printf("Infoaccess/%s%s_%d\t", kind ? "volume_" : "", things[t].name, class);
                for (unsigned r = 0; r < sizeof rights / sizeof *rights; r++) printf("%s=%lx ", rights[r].name, (unsigned long)got[r][class]);
                printf("\n");
            }
        }
    RemoveDirectoryW(L"infoaccess.d\\ld");
    DeleteFileW(L"infoaccess.d\\lf");
    DeleteFileW(L"infoaccess.d\\f.txt");
    RemoveDirectoryW(L"infoaccess.d\\d");
    RemoveDirectoryW(L"infoaccess.d");
    return 0;
}
