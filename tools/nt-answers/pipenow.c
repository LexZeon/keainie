/* SPDX-License-Identifier: MIT
 * 接 pipewait.c 的 nowait_room、nowait_message 和 nowait_reader。文档「Named Pipe Type, Read, and Wait Modes」
 * 没说配额为零、两条消息合起来超配额、读队里已有请求时实际写入多少。只用自己建的一对管道。
 * 两种位数都编，不另加库。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>

static DWORD put(HANDLE h, DWORD n)
{
    static BYTE data[8192];
    DWORD wrote = 0;
    return WriteFile(h, data, n, &wrote, NULL) ? wrote : 100000 + GetLastError();
}

static int ask(unsigned seq, DWORD kind, DWORD quota, DWORD first, DWORD second, int waiting)
{
    WCHAR path[96];
    swprintf(path, 96, L"\\\\.\\pipe\\KeainieNow%08lx_%u", GetCurrentProcessId(), seq);
    HANDLE server = CreateNamedPipeW(path, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                                     kind, 1, quota, quota, 100, NULL);
    if (server == INVALID_HANDLE_VALUE) return 1;
    HANDLE client = CreateFileW(path, GENERIC_WRITE | FILE_WRITE_ATTRIBUTES, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (client == INVALID_HANDLE_VALUE) { CloseHandle(server); return 2; }
    DWORD mode = PIPE_NOWAIT, got = 0, available = 0, left = 0;
    OVERLAPPED o = {0};
    BYTE data[1000];
    int result = 0;
    if (!SetNamedPipeHandleState(client, &mode, NULL, NULL)) { result = 3; goto done; }
    if (waiting) {
        o.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
        if (!o.hEvent) { result = 4; goto done; }
        if (ReadFile(server, data, sizeof data, NULL, &o) || GetLastError() != ERROR_IO_PENDING) {
            result = 5;
            goto done;
        }
    }
    DWORD a = put(client, first);
    DWORD b = second ? put(client, second) : 0;
    DWORD status = 0;
    if (waiting) {
        if (WaitForSingleObject(o.hEvent, 300) != WAIT_OBJECT_0) CancelIoEx(server, &o);
        if (!GetOverlappedResult(server, &o, &got, TRUE)) status = GetLastError();
    }
    if (!PeekNamedPipe(server, NULL, 0, NULL, &available, &left)) { result = 6; goto done; }
    printf("%s_%lu_%lu_%lu_%d\t%lu %lu read=%lu err=%lu available=%lu left=%lu\n",
           kind ? "message" : "byte", quota, first, second, waiting, a, b, got, status, available, left);
done:
    if (o.hEvent) CloseHandle(o.hEvent);
    CloseHandle(client);
    CloseHandle(server);
    return result;
}

int main(void)
{
    unsigned seq = 0;
    for (int message = 0; message < 2; ++message) {
        DWORD type = message ? PIPE_TYPE_MESSAGE : PIPE_TYPE_BYTE;
        int e = ask(++seq, type, 0, 1, 4096, 0);
        if (e) return e;
        for (DWORD n = 4095; n <= 4097; ++n) {
            e = ask(++seq, type, 4096, 100, n - 100, 0);
            if (e) return e;
            e = ask(++seq, type, 4096, 1000 + n, 0, 1);
            if (e) return e;
        }
    }
    return 0;
}
