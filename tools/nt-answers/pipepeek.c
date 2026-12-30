/* SPDX-License-Identifier: MIT
 * 接 Server 2025 Pipes/raw_peek_*。NtFsControlFile 带事件和完成端口时，调用返回什么，
 * 状态块写什么，通知几次？另问异步字节管道。用 Win32 复查内容，只开同进程的一对。 */
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { ULONG_PTR status, info; } Io;
static LONG (NTAPI *control)(HANDLE, HANDLE, void *, void *, Io *, ULONG, void *, ULONG, void *, ULONG);

static int run(int message, DWORD room, int notify)
{
    WCHAR name[100];
    swprintf(name, 100, L"\\\\.\\pipe\\peek-%lu-%d-%lu-%d", GetCurrentProcessId(), message, room, notify);
    HANDLE s = CreateNamedPipeW(name, PIPE_ACCESS_OUTBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                                message ? PIPE_TYPE_MESSAGE : PIPE_TYPE_BYTE, 1, 4096, 4096, 0, NULL);
    if (s == INVALID_HANDLE_VALUE) return 1;
    HANDLE c = CreateFileW(name, GENERIC_READ, 0, NULL, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, NULL);
    HANDLE event = NULL, port = NULL;
    OVERLAPPED marker = {0}, *packet = NULL;
    ULONG_PTR key = 0;
    DWORD n = 0, bytes = 0, err = 0, left = 0, all = 0;
    char data[8] = {0};
    Io io = {0x55, 0x77};
    struct { DWORD state, all, count, length; BYTE data[8]; } b;
    memset(&b, 0xcc, sizeof b);
    if (c == INVALID_HANDLE_VALUE || !WriteFile(s, "ghijk", 5, &n, NULL) || n != 5) return 2;
    if (notify) {
        event = CreateEventW(NULL, TRUE, FALSE, NULL);
        port = CreateIoCompletionPort(c, NULL, 13, 0);
        if (!event || !port) return 3;
    }
    LONG st = control(c, event, NULL, notify ? &marker : NULL, &io, 0x11400c, NULL, 0, &b, 16 + room);
    DWORD immediate = (DWORD)io.status;
    DWORD wait = WaitForSingleObject(notify ? event : c, st == 0x103 ? 2000 : 0);
    if (st == 0x103 && wait != WAIT_OBJECT_0) ExitProcess(4);
    printf("Peek/%c%lu%d\tret=%lx now=%lx wait=%lu final=%lx,%lu header=%lu,%lu,%lu,%lu next=%02x",
           message ? 'm' : 'b', room, notify, (ULONG)st, immediate, wait, (DWORD)io.status, (DWORD)io.info,
           b.state, b.all, b.count, b.length, b.data[room]);
    if (notify) {
        if (!GetQueuedCompletionStatus(port, &bytes, &key, &packet, 200)) err = GetLastError();
        printf(" packet=%lu,%lu,%lu,%d", err, bytes, (DWORD)key, packet == &marker);
    }
    BOOL ok = PeekNamedPipe(c, data, 3, &n, &all, &left);
    printf(" win=%d,%lu,%lu,%lu,%.3s", ok, n, all, left, data);
    if (notify) {
        packet = NULL;
        BOOL extra = GetQueuedCompletionStatus(port, &bytes, &key, &packet, 0);
        printf(" extra=%lu", extra ? 0 : GetLastError());
        CloseHandle(port);
        CloseHandle(event);
    }
    puts("");
    CloseHandle(c);
    CloseHandle(s);
    return 0;
}

int main(void)
{
    FARPROC proc = GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtFsControlFile");
    if (!proc) return 5;
    memcpy(&control, &proc, sizeof control);
    for (int msg = 1; msg >= 0; --msg) {
        for (int notify = 0; notify < 2; ++notify) {
            for (DWORD room = 0; room <= 6; room += 3) {
                int err = run(msg, room, notify);
                if (err) return err;
            }
        }
    }
    return 0;
}
