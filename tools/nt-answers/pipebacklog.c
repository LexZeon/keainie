/* SPDX-License-Identifier: MIT
 * 接 pipes.c 的 full_waits、big_cancel_peek。前一笔还有剩余，后一笔也来排队，
 * 取消中间一笔时读端还看见多少？只在本进程建管道。 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#include <string.h>

static char data[3][4000];
static OVERLAPPED writes[3];

static int run(int third, DWORD take)
{
    WCHAR name[96];
    swprintf(name, 96, L"\\\\.\\pipe\\pipebacklog-%lu-%d-%lu", GetCurrentProcessId(), third, take);
    HANDLE s = CreateNamedPipeW(name, PIPE_ACCESS_OUTBOUND | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                                PIPE_TYPE_BYTE, 1, 4096, 4096, 0, NULL);
    if (s == INVALID_HANDLE_VALUE) return 1;
    HANDLE c = CreateFileW(name, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    int ret = 1;
    char buf[12000];
    DWORD n = 0, count = 2 + third, before, after;
    memset(writes, 0, sizeof writes);
    if (c == INVALID_HANDLE_VALUE) goto done;
    printf("Mix/%d_%lu", third, take);
    for (DWORD i = 0; i < count; ++i) {
        memset(data[i], 'a' + i, sizeof data[i]);
        writes[i].hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
        if (!writes[i].hEvent) goto done;
        BOOL ok = WriteFile(s, data[i], sizeof data[i], &n, &writes[i]);
        DWORD e = ok ? 0 : GetLastError();
        printf(" start%lu=%lu", i, e);
        if (!ok && e != ERROR_IO_PENDING) goto done;
    }
    if (take && (!ReadFile(c, buf, take, &n, NULL) || n != take)) goto done;
    if (!PeekNamedPipe(c, NULL, 0, NULL, &before, NULL)) goto done;
    BOOL ok = CancelIoEx(s, &writes[1]);
    DWORD error = ok ? 0 : GetLastError();
    DWORD wait = WaitForSingleObject(writes[1].hEvent, 500);
    if (!PeekNamedPipe(c, NULL, 0, NULL, &after, NULL)) goto done;
    printf(" before=%lu cancel=%lu wait=%lu after=%lu", before, error, wait, after);
    for (int round = 0; round < 3; ++round) {
        DWORD available, a = 0, b = 0, d = 0;
        if (third) WaitForSingleObject(writes[2].hEvent, 100);
        if (!PeekNamedPipe(c, NULL, 0, NULL, &available, NULL)) goto done;
        if (!available) break;
        if (available > sizeof buf || !ReadFile(c, buf, available, &n, NULL)) goto done;
        for (DWORD i = 0; i < n; ++i) {
            a += buf[i] == 'a';
            b += buf[i] == 'b';
            d += buf[i] == 'c';
        }
        printf(" read=%lu/%lu/%lu", a, b, d);
    }
    for (DWORD i = 0; i < count; ++i) {
        n = 0;
        ok = GetOverlappedResult(s, &writes[i], &n, FALSE);
        error = ok ? 0 : GetLastError();
        printf(" end%lu=%lu/%lu", i, error, n);
    }
    ret = 0;
done:
    putchar('\n');
    CancelIoEx(s, NULL);
    if (c != INVALID_HANDLE_VALUE) CloseHandle(c);
    for (DWORD i = 0; i < count; ++i) {
        if (!writes[i].hEvent) continue;
        if (WaitForSingleObject(writes[i].hEvent, 1000) != WAIT_OBJECT_0) ret = 1;
        CloseHandle(writes[i].hEvent);
    }
    CloseHandle(s);
    return ret;
}

int main(void)
{
    for (int third = 0; third < 2; ++third)
        if (run(third, 0) || run(third, 1000) || run(third, 4000)) return 1;
    return 0;
}
