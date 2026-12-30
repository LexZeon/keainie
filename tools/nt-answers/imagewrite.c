/* SPDX-License-Identifier: MIT
 * 正装载着、正运行着的 exe 和 dll，给人打开来写、截短、盖掉、换掉时答什么，内容动没动。
 * 据微软 CreateFileW、LoadLibraryExW、CopyFileW、MoveFileExW、ReplaceFileW、SetEndOfFile 的文档；文档没说装载着的，所以整类问。
 * 在自己新建的临时目录里用本题的副本，每种问法重新拷。动手的有本进程，也有另开的一个（other）。不用额外的库 */
#include <windows.h>
#include <stdio.h>
#include <wchar.h>

static WCHAR me[MAX_PATH], dir[MAX_PATH], path[MAX_PATH], next[MAX_PATH], back[MAX_PATH];

static DWORD open_as(DWORD access, DWORD how)
{
    HANDLE f = CreateFileW(path, access, 7, NULL, how, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return GetLastError();
    CloseHandle(f);
    return 0;
}

/* 一种动法，答错误码 */
static DWORD act(int op)
{
    HANDLE f;
    DWORD error;
    SetLastError(0);
    switch (op) {
    case 0: return open_as(GENERIC_WRITE, OPEN_EXISTING);
    case 1: return open_as(GENERIC_READ | GENERIC_WRITE, OPEN_ALWAYS);
    case 2: return open_as(FILE_WRITE_DATA, OPEN_EXISTING);
    case 3: return open_as(FILE_APPEND_DATA, OPEN_EXISTING);
    case 4: return open_as(FILE_WRITE_ATTRIBUTES, OPEN_EXISTING);
    case 5: return open_as(FILE_WRITE_EA, OPEN_EXISTING);
    case 6: return open_as(DELETE, OPEN_EXISTING);
    case 7: return open_as(WRITE_DAC, OPEN_EXISTING);
    case 8: return open_as(GENERIC_WRITE, CREATE_ALWAYS);
    case 9: return open_as(FILE_READ_ATTRIBUTES, CREATE_ALWAYS);
    case 10: return open_as(GENERIC_WRITE, TRUNCATE_EXISTING);
    case 11: return CopyFileW(me, path, FALSE) ? 0 : GetLastError();
    case 12: return MoveFileExW(next, path, MOVEFILE_REPLACE_EXISTING) ? 0 : GetLastError();
    case 13: return ReplaceFileW(path, next, back, 0, NULL, NULL) ? 0 : GetLastError();
    case 14: return MoveFileExW(path, back, MOVEFILE_REPLACE_EXISTING) ? 0 : GetLastError();
    case 15:
        f = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_DELETE_ON_CLOSE, NULL);
        error = f == INVALID_HANDLE_VALUE ? GetLastError() : 0;
        if (!error) CloseHandle(f);
        return error;
    }
    return 99999;
}
#define OPS 16

static DWORD ask_other(int op)
{
    WCHAR line[MAX_PATH + 40];
    STARTUPINFOW start = {.cb = sizeof start};
    PROCESS_INFORMATION child;
    DWORD code = 88888;
    swprintf(line, MAX_PATH + 40, L"\"%ls\" act %d", me, op);
    if (!CreateProcessW(me, line, NULL, NULL, FALSE, 0, NULL, NULL, &start, &child)) return 77777;
    WaitForSingleObject(child.hProcess, 20000);
    GetExitCodeProcess(child.hProcess, &code);
    CloseHandle(child.hThread);
    CloseHandle(child.hProcess);
    return code;
}

/* 0 没装；1 LoadLibrary；2 装完放掉；3 当数据装；4 当映像资源装；5 只有 SEC_IMAGE 的 section；6 正运行着；7 运行完了 */
struct hold { HMODULE module; HANDLE map, process; };

static struct hold take(int how)
{
    struct hold h = {0};
    if (how == 1 || how == 2) h.module = LoadLibraryExW(path, NULL, DONT_RESOLVE_DLL_REFERENCES);
    if (how == 2) FreeLibrary(h.module), h.module = NULL;
    if (how == 3) h.module = LoadLibraryExW(path, NULL, LOAD_LIBRARY_AS_DATAFILE);
    if (how == 4) h.module = LoadLibraryExW(path, NULL, LOAD_LIBRARY_AS_IMAGE_RESOURCE);
    if (how == 5) {
        HANDLE f = CreateFileW(path, GENERIC_READ | GENERIC_EXECUTE, 7, NULL, OPEN_EXISTING, 0, NULL);
        h.map = CreateFileMappingW(f, NULL, PAGE_READONLY | SEC_IMAGE, 0, 0, NULL);
        CloseHandle(f);
    }
    if (how == 6 || how == 7) {
        WCHAR line[MAX_PATH + 20];
        STARTUPINFOW start = {.cb = sizeof start};
        PROCESS_INFORMATION child = {0};
        swprintf(line, MAX_PATH + 20, L"\"%ls\" wait", path);
        if (CreateProcessW(path, line, NULL, NULL, FALSE, 0, NULL, NULL, &start, &child)) {
            CloseHandle(child.hThread);
            h.process = child.hProcess;
            Sleep(200);
            if (how == 7) TerminateProcess(h.process, 0), WaitForSingleObject(h.process, 5000), Sleep(100);
        }
    }
    return h;
}

static void release(struct hold h)
{
    if (h.module) FreeLibrary(h.module);
    if (h.map) CloseHandle(h.map);
    if (h.process) TerminateProcess(h.process, 0), WaitForSingleObject(h.process, 5000), CloseHandle(h.process), Sleep(50);
}

static ULONGLONG size_of(const WCHAR *at)
{
    WIN32_FILE_ATTRIBUTE_DATA d;
    return GetFileAttributesExW(at, GetFileExInfoStandard, &d) ? (ULONGLONG)d.nFileSizeHigh << 32 | d.nFileSizeLow : ~0ull;
}

static int fresh(void)
{
    DeleteFileW(path), DeleteFileW(next), DeleteFileW(back);
    return CopyFileW(me, path, TRUE) && CopyFileW(me, next, TRUE);
}

int wmain(int argc, WCHAR **argv)
{
    WCHAR temp[MAX_PATH];
    if (argc > 1 && !wcscmp(argv[1], L"wait")) return Sleep(20000), 0;
    GetModuleFileNameW(NULL, me, MAX_PATH);
    GetTempPathW(MAX_PATH, temp);
    swprintf(dir, MAX_PATH, L"%lsimagewrite", temp);
    swprintf(path, MAX_PATH, L"%ls\\held.dll", dir);
    swprintf(next, MAX_PATH, L"%ls\\next.dll", dir);
    swprintf(back, MAX_PATH, L"%ls\\back.dll", dir);
    if (argc > 2) return (int)act(_wtoi(argv[2]));
    CreateDirectoryW(dir, NULL);
    setvbuf(stdout, NULL, _IONBF, 0);
    ULONGLONG whole = size_of(me);
    for (int how = 0; how < 8; how++)
        for (int other = 0; other < 2; other++) {
            printf("ImageWrite/%d_%s\t", how, other ? "other" : "self");
            for (int op = 0; op < OPS; op++) {
                if (!fresh()) { printf("%d:setup=%lu ", op, GetLastError()); continue; }
                struct hold h = take(how);
                DWORD got = other ? ask_other(op) : act(op);
                ULONGLONG left = size_of(path);
                /* 大小：原样、清空、没了 */
                printf("%d:%lu%s ", op, got, left == whole ? "" : left == 0 ? "/empty" : left == ~0ull ? "/gone" : "/other");
                release(h);
            }
            printf("\n");
        }
    /* 先开好能写的句柄，再装；装着时写、截短、伸长 */
    for (int how = 0; how < 7; how++) {
        if (!fresh()) continue;
        HANDLE f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
        SetLastError(0);
        struct hold h = take(how);
        DWORD held = GetLastError(), n = 0;
        SetFilePointer(f, 0, NULL, FILE_END);
        DWORD wrote = WriteFile(f, "x", 1, &n, NULL) ? 0 : GetLastError();
        SetFilePointer(f, 100, NULL, FILE_BEGIN);
        DWORD shrank = SetEndOfFile(f) ? 0 : GetLastError();
        printf("ImageWrite/before_%d\theld=%d error=%lu write=%lu/%lu shrink=%lu size=%s\n", how, h.module || h.map || h.process,
               how == 2 ? 0 : held, wrote, n, shrank, size_of(path) == 100 ? "100" : size_of(path) == whole ? "whole" : "longer");
        release(h);
        CloseHandle(f);
    }
    DeleteFileW(path), DeleteFileW(next), DeleteFileW(back);
    RemoveDirectoryW(dir);
    return 0;
}
