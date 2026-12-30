/* SPDX-License-Identifier: MIT
 * 接 pipewait.c 的 peek_other 和 flush_disconnect_sync。另一柄等在后面时，撤前一笔、
 * 撤后一笔、读空或关对端各会怎样？只用本进程的两个工作线程和一条本地管道。 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>

typedef struct {
    HANDLE pipe;
    char how;
    DWORD error, count;
} Job;

static DWORD WINAPI work(void *arg)
{
    Job *j = arg;
    char data[8];
    BOOL ok;
    switch (j->how) {
    case 'r': ok = ReadFile(j->pipe, data, sizeof data, &j->count, NULL); break;
    case 'p': ok = PeekNamedPipe(j->pipe, NULL, 0, NULL, &j->count, NULL); break;
    case 'f': ok = FlushFileBuffers(j->pipe); break;
    default: ok = DisconnectNamedPipe(j->pipe); break;
    }
    j->error = ok ? 0 : GetLastError();
    return 0;
}

static int run(int flush, int cancel)
{
    WCHAR name[96];
    swprintf(name, 96, L"\\\\.\\pipe\\pipeorder-%lu-%d-%d", GetCurrentProcessId(), flush, cancel);
    HANDLE s = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                                PIPE_TYPE_BYTE, 1, 4096, 4096, 0, NULL);
    if (s == INVALID_HANDLE_VALUE) return 1;
    HANDLE c = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    HANDLE other, self = GetCurrentProcess();
    if (c == INVALID_HANDLE_VALUE || !DuplicateHandle(self, s, self, &other, 0, FALSE, DUPLICATE_SAME_ACCESS)) return 2;
    DWORD n = 0, err = 0;
    if (flush && (!WriteFile(s, "ab", 2, &n, NULL) || n != 2)) return 3;
    Job a = {s, flush ? 'f' : 'r', 0, 0}, b = {other, flush ? 'd' : 'p', 0, 0};
    HANDLE first = CreateThread(NULL, 0, work, &a, 0, NULL);
    if (!first) return 4;
    DWORD one = WaitForSingleObject(first, 150);
    HANDLE second = CreateThread(NULL, 0, work, &b, 0, NULL);
    if (!second) ExitProcess(5);
    DWORD two = WaitForSingleObject(second, 150);
    if (cancel == 1 || cancel == 2) {
        if (!CancelSynchronousIo(cancel == 1 ? first : second)) err = GetLastError();
    } else if (cancel == 3 && !CancelIoEx(s, NULL)) err = GetLastError();
    DWORD before = WaitForSingleObject(second, 150);
    char data[8];
    n = 0;
    DWORD peer = 0;
    if (flush) {
        if (!ReadFile(c, data, sizeof data, &n, NULL)) peer = GetLastError();
    } else if (!WriteFile(c, "ab", 2, &n, NULL)) peer = GetLastError();
    HANDLE threads[] = {first, second};
    if (WaitForMultipleObjects(2, threads, TRUE, 2000) != WAIT_OBJECT_0) ExitProcess(6);
    printf("Order/%c%c%d\tbefore=%lu,%lu cancel=%lu then=%lu peer=%lu,%lu a=%lu,%lu b=%lu,%lu\n",
           a.how, b.how, cancel, one, two, err, before, peer, n, a.error, a.count, b.error, b.count);
    CloseHandle(first);
    CloseHandle(second);
    CloseHandle(other);
    CloseHandle(s);
    CloseHandle(c);
    return 0;
}

int main(void)
{
    for (int flush = 0; flush < 2; flush++) {
        for (int cancel = 0; cancel < 4; cancel++) {
            int result = run(flush, cancel);
            if (result) ExitProcess(result);
        }
    }
    return 0;
}
