// SPDX-License-Identifier: MIT
// 据 q_event.h、q_close.h、console.c、q_adapters.c、net.c、notconn.c、httpd.c。
// 默认只问事件和标准端。各组独立运行，不注册网址、不连接、不输出主机名和接口地址。
#define _WIN32_WINNT 0x0a00
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <iphlpapi.h>
#include <http.h>
#include <stdio.h>
#include <string.h>

static int events(void)
{
    typedef LONG (NTAPI *Close)(HANDLE);
    union { FARPROC p; Close call; } close;
    close.p = GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtClose");
    if (!close.p) return 2;
    int failed = 0;
    for (int manual = 0; manual <= 1; ++manual) {
        HANDLE h = CreateEventW(NULL, manual, FALSE, NULL);
        if (!h || !SetEvent(h)) return 2;
        DWORD first = WaitForSingleObject(h, 0);
        DWORD second = WaitForSingleObject(h, 0);
        LONG a = close.call(h);
        LONG b = close.call(h);
        printf("event %d %lx %lx %08lx %08lx\n", manual, first, second, (ULONG)a, (ULONG)b);
        failed |= first || second != (manual ? WAIT_OBJECT_0 : WAIT_TIMEOUT) || a || (ULONG)b != 0xc0000008;
    }
    for (int i = 0; i < 2; ++i) {
        HANDLE h = GetStdHandle(i ? STD_OUTPUT_HANDLE : STD_INPUT_HANDLE);
        DWORD type = GetFileType(h), mode = 0;
        BOOL ok = GetConsoleMode(h, &mode);
        DWORD e = ok ? 0 : GetLastError();
        printf("std %d type=%lu ok=%d mode=%lx error=%lu\n", i, type, !!ok, mode, e);
    }
    return failed;
}

static int net(void)
{
    WSADATA ws;
    if (WSAStartup(MAKEWORD(2, 2), &ws)) return 2;
    for (int i = 0; i < 2; ++i) {
        NET_LUID id;
        id.Value = ~(ULONG64)0;
        DWORD e = ConvertInterfaceIndexToLuid(i ? 0x7ffffff0 : 0, &id);
        printf("index %d %lu kept=%d zero=%d\n", i, e, id.Value == ~(ULONG64)0, !id.Value);
    }
    char name[512] = {0};
    int r = gethostname(name, sizeof name - 1);
    int error = r ? WSAGetLastError() : 0;
    printf("name %d %d\n", r, error);
    if (!r) {
        int n = (int)strlen(name);
        for (int i = 0; i <= 1; ++i) {
            char out[513];
            memset(out, 77, sizeof out);
            r = gethostname(out, n + i);
            error = r ? WSAGetLastError() : 0;
            printf("room %d %d %d same=%d tail=%d\n", i, r, error,
                   !r && !memcmp(name, out, n + 1), out[n + i] == 77);
        }
    }
    SOCKET s = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (s == INVALID_SOCKET) { WSACleanup(); return 2; }
    u_long nonblock = 1;
    if (ioctlsocket(s, FIONBIO, &nonblock)) { closesocket(s); WSACleanup(); return 2; }
    for (int i = 0; i < 2; ++i) {
        char c;
        r = recv(s, &c, 1, 0);
        error = r == SOCKET_ERROR ? WSAGetLastError() : 0;
        printf("recv %d %d %d\n", i, r, error);
        if (!i && closesocket(s)) { WSACleanup(); return 2; }
    }
    WSACleanup();
    return 0;
}

static int queue(void)
{
    HTTPAPI_VERSION v = {2, 0};
    HANDLE h = NULL;
    ULONG r = HttpInitialize(v, HTTP_INITIALIZE_SERVER, NULL);
    if (r) { printf("init %lu\n", r); return 2; }
    r = HttpCreateRequestQueue(v, NULL, NULL, 0x100, &h);
    printf("bad-flags %lu\n", r);
    if (!r) HttpCloseRequestQueue(h);
    printf("bad-handle %lu\n", HttpCloseRequestQueue((HANDLE)(ULONG_PTR)0x1234));
    r = HttpCreateRequestQueue(v, NULL, NULL, 0, &h);
    if (r) { printf("open %lu\n", r); HttpTerminate(HTTP_INITIALIZE_SERVER, NULL); return 2; }
    // 可能尚未完成，空间和 OVERLAPPED 在进程结束前始终有效。
    static HTTP_REQUEST request;
    static OVERLAPPED o;
    o.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    if (!o.hEvent) return 2;
    r = HttpReceiveHttpRequest(h, HTTP_NULL_ID, 0, &request, sizeof request, NULL, &o);
    printf("receive %lu\n", r);
    if (r == ERROR_IO_PENDING) {
        for (int i = 0; i < 2; ++i) {
            SetLastError(777);
            BOOL ok = CancelIoEx(h, &o);
            DWORD e = ok ? 0 : GetLastError();
            printf("cancel %d %d %lu\n", i, !!ok, e);
        }
        DWORD wait = WaitForSingleObject(o.hEvent, 3000);
        printf("wait %lu\n", wait);
        if (wait != WAIT_OBJECT_0) return 2;
        DWORD bytes = 777;
        BOOL ok = GetOverlappedResult(h, &o, &bytes, FALSE);
        DWORD e = ok ? 0 : GetLastError();
        printf("done %d %lu %lu\n", !!ok, e, bytes);
    }
    CloseHandle(o.hEvent);
    printf("close %lu\n", HttpCloseRequestQueue(h));
    HttpTerminate(HTTP_INITIALIZE_SERVER, NULL);
    return 0;
}

static int names(void)
{
    // 在本次专用的空目录下建两个文件。若同名目录已存在就不动。
    if (!CreateDirectoryW(L"b126-names", NULL)) return 2;
    const WCHAR *files[] = {L"b126-names\\plain", L"b126-names\\d.txt"};
    int made = 0;
    for (; made < 2; ++made) {
        HANDLE f = CreateFileW(files[made], GENERIC_WRITE, 0, NULL, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, NULL);
        if (f == INVALID_HANDLE_VALUE) break;
        CloseHandle(f);
    }
    if (made == 2) {
        WIN32_FIND_DATAW item;
        HANDLE h = FindFirstFileW(L"b126-names\\*.*", &item);
        int plain = 0, dotted = 0;
        if (h != INVALID_HANDLE_VALUE) {
            do {
                plain += !wcscmp(item.cFileName, L"plain");
                dotted += !wcscmp(item.cFileName, L"d.txt");
            } while (FindNextFileW(h, &item));
        }
        DWORD e = GetLastError();
        printf("names %d %d %lu\n", plain, dotted, e);
        if (h != INVALID_HANDLE_VALUE) FindClose(h);
    }
    for (int i = 0; i < made; ++i) DeleteFileW(files[i]);
    return RemoveDirectoryW(L"b126-names") && made == 2 ? 0 : 2;
}

int main(int argc, char **argv)
{
    if (argc == 1) return events();
    if (!strcmp(argv[1], "net")) return net();
    if (!strcmp(argv[1], "queue")) return queue();
    if (!strcmp(argv[1], "names")) return names();
    return 2;
}
