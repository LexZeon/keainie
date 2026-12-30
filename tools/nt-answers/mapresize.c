/* SPDX-License-Identifier: MIT
 * 据微软 CreateFileMappingW、SetEndOfFile、NtCreateFile 和 q_section.h、q_eof.h。
 * 小映射、按句柄改尾经不同的硬链接操作。加 overwrite 再问按名字覆盖，覆盖后不碰映射的页。
 * 每次用临时目录下自己新建的两个名字。库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

static DWORD length(HANDLE f)
{
    return GetFileSize(f, NULL);
}

static int one(const WCHAR *name, const WCHAR *other, int keep, int op)
{
    HANDLE a = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    HANDLE b = INVALID_HANDLE_VALUE, large = NULL, smaller = NULL;
    void *view = NULL;
    DWORD got, held, after, retry, win = 0;
    char tail[4];
    int ok = 0, linked = 0;
    IO_STATUS_BLOCK io;
    NTSTATUS status = 0x55555555;
    memset(&io, 0x55, sizeof io);
    if (a == INVALID_HANDLE_VALUE) return 0;
    if (!(linked = CreateHardLinkW(other, name, NULL))) goto done;
    b = CreateFileW(other, GENERIC_READ | GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (b == INVALID_HANDLE_VALUE || !WriteFile(a, "abcde", 5, &got, NULL) || got != 5) goto done;
    large = CreateFileMappingW(a, NULL, PAGE_READWRITE, 0, 65536, NULL);
    if (!large || length(a) != 65536 || SetFilePointer(a, 65532, NULL, FILE_BEGIN) != 65532 ||
        !WriteFile(a, "tail", 4, &got, NULL) || got != 4) goto done;
    if (keep >= 2 && !(view = MapViewOfFile(large, FILE_MAP_READ, 0, 0, 0))) goto done;
    if (keep == 0 || keep == 3) { CloseHandle(large); large = NULL; }

    if (op == 0) {
        smaller = CreateFileMappingW(b, NULL, PAGE_READWRITE, 0, 16384, NULL);
        if (!smaller) goto done;
        CloseHandle(smaller);
        held = length(b);
        if (SetFilePointer(a, 65532, NULL, FILE_BEGIN) != 65532 ||
            !ReadFile(a, tail, sizeof tail, &got, NULL) || got != 4 || memcmp(tail, "tail", 4)) goto done;
        if (!SetEndOfFile(b)) win = GetLastError();
    } else if (op <= 3) {
        static const ULONG how[] = {0, 0, 4, 5};
        UNICODE_STRING path;
        OBJECT_ATTRIBUTES obj;
        HANDLE opened = NULL;
        held = length(b);
        if (!RtlDosPathNameToNtPathName_U(other, &path, NULL, NULL)) goto done;
        InitializeObjectAttributes(&obj, &path, OBJ_CASE_INSENSITIVE, NULL, NULL);
        status = NtCreateFile(&opened, GENERIC_READ | GENERIC_WRITE | DELETE | SYNCHRONIZE, &obj,
                              &io, NULL, 0, 7, how[op], FILE_NON_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT, NULL, 0);
        if (!status) CloseHandle(opened);
        RtlFreeUnicodeString(&path);
    } else {
        held = length(b);
        HANDLE opened = CreateFileW(other, GENERIC_WRITE, 7, NULL, op == 4 ? CREATE_ALWAYS : TRUNCATE_EXISTING, 0, NULL);
        if (opened == INVALID_HANDLE_VALUE) win = GetLastError();
        else CloseHandle(opened);
    }
    after = length(b);
    if (view) { if (!UnmapViewOfFile(view)) goto done; view = NULL; }
    if (large) { CloseHandle(large); large = NULL; }
    retry = SetEndOfFile(b) ? 0 : GetLastError();
    printf("MapSize/%d_%d\theld=%lu win=%lu nt=%08lx io=%08lx info=%lx after=%lu retry=%lu end=%lu\n",
           keep, op, held, win, (ULONG)status, (ULONG)io.Status, (ULONG)io.Information, after, retry, length(a));
    ok = 1;
done:
    if (view) UnmapViewOfFile(view);
    if (large) CloseHandle(large);
    if (b != INVALID_HANDLE_VALUE) CloseHandle(b);
    CloseHandle(a);
    if (linked && !DeleteFileW(other)) ok = 0;
    return DeleteFileW(name) && ok;
}

int main(int argc, char **argv)
{
    WCHAR temp[MAX_PATH], name[MAX_PATH], other[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, temp);
    if (!n || n > MAX_PATH - 40) return 2;
    swprintf(name, MAX_PATH, L"%lsmap-size-%lu-a", temp, GetCurrentProcessId());
    swprintf(other, MAX_PATH, L"%lsmap-size-%lu-b", temp, GetCurrentProcessId());
    int last = argc == 2 && !strcmp(argv[1], "overwrite") ? 5 : 0;
    for (int keep = 0; keep <= 3; keep++) {
        for (int op = 0; op <= last; op++) if (!one(name, other, keep, op)) return 1;
    }
    return 0;
}
