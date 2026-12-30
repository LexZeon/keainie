/* SPDX-License-Identifier: MIT
 * 文档「CreateHardLinkW」「ReadDirectoryChangesW」「FILE_NOTIFY_INFORMATION」。
 * 盯以前就在子文件夹里的文件，给它添名字。只听名字、再听属性，原名和新名各报什么？
 * 一条也不合并。每次只在新建的空文件夹里做。库：没有。 */
#define _WIN32_WINNT 0x0600
#include <windows.h>
#include <stddef.h>
#include <stdio.h>

static BOOL collect(HANDLE dir, DWORD filter, BOOL deep, BOOL brief)
{
    OVERLAPPED ov = {0};
    DWORD buf[1024], n, wait;
    BOOL ok = FALSE, made = FALSE;
    ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!ov.hEvent) return FALSE;
    printf("WL/%lx tree=%d brief=%d", filter, deep, brief);
    for (int round = 0; round < 16; ++round) {
        ResetEvent(ov.hEvent);
        if (!ReadDirectoryChangesW(dir, buf, sizeof buf, deep, filter, NULL, &ov, NULL)) {
            printf(" watch=%lu", GetLastError());
            break;
        }
        if (!round) {
            made = CreateHardLinkW(L"sub\\second", L"sub\\first", NULL);
            if (!made) printf(" link=%lu", GetLastError());
            if (made && brief && !DeleteFileW(L"sub\\second")) {
                printf(" delete=%lu", GetLastError());
                made = FALSE;
            }
        }
        wait = WaitForSingleObject(ov.hEvent, round ? 250 : 1200);
        if (wait != WAIT_OBJECT_0) {
            CancelIoEx(dir, &ov);
            if (!GetOverlappedResult(dir, &ov, &n, TRUE)) {
                ok = made && wait == WAIT_TIMEOUT && GetLastError() == ERROR_OPERATION_ABORTED;
                break;
            }
        } else if (!GetOverlappedResult(dir, &ov, &n, FALSE)) {
            printf(" result=%lu", GetLastError());
            break;
        }
        if (!n || n > sizeof buf) break;
        const DWORD header = offsetof(FILE_NOTIFY_INFORMATION, FileName);
        for (DWORD pos = 0; ; ) {
            if (n - pos < header) goto done;
            const FILE_NOTIFY_INFORMATION *f = (const void *)((BYTE *)buf + pos);
            if ((f->FileNameLength & 1) || f->FileNameLength > n - pos - header) goto done;
            printf(" %lu:%.*ls", f->Action, (int)(f->FileNameLength / 2), f->FileName);
            if (!f->NextEntryOffset) break;
            if ((f->NextEntryOffset & 3) || f->NextEntryOffset > n - pos) goto done;
            pos += f->NextEntryOffset;
        }
    }
done:
    CloseHandle(ov.hEvent);
    puts(ok ? " end" : " incomplete");
    return ok;
}

int main(void)
{
    WCHAR root[64];
    int failed = 0;
    swprintf(root, 64, L"watchlink-%lu", GetCurrentProcessId());
    if (!CreateDirectoryW(root, NULL) || !SetCurrentDirectoryW(root) || !CreateDirectoryW(L"sub", NULL)) return 2;
    HANDLE file = CreateFileW(L"sub\\first", GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return 2;
    CloseHandle(file);
    const DWORD names = FILE_NOTIFY_CHANGE_FILE_NAME;
    for (int i = 0; i < 4; ++i) {
        HANDLE dir = CreateFileW(L".", FILE_LIST_DIRECTORY, 7, NULL, OPEN_EXISTING,
                                 FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, NULL);
        if (dir == INVALID_HANDLE_VALUE) return 2;
        DWORD filter = i == 3 ? names | FILE_NOTIFY_CHANGE_ATTRIBUTES | FILE_NOTIFY_CHANGE_LAST_WRITE : names;
        if (!collect(dir, filter, i != 1, i == 2)) failed = 1;
        CloseHandle(dir);
        if (!DeleteFileW(L"sub\\second") && GetLastError() != ERROR_FILE_NOT_FOUND) failed = 1;
    }
    if (!DeleteFileW(L"sub\\first") || !RemoveDirectoryW(L"sub") ||
        !SetCurrentDirectoryW(L"..") || !RemoveDirectoryW(root)) return 2;
    return failed;
}
