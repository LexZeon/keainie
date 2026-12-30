/* SPDX-License-Identifier: MIT
 * 据微软 CreateFileMappingW、MapViewOfFile、DeleteFileW。补 deleting.c：拿着映射的是另一个程序。
 * 不执行被测副本。无参数先测同进程，--pair 让本题的另一个进程只管映射。编译加 -municode。 */
#include <windows.h>
#include <stdio.h>
#include <wchar.h>

static WCHAR self[MAX_PATH], dir[MAX_PATH], copy[MAX_PATH], ready[80], release[80];
static const WCHAR *modes[] = {L"section", L"both", L"view", L"data"};

static int names(DWORD pid)
{
    WCHAR temp[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, temp);
    return n && n < MAX_PATH - 48 &&
           swprintf(dir, MAX_PATH, L"%lsheld-image-%lu", temp, pid) > 0 &&
           swprintf(copy, MAX_PATH, L"%ls\\copy.bin", dir) > 0 &&
           swprintf(ready, 80, L"Local\\ImageInUseReady-%lu", pid) > 0 &&
           swprintf(release, 80, L"Local\\ImageInUseRelease-%lu", pid) > 0;
}

static DWORD remove_copy(void) { return DeleteFileW(copy) ? 0 : GetLastError(); }
static DWORD lookup(void) { return GetFileAttributesW(copy) != INVALID_FILE_ATTRIBUTES ? 0 : GetLastError(); }

static void ask(void)
{
    DWORD removed = remove_copy();
    printf(" del=%lu held=%lu", removed, lookup());
}

/* 先关原文件，等删除和查名都结束才放掉映射。 */
static int hold(int mode, HANDLE signal, HANDLE done)
{
    HANDLE file = CreateFileW(copy, GENERIC_READ | GENERIC_EXECUTE, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return 0;
    HANDLE map = CreateFileMappingW(file, NULL, PAGE_READONLY | (mode == 3 ? 0 : SEC_IMAGE), 0, 0, NULL);
    if (!CloseHandle(file) || !map) return 0;
    void *view = mode ? MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0) : NULL;
    int ok = !mode || view != NULL;
    if (mode == 2) {
        if (!CloseHandle(map)) ok = 0;
        map = NULL;
    }
    if (ok) {
        if (signal) ok = SetEvent(signal) && WaitForSingleObject(done, 15000) == WAIT_OBJECT_0;
        else ask();
    }
    if (view && !UnmapViewOfFile(view)) ok = 0;
    if (map && !CloseHandle(map)) ok = 0;
    return ok;
}

static int pair(int mode)
{
    STARTUPINFOW start = {0};
    PROCESS_INFORMATION child;
    WCHAR args[96];
    start.cb = sizeof start;
    HANDLE signal = CreateEventW(NULL, TRUE, FALSE, ready);
    if (!signal || GetLastError() == ERROR_ALREADY_EXISTS) return 0;
    HANDLE done = CreateEventW(NULL, TRUE, FALSE, release);
    if (!done || GetLastError() == ERROR_ALREADY_EXISTS) return 0;
    if (swprintf(args, 96, L"held-image.exe --hold %lu %d", GetCurrentProcessId(), mode) < 0 ||
        !CreateProcessW(self, args, NULL, NULL, FALSE, CREATE_NO_WINDOW, NULL, NULL, &start, &child)) return 0;
    CloseHandle(child.hThread);
    HANDLE wait[] = {signal, child.hProcess};
    int up = WaitForMultipleObjects(2, wait, FALSE, 15000) == WAIT_OBJECT_0;
    if (up) ask();
    int live = WaitForSingleObject(child.hProcess, 0) == WAIT_TIMEOUT;
    DWORD code;
    int ended = SetEvent(done) && WaitForSingleObject(child.hProcess, 20000) == WAIT_OBJECT_0 &&
                GetExitCodeProcess(child.hProcess, &code) && !code;
    printf(" ready=%d live=%d done=%d", up, live, ended);
    CloseHandle(child.hProcess);
    CloseHandle(done);
    CloseHandle(signal);
    return up && live && ended;
}

int wmain(int argc, WCHAR **argv)
{
    if (argc == 4 && !wcscmp(argv[1], L"--hold")) {
        WCHAR *end;
        DWORD pid = wcstoul(argv[2], &end, 10);
        if (!pid || *end || !names(pid) || wcslen(argv[3]) != 1 || !wcschr(L"0123", *argv[3])) return 2;
        HANDLE signal = OpenEventW(EVENT_MODIFY_STATE, FALSE, ready);
        HANDLE done = OpenEventW(SYNCHRONIZE, FALSE, release);
        return signal && done && hold(*argv[3] - L'0', signal, done) ? 0 : 1;
    }
    int two = argc == 2 && !wcscmp(argv[1], L"--pair");
    if (argc != 1 && !two) return 2;
    DWORD n = GetModuleFileNameW(NULL, self, MAX_PATH);
    if (!n || n >= MAX_PATH || !names(GetCurrentProcessId()) || !CreateDirectoryW(dir, NULL)) return 1;
    for (int mode = 0; mode < 4; ++mode) {
        if (!CopyFileW(self, copy, TRUE)) return 1;
        printf("Hold/%ls", modes[mode]);
        int ok = two ? pair(mode) : hold(mode, NULL, NULL);
        DWORD after = lookup(), retry = remove_copy();
        printf(" after=%lu retry=%lu\n", after, retry);
        if (!ok || (retry && retry != ERROR_FILE_NOT_FOUND)) return 1;
    }
    if (!RemoveDirectoryW(dir)) return 1;
    puts("END");
    return 0;
}
