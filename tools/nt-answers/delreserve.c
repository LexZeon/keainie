/* SPDX-License-Identifier: MIT
 * 微软 Handle Inheritance、FILE_DISPOSITION_INFO，另见 chromium/xgone.c 的 unmarked_there。
 * 父进程还拿着，子进程能不能撤销？先空手，再先开 1100 份。第 66 份设删除前关掉第一份。
 * 只在新建的 delreserve_work 里做。子进程只看继承的最后三个文件。库：-municode */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <wchar.h>

enum { FILL = 1100, LAST = 66, FIRST = 64 };

static int pending(HANDLE h)
{
    FILE_STANDARD_INFO info;
    if (!GetFileInformationByHandleEx(h, FileStandardInfo, &info, sizeof(info))) return -(int)GetLastError();
    return info.DeletePending != 0;
}

static int child(WCHAR **args)
{
    FILE_DISPOSITION_INFO off = {FALSE};
    for (int i = FIRST; i <= LAST; i++) {
        HANDLE h = (HANDLE)(UINT_PTR)wcstoull(args[i - FIRST], NULL, 10);
        int before = pending(h);
        DWORD e = SetFileInformationByHandle(h, FileDispositionInfo, &off, sizeof(off)) ? 0 : GetLastError();
        printf("child/%d before=%d cancel=%lu after=%d\n", i, before, e, pending(h));
        if (!CloseHandle(h)) return 4;
    }
    return 0;
}

static BOOL cancel_in_child(HANDLE *h)
{
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi;
    WCHAR exe[MAX_PATH], line[128];
    DWORD len = GetModuleFileNameW(NULL, exe, MAX_PATH), code;
    if (!len || len >= MAX_PATH) return FALSE;
    si.cb = sizeof(si);
    if (swprintf(line, 128, L"delreserve.exe child %llu %llu %llu", (ULONG64)(UINT_PTR)h[64],
                 (ULONG64)(UINT_PTR)h[65], (ULONG64)(UINT_PTR)h[66]) < 0) return FALSE;
    fflush(stdout);
    if (!CreateProcessW(exe, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return FALSE;
    CloseHandle(pi.hThread);
    BOOL ok = WaitForSingleObject(pi.hProcess, 15000) == WAIT_OBJECT_0 &&
              GetExitCodeProcess(pi.hProcess, &code) && code == 0;
    CloseHandle(pi.hProcess);
    return ok;
}

static int run(int count)
{
    HANDLE held[FILL], h[LAST + 1];
    FILE_DISPOSITION_INFO on = {TRUE};
    SECURITY_ATTRIBUTES inherit = {sizeof(inherit), NULL, TRUE};
    char path[32];
    DWORD n;
    printf("fill=%d\n", count);
    for (int i = 0; i < count; i++) {
        snprintf(path, sizeof(path), "hold%d", i);
        held[i] = CreateFileA(path, GENERIC_READ, 7, NULL, CREATE_NEW, 0, NULL);
        if (held[i] == INVALID_HANDLE_VALUE) return 2;
    }
    for (int i = 1; i <= LAST; i++) {
        BYTE tag = (BYTE)i;
        snprintf(path, sizeof(path), "doc%d", i);
        h[i] = CreateFileA(path, GENERIC_READ | GENERIC_WRITE | DELETE, 7, i >= FIRST ? &inherit : NULL,
                           CREATE_NEW, 0, NULL);
        if (h[i] == INVALID_HANDLE_VALUE || !WriteFile(h[i], &tag, 1, &n, NULL) || n != 1) return 2;
    }
    for (int i = 1; i <= LAST; i++) {
        if (i == LAST && !CloseHandle(h[1])) return 3;
        if (!SetFileInformationByHandle(h[i], FileDispositionInfo, &on, sizeof(on))) return 3;
    }
    if (!cancel_in_child(h)) return 4;
    for (int i = 2; i <= LAST; i++) {
        if (i >= FIRST) printf("parent/%d pending=%d\n", i, pending(h[i]));
        if (!CloseHandle(h[i])) return 5;
    }
    for (int i = 1; i <= LAST; i++) {
        BYTE data[2] = {0};
        snprintf(path, sizeof(path), "doc%d", i);
        HANDLE file = CreateFileA(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
        if (file == INVALID_HANDLE_VALUE) {
            DWORD e = GetLastError();
            if (i >= FIRST || e != ERROR_FILE_NOT_FOUND) printf("end/%d error=%lu\n", i, e);
            if (e != ERROR_FILE_NOT_FOUND) return 5;
        } else {
            if (!ReadFile(file, data, sizeof(data), &n, NULL) || !CloseHandle(file)) return 5;
            printf("end/%d bytes=%lu tag=%u\n", i, n, (unsigned)data[0]);
            if (!DeleteFileA(path)) return 6;
        }
    }
    for (int i = 0; i < count; i++) {
        snprintf(path, sizeof(path), "hold%d", i);
        if (!CloseHandle(held[i]) || !DeleteFileA(path)) return 6;
    }
    return 0;
}

int wmain(int argc, WCHAR **argv)
{
    if (argc != 1) return argc == 5 && !wcscmp(argv[1], L"child") ? child(argv + 2) : 1;
    if (!CreateDirectoryW(L"delreserve_work", NULL) || !SetCurrentDirectoryW(L"delreserve_work")) return 1;
    int rc = run(0);
    if (!rc) rc = run(FILL);
    if (rc) return rc;
    return SetCurrentDirectoryW(L"..") && RemoveDirectoryW(L"delreserve_work") ? 0 : 6;
}
