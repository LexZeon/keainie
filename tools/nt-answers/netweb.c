/* SPDX-License-Identifier: MIT
 * 文档 WinHttpSetTimeouts、WinHTTP Option Flags、WINHTTP_STATUS_CALLBACK。
 * 不带参数只问选项。带端口时只访问同机 net-loop.py 的回环服务。链接 winhttp。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winhttp.h>
#include <stdio.h>

static DWORD failure;
static void CALLBACK status(HINTERNET h, DWORD_PTR ctx, DWORD code, void *data, DWORD n)
{
    if (code == WINHTTP_CALLBACK_STATUS_SECURE_FAILURE && n == sizeof(DWORD)) failure = *(DWORD *)data;
}

static void one(HINTERNET conn, const WCHAR *path, DWORD mode, BOOL tls)
{
    BOOL post = !wcscmp(path, L"/303");
    HINTERNET r = WinHttpOpenRequest(conn, post ? L"POST" : L"GET", path, NULL, NULL, NULL, tls ? WINHTTP_FLAG_SECURE : 0);
    DWORD n = sizeof(DWORD), code = 0, avail = 0, used = 0, e = 0;
    char data[128] = {0};
    BOOL ok;
    failure = 0;
    if (!r) { printf("Open/%ls\te=%lu\n", path, GetLastError()); return; }
    ok = WinHttpSetOption(r, WINHTTP_OPTION_DECOMPRESSION, &mode, sizeof(mode));
    if (!ok) printf("Set/%ls\te=%lu\n", path, GetLastError());
    if (!wcscmp(path, L"/limit")) {
        DWORD max = 1;
        WinHttpSetOption(r, WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS, &max, sizeof(max));
    }
    if (!wcscmp(path, L"/never")) {
        DWORD policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        WinHttpSetOption(r, WINHTTP_OPTION_REDIRECT_POLICY, &policy, sizeof(policy));
    }
    if (!wcscmp(path, L"/slow") || !wcscmp(path, L"/body")) WinHttpSetTimeouts(r, 0, 2000, 2000, 150);
    if (!WinHttpSendRequest(r, NULL, 0, NULL, 0, 0, 0) || !WinHttpReceiveResponse(r, NULL) ||
        !WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, NULL, &code, &n, NULL))
        e = GetLastError();
    while (!e && used < sizeof(data)) {
        if (!WinHttpQueryDataAvailable(r, &avail)) { e = GetLastError(); break; }
        if (!avail) break;
        if (!WinHttpReadData(r, data + used, min(sizeof(data) - used, min(3, avail)), &n)) { e = GetLastError(); break; }
        if (!n) break;
        used += n;
    }
    printf("Web%ls\te=%lu status=%lu bytes=%lu match=%d secure=%lx\n", path, e, code, used,
           used == 11 && !memcmp(data, "hello world", 11), failure);
    WinHttpCloseHandle(r);
}

int main(int argc, char **argv)
{
    int port = argc > 1 ? atoi(argv[1]) : 0;
    HINTERNET s = WinHttpOpen(L"nt", WINHTTP_ACCESS_TYPE_NO_PROXY, NULL, NULL, 0);
    DWORD mode = 3, value = 0, n = sizeof(value);
    BOOL ok = WinHttpSetTimeouts(s, -2, 0, 0, 0);
    printf("Web/timeout\te=%lu\n", ok ? 0 : GetLastError());
    WinHttpSetTimeouts(s, 0, 2000, 2000, 2000);
    WinHttpSetStatusCallback(s, status, WINHTTP_CALLBACK_FLAG_SECURE_FAILURE, 0);
    HINTERNET c = WinHttpConnect(s, L"127.0.0.1", port ? port : 80, 0);
    HINTERNET r = WinHttpOpenRequest(c, L"GET", L"/", NULL, NULL, NULL, 0);
    ok = WinHttpSetOption(r, WINHTTP_OPTION_DECOMPRESSION, &mode, sizeof(mode));
    printf("Web/set\te=%lu\n", ok ? 0 : GetLastError());
    ok = WinHttpQueryOption(r, WINHTTP_OPTION_DECOMPRESSION, &value, &n);
    printf("Web/query\te=%lu mode=%lu n=%lu\n", ok ? 0 : GetLastError(), value, n);
    n = sizeof(value);
    ok = WinHttpQueryOption(r, WINHTTP_OPTION_RECEIVE_TIMEOUT, &value, &n);
    printf("Web/receive\te=%lu ms=%lu\n", ok ? 0 : GetLastError(), value);
    WinHttpCloseHandle(r);
    if (port > 0 && port <= 65535) {
        if (argc == 3 && !strcmp(argv[2], "tls")) one(c, L"/cert", 0, TRUE);
        else {
            const WCHAR *paths[] = {L"/303", L"/never", L"/limit", L"/gzip", L"/deflate", L"/chunks", L"/body", L"/slow"};
            for (int i = 0; i < 8; i++) one(c, paths[i], mode, FALSE);
            one(c, L"/raw", 0, FALSE);
        }
    }
    WinHttpCloseHandle(c);
    WinHttpCloseHandle(s);
    return 0;
}
