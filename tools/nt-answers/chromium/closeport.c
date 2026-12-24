/* SPDX-License-Identifier: MIT
 * 带着没做完的请求关句柄，绑着的完成端口收不收得到（文档「ReadDirectoryChangesW」「CreateIoCompletionPort」「CancelIoEx」没说关掉时怎样）：
 * 盯着文件夹、读管道、等人来连。libuv（Node、Electron）收尾时先关句柄，再等每一笔都回到端口，少一笔就永远不退。
 * 每行一个答案：CP/<题>\t<端口收到的：成不成 几个字节 键 是不是这一笔 错误码 OVERLAPPED 里的状态>，再收一次看有没有多的。
 * 库： */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
#define ANS(name, ...) do { printf("CP/%s\t", name); printf(__VA_ARGS__); printf("\n"); fflush(stdout); } while (0)
static WCHAR root[MAX_PATH]; static DWORD room[1024]; static OVERLAPPED o, o2;
static const char *got(HANDLE port, DWORD ms)
{
    static char b[8][120]; static int n; char *t = b[n = (n + 1) & 7]; DWORD bytes = 77; ULONG_PTR key = 77; OVERLAPPED *p = (OVERLAPPED *)77; SetLastError(0);
    BOOL ok = GetQueuedCompletionStatus(port, &bytes, &key, &p, ms); DWORD e = GetLastError();
    if (!p || p == (OVERLAPPED *)77) sprintf(t, "none e=%lu", e); else sprintf(t, "%d %lu key=%lu %s e=%lu st=%lx", ok, bytes, (unsigned long)key, p == &o ? "first" : p == &o2 ? "second" : "other", ok ? 0 : e, (DWORD)p->Internal); return t;
}
static HANDLE folder(void) { return CreateFileW(root, FILE_LIST_DIRECTORY, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, NULL); }
static BOOL ask(HANDLE h, OVERLAPPED *at) { memset(at, 0, sizeof *at); return ReadDirectoryChangesW(h, room, sizeof room, FALSE, FILE_NOTIFY_CHANGE_FILE_NAME, NULL, at, NULL); }
int main(void)
{
    HANDLE h, h2, port, w; DWORD r; char buffer[16]; WCHAR name[] = L"\\\\.\\pipe\\cp_probe"; int i;
    GetTempPathW(MAX_PATH - 20, root); lstrcatW(root, L"cp_probe"); CreateDirectoryW(root, NULL);
    h = folder(); port = CreateIoCompletionPort(h, NULL, 5, 0); r = ask(h, &o); ANS("watch_waiting", "%lu %s", r, got(port, 100)); CloseHandle(h); ANS("watch_close", "%s", got(port, 1000)); ANS("watch_close_more", "%s", got(port, 100)); CloseHandle(port);
    h = folder(); port = CreateIoCompletionPort(h, NULL, 5, 0); ask(h, &o); ask(h, &o2); CloseHandle(h); { const char *a = got(port, 1000), *b = got(port, 1000); ANS("watch_two_close", "%s | %s", a, b); } CloseHandle(port);
    h = folder(); port = CreateIoCompletionPort(h, NULL, 5, 0); ask(h, &o); DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &h2, 0, FALSE, DUPLICATE_SAME_ACCESS); CloseHandle(h); ANS("watch_close_one_of_two", "%s", got(port, 200)); CloseHandle(h2); ANS("watch_close_last", "%s", got(port, 1000)); CloseHandle(port);
    h = folder(); port = CreateIoCompletionPort(h, NULL, 5, 0); ask(h, &o); r = CancelIoEx(h, &o); ANS("watch_cancel", "%lu %s", r, got(port, 1000)); CloseHandle(h); ANS("watch_cancel_close", "%s", got(port, 200)); CloseHandle(port);
    h = folder(); port = CreateIoCompletionPort(h, NULL, 5, 0); SetFileCompletionNotificationModes(h, FILE_SKIP_COMPLETION_PORT_ON_SUCCESS | FILE_SKIP_SET_EVENT_ON_HANDLE); ask(h, &o); CloseHandle(h); ANS("watch_skip_close", "%s", got(port, 1000)); CloseHandle(port);
    h = folder(); port = CreateIoCompletionPort(h, NULL, 5, 0); memset(&o, 0, sizeof o); o.hEvent = (HANDLE)((ULONG_PTR)(w = CreateEventW(NULL, TRUE, FALSE, NULL)) | 1);
    ReadDirectoryChangesW(h, room, sizeof room, FALSE, FILE_NOTIFY_CHANGE_FILE_NAME, NULL, &o, NULL); CloseHandle(h); r = WaitForSingleObject(w, 1000); ANS("watch_low_bit_close", "event=%lu %s", r, got(port, 200)); CloseHandle(port); CloseHandle(w);
    h = folder(); port = CreateIoCompletionPort(h, NULL, 5, 0); ask(h, &o); RemoveDirectoryW(root); ANS("watch_folder_gone", "%s", got(port, 500)); CloseHandle(h); ANS("watch_folder_gone_close", "%s", got(port, 500)); CloseHandle(port); CreateDirectoryW(root, NULL);
    for (i = 0; i < 2; i++) { /* 管道：等人来连、读着 */
        h = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 64, 64, 0, NULL); port = CreateIoCompletionPort(h, NULL, 6, 0); w = INVALID_HANDLE_VALUE; memset(&o, 0, sizeof o);
        if (i) { w = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); ReadFile(h, buffer, 8, NULL, &o); } else ConnectNamedPipe(h, &o);
        CloseHandle(h); { const char *a = got(port, 1000), *b = got(port, 100); ANS(i ? "pipe_read_close" : "pipe_listen_close", "%s | %s", a, b); } CloseHandle(port); if (w != INVALID_HANDLE_VALUE) CloseHandle(w);
    }
    h = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, PIPE_TYPE_BYTE, 1, 64, 64, 0, NULL); w = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, NULL); port = CreateIoCompletionPort(w, NULL, 7, 0);
    memset(&o, 0, sizeof o); ReadFile(w, buffer, 8, NULL, &o); CloseHandle(w); ANS("client_read_close", "%s", got(port, 1000)); CloseHandle(port);
    w = CreateFileW(name, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL); (void)w; CloseHandle(h); RemoveDirectoryW(root);
    return 0;
}
