/* SPDX-License-Identifier: MIT
 * WinHTTP 发出去的请求头到底是哪几行、什么次序（文档「WinHttpAddRequestHeaders」「WinHttpSendRequest」），
 * 和回应的头很长时怎么答（文档「WINHTTP_OPTION_MAX_RESPONSE_HEADER_SIZE」）。
 * 本机开一个小服务当代理，不用真的网站。
 * 编译：x86_64-w64-mingw32-gcc -O1 -static reqheaders.c -lwinhttp -lws2_32 */
#include <winsock2.h>
#include <windows.h>
#include <winhttp.h>
#include <stdio.h>
#include <string.h>

static SOCKET door;
static int port;
static char reply[400000], got[20000];

static DWORD WINAPI serve(void *arg)
{
    for (;;) {
        static char buf[32768]; int n = 0, k; char *p;
        SOCKET s = accept(door, NULL, NULL);
        if (s == INVALID_SOCKET) return 0;
        while (n < (int)sizeof buf - 1 && (k = recv(s, buf + n, sizeof buf - 1 - n, 0)) > 0) { n += k; buf[n] = 0; if (strstr(buf, "\r\n\r\n")) break; }
        got[0] = 0;
        for (p = strstr(buf, "\r\n"); p && p[2] && p[2] != '\r'; p = strstr(p + 2, "\r\n")) {
            char *e = strstr(p + 2, "\r\n");
            sprintf(got + strlen(got), "[%.*s]", (int)(e - p - 2), p + 2);
        }
        send(s, reply, strlen(reply), 0);
        shutdown(s, SD_SEND); while (recv(s, buf, sizeof buf, 0) > 0) ; closesocket(s);
    }
}

static HINTERNET session, c, r;
static void fresh(void)
{
    WCHAR proxy[40];
    if (r) { WinHttpCloseHandle(r); WinHttpCloseHandle(c); WinHttpCloseHandle(session); }
    wsprintfW(proxy, L"127.0.0.1:%d", port);
    session = WinHttpOpen(L"k", WINHTTP_ACCESS_TYPE_NAMED_PROXY, proxy, NULL, 0);
    c = WinHttpConnect(session, L"a.test.com", 80, 0); r = WinHttpOpenRequest(c, L"GET", L"/", NULL, NULL, NULL, 0);
    strcpy(reply, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"); strcpy(got, "none");
}
static DWORD go(const WCHAR *extra)
{
    if (!WinHttpSendRequest(r, extra, extra ? -1 : 0, NULL, 0, 0, 0)) return GetLastError();
    if (!WinHttpReceiveResponse(r, NULL)) return GetLastError();
    return 0;
}
static void sent(const char *name, const WCHAR *extra)
{
    DWORD e = go(extra); printf("%s\t%lu\t", name, e);
    /* 不是字的写成 <编号> */
    for (const unsigned char *p = (const unsigned char *)(e ? "" : got); *p; p++) printf(*p < 32 || *p > 126 ? "<%02x>" : "%c", *p);
    printf("\n");
}
#define A 0x20000000
#define N 0x10000000
#define R 0x80000000
#define COMMA 0x40000000
#define SEMI 0x01000000
static void add(const WCHAR *text, DWORD flags)
{
    BOOL ok; SetLastError(0); ok = WinHttpAddRequestHeaders(r, text, -1, flags); printf("  %ls %08lx\t%d %lu\n", text, flags, ok, ok ? 0 : GetLastError());
}

static void sends(void)
{
    fresh(); sent("none", NULL);
    fresh(); sent("one", L"X: 1");
    fresh(); sent("twice", L"X: 1\r\nX: 2");
    fresh(); sent("twice-case", L"X: 1\r\nx: 2");
    fresh(); sent("three", L"X: 1\r\nX: 2\r\nX: 3");
    fresh(); sent("same", L"X: 1\r\nX: 1");
    fresh(); sent("accept", L"Accept: a/b\r\nAccept: c/d");
    fresh(); sent("cookie", L"Cookie: m=1\r\nCookie: n=2");
    fresh(); sent("range", L"Range: bytes=0-1\r\nRange: bytes=2-3");
    fresh(); sent("agent", L"User-Agent: me");
    fresh(); sent("host", L"Host: other.test");
    fresh(); sent("connection", L"Connection: close");
    fresh(); sent("empty", L"X:");
    fresh(); sent("empty-after", L"X: 1\r\nX:");
    fresh(); sent("tail", L"X: 1\r\n");
    fresh(); sent("space", L"X:   1  ");
    fresh(); sent("no-space", L"X:1");
    fresh(); sent("name-space", L"X : 1");
    fresh(); sent("no-colon", L"X");
    fresh(); sent("no-name", L": 1");
    fresh(); sent("middle-bad", L"X: 1\r\nbad\r\nY: 2");
    fresh(); sent("order", L"Z: 1\r\nAccept: q\r\nB: 2\r\nCookie: c=1\r\nA: 3");
    fresh(); add(L"X: 0", A); sent("added-then", L"X: 1");
    fresh(); add(L"X: 0", A); sent("added-then-two", L"X: 1\r\nX: 2");
    fresh(); add(L"Cookie: a=0", A); sent("added-cookie", L"Cookie: m=1");
    fresh(); sent("again 1", L"X: 1"); sent("again 2", L"X: 2"); sent("again 3", NULL);
}
static void adds(void)
{
    static const DWORD how[] = {A, N, R, A | R, COMMA, SEMI, A | COMMA, A | SEMI, A | N, R | COMMA, 0, A | R | COMMA};
    for (int i = 0; i < 12; i++) { char name[40]; fresh(); sprintf(name, "missing %08lx", how[i]); add(L"X: 1", how[i]); sent(name, NULL); }
    for (int i = 0; i < 12; i++) { char name[40]; fresh(); sprintf(name, "present %08lx", how[i]); add(L"W: 0", A); add(L"X: 1", A); add(L"Y: 2", A); add(L"X: 3", how[i]); sent(name, NULL); }
    for (int i = 0; i < 12; i++) { char name[40]; fresh(); sprintf(name, "several %08lx", how[i]); add(L"X: 1", A); add(L"X: 2", A); add(L"X: 3", how[i]); sent(name, NULL); }
    for (int i = 0; i < 12; i++) { char name[40]; fresh(); sprintf(name, "cookie %08lx", how[i]); add(L"Cookie: a=1", A); add(L"Cookie: b=2", how[i]); sent(name, NULL); }
    for (int i = 0; i < 12; i++) { char name[40]; fresh(); sprintf(name, "empty %08lx", how[i]); add(L"X: 1", A); add(L"X:", how[i]); sent(name, NULL); }
    for (int i = 0; i < 12; i++) { char name[40]; fresh(); sprintf(name, "pair %08lx", how[i]); add(L"X: 1\r\nX: 2", how[i]); sent(name, NULL); }
}
static void answer(const char *name, DWORD limit)
{
    static WCHAR value[200000]; DWORD e, n = sizeof value, code = 0, raw = 0, ve = 0;
    if (limit && !WinHttpSetOption(r, WINHTTP_OPTION_MAX_RESPONSE_HEADER_SIZE, &limit, 4)) printf("  option %lu\n", GetLastError());
    e = go(NULL); value[0] = 0;
    if (!e) {
        if (!WinHttpQueryHeaders(r, WINHTTP_QUERY_CUSTOM, L"X", value, &n, NULL)) ve = GetLastError();
        n = 4; WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, NULL, &code, &n, NULL);
        WinHttpQueryHeaders(r, WINHTTP_QUERY_RAW_HEADERS_CRLF, NULL, NULL, &raw, NULL);
    }
    printf("%s\terr %lu status %lu x %d (%lu) raw %lu\n", name, e, code, lstrlenW(value), ve, raw / 2);
}
static void lines(int count, int each)
{
    char *p = reply + sprintf(reply, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n");
    for (int i = 0; i < count; i++) { p += sprintf(p, "X: "); memset(p, 'x', each); p += each; p += sprintf(p, "\r\n"); }
    strcpy(p, "\r\n");
}
static void longer(void)
{
    static const int size[] = {1400, 1460, 1500, 4096, 8192, 16384, 32768, 60000, 65000, 65400, 65470, 65536, 66000, 100000}; char name[60];
    for (int i = 0; i < 14; i++) { fresh(); lines(1, size[i]); sprintf(name, "line %d", size[i]); answer(name, 0); }
    for (int i = 20; i <= 80; i += 15) { fresh(); lines(i, 1000); sprintf(name, "lines %d", i); answer(name, 0); }
    fresh(); lines(1, 500); answer("limit 400", 400); fresh(); lines(1, 500); answer("limit 1000", 1000); fresh(); lines(1, 3000); answer("limit 2000", 2000); fresh(); lines(1, 100000); answer("limit 200000", 200000);
    fresh(); { char *p = reply + sprintf(reply, "HTTP/1.1 200 "); memset(p, 'O', 3000); strcpy(p + 3000, "\r\nContent-Length: 0\r\nConnection: close\r\nX: 1\r\n\r\n"); } answer("status-text 3000", 0);
}

/* 文档里 HTTP_HEADER_ID 列出的那些，各加两回 */
static const char *const known[] = {"Cache-Control", "Connection", "Date", "Keep-Alive", "Pragma", "Trailer", "Transfer-Encoding", "Upgrade", "Via", "Warning", "Allow", "Content-Length", "Content-Type", "Content-Encoding", "Content-Language", "Content-Location", "Content-MD5", "Content-Range",
    "Expires", "Last-Modified", "Accept", "Accept-Charset", "Accept-Encoding", "Accept-Language", "Authorization", "Cookie", "Expect", "From", "Host", "If-Match", "If-Modified-Since", "If-None-Match", "If-Range", "If-Unmodified-Since", "Max-Forwards", "Proxy-Authorization", "Referer", "Range", "TE", "Translate", "User-Agent",
    "Proxy-Connection", "Origin", "Set-Cookie", "ETag", "Server", "Location", "Vary", "DNT", "X-Forwarded-For"};
static void doubles(void)
{
    for (int i = 0; i < 50; i++) {
        WCHAR text[60]; char name[60]; fresh();
        wsprintfW(text, L"%hs: 7", known[i]); add(text, A); wsprintfW(text, L"%hs: 8", known[i]); add(text, A);
        if (i == 6 || i == 11 || i == 26 || i == 7) continue;
        sprintf(name, "%s", known[i]); sent(name, NULL);
    }
}
static void order(void)
{
    WCHAR text[60];
    for (int way = 0; way < 2; way++) {
        fresh();
        for (int k = 0; k < 50; k++) { int i = way ? k : 49 - k; if (i == 6 || i == 11 || i == 26 || i == 7 || i == 1 || i == 41) continue; wsprintfW(text, L"%hs: %d", known[i], i); WinHttpAddRequestHeaders(r, text, -1, A); }
        sent(way ? "up" : "down", NULL);
    }
    fresh(); WinHttpCloseHandle(r); r = WinHttpOpenRequest(c, L"POST", L"/", NULL, NULL, NULL, 0); add(L"Z: 1", A); printf("post\t%d", WinHttpSendRequest(r, L"Content-Type: a/b\r\nB: 2", -1, "abc", 3, 3, 0)); printf(" %d\t%s\n", WinHttpReceiveResponse(r, NULL), got);
    fresh(); WinHttpCloseHandle(r); r = WinHttpOpenRequest(c, L"POST", L"/", NULL, NULL, NULL, 0); sent("post-empty", NULL);
    fresh(); { const WCHAR *types[] = {L"text/*", L"image/png", NULL}; WinHttpCloseHandle(r); r = WinHttpOpenRequest(c, L"GET", L"/", NULL, L"http://from.test/", types, 0); } sent("types", L"Z: 1\r\nAccept: more/x");
    fresh(); { DWORD all = 3; WinHttpSetOption(r, 118, &all, 4); } sent("decompression", L"Z: 1");
    fresh(); { DWORD off = 8; WinHttpSetOption(r, WINHTTP_OPTION_DISABLE_FEATURE, &off, 4); } sent("no-keep-alive", NULL);
    fresh(); { DWORD off = 8; WinHttpSetOption(r, WINHTTP_OPTION_DISABLE_FEATURE, &off, 4); } sent("no-keep-alive-mine", L"Connection: Keep-Alive");
    /* 不走代理，直接连 */
    for (int i = 0; i < 4; i++) {
        WCHAR name[40]; fresh(); WinHttpCloseHandle(r); WinHttpCloseHandle(c); WinHttpCloseHandle(session);
        session = WinHttpOpen(i == 3 ? NULL : L"k", WINHTTP_ACCESS_TYPE_NO_PROXY, NULL, NULL, 0); c = WinHttpConnect(session, L"127.0.0.1", port, 0); r = WinHttpOpenRequest(c, i == 2 ? L"POST" : L"GET", L"/", NULL, NULL, NULL, 0);
        wsprintfW(name, L":%d", port); sprintf(reply, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        DWORD e = go(i ? L"Z: 1\r\nAccept: a/b" : NULL); char want[20], *p; sprintf(want, ":%d]", port); if ((p = strstr(got, want))) memmove(p, p + strlen(want) - 1, strlen(p + strlen(want) - 1) + 1); printf("direct %d\t%lu\t%s\n", i, e, got);
    }
}
static void odd(void)
{
    static const WCHAR *const texts[] = {L"X : 1", L"X", L": 1", L"X: 1\r\nbad\r\nY: 2", L"X: 1\r\n\r\nY: 2", L"X: 1\r\n\r\n", L"X: 1\nY: 2", L"X: 1\rY: 2", L"\r\nX: 1", L" X: 1", L"X: 1\r\n Y: 2", L"X: a\tb", L"X:\t1", L"X: a:b", L"X:", L"X: ", L"X:  ", L"X\t: 1", L"X(: 1", L"X y: 1", L"\x4e2d: 1", L"X: \x4e2d", L"X: \xe9", L"", L"\r\n", L"X: 1;", L"GET / HTTP/1.1", L"X: \x20ac", L"X: \x100", L"X: \xe9\x4e2d", L"X: \x1", L"X: a\x7f"};
    for (int i = 0; i < 32; i++) { char name[20]; fresh(); SetLastError(0); { BOOL ok = WinHttpAddRequestHeaders(r, texts[i], -1, A); printf("  text %d\t%d %lu\n", i, ok, ok ? 0 : GetLastError()); } sprintf(name, "text %d", i); sent(name, NULL); }
    fresh(); add(L"X: 0", A); sent("resend 1", L"X: 1"); sent("resend 2", L"X: 2"); sent("resend 3", L"X: 3\r\nX: 4"); add(L"X: 5", A); sent("resend 4", L"X: 6"); sent("resend 5", L"Cookie: a=1"); sent("resend 6", L"Cookie: b=1\r\nY: 2");
    fresh(); add(L"Cookie: a=1", A); add(L"Cookie:", A); sent("cookie-empty", NULL); fresh(); add(L"Cookie:", A); add(L"Cookie: a=1", A); sent("empty-cookie", NULL); fresh(); add(L"Accept:", A); add(L"Accept: a/b", A); sent("empty-accept", NULL);
    fresh(); add(L"User-Agent:", A); sent("agent-empty", NULL); fresh(); add(L"Host:", A); sent("host-empty", NULL); fresh(); add(L"User-Agent: a", A); add(L"User-Agent:", R); sent("agent-removed", NULL);
    fresh(); add(L"X: 1", A); add(L"X: 2", A); add(L"X:", R); sent("remove-one", NULL); add(L"X:", R); sent("remove-two", NULL); add(L"X:", R);
}

static void look(const char *name, HINTERNET h)
{
    static const DWORD which[] = {WINHTTP_OPTION_MAX_RESPONSE_HEADER_SIZE, WINHTTP_OPTION_MAX_RESPONSE_DRAIN_SIZE};
    for (int i = 0; i < 2; i++) { DWORD v = 77, n = 4; BOOL ok; SetLastError(0); ok = WinHttpQueryOption(h, which[i], &v, &n); printf("%s %lu\t%d %lu %lu %lu\n", name, which[i], ok, ok ? 0 : GetLastError(), v, n); }
}
static void options(void)
{
    static const DWORD values[] = {0, 1, 100, 65536, 1000000, 0x7fffffff, 0xffffffff};
    fresh(); look("session", session); look("connect", c); look("request", r);
    for (int i = 0; i < 7; i++) for (int k = 91; k < 93; k++) { DWORD v = values[i]; BOOL ok; SetLastError(0); ok = WinHttpSetOption(r, k, &v, 4); printf("set %d %lu\t%d %lu\n", k, v, ok, ok ? 0 : GetLastError()); look("  after", r); }
    fresh(); { DWORD v = 400; printf("on session\t%d\n", WinHttpSetOption(session, 91, &v, 4)); } look("old request", r); WinHttpCloseHandle(r); r = WinHttpOpenRequest(c, L"GET", L"/", NULL, NULL, NULL, 0); look("new request", r); lines(1, 500); answer("new request 500", 0);
    fresh(); { DWORD v = 400; SetLastError(0); BOOL ok = WinHttpSetOption(c, 91, &v, 4); printf("on connect\t%d %lu\n", ok, ok ? 0 : GetLastError()); }
    fresh(); { char v[2] = {1, 2}; SetLastError(0); BOOL ok = WinHttpSetOption(r, 91, v, 2); printf("short\t%d %lu\n", ok, ok ? 0 : GetLastError()); }
    fresh(); lines(1, 500); answer("limit 0", 0); fresh(); { DWORD v = 0; WinHttpSetOption(r, 91, &v, 4); } lines(1, 500); answer("limit really 0", 0);
}

/* 去一趟，把回应里程序看得到的都写出来 */
static void shown(const char *name, const WCHAR *header)
{
    static WCHAR value[9000]; DWORD e, n = 4, code = 0, at = 0; char body[20] = "";
    e = go(NULL); printf("%s\t%lu", name, e);
    if (!e) {
        WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, NULL, &code, &n, NULL); printf(" %lu", code);
        n = sizeof value; printf(" version '%ls'", WinHttpQueryHeaders(r, WINHTTP_QUERY_VERSION, NULL, value, &n, NULL) ? value : L"none"); n = sizeof value; printf(" text '%ls'", WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_TEXT, NULL, value, &n, NULL) ? value : L"none");
        while (n = sizeof value, WinHttpQueryHeaders(r, WINHTTP_QUERY_CUSTOM, header, value, &n, &at)) { printf(" x '"); for (WCHAR *p = value; *p; p++) printf(*p < 32 || *p > 126 ? "<%x>" : "%c", *p); printf("'"); }
        n = sizeof value; value[0] = 0; WinHttpQueryHeaders(r, WINHTTP_QUERY_RAW_HEADERS_CRLF, NULL, value, &n, NULL); printf(" raw '"); for (WCHAR *p = value; *p; p++) if (*p != '\n') printf(*p == '\r' ? "/" : *p < 32 || *p > 126 ? "<%x>" : "%c", *p); printf("'");
        n = 0; if (WinHttpReadData(r, body, 10, &n)) printf(" body %lu %s", n, body); else printf(" body err %lu", GetLastError());
    }
    printf("\n");
}
/* 正式回应以前的中间回应，和头一行的各种写法 */
static void interim(void)
{
    static const char *const first[] = {
        "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nX: last\r\n", "HTTP/1.1 100 Continue\r\nX: early\r\n\r\nHTTP/1.1 200 OK\r\nX: last\r\n", "HTTP/1.1 102 Processing\r\n\r\nHTTP/1.1 200 OK\r\nX: last\r\n", "HTTP/1.1 103 Early Hints\r\nX: early\r\n\r\nHTTP/1.1 200 OK\r\nX: last\r\n",
        "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 103 Early Hints\r\n\r\nHTTP/1.1 404 No\r\nX: last\r\n", "HTTP/1.1 199 Odd\r\n\r\nHTTP/1.1 200 OK\r\nX: last\r\n", "HTTP/1.1 101 Switching Protocols\r\nX: early\r\n\r\nHTTP/1.1 200 OK\r\nX: last\r\n",
        "HTTP/1.1 200\r\nX: last\r\n", "HTTP/1.1 200 \r\nX: last\r\n", "HTTP/1.0 200 OK\r\nX: last\r\n", "HTTP/2.0 200 OK\r\nX: last\r\n", "ICY 200 OK\r\nX: last\r\n", "\r\nHTTP/1.1 200 OK\r\nX: last\r\n", "HTTP/1.1  200  OK\r\nX: last\r\n", "http/1.1 200 OK\r\nX: last\r\n", "HTTP/1.1 20 OK\r\nX: last\r\n", "HTTP/1.1 2000 OK\r\nX: last\r\n", "HTTP/1.1 600 OK\r\nX: last\r\n", "HTTP/1.1 200 OK\nX: last\n",
        "HTTP/1.1 200 OK\r\nX : last\r\n", "HTTP/1.1 200 OK\r\nX: a\r\n b\r\n", "HTTP/1.1 200 OK\r\nnothing\r\nX: last\r\n", "HTTP/1.1 200 OK\r\n: none\r\nX: last\r\n", "HTTP/1.1 200 OK\r\nA b: none\r\nX: last\r\n", "HTTP/1.1 200 OK\r\nX:\r\n", "HTTP/1.1 200 OK\r\nX:last\r\n", "HTTP/1.1 200 OK\r\nX:   last  \r\n", "HTTP/1.1 200 OK\r\nX: \xe9\r\n", "HTTP/1.1 200 OK\r\nX: a\r\nX: b\r\n",
    };
    for (int i = 0; i < 29; i++) {
        char name[20]; sprintf(name, "reply %d", i); fresh(); sprintf(reply, "%sContent-Length: 2\r\nConnection: close\r\n\r\nhi", first[i]); shown(name, L"X");
    }
}
/* 回应里同名的头来两行；名字大小写不照写 */
static void replies(void)
{
    static const char *const names[] = {"Cache-Control", "Connection", "Date", "Keep-Alive", "Pragma", "Trailer", "Upgrade", "Via", "Warning", "Allow", "Content-Type", "Content-Encoding", "Content-Language", "Content-Location", "Content-MD5", "Content-Range", "Expires", "Last-Modified",
        "Accept-Ranges", "Age", "ETag", "Location", "Proxy-Authenticate", "Retry-After", "Server", "Set-Cookie", "Vary", "WWW-Authenticate", "Accept", "Cookie", "Host", "Proxy-Connection", "P3P", "Link", "Content-Disposition", "Strict-Transport-Security", "Status", "Set-Cookie2"};
    char *p; WCHAR wide[40];
    for (int i = 0; i < 38; i++) { fresh(); sprintf(reply, "HTTP/1.1 200 OK\r\n%s: 7\r\n%s: 8\r\nContent-Length: 2\r\n\r\nhi", names[i], names[i]); wsprintfW(wide, L"%hs", names[i]); shown(names[i], wide); }
    fresh(); p = reply + sprintf(reply, "HTTP/1.1 200 OK\r\nZ: 1\r\nContent-Length: 2\r\n"); for (int i = 37; i >= 0; i--) p += sprintf(p, "%s: %d\r\n", names[i], i); strcpy(p, "\r\nhi"); shown("all", L"Z");
    fresh(); strcpy(reply, "HTTP/1.1 200 OK\r\nx-LOW: 1\r\ncontent-length: 2\r\nSERVER: q\r\nset-cookie: a=1\r\nlAst-mOdified: w\r\n\r\nhi"); shown("case", L"X-low");
    fresh(); strcpy(reply, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\nhi"); shown("length-same", L"Content-Length");
    fresh(); strcpy(reply, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 1\r\n\r\nhi"); shown("length-other", L"Content-Length");
    fresh(); strcpy(reply, "HTTP/1.1 200 OK\r\nContent-Length: x\r\n\r\nhi"); shown("length-bad", L"Content-Length");
    fresh(); strcpy(reply, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nh\r\n0\r\n\r\n"); shown("length-chunked", L"Transfer-Encoding");
    fresh(); strcpy(reply, "HTTP/1.1 200 OK\r\nTransfer-Encoding: CHUNKED\r\n\r\n1\r\nh\r\n0\r\n\r\n"); shown("chunked-upper", L"Transfer-Encoding");
    fresh(); strcpy(reply, "HTTP/1.1 200 OK\r\nX: a\r\n\tb\r\n  c\r\nSet-Cookie: k=v;\r\n path=/\r\nX\t: d\r\nContent-Length: 2\r\n\r\nhi"); shown("folds", L"X");
    fresh(); strcpy(reply, "HTTP/1.1 200 OK\r\nX: a\r\n\tb\r\n  c  \r\nVary: k\r\n v\r\nContent-Length: 2\r\n\r\nhi"); shown("folds-2", L"Vary");
    fresh(); strcpy(reply, "HTTP/1.1 200 OK\r\n folded\r\nContent-Length: 2\r\n\r\nhi"); shown("fold-first", L"X");
    fresh(); strcpy(reply, "HTTP/1.1 200 OK\r\nX\xe9: 1\r\nContent-Length: 2\r\n\r\nhi"); shown("name-high", L"X");
    fresh(); strcpy(reply, "HTTP/1.1 200 OK\r\nX: a\x01\tb\x7f\r\nContent-Length: 2\r\n\r\nhi"); shown("value-control", L"X");
    fresh(); strcpy(reply, "HTTP/1.1 204 No\r\n\r\n"); shown("no-headers", L"X");
    fresh(); strcpy(reply, "HTTP/1.1 200 OK\r\nX: 1\r\n"); shown("cut", L"X");
    fresh(); strcpy(reply, "HTTP/1.1 200 O"); shown("cut-first", L"X");
    fresh(); strcpy(reply, ""); shown("nothing", L"X");
    fresh(); strcpy(reply, "HTTP/1.1 100 Continue\r\n\r\n"); shown("only-100", L"X");
    fresh(); sent("request-case", L"accept: 1\r\nCOOKIE: a=1\r\nuser-agent: x\r\nx-Low: 1\r\ncontent-TYPE: q\r\nhost: h");
    fresh(); sent("request-connection", L"connection: CLOSE"); fresh(); sent("request-connection-list", L"Connection: foo, close"); fresh(); sent("request-connection-keep", L"Connection: keep-alive");
}

int main(int argc, char **argv)
{
    static const struct { const char *name; void (*run)(void); } parts[] = {{"sends", sends}, {"adds", adds}, {"longer", longer}, {"doubles", doubles}, {"order", order}, {"odd", odd}, {"options", options}, {"interim", interim}, {"replies", replies}};
    struct sockaddr_in a = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}; int n = sizeof a; WSADATA w;
    setvbuf(stdout, NULL, _IONBF, 0);
    WSAStartup(0x202, &w); door = socket(AF_INET, SOCK_STREAM, 0); bind(door, (struct sockaddr *)&a, sizeof a); listen(door, 20);
    getsockname(door, (struct sockaddr *)&a, &n); port = ntohs(a.sin_port); CreateThread(NULL, 0, serve, NULL, 0, NULL);
    for (int i = 0; i < 9; i++) if (argc < 2 || !strcmp(argv[1], parts[i].name)) parts[i].run();
    TerminateProcess(GetCurrentProcess(), 0);
}
