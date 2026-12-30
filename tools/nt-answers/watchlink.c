/* SPDX-License-Identifier: MIT
 * B141②。依 ReadDirectoryChangesW、CreateHardLinkW、FILE_NOTIFY_INFORMATION。
 * 已有两个名字的文件再添一个。只听文件名和同时听属性、写入、大小时，各报哪几个名字？
 * 每次用新目录。保留重复项，竖线分隔每次完成，不把等不到和调用失败混在一起。 */
#define _WIN32_WINNT 0x0600
#include <windows.h>
#include <stdio.h>
#include <stddef.h>

#define OLD L"in\\old"
#define NEW L"in\\new"
static DWORD buf[1024];

static int observe(DWORD mask, BOOL deep, BOOL collision, BOOL remove_now)
{
    OVERLAPPED ov = {0};
    DWORD n, err, wait;
    int ok = 0;
    HANDLE dir = CreateFileW(L".", FILE_LIST_DIRECTORY, 7, NULL, OPEN_EXISTING,
                             FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, NULL);
    if (dir == INVALID_HANDLE_VALUE) return 0;
    ov.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!ov.hEvent) goto done;
    printf("WL/%lx_%d_%d_%d", mask, deep, collision, remove_now);
    for (int batch = 0; batch < 16; batch++) {
        ResetEvent(ov.hEvent);
        if (!ReadDirectoryChangesW(dir, buf, sizeof buf, deep, mask, NULL, &ov, NULL)) goto done;
        if (!batch) {
            BOOL made = CreateHardLinkW(collision ? L"other" : NEW, OLD, NULL);
            err = made ? 0 : GetLastError();
            printf(" link=%lu", err);
            if (made && remove_now && !DeleteFileW(NEW)) printf(" delete=%lu", GetLastError());
        }
        wait = WaitForSingleObject(ov.hEvent, batch ? 300 : 1500);
        if (wait != WAIT_OBJECT_0) {
            CancelIoEx(dir, &ov);
            if (!GetOverlappedResult(dir, &ov, &n, TRUE)) {
                if (wait == WAIT_TIMEOUT && GetLastError() == ERROR_OPERATION_ABORTED) {
                    printf(" quiet");
                    ok = 1;
                }
                goto done;
            }
        } else if (!GetOverlappedResult(dir, &ov, &n, TRUE)) goto done;
        printf(" |");
        if (!n || n > sizeof buf) goto done;
        for (DWORD pos = 0; ; ) {
            FILE_NOTIFY_INFORMATION *f = (void *)((BYTE *)buf + pos);
            size_t head = offsetof(FILE_NOTIFY_INFORMATION, FileName);
            if (n - pos < head || f->FileNameLength > n - pos - head || f->FileNameLength % 2) goto done;
            printf(" %lu:%.*ls", f->Action, (int)(f->FileNameLength / 2), f->FileName);
            if (!f->NextEntryOffset) break;
            if (f->NextEntryOffset < head + f->FileNameLength || f->NextEntryOffset >= n - pos ||
                f->NextEntryOffset % 4) goto done;
            pos += f->NextEntryOffset;
        }
    }
done:
    if (!ok) printf(" incomplete");
    puts("");
    if (ov.hEvent) CloseHandle(ov.hEvent);
    CloseHandle(dir);
    return ok;
}

int main(void)
{
    static const struct { DWORD mask; BOOL deep, collision, remove_now; } cases[] = {
        {1, TRUE, FALSE, FALSE}, {1, FALSE, FALSE, FALSE}, {1, TRUE, TRUE, FALSE},
        {1, TRUE, FALSE, TRUE}, {0x1f, TRUE, FALSE, FALSE}, {0x1f, TRUE, FALSE, TRUE}
    };
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        WCHAR root[48];
        swprintf(root, 48, L"watchlink-%lu-%u", GetCurrentProcessId(), i);
        if (!CreateDirectoryW(root, NULL) || !SetCurrentDirectoryW(root) || !CreateDirectoryW(L"in", NULL)) return 1;
        HANDLE h = CreateFileW(OLD, GENERIC_WRITE, 7, NULL, CREATE_NEW, 0, NULL);
        if (h == INVALID_HANDLE_VALUE || !CloseHandle(h) || !CreateHardLinkW(L"other", OLD, NULL)) return 1;
        int ok = observe(cases[i].mask, cases[i].deep, cases[i].collision, cases[i].remove_now);
        if (!DeleteFileW(NEW) && GetLastError() != ERROR_FILE_NOT_FOUND) return 1;
        if (!DeleteFileW(L"other") || !DeleteFileW(OLD) || !RemoveDirectoryW(L"in") ||
            !SetCurrentDirectoryW(L"..") || !RemoveDirectoryW(root) || !ok) return 1;
    }
    puts("END");
    return 0;
}
