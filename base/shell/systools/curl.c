/* SPDX-License-Identifier: MIT
 * 微软「curl on Windows」、curl 官方手册和 everything curl「Exit code」。
 * 只做单 URL 下载；不转交宿主，不读 curlrc、凭据，不自动登录或放宽证书检查。 */
#include "paths.h"
#include <winhttp.h>
#include <shlwapi.h>

static BOOL silent, errors, follow, fail_http, head, remote_name;
static const WCHAR *dest, *url;
static WCHAR filename[32768];
static BYTE block[65536];

static int options(int argc, WCHAR **argv)
{
    for (int i = 1; i < argc; i++) {
        const WCHAR *p = argv[i];
        if (!wcscmp(p, L"--silent")) silent = TRUE;
        else if (!wcscmp(p, L"--show-error")) errors = TRUE;
        else if (!wcscmp(p, L"--location")) follow = TRUE;
        else if (!wcscmp(p, L"--fail")) fail_http = TRUE;
        else if (!wcscmp(p, L"--head")) head = TRUE;
        else if (!wcscmp(p, L"--remote-name")) remote_name = TRUE;
        else if (!wcscmp(p, L"--output") && i+1 < argc) dest = argv[++i];
        else if (*p == '-') {
            if (!p[1]) return 2;
            while (*++p) {
                switch (*p) {
                case 's': silent = TRUE; break;
                case 'S': errors = TRUE; break;
                case 'L': follow = TRUE; break;
                case 'f': fail_http = TRUE; break;
                case 'I': head = TRUE; break;
                case 'O': remote_name = TRUE; break;
                case 'o':
                    if (p[1]) dest = p+1;
                    else if (i+1 < argc) dest = argv[++i];
                    else return 2;
                    p += wcslen(p)-1;
                    break;
                default: return 2;
                }
            }
        } else if (!url) url = p;
        else return 2;
    }
    if (!url || (dest && remote_name)) return 2;
    if (!*url || wcspbrk(url, L"\r\n")) return 3;
    if (remote_name) {
        const WCHAR *end = url + wcscspn(url, L"?#"), *base = end;
        while (base > url && base[-1] != '/') base--;
        if (end == base || end-base >= (int)ARRAYSIZE(filename)) return 23;
        wmemcpy(filename, base, end-base);
        const WCHAR *scheme = wcsstr(url, L"://");
        if (!scheme || base <= scheme+3 || !component(filename)) return 23;
        dest = filename;
    }
    return 0;
}

static HANDLE output_file(void)
{
    if (!dest || !wcscmp(dest, L"-")) return GetStdHandle(STD_OUTPUT_HANDLE);
    return CreateFileW(dest, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
}

static int finish(HANDLE out, int result)
{
    if (dest && wcscmp(dest, L"-") && !CloseHandle(out) && !result) return 23;
    return result;
}

/* 微软 PathCreateFromUrlW，只收带本地盘符的 file:///。 */
static int local_file(void)
{
    WCHAR path[32768];
    DWORD len = ARRAYSIZE(path);
    if (head) return 2;
    if (_wcsnicmp(url, L"file:///", 8) || wcspbrk(url, L"?#") ||
        FAILED(PathCreateFromUrlW(url, path, &len, 0)) || !path[0] ||
        path[1] != ':' || path[2] != '\\') return 3;
    HANDLE in = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING,
                            FILE_FLAG_SEQUENTIAL_SCAN, NULL);
    if (in == INVALID_HANDLE_VALUE) return 37;
    HANDLE out = output_file();
    int result = 0;
    if (out == INVALID_HANDLE_VALUE) result = 23;
    else {
        for (;;) {
            DWORD n;
            if (!ReadFile(in, block, sizeof(block), &n, NULL)) { result = 37; break; }
            if (!n) break;
            if (!bytes(out, block, n)) { result = 23; break; }
        }
        result = finish(out, result);
    }
    CloseHandle(in);
    return result;
}

/* 微软 WinHTTP Error Messages，对应 curl 的退出表。 */
static int http_error(void)
{
    switch (GetLastError()) {
    case ERROR_WINHTTP_INVALID_URL: return 3;
    case ERROR_WINHTTP_NAME_NOT_RESOLVED: return 6;
    case ERROR_WINHTTP_CANNOT_CONNECT: return 7;
    case ERROR_WINHTTP_TIMEOUT: return 28;
    case ERROR_WINHTTP_REDIRECT_FAILED: return 47;
    case ERROR_WINHTTP_SECURE_FAILURE:
    case ERROR_WINHTTP_SECURE_CERT_CN_INVALID:
    case ERROR_WINHTTP_SECURE_CERT_DATE_INVALID:
    case ERROR_WINHTTP_SECURE_INVALID_CA: return 60;
    default: return 56;
    }
}

static int response(HINTERNET req)
{
    DWORD status, n = sizeof(status);
    if (!WinHttpQueryHeaders(req, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                              NULL, &status, &n, NULL)) return http_error();
    if (fail_http && status >= 400) return 22;
    HANDLE out = output_file();
    if (out == INVALID_HANDLE_VALUE) return 23;
    if (head) {
        WCHAR *text = NULL;
        n = 0;
        WinHttpQueryHeaders(req, WINHTTP_QUERY_RAW_HEADERS_CRLF, NULL, NULL, &n, NULL);
        if (GetLastError() != ERROR_INSUFFICIENT_BUFFER || n > 1024*1024) return finish(out, 56);
        if (!(text = malloc(n))) return finish(out, 27);
        int result = 56;
        if (WinHttpQueryHeaders(req, WINHTTP_QUERY_RAW_HEADERS_CRLF, NULL, text, &n, NULL)) {
            int len = WideCharToMultiByte(CP_UTF8, 0, text, -1, NULL, 0, NULL, NULL);
            char *buf = len ? malloc(len) : NULL;
            result = buf && WideCharToMultiByte(CP_UTF8, 0, text, -1, buf, len, NULL, NULL) &&
                     bytes(out, buf, len-1) ? 0 : 23;
            free(buf);
        }
        free(text);
        return finish(out, result);
    }
    /* WINHTTP_QUERY_FLAG_NUMBER 只有 32 位，4 GiB 以上的长度按文字读。 */
    WCHAR length[32];
    n = sizeof(length);
    BOOL known = WinHttpQueryHeaders(req, WINHTTP_QUERY_CONTENT_LENGTH, NULL, length, &n, NULL);
    ULONGLONG expected = known ? _wcstoui64(length, NULL, 10) : 0, total = 0;
    for (;;) {
        if (!WinHttpReadData(req, block, sizeof(block), &n)) return finish(out, http_error());
        if (!n) break;
        if (!bytes(out, block, n)) return finish(out, 23);
        total += n;
    }
    return finish(out, known && total != expected ? 18 : 0);
}

/* 微软 WinHttpCrackUrl、WinHttpOpenRequest、WINHTTP_OPTION_DISABLE_FEATURE。
 * URL 带用户信息就拒绝，保留查询串，片段不发给服务端。 */
static int http(void)
{
    static WCHAR host[512], path[32768];
    URL_COMPONENTS parts = {0};
    parts.dwStructSize = sizeof(parts);
    parts.dwHostNameLength = parts.dwUrlPathLength = parts.dwUserNameLength = parts.dwPasswordLength = (DWORD)-1;
    DWORD len = (DWORD)wcscspn(url, L"#");
    if (!WinHttpCrackUrl(url, len, 0, &parts) || !parts.dwHostNameLength ||
        parts.dwHostNameLength >= ARRAYSIZE(host) || parts.dwUserNameLength || parts.dwPasswordLength ||
        parts.dwUrlPathLength >= ARRAYSIZE(path)-1) return 3;
    wmemcpy(host, parts.lpszHostName, parts.dwHostNameLength);
    /* WinHttpCrackUrl 在主机名后紧跟 ? 时可返回空路径，保留查询串。 */
    if (!parts.dwUrlPathLength) {
        const WCHAR *query = wmemchr(url, '?', len);
        if (query) {
            parts.lpszUrlPath = (WCHAR *)query;
            parts.dwUrlPathLength = len - (DWORD)(query-url);
        }
    }
    BOOL slash = !parts.dwUrlPathLength || parts.lpszUrlPath[0] != '/';
    if (slash) path[0] = '/';
    if (parts.dwUrlPathLength) wmemcpy(path+slash, parts.lpszUrlPath, parts.dwUrlPathLength);
    /* 微软 WinHttpOpen。只直连，不读用户或系统代理。 */
    HINTERNET session = WinHttpOpen(L"Keainie", WINHTTP_ACCESS_TYPE_NO_PROXY, NULL, NULL, 0);
    if (!session) return http_error();
    HINTERNET connection = WinHttpConnect(session, host, parts.nPort, 0);
    HINTERNET request = connection ? WinHttpOpenRequest(connection, head ? L"HEAD" : L"GET", path, NULL,
        NULL, NULL, parts.nScheme == INTERNET_SCHEME_HTTPS ? WINHTTP_FLAG_SECURE : 0) : NULL;
    DWORD disable = WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES |
                    (follow ? 0 : WINHTTP_DISABLE_REDIRECTS);
    int result;
    if (!request || !WinHttpSetOption(request, WINHTTP_OPTION_DISABLE_FEATURE, &disable, sizeof(disable)) ||
        !WinHttpSendRequest(request, NULL, 0, NULL, 0, 0, 0) || !WinHttpReceiveResponse(request, NULL))
        result = http_error();
    else result = response(request);
    if (request) WinHttpCloseHandle(request);
    if (connection) WinHttpCloseHandle(connection);
    WinHttpCloseHandle(session);
    return result;
}

int wmain(int argc, WCHAR **argv)
{
    if (argc == 2 && (!wcscmp(argv[1], L"--version") || !wcscmp(argv[1], L"-V")))
        return !put(L"Keainie curl (WinHTTP) file http https\r\n");
    if (argc == 2 && (!wcscmp(argv[1], L"--help") || !wcscmp(argv[1], L"-h")))
        return !put(L"curl [-fsSLI] [-o <file> | -O] <URL>\r\n");
    int result = options(argc, argv);
    if (!result) {
        if (!_wcsnicmp(url, L"file:", 5)) result = local_file();
        else if (!_wcsnicmp(url, L"http://", 7) || !_wcsnicmp(url, L"https://", 8)) result = http();
        else result = wcschr(url, ':') ? 1 : 3;
    }
    if (result && (!silent || errors)) {
        WCHAR msg[40];
        _snwprintf(msg, ARRAYSIZE(msg), L"curl: (%d)\r\n", result);
        output(STD_ERROR_HANDLE, msg);
    }
    return result;
}
