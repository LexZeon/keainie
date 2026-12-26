/* SPDX-License-Identifier: MIT
 * 程序自己开网页服务（文档「HTTP Server API」，httpapi.dll；.NET 的 HttpListener 就是它）：地址怎么登记，一个请求交给程序时长什么样，
 * 程序答的话变成哪些字节，没人接的、写坏了的系统自己答什么。客户端是同一个程序里的套接字，发的、收的都是原样的字节。
 *   x86_64-w64-mingw32-gcc -O1 -static -o httpd.exe httpd.c -lhttpapi -lws2_32；32 位的用另一个端口，两份能一起跑 */
#define _WIN32_WINNT 0x0A00
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <http.h>
#include <stdio.h>
#include <string.h>

/* 公开文档里有、mingw 的头文件里没有的 */
#ifndef HTTP_AUTH_ENABLE_BASIC
#define HTTP_AUTH_ENABLE_BASIC 1
#endif
#ifndef HTTP_CREATE_REQUEST_QUEUE_FLAG_OPEN_EXISTING
#define HTTP_CREATE_REQUEST_QUEUE_FLAG_OPEN_EXISTING 1
#endif

#ifdef _WIN64
#define PORT "48123"
#else
#define PORT "48323"
#endif
#define WIDE2(x) L##x
#define WIDE(x) WIDE2(x)
#define PORT_W WIDE(PORT)
static int port;
static HANDLE queue;
static HTTP_SERVER_SESSION_ID session;
static HTTP_URL_GROUP_ID group;

/* 不好印的写成 \xx；日期每次不一样，盖掉 */
static void bytes(const char *text, int length)
{
    int i;
    for (i = 0; i < length; i++) {
        if (length - i > 35 && !memcmp(text + i, "Date: ", 6)) { printf("Date: #"); i += 34; continue; }
        if (text[i] == '\r') printf("\\r"); else if (text[i] == '\n') printf("\\n");
        else if (text[i] < 32 || text[i] > 126) printf("\\%02x", (BYTE)text[i]); else putchar(text[i]);
    }
}
static void wide(const WCHAR *text, int size) { int i; if (!text) printf("-"); else for (i = 0; i < size / 2; i++) printf(text[i] > 32 && text[i] < 127 ? "%c" : "{%x}", text[i]); }

struct Client { char send[70000]; int length, half, wait; char got[70000]; int size, closed; HANDLE thread; SOCKET s; };
static DWORD WINAPI talk(void *argument)
{
    struct Client *c = argument; struct sockaddr_in to = {AF_INET}; int n; DWORD wait = c->wait ? c->wait : 700;
    to.sin_port = htons(port); to.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    c->s = socket(AF_INET, SOCK_STREAM, 0);
    if (connect(c->s, (void *)&to, sizeof(to))) { c->closed = 100000 + WSAGetLastError(); return 0; }
    setsockopt(c->s, SOL_SOCKET, SO_RCVTIMEO, (char *)&wait, sizeof(wait));
    send(c->s, c->send, c->half ? c->half : c->length, 0);
    if (c->half) { Sleep(300); send(c->s, c->send + c->half, c->length - c->half, 0); }
    while (c->size < (int)sizeof(c->got) && (n = recv(c->s, c->got + c->size, sizeof(c->got) - c->size, 0)) > 0) c->size += n;
    c->closed = n == 0 ? 1 : WSAGetLastError() == WSAETIMEDOUT ? 0 : WSAGetLastError();
    closesocket(c->s);
    return 0;
}
static struct Client *start(const char *text, int half, int wait)
{
    struct Client *c = calloc(1, sizeof(*c));
    c->length = strlen(text); memcpy(c->send, text, c->length); c->half = half; c->wait = wait;
    c->thread = CreateThread(NULL, 0, talk, c, 0, NULL);
    return c;
}
static void told(const char *what, struct Client *c)
{
    WaitForSingleObject(c->thread, 20000);
    printf("%s\tclient\t%s\t%d\t", what, c->closed == 1 ? "closed" : c->closed == 0 ? "open" : "error", c->size); bytes(c->got, c->size > 1200 ? 1200 : c->size); printf("\n");
    free(c);
}

static BYTE room[32768];
static HTTP_REQUEST_V2 *request = (void *)room;
static ULONG take(const char *what, ULONG flags, ULONG size)
{
    DWORD got = 0; ULONG r, i; HTTP_REQUEST_V1 *q = (void *)request; OVERLAPPED wait = {0};
    wait.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    memset(room, 0xcc, sizeof(room));
    r = HttpReceiveHttpRequest(queue, HTTP_NULL_ID, flags, (void *)room, size, NULL, &wait);
    if (r == ERROR_IO_PENDING) {
        /* 等一秒半没有，就是没交给程序 */
        if (WaitForSingleObject(wait.hEvent, 1500)) CancelIoEx(queue, &wait);
        r = GetOverlappedResult(queue, &wait, &got, TRUE) ? 0 : GetLastError();
    } else if (!r) got = wait.InternalHigh;
    CloseHandle(wait.hEvent);
    printf("%s\treceive\t%lu\t%d\n", what, r, got > sizeof(HTTP_REQUEST_V2));
    if (r) return r;
    printf("%s\trequest\tflags %lx version %u.%u verb %d ", what, q->Flags, q->Version.MajorVersion, q->Version.MinorVersion, q->Verb);
    bytes(q->pUnknownVerb ? q->pUnknownVerb : "-", q->pUnknownVerb ? q->UnknownVerbLength : 1);
    printf(" raw "); bytes(q->pRawUrl, q->RawUrlLength); printf(" zero %d context %llx same %d\n", q->pRawUrl[q->RawUrlLength], q->UrlContext, q->ConnectionId == q->RequestId);
    printf("%s\turl\t", what); wide(q->CookedUrl.pFullUrl, q->CookedUrl.FullUrlLength); printf(" host "); wide(q->CookedUrl.pHost, q->CookedUrl.HostLength);
    printf(" path "); wide(q->CookedUrl.pAbsPath, q->CookedUrl.AbsPathLength); printf(" query "); wide(q->CookedUrl.pQueryString, q->CookedUrl.QueryStringLength); printf("\n");
    printf("%s\theaders\t", what);
    for (i = 0; i < HttpHeaderRequestMaximum; i++) if (q->Headers.KnownHeaders[i].RawValueLength) { printf("%lu=", i); bytes(q->Headers.KnownHeaders[i].pRawValue, q->Headers.KnownHeaders[i].RawValueLength); printf(" | "); }
    for (i = 0; i < q->Headers.UnknownHeaderCount; i++) { bytes(q->Headers.pUnknownHeaders[i].pName, q->Headers.pUnknownHeaders[i].NameLength); printf(":"); bytes(q->Headers.pUnknownHeaders[i].pRawValue, q->Headers.pUnknownHeaders[i].RawValueLength); printf(" | "); }
    printf("trailers %u\n", q->Headers.TrailerCount);
    printf("%s\tmore\treceived %llu chunks %u", what, q->BytesReceived, q->EntityChunkCount);
    for (i = 0; i < q->EntityChunkCount; i++) { printf(" type %d ", q->pEntityChunks[i].DataChunkType); bytes(q->pEntityChunks[i].FromMemory.pBuffer, q->pEntityChunks[i].FromMemory.BufferLength); }
    printf(" ssl %d family %d\n", q->pSslInfo != NULL, q->Address.pRemoteAddress->sa_family);
    return 0;
}
static void body(const char *what, ULONG size)
{
    char part[4096]; ULONG got, r, i;
    for (i = 0; i < 8; i++) { got = 77; r = HttpReceiveRequestEntityBody(queue, request->RequestId, 0, part, size, &got, NULL); printf("%s\tbody\t%lu\t%lu\t", what, r, got); if (!r) bytes(part, got); printf("\n"); if (r) break; }
}
static ULONG answer(const char *what, USHORT code, const char *reason, ULONG flags, const char *text, int which, const char *value, const char *name, const char *other)
{
    HTTP_RESPONSE_V2 a = {0}; HTTP_DATA_CHUNK chunk = {0}; HTTP_UNKNOWN_HEADER extra = {0}; ULONG sent = 0, r;
    a.StatusCode = code; a.pReason = reason; a.ReasonLength = strlen(reason);
    if (value) { a.Headers.KnownHeaders[which].pRawValue = value; a.Headers.KnownHeaders[which].RawValueLength = strlen(value); }
    if (name) { extra.pName = name; extra.NameLength = strlen(name); extra.pRawValue = other; extra.RawValueLength = strlen(other); a.Headers.pUnknownHeaders = &extra; a.Headers.UnknownHeaderCount = 1; }
    if (text) { chunk.DataChunkType = HttpDataChunkFromMemory; chunk.FromMemory.pBuffer = (void *)text; chunk.FromMemory.BufferLength = strlen(text); a.pEntityChunks = &chunk; a.EntityChunkCount = 1; }
    r = HttpSendHttpResponse(queue, request->RequestId, flags, (void *)&a, NULL, &sent, NULL, 0, NULL, NULL);
    printf("%s\tsend\t%lu\t%lu\n", what, r, sent);
    return r;
}
static void order(const char *what)
{
    HTTP_RESPONSE_V2 a = {0}; HTTP_UNKNOWN_HEADER extra[2] = {{4, 1, "Aaaa", "1"}, {4, 0, "Bbbb", ""}}; ULONG sent = 0, i; static const int which[] = {29, 27, 22, 14, 4, 0};
    a.StatusCode = 200; a.pReason = "OK"; a.ReasonLength = 2; a.Headers.pUnknownHeaders = extra; a.Headers.UnknownHeaderCount = 2; a.Version.MajorVersion = 1;
    for (i = 0; i < 6; i++) { a.Headers.KnownHeaders[which[i]].pRawValue = "v"; a.Headers.KnownHeaders[which[i]].RawValueLength = 1; }
    printf("%s\tsend\t%lu\n", what, HttpSendHttpResponse(queue, request->RequestId, 0, (void *)&a, NULL, &sent, NULL, 0, NULL, NULL));
}
static ULONG more(const char *what, const char *text, ULONG flags)
{
    HTTP_DATA_CHUNK chunk = {0}; ULONG sent = 0, r;
    chunk.DataChunkType = HttpDataChunkFromMemory; chunk.FromMemory.pBuffer = (void *)text; chunk.FromMemory.BufferLength = text ? strlen(text) : 0;
    r = HttpSendResponseEntityBody(queue, request->RequestId, flags, text ? 1 : 0, text ? &chunk : NULL, &sent, NULL, 0, NULL, NULL);
    printf("%s\tsend_more\t%lu\t%lu\n", what, r, sent);
    return r;
}

static void url(const WCHAR *form)
{
    WCHAR text[200]; ULONG r;
    swprintf(text, 200, form, port);
    r = HttpAddUrlToUrlGroup(group, text, 5, 0);
    printf("url\t%ls\t%lu\t", form, r);
    if (!r) printf("%lu", HttpAddUrlToUrlGroup(group, text, 5, 0)); else printf("-");
    printf("\t%lu\n", HttpRemoveUrlFromUrlGroup(group, text, 0));
}

static void names(void)
{
    HTTPAPI_VERSION one = HTTPAPI_VERSION_1, two = HTTPAPI_VERSION_2, none = {0, 0}, nine = {9, 0}; ULONG x = 0; HANDLE h = NULL; HTTP_SERVER_SESSION_ID s = 0; HTTP_URL_GROUP_ID g = 0; HTTP_BINDING_INFO bind = {{1}, NULL};
    printf("init\t%lu %lu %lu %lu %lu %lu\n", HttpInitialize(two, 0, NULL), HttpInitialize(none, HTTP_INITIALIZE_SERVER, NULL), HttpInitialize(nine, HTTP_INITIALIZE_SERVER, NULL), HttpInitialize(two, 0x80, NULL), HttpInitialize(two, HTTP_INITIALIZE_SERVER, &x), HttpInitialize(one, HTTP_INITIALIZE_SERVER, NULL));
    printf("session\t%lu %lu %lu %lu\n", HttpCreateServerSession(one, &s, 0), HttpCreateServerSession(two, NULL, 0), HttpCreateServerSession(two, &s, 1), HttpCloseServerSession(0x1234));
    printf("group\t%lu %lu %lu\n", HttpCreateUrlGroup(0x1234, &g, 0), HttpCreateUrlGroup(session, &g, 1), HttpCloseUrlGroup(0x1234));
    printf("queue\t%lu %lu %lu\n", HttpCreateRequestQueue(one, NULL, NULL, 0, &h), HttpCreateRequestQueue(two, NULL, NULL, 0x100, &h), HttpCloseRequestQueue((HANDLE)0x1234));
    printf("unbound\t%lu\n", HttpAddUrlToUrlGroup(group, L"http://localhost:48999/", 0, 0)); HttpRemoveUrlFromUrlGroup(group, L"http://localhost:48999/", 0);
    bind.RequestQueueHandle = queue;
    printf("bind\t%lu %lu\n", HttpSetUrlGroupProperty(group, HttpServerBindingProperty, &bind, 1), HttpSetUrlGroupProperty(group, HttpServerBindingProperty, &bind, sizeof(bind)));
    url(L"http://localhost:%d/"); url(L"http://localhost:%d"); url(L"http://localhost/"); url(L"http://LOCALHOST:%d/A/"); url(L"http://localhost:%d/a/b"); url(L"http://localhost:%d/a?b/"); url(L"http://127.0.0.1:%d/"); url(L"http://[::1]:%d/");
    url(L"http://+:%d/"); url(L"http://*:%d/a/"); url(L"https://localhost:%d/"); url(L"ftp://localhost:%d/"); url(L"localhost:%d/"); url(L"http://localhost:0/"); url(L"http://localhost:70000/"); url(L"http://:%d/"); url(L"http://localhost:%d/a%%20b/"); url(L"http://localhost:%d/a//b/"); url(L"");
}

#define HOST "Host: localhost:" PORT "\r\n"
#define END "Connection: close\r\n\r\n"
static int bind_(SOCKET s, struct sockaddr_in *at) { return bind(s, (void *)at, sizeof(*at)); }
#define SELF(what, text) c = start(text, 0, 1500); told(what, c)
static void requests(void)
{
    static char big[66000]; struct Client *c; int i; ULONG r; HTTP_REQUEST_ID id;
    c = start("GET /a/b%20c/../d?x=1&y=%41 HTTP/1.1\r\n" HOST "User-Agent: me\r\nAccept: */*\r\nX-One:  two  \r\nCookie: a=b\r\nX-One: three\r\nAccept: text/html\r\n\r\n", 0, 0);
    if (!take("get", 0, sizeof(room))) { body("get", 100); answer("get", 200, "OK", 0, "hello", HttpHeaderResponseMaximum - 1, NULL, "X-Mine", "yes"); r = answer("get_again", 200, "OK", 0, "hello", 0, NULL, NULL, NULL); } told("get", c);
    c = start("POST /post HTTP/1.1\r\n" HOST "Content-Type: text/plain\r\nContent-Length: 11\r\n" "Connection: close\r\n\r\nhello world", 0, 0);
    if (!take("post", 0, sizeof(room))) { body("post", 4); answer("post", 201, "Made", 0, "ok", HttpHeaderContentType, "text/plain", NULL, NULL); } told("post", c);
    c = start("POST /copy HTTP/1.1\r\n" HOST "Content-Length: 5\r\n" END "hello", 0, 0);
    if (!take("copy", HTTP_RECEIVE_REQUEST_FLAG_COPY_BODY, sizeof(room))) { body("copy", 100); answer("copy", 200, "", 0, NULL, HttpHeaderServer, "Mine/1", NULL, NULL); } told("copy", c);
    c = start("POST /late HTTP/1.1\r\n" HOST "Content-Length: 5\r\n" END "hello", 88, 0);
    if (!take("late", HTTP_RECEIVE_REQUEST_FLAG_COPY_BODY, sizeof(room))) { body("late", 100); answer("late", 204, "No Content", 0, NULL, 0, NULL, NULL, NULL); } told("late", c);
    c = start("POST /chunked HTTP/1.1\r\n" HOST "Transfer-Encoding: chunked\r\nTrailer: X-T\r\n" END "5\r\nhello\r\n3;a=b\r\nabc\r\n0\r\nX-T: 1\r\n\r\n", 0, 0);
    if (!take("chunked", 0, sizeof(room))) { body("chunked", 100); answer("chunked", 304, "Not Modified", 0, NULL, 0, NULL, NULL, NULL); } told("chunked", c);
    c = start("POST /expect HTTP/1.1\r\n" HOST "Content-Length: 2\r\nExpect: 100-continue\r\n" END "ab", 0, 0);
    if (!take("expect", 0, sizeof(room))) { body("expect", 100); answer("expect", 200, "OK", 0, "x", 0, NULL, NULL, NULL); } told("expect", c);
    c = start("HEAD /head HTTP/1.1\r\n" HOST END, 0, 0);
    if (!take("head", 0, sizeof(room))) answer("head", 200, "OK", 0, "hidden", 0, NULL, NULL, NULL); told("head", c);
    c = start("GET /old HTTP/1.0\r\n\r\n", 0, 0);
    if (!take("old", 0, sizeof(room))) answer("old", 200, "OK", 0, "x", 0, NULL, NULL, NULL); told("old", c);
    c = start("GET /old_host HTTP/1.0\r\n" HOST "\r\n", 0, 0);
    if (!take("old_host", 0, sizeof(room))) answer("old_host", 200, "OK", 0, "x", 0, NULL, NULL, NULL); told("old_host", c);
    c = start("GET /old_keep HTTP/1.0\r\n" HOST "Connection: keep-alive\r\n\r\n", 0, 0);
    if (!take("old_keep", 0, sizeof(room))) answer("old_keep", 200, "OK", 0, "x", 0, NULL, NULL, NULL); told("old_keep", c);
    c = start("BREW http://other:99/abs HTTP/1.1\r\n" HOST END, 0, 0);
    if (!take("verb", 0, sizeof(room))) answer("verb", 200, "OK", HTTP_SEND_RESPONSE_FLAG_DISCONNECT, "x", 0, NULL, NULL, NULL); told("verb", c);
    c = start("GET /stream HTTP/1.1\r\n" HOST "\r\n", 0, 0);
    if (!take("stream", 0, sizeof(room))) { answer("stream", 200, "OK", HTTP_SEND_RESPONSE_FLAG_MORE_DATA, NULL, 0, NULL, NULL, NULL); more("stream", "part one ", HTTP_SEND_RESPONSE_FLAG_MORE_DATA); more("stream", "part two", 0); more("stream", "late", 0); } told("stream", c);
    c = start("GET /framed HTTP/1.1\r\n" HOST "\r\n", 0, 0);
    if (!take("framed", 0, sizeof(room))) { answer("framed", 200, "OK", HTTP_SEND_RESPONSE_FLAG_MORE_DATA, NULL, HttpHeaderTransferEncoding, "chunked", NULL, NULL); more("framed", "2\r\nab\r\n", HTTP_SEND_RESPONSE_FLAG_MORE_DATA); more("framed", "0\r\n\r\n", 0); } told("framed", c);
    c = start("GET /length HTTP/1.1\r\n" HOST "\r\n", 0, 0);
    if (!take("length", 0, sizeof(room))) { answer("length", 200, "OK", HTTP_SEND_RESPONSE_FLAG_MORE_DATA, NULL, HttpHeaderContentLength, "4", NULL, NULL); more("length", "ab", HTTP_SEND_RESPONSE_FLAG_MORE_DATA); more("length", "cd", 0); } told("length", c);
    c = start("GET /1 HTTP/1.1\r\n" HOST "\r\nGET /2 HTTP/1.1\r\n" HOST END, 0, 0);
    for (i = 0; i < 2; i++) if (!take("two", 0, sizeof(room))) answer("two", 200, "OK", 0, i ? "second" : "first", 0, NULL, NULL, NULL); told("two", c);
    c = start("GET /unread HTTP/1.1\r\n" HOST "Content-Length: 3\r\n\r\nabcGET /next HTTP/1.1\r\n" HOST END, 0, 0);
    for (i = 0; i < 2; i++) if (!take("unread", 0, sizeof(room))) answer("unread", 200, "OK", 0, i ? "second" : "first", 0, NULL, NULL, NULL); told("unread", c);
    c = start("GET /small HTTP/1.1\r\n" HOST END, 0, 0);
    { ULONG got = 0; memset(room, 0, sizeof(room)); r = HttpReceiveHttpRequest(queue, HTTP_NULL_ID, 0, (void *)room, sizeof(HTTP_REQUEST_V2), &got, NULL); id = request->RequestId;
      printf("small\t%lu\t%d\t%d\n", r, got > sizeof(HTTP_REQUEST_V2), id != 0); r = HttpReceiveHttpRequest(queue, id, 0, (void *)room, sizeof(room), &got, NULL); printf("small_again\t%lu\t", r); bytes(request->pRawUrl, request->RawUrlLength); printf("\n");
      answer("small", 200, "OK", 0, "x", 0, NULL, NULL, NULL); r = HttpReceiveHttpRequest(queue, 0x1234567, 0, (void *)room, sizeof(room), &got, NULL); printf("no_such\t%lu\n", r); } told("small", c);
    c = start("GET /thrice HTTP/1.1\r\n" HOST END, 0, 0);
    if (!take("thrice", 0, sizeof(room))) { ULONG got; id = request->RequestId; r = HttpReceiveHttpRequest(queue, id, 0, (void *)room, sizeof(room), &got, NULL); printf("thrice\t%lu\n", r); request->RequestId = id; answer("thrice", 200, "OK", 0, "x", 0, NULL, NULL, NULL); } told("thrice", c);
    /* 头的次序、程序自己给了的、转义、Host 的几种写法 */
    c = start("GET /order HTTP/1.1\r\n" HOST END, 0, 0); if (!take("order", 0, sizeof(room))) order("order"); told("order", c);
    c = start("GET /keep_404 HTTP/1.1\r\nHost: nobody\r\n\r\nGET /2 HTTP/1.1\r\n" HOST END, 0, 0); take("after_bad", 0, sizeof(room)); told("after_bad", c);
    c = start("GET /cookies HTTP/1.1\r\nCookie: a=1\r\nCookie: b=2\r\n" HOST "Vary: q\r\nx-a: 1\r\nX-B: 2\r\nX-A: 3\r\n" END, 0, 0); if (!take("cookies", 0, sizeof(room))) answer("cookies", 200, "OK", 0, "x", HttpHeaderContentLength, "1", NULL, NULL); told("cookies", c);
    c = start("GET /referers HTTP/1.1\r\nReferer: x\r\nReferer: y\r\n" HOST END, 0, 0); take("referers", 0, sizeof(room)); told("referers", c);
    c = start("POST /slow HTTP/1.1\r\n" HOST "Expect: 100-continue\r\nContent-Length: 5\r\n" END "hello", 106, 0); if (!take("slow", 0, sizeof(room))) { body("slow", 100); answer("slow", 200, "OK", 0, "x", 0, NULL, NULL, NULL); } told("slow", c);
    c = start("GET /shut HTTP/1.1\r\n" HOST "\r\n", 0, 0); if (!take("shut", 0, sizeof(room))) answer("shut", 200, "OK", 0, "x", HttpHeaderConnection, "close", NULL, NULL); told("shut", c);
    c = start("GET /drop HTTP/1.1\r\n" HOST "\r\n", 0, 0); if (!take("drop", 0, sizeof(room))) answer("drop", 404, "Nope", HTTP_SEND_RESPONSE_FLAG_DISCONNECT, NULL, HttpHeaderDate, "today", NULL, NULL); told("drop", c);
    c = start("DELETE /A%2Fb%C3%A9%2b+c/./e//f%5Cg\\h?q=%20\xc3\xa9 HTTP/1.1\r\nhost: LOCALHOST:" PORT "\r\nx-mine:\r\nRange:bytes=0-\r\n" END, 0, 0); if (!take("escape", 0, sizeof(room))) answer("escape", 200, "OK", 0, NULL, 0, NULL, NULL, NULL); told("escape", c);
    c = start("PUT / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n" END, 0, 0); if (!take("host_no_port", 0, sizeof(room))) answer("host_no_port", 200, "OK", 0, NULL, 0, NULL, NULL, NULL); told("host_no_port", c);
    c = start("GET / HTTP/1.1\r\nHost: localhost:1\r\n" END, 0, 0); if (!take("host_port", 0, sizeof(room))) answer("host_port", 200, "OK", 0, NULL, 0, NULL, NULL, NULL); told("host_port", c);
    c = start("GET / HTTP/1.1\r\nHost: 127.0.0.1:" PORT "\r\n" END, 0, 0); if (!take("host_ip", 0, sizeof(room))) answer("host_ip", 200, "OK", 0, NULL, 0, NULL, NULL, NULL); told("host_ip", c);
    c = start("GET http://localhost:" PORT "/abs HTTP/1.1\r\nHost: other\r\n" END, 0, 0); if (!take("absolute", 0, sizeof(room))) answer("absolute", 200, "OK", 0, NULL, 0, NULL, NULL, NULL); told("absolute", c);
    c = start("BREW /pot HTTP/1.1\r\n" HOST "A : b\r\n" END, 0, 0); if (!take("own_verb", 0, sizeof(room))) answer("own_verb", 200, "OK", 0, NULL, 0, NULL, NULL, NULL); told("own_verb", c);
    c = start("GET /cancel HTTP/1.1\r\n" HOST "\r\n", 0, 0);
    if (!take("cancel", 0, sizeof(room))) { printf("cancel\t%lu\n", HttpCancelHttpRequest(queue, request->RequestId, NULL)); answer("cancel", 200, "OK", 0, "x", 0, NULL, NULL, NULL); } told("cancel", c);
    /* 系统自己答的：没登记的、写坏的 */
    SELF("no_host", "GET /x HTTP/1.1\r\n\r\n"); SELF("other_host", "GET /x HTTP/1.1\r\nHost: example.com\r\n\r\n"); SELF("two_hosts", "GET /x HTTP/1.1\r\n" HOST HOST "\r\n"); SELF("bad_line", "GET /x\r\n\r\n"); SELF("garbage", "\x16\x03\x01\x02\r\n\r\n");
    SELF("version", "GET /x HTTP/3.0\r\n" HOST "\r\n"); SELF("bad_header", "GET /x HTTP/1.1\r\n" HOST "no colon\r\n\r\n"); SELF("no_length", "POST /x HTTP/1.1\r\n" HOST "\r\n"); SELF("bad_length", "POST /x HTTP/1.1\r\n" HOST "Content-Length: 1x\r\n\r\n");
    SELF("two_lengths", "POST /x HTTP/1.1\r\n" HOST "Content-Length: 1\r\nContent-Length: 2\r\n\r\nab"); SELF("bad_coding", "POST /x HTTP/1.1\r\n" HOST "Transfer-Encoding: gzip\r\n\r\n"); SELF("no_slash", "GET x HTTP/1.1\r\n" HOST "\r\n"); SELF("bad_percent", "GET /%zz HTTP/1.1\r\n" HOST "\r\n");
    strcpy(big, "GET /"); memset(big + 5, 'u', 17000); strcpy(big + 17005, " HTTP/1.1\r\n" HOST "\r\n"); SELF("long_url", big);
    strcpy(big, "GET /x HTTP/1.1\r\n" HOST "X: "); memset(big + strlen(big), 'v', 17000); strcpy(big + strlen(big), "\r\n\r\n"); SELF("long_header", big);
}

/* 异步的：完成端口上来的包，设了「成功了不要包」的，关掉时挂着的 */
static void later(void)
{
    static BYTE space[16384]; HANDLE io = CreateIoCompletionPort(queue, NULL, 0x77, 1); OVERLAPPED o = {0}, *back = NULL; DWORD n = 0; ULONG_PTR key = 0; ULONG r, got; struct Client *c; BOOL ok; HTTP_DATA_CHUNK chunk = {0}; HTTP_RESPONSE_V2 a = {0};
    printf("port\t%d %d\n", io != NULL, SetFileCompletionNotificationModes(queue, 3));
    r = HttpReceiveHttpRequest(queue, HTTP_NULL_ID, 0, (void *)space, sizeof(space), NULL, &o); printf("later\t%lu\t%lx\n", r, (ULONG)o.Internal);
    c = start("GET /later HTTP/1.1\r\n" HOST END, 0, 0);
    ok = GetQueuedCompletionStatus(io, &n, &key, &back, 5000); printf("later_packet\t%d %lu %d %lx %d\t", ok, ok ? 0 : GetLastError(), n > sizeof(HTTP_REQUEST_V2), (ULONG)key, back == &o); bytes(((HTTP_REQUEST_V2 *)space)->pRawUrl, 6); printf("\n");
    memset(&o, 0, sizeof(o)); a.StatusCode = 200; a.pReason = "OK"; a.ReasonLength = 2; chunk.FromMemory.pBuffer = "later"; chunk.FromMemory.BufferLength = 5; a.pEntityChunks = &chunk; a.EntityChunkCount = 1;
    r = HttpSendHttpResponse(queue, ((HTTP_REQUEST_V2 *)space)->RequestId, 0, (void *)&a, NULL, NULL, NULL, 0, &o, NULL); printf("later_send\t%d\n", r == 0 || r == ERROR_IO_PENDING);
    if (r == ERROR_IO_PENDING) { back = NULL; ok = GetQueuedCompletionStatus(io, &n, &key, &back, 5000); printf("later_sent\t%d\n", ok && back == &o); } else printf("later_sent\t1\n");
    told("later", c);
    memset(&o, 0, sizeof(o)); got = 0; r = HttpReceiveHttpRequest(queue, HTTP_NULL_ID, 0, (void *)space, sizeof(space), NULL, &o); printf("pending\t%lu\n", r);
    printf("shutdown\t%lu\n", HttpShutdownRequestQueue(queue)); back = NULL; ok = GetQueuedCompletionStatus(io, &n, &key, &back, 2000); printf("shutdown_packet\t%d %lu %d\n", ok, ok ? 0 : GetLastError(), back == &o);
    r = HttpReceiveHttpRequest(queue, HTTP_NULL_ID, 0, (void *)space, sizeof(space), &got, NULL); printf("after_shutdown\t%lu\n", r);
    c = start("GET /gone HTTP/1.1\r\n" HOST END, 0, 1500); told("gone", c);
    printf("close\t%lu %lu %lu %lu\n", HttpCloseUrlGroup(group), HttpCloseServerSession(session), HttpCloseRequestQueue(queue), HttpTerminate(HTTP_INITIALIZE_SERVER, NULL));
}

/* 第二个队列：完成端口的几种情形、撤、断开、地址谁先谁后、属性、从文件里答 */
static HANDLE io;
static void packet(const char *what)
{
    DWORD n = 0; ULONG_PTR key = 0; OVERLAPPED *back = NULL; BOOL ok = GetQueuedCompletionStatus(io, &n, &key, &back, 700);
    if (back) printf("%s\tpacket\t%lu\t%lu\t%lx\n", what, ok ? 0 : GetLastError(), n > sizeof(HTTP_REQUEST_V2) ? 9999 : n, (ULONG)back->Internal); else printf("%s\tpacket\tnone\n", what);
}
static ULONG get(const char *what, HTTP_REQUEST_ID id, ULONG size, OVERLAPPED *o)
{
    ULONG got = 0, r; memset(room, 0, sizeof(room)); r = HttpReceiveHttpRequest(queue, id, 0, (void *)room, size, o ? NULL : &got, o); printf("%s\tget\t%lu\t%d\n", what, r, request->RequestId != 0); return r;
}
static void whose(const char *what, const char *path, const char *host)
{
    char text[300]; struct Client *c; OVERLAPPED o = {0}; ULONG r; HANDLE done = CreateEventW(NULL, TRUE, FALSE, NULL);
    sprintf(text, "GET %s HTTP/1.1\r\nHost: %s\r\nConnection: close\r\n\r\n", path, host); c = start(text, 0, 900); o.hEvent = (HANDLE)((ULONG_PTR)done | 1); /* 最低位是 1：不要往完成端口放包 */
    r = HttpReceiveHttpRequest(queue, HTTP_NULL_ID, 0, (void *)room, sizeof(room), NULL, &o);
    if (r == ERROR_IO_PENDING && WaitForSingleObject(done, 1200)) { CancelIoEx(queue, &o); WaitForSingleObject(done, 1000); }
    printf("whose\t%s\t%s\t%s\t", what, path, host); if (r != ERROR_IO_PENDING && r) printf("%lu", r); else if (o.Internal) printf("none"); else { printf("%llu", request->UrlContext); HttpCancelHttpRequest(queue, request->RequestId, NULL); }
    WaitForSingleObject(c->thread, 9000); printf("\t%.12s\n", c->size > 12 ? c->got : "-"); CloseHandle(done);
}
static void add(const WCHAR *form, int at, HTTP_URL_CONTEXT context) { WCHAR text[200]; swprintf(text, 200, form, at); printf("add\t%ls\t%lu\n", form, HttpAddUrlToUrlGroup(group, text, context, 0)); }
static void drop(const WCHAR *form, int at) { WCHAR text[200]; swprintf(text, 200, form, at); HttpRemoveUrlFromUrlGroup(group, text, 0); }
static void second(void)
{
    HTTPAPI_VERSION two = HTTPAPI_VERSION_2; HTTP_BINDING_INFO bind = {{1}, NULL}; HTTP_URL_GROUP_ID other = 0; WCHAR text[200]; struct Client *c; OVERLAPPED o = {0}, p = {0}; int round, i; HTTP_REQUEST_ID id; HTTP_CONNECTION_ID line; ULONG r, got, back;
    HttpInitialize(two, HTTP_INITIALIZE_SERVER, NULL); HttpCreateServerSession(two, &session, 0); HttpCreateUrlGroup(session, &group, 0); HttpCreateUrlGroup(session, &other, 0); HttpCreateRequestQueue(two, L"KeainieAsk", NULL, 0, &queue);
    bind.RequestQueueHandle = queue; HttpSetUrlGroupProperty(group, HttpServerBindingProperty, &bind, sizeof(bind)); io = CreateIoCompletionPort(queue, NULL, 0x77, 1);
    add(L"http://localhost:%d/", port, 1);
    swprintf(text, 200, L"http://localhost:%d/", port); printf("other_group\t%lu\n", HttpAddUrlToUrlGroup(other, text, 0, 0)); swprintf(text, 200, L"http://localhost:%d/none/", port); printf("no_queue\t%lu\n", HttpAddUrlToUrlGroup(other, text, 0, 0));
    whose("no_queue", "/none/x", "localhost:" PORT);
    for (round = 0; round < 2; round++) {
        const char *what = round ? "skip" : "plain";
        if (round) SetFileCompletionNotificationModes(queue, 3);
        c = start("GET /ready HTTP/1.1\r\n" HOST END, 0, 3000); Sleep(300);
        memset(&o, 0, sizeof(o)); get(what, HTTP_NULL_ID, sizeof(HTTP_REQUEST_V2), &o); id = request->RequestId; packet(what);
        memset(&o, 0, sizeof(o)); get(what, id, sizeof(room), &o); packet(what); answer(what, 200, "OK", 0, "x", 0, NULL, NULL, NULL); told(what, c);
        memset(&o, 0, sizeof(o)); get(what, HTTP_NULL_ID, sizeof(HTTP_REQUEST_V2), &o); c = start("GET /small HTTP/1.1\r\n" HOST END, 0, 3000); packet(what); id = request->RequestId; printf("%s\tid\t%d\n", what, id != 0);
        memset(&o, 0, sizeof(o)); get(what, id, sizeof(room), &o); packet(what); answer(what, 200, "OK", 0, "y", 0, NULL, NULL, NULL); told(what, c);
        memset(&o, 0, sizeof(o)); r = HttpReceiveHttpRequest(queue, 0x1234567, 0, (void *)room, sizeof(room), NULL, &o); printf("%s\tbad_id\t%lu\n", what, r); packet(what);
    }
    memset(&o, 0, sizeof(o)); get("cancelled", HTTP_NULL_ID, sizeof(room), &o); printf("cancelled\t%d", CancelIoEx(queue, &o)); printf(" %d %lu\n", CancelIoEx(queue, &o), GetLastError()); packet("cancelled");
    c = start("POST /kept HTTP/1.1\r\n" HOST "Content-Length: 5\r\n\r\nhello", 65, 900);
    if (!get("kept", HTTP_NULL_ID, sizeof(room), NULL)) {
        line = request->ConnectionId; id = request->RequestId; memset(&o, 0, sizeof(o)); memset(&p, 0, sizeof(p));
        r = HttpWaitForDisconnect(queue, line, &p); printf("disconnect\t%lu\n", r);
        r = HttpReceiveRequestEntityBody(queue, id, 0, room + 8000, 100, NULL, &o); printf("kept\tbody\t%lu\n", r); packet("kept");
        memset(&o, 0, sizeof(o)); r = HttpReceiveRequestEntityBody(queue, id, 0, room + 8000, 100, NULL, &o); printf("kept\tend\t%lu\n", r); packet("kept"); answer("kept", 200, "OK", 0, "x", 0, NULL, NULL, NULL); told("kept", c); packet("disconnect");
        printf("disconnected\t%lu\n", HttpWaitForDisconnect(queue, line, &p));
    }
    c = start("POST /gone HTTP/1.1\r\n" HOST "Content-Length: 50\r\n\r\nhello", 0, 100);
    if (!get("left", HTTP_NULL_ID, sizeof(room), NULL)) { got = 0; id = request->RequestId; r = HttpReceiveRequestEntityBody(queue, id, 0, room + 8000, 100, &got, NULL); printf("left\tbody\t%lu %lu\n", r, got); Sleep(500); got = 0; r = HttpReceiveRequestEntityBody(queue, id, 0, room + 8000, 100, &got, NULL); printf("left\tbody\t%lu %lu\n", r, got); answer("left", 200, "OK", 0, "x", 0, NULL, NULL, NULL); } told("left", c);
    c = start("GET /away HTTP/1.1\r\n" HOST "\r\n", 0, 50); Sleep(500);
    if (!get("away", HTTP_NULL_ID, sizeof(room), NULL)) answer("away", 200, "OK", HTTP_SEND_RESPONSE_FLAG_MORE_DATA, NULL, 0, NULL, NULL, NULL), more("away", "x", 0); told("away", c);
    c = start("POST /fill HTTP/1.1\r\n" HOST "Content-Length: 9\r\n\r\nhellofill", 70, 1500);
    if (!get("fill", HTTP_NULL_ID, sizeof(room), NULL)) { id = request->RequestId; for (i = 0; i < 3; i++) { got = 0; r = HttpReceiveRequestEntityBody(queue, id, HTTP_RECEIVE_REQUEST_ENTITY_BODY_FLAG_FILL_BUFFER, room + 8000, 7, &got, NULL); printf("fill\tbody\t%lu %lu\n", r, got); } answer("fill", 200, "OK", 0, NULL, 0, NULL, NULL, NULL); } told("fill", c);
    /* 从文件里答，两块；头的全部次序 */
    c = start("GET /file HTTP/1.1\r\n" HOST END, 0, 1500);
    if (!get("file", HTTP_NULL_ID, sizeof(room), NULL)) {
        WCHAR path[MAX_PATH]; HANDLE f; HTTP_RESPONSE_V2 a = {0}; HTTP_DATA_CHUNK chunk[3] = {{0}}; DWORD n;
        GetTempPathW(MAX_PATH, path); wcscat(path, L"keainie-httpd.txt"); f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL); WriteFile(f, "0123456789", 10, &n, NULL);
        chunk[0].DataChunkType = HttpDataChunkFromFileHandle; chunk[0].FromFileHandle.FileHandle = f; chunk[0].FromFileHandle.ByteRange.StartingOffset.QuadPart = 2; chunk[0].FromFileHandle.ByteRange.Length.QuadPart = 3;
        chunk[1].DataChunkType = HttpDataChunkFromMemory; chunk[1].FromMemory.pBuffer = "-+-"; chunk[1].FromMemory.BufferLength = 3; chunk[2] = chunk[0]; chunk[2].FromFileHandle.ByteRange.Length.QuadPart = HTTP_BYTE_RANGE_TO_EOF;
        a.StatusCode = 200; a.pReason = "OK"; a.ReasonLength = 2; a.pEntityChunks = chunk; a.EntityChunkCount = 3; for (i = 0; i < 30; i++) if (i != 6 && i != 11) { static char names[30][4]; sprintf(names[i], "%d", i); a.Headers.KnownHeaders[i].pRawValue = names[i]; a.Headers.KnownHeaders[i].RawValueLength = strlen(names[i]); }
        got = 0; r = HttpSendHttpResponse(queue, request->RequestId, 0, (void *)&a, NULL, &got, NULL, 0, NULL, NULL); printf("file\tsend\t%lu %lu\n", r, got); CloseHandle(f);
    } told("file", c);
    /* 地址谁先谁后 */
    add(L"http://localhost:%d/p/", port, 2); add(L"http://+:%d/p/", port, 3); add(L"http://*:%d/p/", port, 4); add(L"http://127.0.0.1:%d/p/", port, 5); add(L"http://localhost:%d/p/q/", port, 6);
    whose("all", "/p/x", "localhost:" PORT); whose("all", "/P", "localhost:" PORT); whose("all", "/px", "localhost:" PORT); whose("all", "/p/Q/x", "localhost:" PORT); whose("all", "/p/x", "127.0.0.1:" PORT); whose("all", "/p/x", "example.com"); whose("all", "/z", "example.com");
    drop(L"http://+:%d/p/", port); whose("no_plus", "/p/x", "localhost:" PORT); whose("no_plus", "/p/q", "LocalHost"); whose("no_plus", "/p/x", "127.0.0.1:" PORT); whose("no_plus", "/p/x", "example.com"); whose("no_plus", "/q", "127.0.0.1");
    drop(L"http://127.0.0.1:%d/p/", port); whose("no_ip", "/p/x", "127.0.0.1:" PORT); whose("no_ip", "/q", "127.0.0.1");
    /* 端口已经给普通套接字占着 */
    { struct sockaddr_in at = {AF_INET}; SOCKET s = socket(AF_INET, SOCK_STREAM, 0); at.sin_port = htons(port + 1); printf("taken\t%d %d\n", bind_(s, &at), listen(s, 5)); add(L"http://localhost:%d/", port + 1, 1); add(L"http://+:%d/", port + 1, 1); closesocket(s);
      s = socket(AF_INET, SOCK_STREAM, 0); at.sin_port = htons(port + 2); at.sin_addr.s_addr = htonl(INADDR_LOOPBACK); printf("taken\t%d %d\n", bind_(s, &at), listen(s, 5)); add(L"http://localhost:%d/", port + 2, 1); closesocket(s);
      s = socket(AF_INET, SOCK_STREAM, 0); at.sin_port = htons(port); printf("takes\t%d\n", bind_(s, &at) ? WSAGetLastError() : 0); closesocket(s); }
    /* 属性 */
    for (i = 0; i <= 10; i++) { BYTE part[256]; got = 0; memset(part, 0, sizeof(part)); r = HttpQueryRequestQueueProperty(queue, i, part, sizeof(part), 0, &got, NULL); printf("query\t%d\t%lu %lu %lx", i, r, r ? 0 : got, *(ULONG *)part); got = 0; memset(part, 0, sizeof(part)); r = HttpQueryUrlGroupProperty(group, i, part, sizeof(part), &got); printf("\t%lu %lu %lx", r, r ? 0 : got, *(ULONG *)part); got = 0; memset(part, 0, sizeof(part)); r = HttpQueryServerSessionProperty(session, i, part, sizeof(part), &got); printf("\t%lu %lu %lx\n", r, r ? 0 : got, *(ULONG *)part); }
    { HTTP_TIMEOUT_LIMIT_INFO times = {{1}, 10, 11, 12, 13, 14, 1000}; ULONG length = 5000, level = Http503ResponseVerbosityFull; HTTP_STATE_INFO off = {{1}, HttpEnabledStateInactive}, on = {{1}, HttpEnabledStateActive}; HTTP_ENABLED_STATE state = HttpEnabledStateInactive; HTTP_SERVER_AUTHENTICATION_INFO basic = {{1}, HTTP_AUTH_ENABLE_BASIC};
      printf("set\t%lu %lu %lu %lu", HttpSetUrlGroupProperty(group, HttpServerTimeoutsProperty, &times, sizeof(times)), HttpSetServerSessionProperty(session, HttpServerTimeoutsProperty, &times, sizeof(times)), HttpSetRequestQueueProperty(queue, HttpServerQueueLengthProperty, &length, sizeof(length), 0, NULL), HttpSetRequestQueueProperty(queue, HttpServer503VerbosityProperty, &level, sizeof(level), 0, NULL)); printf(" %lu %lu\n", HttpSetUrlGroupProperty(group, HttpServerAuthenticationProperty, &basic, sizeof(basic)), HttpSetUrlGroupProperty(group, HttpServerStateProperty, &off, 3)); basic.AuthSchemes = 0; HttpSetUrlGroupProperty(group, HttpServerAuthenticationProperty, &basic, sizeof(basic));
      printf("state\t%lu\n", HttpSetUrlGroupProperty(group, HttpServerStateProperty, &off, sizeof(off))); SELF("group_off", "GET /x HTTP/1.1\r\n" HOST END); HttpSetUrlGroupProperty(group, HttpServerStateProperty, &on, sizeof(on)); printf("state\t%lu\n", HttpSetRequestQueueProperty(queue, HttpServerStateProperty, &state, sizeof(state), 0, NULL)); SELF("queue_off", "GET /x HTTP/1.1\r\n" HOST END); state = HttpEnabledStateActive; HttpSetRequestQueueProperty(queue, HttpServerStateProperty, &state, sizeof(state), 0, NULL); }
    { HTTP_SERVICE_CONFIG_URLACL_QUERY ask = {HttpServiceConfigQueryNext, {NULL}, 0}; got = 0; r = HttpQueryServiceConfiguration(NULL, HttpServiceConfigUrlAclInfo, &ask, sizeof(ask), NULL, 0, &got, NULL); printf("config\t%lu %lu", r, HttpFlushResponseCache(queue, L"http://localhost:" PORT_W L"/", 0, NULL)); back = HttpInitialize(two, HTTP_INITIALIZE_CONFIG, NULL); r = HttpQueryServiceConfiguration(NULL, HttpServiceConfigUrlAclInfo, &ask, sizeof(ask), NULL, 0, &got, NULL); printf(" %lu %lu\n", back, r); HttpTerminate(HTTP_INITIALIZE_CONFIG, NULL); }
    /* 关了：有名字的再开、正答到一半的、地址还登记着队列没了 */
    { HANDLE again = NULL; printf("named\t%lu", HttpCreateRequestQueue(two, L"KeainieAsk", NULL, 0, &again)); printf(" %lu", HttpCreateRequestQueue(two, L"KeainieAsk", NULL, HTTP_CREATE_REQUEST_QUEUE_FLAG_OPEN_EXISTING, &again)); if (again) printf(" %d", CloseHandle(again)); printf(" %lu\n", HttpCreateRequestQueue(two, L"KeainieNone", NULL, HTTP_CREATE_REQUEST_QUEUE_FLAG_OPEN_EXISTING, &again)); }
    c = start("GET /half HTTP/1.1\r\n" HOST "\r\n", 0, 1500); if (!get("half", HTTP_NULL_ID, sizeof(room), NULL)) answer("half", 200, "OK", HTTP_SEND_RESPONSE_FLAG_MORE_DATA, NULL, HttpHeaderContentLength, "9", NULL, NULL);
    printf("queue_closed\t%lu\n", HttpCloseRequestQueue(queue)); told("half", c); SELF("no_queue_left", "GET /x HTTP/1.1\r\n" HOST END);
    HttpCloseServerSession(session); c = start("GET /x HTTP/1.1\r\n" HOST END, 0, 500); WaitForSingleObject(c->thread, 9000); printf("session_closed\t%d\n", c->closed); printf("group_after\t%lu\n", HttpCloseUrlGroup(group)); HttpTerminate(HTTP_INITIALIZE_SERVER, NULL);
}

/* 老的一套（1.0 版）：一个句柄管到底 */
static void first(void)
{
    HTTPAPI_VERSION one = HTTPAPI_VERSION_1; WCHAR text[100]; struct Client *c;
    HttpInitialize(one, HTTP_INITIALIZE_SERVER, NULL);
    printf("one\t%lu", HttpCreateHttpHandle(&queue, 0)); swprintf(text, 100, L"http://localhost:%d/v1/", port);
    printf(" %lu", HttpAddUrl(queue, text, NULL)); printf(" %lu", HttpAddUrl(queue, text, NULL)); printf(" %lu\n", HttpRemoveUrl(queue, L"http://localhost:1/"));
    c = start("GET /v1/x HTTP/1.1\r\n" HOST END, 0, 0); if (!take("one", 0, sizeof(room))) answer("one", 200, "OK", 0, "one", 0, NULL, NULL, NULL); told("one", c);
    c = start("GET /v2/x HTTP/1.1\r\n" HOST END, 0, 1500); told("one_other", c);
    printf("one_end\t%lu %d\n", HttpRemoveUrl(queue, text), CloseHandle(queue)); HttpTerminate(HTTP_INITIALIZE_SERVER, NULL);
    c = start("GET /v1/x HTTP/1.1\r\n" HOST END, 0, 1500); WaitForSingleObject(c->thread, 9000); printf("after_all\t%d\n", c->closed);
}

int main(int count, char **args)
{
    WSADATA data; HTTPAPI_VERSION two = HTTPAPI_VERSION_2; WCHAR text[100];
    port = atoi(PORT);
    setvbuf(stdout, NULL, _IONBF, 0); WSAStartup(0x202, &data);
    printf("start\t%lu", HttpInitialize(two, HTTP_INITIALIZE_SERVER, NULL)); printf(" %lu", HttpCreateServerSession(two, &session, 0)); printf(" %lu", HttpCreateUrlGroup(session, &group, 0)); printf(" %lu\n", HttpCreateRequestQueue(two, NULL, NULL, 0, &queue));
    names();
    swprintf(text, 100, L"http://localhost:%d/", port); printf("listen\t%lu\n", HttpAddUrlToUrlGroup(group, text, 0x99, 0));
    requests(); later(); second(); first();
    return 0;
}
