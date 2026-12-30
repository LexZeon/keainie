/* SPDX-License-Identifier: MIT
 * 据 q_section.h 的 file_grows、file_smaller 和 q_write.h 的 end_of_file、append_only。
 * 问同一文件的两个硬链接名：扩到 9 和写 16 字节碰在一起，能否读回完整的尾巴？
 * 另问锁着新文件尾时的追加。只用本次在临时目录里新建的文件。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HANDLE file, start, done;
static volatile LONG stop, failed;
static const char text[] = "abcdefghijklmnop";

static DWORD WINAPI grow(void *unused)
{
    (void)unused;
    for (;;) {
        HANDLE mapping;
        if (WaitForSingleObject(start, 5000) != WAIT_OBJECT_0) return 1;
        if (InterlockedCompareExchange(&stop, 0, 0)) return 0;
        mapping = CreateFileMappingW(file, NULL, PAGE_READWRITE, 0, 9, NULL);
        if (!mapping || !CloseHandle(mapping)) InterlockedExchange(&failed, 1);
        if (!SetEvent(done)) return 1;
    }
}

static int race(HANDLE writer, int mode)
{
    int before = 0, after = 0, fixed = 0, bad = 0;
    for (int i = 0; i < 64; ++i) {
        DWORD n, end;
        char tail[16];
        OVERLAPPED ov = {0};
        if (SetFilePointer(file, 5, NULL, FILE_BEGIN) != 5 || !SetEndOfFile(file)) return 0;
        if (mode == 0 && SetFilePointer(writer, 20, NULL, FILE_BEGIN) != 20) return 0;
        if (mode == 1) ov.Offset = 20;
        if (mode == 2) ov.Offset = ov.OffsetHigh = 0xffffffff;
        if (!SetEvent(start)) return 0;
        if (i % 2) SwitchToThread();
        if (!WriteFile(writer, text, 16, &n, mode == 1 || mode == 2 ? &ov : NULL) || n != 16) return 0;
        if (WaitForSingleObject(done, 5000) != WAIT_OBJECT_0 || InterlockedCompareExchange(&failed, 0, 0)) return 0;
        end = GetFileSize(file, NULL);
        if (end < 16 || end > 36 || SetFilePointer(file, end - 16, NULL, FILE_BEGIN) != end - 16 ||
            !ReadFile(file, tail, 16, &n, NULL) || n != 16 || memcmp(tail, text, 16)) ++bad;
        else if (mode < 2 && end == 36) ++fixed;
        else if (mode >= 2 && end == 21) ++before;
        else if (mode >= 2 && end == 25) ++after;
        else ++bad;
    }
    printf("MapWrite/%d\tfixed=%d before=%d after=%d bad=%d\n", mode, fixed, before, after, bad);
    return 1;
}

static int locked(HANDLE writer, int append_only)
{
    DWORD n = 0, error, retry;
    OVERLAPPED ov = {0};
    ov.Offset = ov.OffsetHigh = 0xffffffff;
    if (SetFilePointer(file, 9, NULL, FILE_BEGIN) != 9 || !SetEndOfFile(file) ||
        !LockFile(file, 9, 0, 1, 0)) return 0;
    error = WriteFile(writer, text, 1, &n, append_only ? NULL : &ov) ? 0 : GetLastError();
    printf("MapLock/%d\terror=%lu bytes=%lu end=%lu", append_only, error, n, GetFileSize(file, NULL));
    if (!UnlockFile(file, 9, 0, 1, 0)) return 0;
    retry = WriteFile(writer, text, 1, &n, append_only ? NULL : &ov) ? 0 : GetLastError();
    printf(" retry=%lu bytes=%lu end=%lu\n", retry, n, GetFileSize(file, NULL));
    return 1;
}

int main(void)
{
    WCHAR dir[MAX_PATH], a[MAX_PATH], b[MAX_PATH];
    HANDLE writer = INVALID_HANDLE_VALUE, append = INVALID_HANDLE_VALUE, thread = NULL;
    DWORD n = GetTempPathW(MAX_PATH, dir), code;
    int linked = 0, ok = 0;
    if (!n || n > MAX_PATH - 40) return 2;
    swprintf(a, MAX_PATH, L"%lsmap-write-%lu-a", dir, GetCurrentProcessId());
    swprintf(b, MAX_PATH, L"%lsmap-write-%lu-b", dir, GetCurrentProcessId());
    file = CreateFileW(a, GENERIC_READ | GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return 2;
    if (!(linked = CreateHardLinkW(b, a, NULL))) goto out;
    writer = CreateFileW(b, GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
    append = CreateFileW(b, FILE_APPEND_DATA, 7, NULL, OPEN_EXISTING, 0, NULL);
    start = CreateEventW(NULL, FALSE, FALSE, NULL);
    done = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (writer == INVALID_HANDLE_VALUE || append == INVALID_HANDLE_VALUE || !start || !done) goto out;
    thread = CreateThread(NULL, 0, grow, NULL, 0, NULL);
    if (!thread) goto out;
    ok = race(writer, 0) && race(writer, 1) && race(writer, 2) && race(append, 3);
    InterlockedExchange(&stop, 1);
    SetEvent(start);
    if (WaitForSingleObject(thread, 6000) != WAIT_OBJECT_0) return 3;
    ok = ok && GetExitCodeThread(thread, &code) && !code && locked(writer, 0) && locked(append, 1);
out:
    if (thread) CloseHandle(thread);
    if (done) CloseHandle(done);
    if (start) CloseHandle(start);
    if (append != INVALID_HANDLE_VALUE) CloseHandle(append);
    if (writer != INVALID_HANDLE_VALUE) CloseHandle(writer);
    CloseHandle(file);
    if (linked && !DeleteFileW(b)) ok = 0;
    return DeleteFileW(a) && ok ? 0 : 1;
}
