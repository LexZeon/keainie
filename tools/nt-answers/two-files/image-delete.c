/* SPDX-License-Identifier: MIT
 * 微软 CreateFileMappingW、MapViewOfFile、DeleteFileW、FILE_DISPOSITION_INFORMATION_EX、MoveFileExW。
 * 在新建的临时目录里，只拿自己的副本问。--peer 另让副本自己跑起来。库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

/* CreateFileMappingW 的 SEC_IMAGE_NO_EXECUTE，和 q_image.h 用同一个值。 */
#ifndef SEC_IMAGE_NO_EXECUTE
#define SEC_IMAGE_NO_EXECUTE 0x11000000u
#endif

static WCHAR self[MAX_PATH], folder[MAX_PATH], path[MAX_PATH], replacement[MAX_PATH];

static DWORD remove_copy(void)
{
    return DeleteFileW(path) ? 0 : GetLastError();
}

static DWORD lookup(void)
{
    return GetFileAttributesW(path) == INVALID_FILE_ATTRIBUTES ? GetLastError() : 0;
}

static int finish(void)
{
    DWORD after = lookup(), retry = after ? after : remove_copy();
    printf(" after=%lu retry=%lu\n", after, retry);
    return after == ERROR_FILE_NOT_FOUND || (!after && !retry);
}

enum action { DEL, FLAGS3, FLAGS7, MOVE };

/* 先关原文件。分别只留 section、只留视图、同一文件的两份 section 先关一份。 */
static int ask(const char *name, DWORD type, int view_only, int twice, enum action action)
{
    if (!CopyFileW(self, path, TRUE)) return 0;
    HANDLE file = CreateFileW(path, GENERIC_READ | GENERIC_EXECUTE, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return 0;
    HANDLE map = CreateFileMappingW(file, NULL, PAGE_READONLY | type, 0, 0, NULL);
    if (map && twice) {
        HANDLE second = CreateFileMappingW(file, NULL, PAGE_READONLY | type, 0, 0, NULL);
        CloseHandle(map);
        map = second;
    }
    CloseHandle(file);
    if (!map) return 0;
    void *view = NULL;
    if (view_only) {
        view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
        if (!CloseHandle(map) || !view) return 0;
    }

    printf("ID/%s", name);
    if (action == DEL) {
        printf(" del=%lu", remove_copy());
    } else if (action == MOVE) {
        HANDLE tmp = CreateFileW(replacement, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
        if (tmp == INVALID_HANDLE_VALUE || !CloseHandle(tmp)) return 0;
        DWORD err = MoveFileExW(replacement, path, MOVEFILE_REPLACE_EXISTING) ? 0 : GetLastError();
        printf(" move=%lu", err);
        if (err && !DeleteFileW(replacement)) return 0;
    } else {
        HANDLE h = CreateFileW(path, DELETE | SYNCHRONIZE, 7, NULL, OPEN_EXISTING, 0, NULL);
        if (h == INVALID_HANDLE_VALUE) {
            printf(" open=%lu", GetLastError());
        } else {
            IO_STATUS_BLOCK io;
            ULONG flags = action == FLAGS3 ? 3 : 7;
            DWORD status = (DWORD)NtSetInformationFile(h, &io, &flags, sizeof flags, 64);
            if (!CloseHandle(h)) return 0;
            printf(" set=%08lx", status);
        }
    }
    printf(" held=%lu", lookup());
    if (!(view ? UnmapViewOfFile(view) : CloseHandle(map))) return 0;
    return finish();
}

static int peer(void)
{
    STARTUPINFOW start = {0};
    PROCESS_INFORMATION child;
    /* CreateProcessW 返回时底座的子进程可能还没装入映像，等副本自己在 main 报到。 */
    WCHAR event[80], args[128];
    if (swprintf(event, 80, L"Local\\KeainieImageReady-%lu", GetCurrentProcessId()) < 0 ||
        swprintf(args, 128, L"copy.exe --wait %ls", event) < 0 || !CopyFileW(self, path, TRUE)) return 0;
    HANDLE ready = CreateEventW(NULL, TRUE, FALSE, event);
    if (!ready || GetLastError() == ERROR_ALREADY_EXISTS) return 0;
    start.cb = sizeof start;
    if (!CreateProcessW(path, args, NULL, NULL, FALSE, CREATE_NO_WINDOW, NULL, NULL, &start, &child)) return 0;
    CloseHandle(child.hThread);
    int running = WaitForSingleObject(ready, 15000) == WAIT_OBJECT_0;
    CloseHandle(ready);
    DWORD err = running ? remove_copy() : ERROR_TIMEOUT;
    DWORD held = lookup(), code;
    int live = WaitForSingleObject(child.hProcess, 0) == WAIT_TIMEOUT;
    int done = WaitForSingleObject(child.hProcess, 15000) == WAIT_OBJECT_0 &&
               GetExitCodeProcess(child.hProcess, &code) && !code;
    CloseHandle(child.hProcess);
    printf("ID/peer del=%lu held=%lu live=%d done=%d", err, held, live, done);
    return done && finish() && running && live;
}

int main(int argc, char **argv)
{
    if (argc == 3 && !strcmp(argv[1], "--wait")) {
        const char prefix[] = "Local\\KeainieImageReady-";
        if (strncmp(argv[2], prefix, sizeof prefix - 1)) return 2;
        HANDLE ready = OpenEventA(EVENT_MODIFY_STATE, FALSE, argv[2]);
        if (!ready || !SetEvent(ready) || !CloseHandle(ready)) return 1;
        Sleep(3000);
        return 0;
    }
    int other = argc == 2 && !strcmp(argv[1], "--peer");
    if (argc != 1 && !other) return 2;
    WCHAR temp[MAX_PATH];
    DWORD len = GetModuleFileNameW(NULL, self, MAX_PATH), n = GetTempPathW(MAX_PATH, temp);
    if (!len || len >= MAX_PATH || !n || n > MAX_PATH - 48 ||
        swprintf(folder, MAX_PATH, L"%lsimage-delete-%lu", temp, GetCurrentProcessId()) < 0 ||
        swprintf(path, MAX_PATH, L"%ls\\copy.exe", folder) < 0 ||
        swprintf(replacement, MAX_PATH, L"%ls\\next", folder) < 0 || !CreateDirectoryW(folder, NULL)) return 1;
    int ok = other ? peer() :
        ask("section", SEC_IMAGE, 0, 0, DEL) && ask("view", SEC_IMAGE, 1, 0, DEL) &&
        ask("twice", SEC_IMAGE, 0, 1, DEL) && ask("data", 0, 1, 0, DEL) &&
        ask("flags3", SEC_IMAGE, 0, 0, FLAGS3) && ask("flags7", SEC_IMAGE, 0, 0, FLAGS7) &&
        ask("move", SEC_IMAGE, 0, 0, MOVE) && ask("noexec", SEC_IMAGE_NO_EXECUTE, 0, 0, DEL);
    if (!ok) fprintf(stderr, "题没做完，最后错误 %lu\n", GetLastError());
    if (!RemoveDirectoryW(folder) || !ok) return 1;
    puts("END");
    return 0;
}
