// SPDX-License-Identifier: MIT
// 据 ReadDirectoryChangesW、CreateHardLinkW、FILE_NOTIFY_INFORMATION。合并两份
// watchlink，第二个和第三个名字用同一种记录法。只印动作和固定代号，保留重复与分批。
#define _WIN32_WINNT 0x0600
#include <windows.h>
#include <stddef.h>
#include <stdio.h>

static const WCHAR *const names[] = {L"in", L"in\\old", L"in\\new", L"other"};

static char label(const FILE_NOTIFY_INFORMATION *f)
{
    for (unsigned i = 0; i < 4; ++i)
        if (f->FileNameLength == wcslen(names[i]) * sizeof(WCHAR) &&
            !memcmp(f->FileName, names[i], f->FileNameLength)) return "DONH"[i];
    return '?';
}

static int observe(DWORD mask, BOOL deep, BOOL collision, BOOL drop)
{
    OVERLAPPED ov = {0};
    DWORD buf[1024], n;
    int ok = 0;
    HANDLE dir = CreateFileW(L".", FILE_LIST_DIRECTORY, 7, NULL, OPEN_EXISTING,
                             FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, NULL);
    if (dir == INVALID_HANDLE_VALUE) return 0;
    ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!ov.hEvent) goto done;
    for (int batch = 0; batch < 16; ++batch) {
        ResetEvent(ov.hEvent);
        if (!ReadDirectoryChangesW(dir, buf, sizeof buf, deep, mask, NULL, &ov, NULL)) goto done;
        if (!batch) {
            BOOL made = CreateHardLinkW(names[collision ? 3 : 2], names[1], NULL);
            DWORD err = made ? 0 : GetLastError();
            printf(" link=%lu", err);
            if (made && drop && !DeleteFileW(names[2])) printf(" delete=%lu", GetLastError());
        }
        DWORD wait = WaitForSingleObject(ov.hEvent, batch ? 300 : 1500);
        if (wait != WAIT_OBJECT_0) CancelIoEx(dir, &ov);
        if (!GetOverlappedResult(dir, &ov, &n, TRUE)) {
            ok = wait == WAIT_TIMEOUT && GetLastError() == ERROR_OPERATION_ABORTED;
            goto done;
        }
        printf(" |");
        if (!n || n > sizeof buf) goto done;
        for (DWORD pos = 0; ; ) {
            FILE_NOTIFY_INFORMATION *f = (void *)((BYTE *)buf + pos);
            size_t head = offsetof(FILE_NOTIFY_INFORMATION, FileName);
            if (n - pos < head || f->FileNameLength > n - pos - head || f->FileNameLength % 2) goto done;
            printf(" %lu:%c", f->Action, label(f));
            if (!f->NextEntryOffset) break;
            if (f->NextEntryOffset < head + f->FileNameLength || f->NextEntryOffset >= n - pos ||
                f->NextEntryOffset % 4) goto done;
            pos += f->NextEntryOffset;
        }
    }
done:
    if (ov.hEvent) CloseHandle(ov.hEvent);
    CloseHandle(dir);
    return ok;
}

int main(void)
{
    static const struct { DWORD mask; BOOL deep, collision, drop; } cases[] = {
        {1,1,0,0}, {1,0,0,0}, {1,1,0,1}, {0x15,1,0,0},
        {1,1,0,0}, {1,0,0,0}, {1,1,1,0}, {1,1,0,1}, {0x1f,1,0,0}, {0x1f,1,0,1}
    };
    if (!CreateDirectoryW(L"ask-watch", NULL) || !SetCurrentDirectoryW(L"ask-watch")) return 1;
    int failed = 0;
    for (unsigned i = 0; i < 10; i++) {
        if (!CreateDirectoryW(names[0], NULL)) return 1;
        HANDLE h = CreateFileW(names[1], GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
        if (h == INVALID_HANDLE_VALUE || !CloseHandle(h)) return 1;
        if (i >= 4 && !CreateHardLinkW(names[3], names[1], NULL)) return 1;
        printf("Watch/%u", i);
        int ok = observe(cases[i].mask, cases[i].deep, cases[i].collision, cases[i].drop);
        puts(ok ? " quiet" : " incomplete");
        if (!ok) failed = 1;
        if (!DeleteFileW(names[2]) && GetLastError() != ERROR_FILE_NOT_FOUND) return 1;
        if (i >= 4 && !DeleteFileW(names[3])) return 1;
        if (!DeleteFileW(names[1]) || !RemoveDirectoryW(names[0])) return 1;
    }
    if (!SetCurrentDirectoryW(L"..") || !RemoveDirectoryW(L"ask-watch")) return 1;
    return failed;
}
