/* SPDX-License-Identifier: MIT
 * 微软 ReadDirectoryChangesW、FILE_NOTIFY_INFORMATION、GetOverlappedResult 和 Window/watch_pending。
 * 七字的通知实交 26 字节。第一次就只给 26，或头一次给足、第二次只给 26，结果一样吗？
 * 每次只建一个文件，只听文件名。库：没有。 */
#define _WIN32_WINNT 0x0600
#include <windows.h>
#include <stdio.h>
#include <string.h>

static BOOL one(HANDLE dir, DWORD room, const WCHAR *name, BOOL *made)
{
    DWORD words[16], n = 0;
    OVERLAPPED ov = {0};
    memset(words, 0x55, sizeof words);
    ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!ov.hEvent) return FALSE;
    if (!ReadDirectoryChangesW(dir, words, room, FALSE, FILE_NOTIFY_CHANGE_FILE_NAME, NULL, &ov, NULL)) {
        printf(" start=%lu", GetLastError());
        CloseHandle(ov.hEvent);
        return room < sizeof words;
    }
    HANDLE file = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    *made = file != INVALID_HANDLE_VALUE;
    if (*made) CloseHandle(file);
    DWORD wait = *made ? WaitForSingleObject(ov.hEvent, 2000) : WAIT_FAILED;
    if (wait != WAIT_OBJECT_0) CancelIoEx(dir, &ov);
    BOOL done = GetOverlappedResult(dir, &ov, &n, TRUE);
    DWORD error = done ? 0 : GetLastError();
    CloseHandle(ov.hEvent);
    printf(" done=%d error=%lu bytes=%lu", done, error, n);
    if (done && n >= 12) printf(" next=%lu action=%lu nameBytes=%lu", words[0], words[1], words[2]);
    if (wait != WAIT_OBJECT_0) printf(" wait=%lu", wait);
    if (room == sizeof words && (!done || n != 16 || words[1] != FILE_ACTION_ADDED)) return FALSE;
    return wait == WAIT_OBJECT_0;
}

int main(void)
{
    WCHAR path[64];
    swprintf(path, 64, L"watchroom-%lu", GetCurrentProcessId());
    if (!CreateDirectoryW(path, NULL) || !SetCurrentDirectoryW(path)) return 2;
    for (int warm = 0; warm <= 1; ++warm) {
        for (DWORD room = 25; room <= 28; ++room) {
            HANDLE dir = CreateFileW(L".", FILE_LIST_DIRECTORY, 7, NULL, OPEN_EXISTING,
                                     FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, NULL);
            if (dir == INVALID_HANDLE_VALUE) return 2;
            printf("WR/warm%d/%lu", warm, room);
            /* 关掉目录以后再清理，不能让第二次拿到头一次删文件的通知。 */
            BOOL first = FALSE, second = FALSE;
            BOOL ok = (!warm || one(dir, 64, L"ab", &first)) && one(dir, room, L"one.txt", &second);
            puts("");
            CloseHandle(dir);
            if (first && !DeleteFileW(L"ab")) ok = FALSE;
            if (second && !DeleteFileW(L"one.txt")) ok = FALSE;
            if (!ok) return 2;
        }
    }
    return SetCurrentDirectoryW(L"..") && RemoveDirectoryW(path) ? 0 : 2;
}
