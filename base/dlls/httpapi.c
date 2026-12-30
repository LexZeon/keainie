/* SPDX-License-Identifier: MIT
 * httpapi.dll（文档「HTTP Server API」）：程序自己开网页服务。.NET 的 HttpListener 就是它，很多桌面程序拿它做自己的后台、
 * 等浏览器登录完跳回来。
 *
 * 真 Windows 上这是内核里的一个驱动，几个程序能合用一个端口。这里做在程序自己的进程里头：听端口、读请求、照地址分给哪个队列、
 * 把程序答的写成字节，都在这一份里。别的进程占着同一个端口的，登记地址时答 32（和真 Windows 上端口给普通套接字占着时一样）。
 *
 * 每一条答什么照真 Windows（tools/nt-answers/httpd.c）。读请求头的在 http_head.h。
 * 请求队列的句柄是底座的 `\\.\KeainieParked`（base/crates/host/src/parked.rs）：完成端口、事件、CancelIoEx 都是它的事，
 * 这里只管什么时候做完、答什么。没给 OVERLAPPED 的就在那条线程上等。
 *
 * 没做的：https（地址登记得上，不听）、几个进程从同一队列取请求、替程序核对用户名密码、存着常用的回答（HttpAddFragmentToCache）。 */
#define HTTPAPI_LINKAGE_EXPORT
#define _WIN32_WINNT 0x0A00
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <winternl.h>
#include <http.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include "http_head.h"

/* 公开文档里有、mingw 的头文件里没有的 */
#ifndef HTTP_RECEIVE_REQUEST_FLAG_FLUSH_BODY
#define HTTP_RECEIVE_REQUEST_FLAG_FLUSH_BODY 2
#endif
#ifndef HTTP_URL_FLAG_REMOVE_ALL
#define HTTP_URL_FLAG_REMOVE_ALL 1
#endif
#define OPAQUE_FROM_NOW 0x40  /* HTTP_SEND_RESPONSE_FLAG_OPAQUE */
#define OPEN_NAMED 1          /* HTTP_CREATE_REQUEST_QUEUE_FLAG_OPEN_EXISTING */

enum { MOST_BODY = 65536, MOST_IN = MOST_HEAD + MOST_BODY, MOST_LINES = 2000 };
#define IDLE_FOR 120000  /* 真 Windows 默认两分钟没动静就关（文档「HTTP_TIMEOUT_LIMIT_INFO」） */
#define LINGER_FOR 5000  /* 答完要关的，等对面先关这么久 */
#define PENDING ((NTSTATUS)0x103)
#define TOO_SMALL ((NTSTATUS)0x80000005)
#define THE_END ((NTSTATUS)0xC0000011)
#define NO_SUCH ((NTSTATUS)0xC000023A)  /* 1229：没有这个请求，或者对面走了 */
#define CANCELLED ((NTSTATUS)0xC0000120)
#define NO_ROOM ((NTSTATUS)0xC000009A)

/* base/crates/host/src/parked.rs 的三个控制码 */
#define PARKED(function) (0x12u << 16 | (function) << 2 | 3)
#define PARK PARKED(0x801)
#define FINISH PARKED(0x802)
#define ANSWER PARKED(0x803)

typedef struct { BYTE *at; ULONG from, length, room; } Bytes;  /* 用掉的在 from 以前 */
typedef struct Wait { struct Wait *next; ULONGLONG number; BYTE *at; ULONG room, flags, bytes; ULONGLONG until; } Wait;
typedef struct Queue {
    struct Queue *next;
    HANDLE handle;
    HANDLE mapping;
    LONG local, *length;
    Wait *waiting;
    ULONG ready, verbosity;
    int off, down;  /* down：HttpShutdownRequestQueue 过了 */
    struct Group *own;  /* 1.0 版的：一个句柄管到底 */
    IO_STATUS_BLOCK watch;  /* 程序只拿 CloseHandle 关了的，靠它知道 */
} Queue;
typedef struct Group {
    struct Group *next;
    ULONGLONG id, session;
    Queue *queue;
    int off;
    HTTP_TIMEOUT_LIMIT_INFO times;
} Group;
typedef struct Url {
    struct Url *next;
    Group *group;
    HTTP_URL_CONTEXT context;
    int kind, secure, port, loops;  /* kind：谁先谁后（route）；loops：只有本机连得到 */
    WCHAR *host, *path;             /* path 不带最后的斜杠 */
    SOCKADDR_STORAGE address;       /* 写的是数字地址的 */
} Url;
typedef struct Session { struct Session *next; ULONGLONG id; } Session;
typedef struct Listener { struct Listener *next; int port, loops; SOCKET sockets[2], holds[2]; } Listener;  /* holds：见 listen_on */
typedef struct Out { struct Out *next; BYTE *data; ULONG at, length; HANDLE file; ULONGLONG from, left; } Out;
typedef struct Request {
    HTTP_REQUEST_ID id;
    Queue *queue;
    HTTP_URL_CONTEXT context;
    char *text;  /* 头的原文，head 里都指着它 */
    int text_length, cooked_length, host_length, path_length;
    WCHAR *cooked;
    ULONGLONG received, order;
    int64_t left;     /* 这一块（或者整个）正文还差多少 */
    int step;         /* 一块一块来的走到哪了，见 more_body */
    char ready, fetched, begun, answered, ended, opaque, continued, close;
    Bytes body;
    Head head;
} Request;
typedef struct Connection {
    struct Connection *next;
    SOCKET socket;
    SOCKADDR_STORAGE peer, here;
    int port;
    HTTP_CONNECTION_ID id;
    Bytes in;
    Out *out;
    ULONGLONG queued, sent, until;  /* until：到这时还没动静就关 */
    Wait *senders, *readers, *watchers;
    Request *request;
    char eof, closing, shut, dead;
} Connection;

static CRITICAL_SECTION lock;
static HANDLE wake;  /* 所有的套接字、「有事」都触发它 */
static Session *sessions;
static Group *groups;
static Url *urls;
static Queue *queues;
static Listener *listeners;
static Connection *connections;
static ULONGLONG numbers = 0x100000000ULL;
static int serving, configuring;

static void work(Connection *c);

/* ---- 字节 ---- */

static int room_for(Bytes *b, ULONG more)
{
    ULONG used = b->length - b->from;
    BYTE *bigger;
    if (b->room - b->length >= more) return 1;
    if (b->from) { memmove(b->at, b->at + b->from, used); b->from = 0; b->length = used; if (b->room - used >= more) return 1; }
    if (more > 0x40000000 || used > 0x40000000) return 0;
    bigger = realloc(b->at, used + more + 512);
    if (!bigger) return 0;
    b->at = bigger;
    b->room = used + more + 512;
    return 1;
}
static int put(Bytes *b, const void *data, ULONG length)
{
    if (!room_for(b, length)) return 0;
    memcpy(b->at + b->length, data, length);
    b->length += length;
    return 1;
}
static int say(Bytes *b, const char *text) { return put(b, text, (ULONG)strlen(text)); }
static ULONG used(const Bytes *b) { return b->length - b->from; }
static const char *first(const Bytes *b) { return (const char *)b->at + b->from; }
static void eat(Bytes *b, ULONG n) { b->from += n; if (b->from == b->length) b->from = b->length = 0; }

/* ---- 一次调用：给了 OVERLAPPED 的挂在队列的句柄上，没给的在这条线程上等 ---- */

typedef struct { HANDLE queue; OVERLAPPED *over, own; int parked; BYTE *at; ULONG size, *got; } Call;

static NTSTATUS control(HANDLE queue, OVERLAPPED *o, ULONG code, const void *in, ULONG length, void *out, ULONG room)
{
    IO_STATUS_BLOCK own = {0};
    HANDLE event = o ? o->hEvent : NULL;
    if (o) { o->Internal = PENDING; o->InternalHigh = 0; }
    return NtDeviceIoControlFile(queue, event, NULL, o && !((ULONG_PTR)event & 1) ? o : NULL, o ? (IO_STATUS_BLOCK *)o : &own, code, (void *)in, length, out, room);
}
static NTSTATUS tell(HANDLE queue, OVERLAPPED *o, ULONG code, ULONGLONG number, NTSTATUS status, ULONG information, const void *data, ULONG length, void *out, ULONG room)
{
    ULONGLONG cells[3] = {number, (ULONG)status, information}, *all = cells;
    NTSTATUS r;
    if (length) {
        all = malloc(sizeof(cells) + length);
        if (!all) return NO_ROOM;
        memcpy(all, cells, sizeof(cells));
        memcpy(all + 3, data, length);
    }
    r = control(queue, o, code, all, sizeof(cells) + length, out, room);
    if (all != cells) free(all);
    return r;
}
static Call call_of(HANDLE queue, OVERLAPPED *over, void *at, ULONG size, ULONG *got)
{
    Call c = {queue, over, {0}, 0, at, size, got};
    return c;
}
/* 当场答 */
static ULONG now(Call *c, NTSTATUS status, ULONG information, const void *data, ULONG length)
{
    if (length > c->size) length = c->size;
    if (c->over && !((ULONG)status >> 30 == 3)) return RtlNtStatusToDosError(tell(c->queue, c->over, ANSWER, 0, status, information, data, length, c->at, c->size));
    if ((ULONG)status >> 30 == 3) return RtlNtStatusToDosError(status);
    if (length) memcpy(c->at, data, length);
    if (c->got) *c->got = information;
    return RtlNtStatusToDosError(status);
}
/* 先挂着，记进 list 的最后 */
static ULONG later(Call *c, Wait **list, ULONG flags, ULONG bytes, ULONGLONG until)
{
    Wait *w = calloc(1, sizeof(*w));
    NTSTATUS r;
    if (!w) return ERROR_NOT_ENOUGH_MEMORY;
    if (!c->over) { c->own.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL); c->own.hEvent = (HANDLE)((ULONG_PTR)c->own.hEvent | 1); }
    w->number = ++numbers; w->at = c->at; w->room = c->size; w->flags = flags; w->bytes = bytes; w->until = until;
    r = control(c->queue, c->over ? c->over : &c->own, PARK, &w->number, sizeof(w->number), c->at, c->size);
    if (r != PENDING) { free(w); if (!c->over) CloseHandle((HANDLE)((ULONG_PTR)c->own.hEvent & ~(ULONG_PTR)1)); return RtlNtStatusToDosError(r); }
    c->parked = 1;
    while (*list) list = &(*list)->next;
    *list = w;
    return ERROR_IO_PENDING;
}
/* 挂着的做完。程序已经撤了的答 0 */
static int finish(HANDLE queue, Wait *w, NTSTATUS status, ULONG information, const void *data, ULONG length)
{
    int r = !tell(queue, NULL, FINISH, w->number, status, information, data, length, NULL, 0);
    free(w);
    return r;
}
static void finish_all(HANDLE queue, Wait **list, NTSTATUS status)
{
    while (*list) { Wait *w = *list; *list = w->next; finish(queue, w, status, 0, NULL, 0); }
}
static void enter(void) { EnterCriticalSection(&lock); }
/* 放开锁；没给 OVERLAPPED 又挂着的，等到做完 */
static ULONG leave(Call *c, ULONG r)
{
    LeaveCriticalSection(&lock);
    if (c && c->parked && !c->over) {
        HANDLE event = (HANDLE)((ULONG_PTR)c->own.hEvent & ~(ULONG_PTR)1);
        WaitForSingleObject(event, INFINITE);
        CloseHandle(event);
        if (c->got) *c->got = (ULONG)c->own.InternalHigh;
        return RtlNtStatusToDosError((NTSTATUS)c->own.Internal);
    }
    return r;
}

static ULONG queue_length(Queue *q);

/* ---- 找 ---- */

static void watch_queue(Queue *q);
static void close_queue(Queue *q, int handle_too);
/* 盯着的那个请求还在，句柄就还开着。不在了：句柄关了（one_end），或者只是程序撤了它所有的 */
static int still_open(Queue *q)
{
    if (*(volatile NTSTATUS *)&q->watch.Status == PENDING) return 1;
    if (tell(q->handle, NULL, FINISH, 0, 0, 0, NULL, 0, NULL, 0) != (NTSTATUS)0xC0000225) { close_queue(q, 0); return 0; }
    watch_queue(q);
    return 1;
}
static Queue *queue_of(HANDLE handle)
{
    Queue *q;
    for (q = queues; q; q = q->next) if (q->handle == handle) return still_open(q) ? q : NULL;
    return NULL;
}
static Group *group_of(ULONGLONG id)
{
    Group *g;
    for (g = groups; g; g = g->next) if (g->id == id && id) return g;
    return NULL;
}
static Connection *connection_of(Queue *q, HTTP_REQUEST_ID id)
{
    Connection *c;
    for (c = connections; c; c = c->next) if (!c->dead && c->request && c->request->id == id && c->request->queue == q && !c->request->answered) return c;
    return NULL;
}

/* ---- 请求 ---- */

static const char *const request_names[] = {"Cache-Control", "Connection", "Date", "Keep-Alive", "Pragma", "Trailer", "Transfer-Encoding", "Upgrade", "Via", "Warning", "Allow",
    "Content-Length", "Content-Type", "Content-Encoding", "Content-Language", "Content-Location", "Content-MD5", "Content-Range", "Expires", "Last-Modified", "Accept", "Accept-Charset",
    "Accept-Encoding", "Accept-Language", "Authorization", "Cookie", "Expect", "From", "Host", "If-Match", "If-Modified-Since", "If-None-Match", "If-Range", "If-Unmodified-Since",
    "Max-Forwards", "Proxy-Authorization", "Referer", "Range", "TE", "Translate", "User-Agent"};
static const char *const response_names[] = {"Accept-Ranges", "Age", "ETag", "Location", "Proxy-Authenticate", "Retry-After", "Server", "Set-Cookie", "Vary", "WWW-Authenticate"};
static const char *const verbs[] = {"OPTIONS", "GET", "HEAD", "POST", "PUT", "DELETE", "TRACE", "CONNECT", "TRACK", "MOVE", "COPY", "PROPFIND", "PROPPATCH", "MKCOL", "LOCK", "UNLOCK", "SEARCH"};
_Static_assert(sizeof(request_names) / sizeof(*request_names) == HttpHeaderRequestMaximum, "请求头的名字照 HTTP_HEADER_ID");
_Static_assert(sizeof(response_names) / sizeof(*response_names) == HttpHeaderResponseMaximum - HttpHeaderAcceptRanges, "回答的也是");
_Static_assert(sizeof(verbs) / sizeof(*verbs) == HttpVerbMaximum - HttpVerbOPTIONS, "HTTP_VERB");

static void drop_request(Connection *c)
{
    Request *r = c->request;
    if (!r) return;
    if (r->ready) r->queue->ready--;
    finish_all(r->queue->handle, &c->readers, NO_SUCH);
    free(r->text); free(r->cooked); free(r->body.at); free(r);
    c->request = NULL;
}
/* 连接没了。结构留给 serve 收 */
static void kill(Connection *c, int reset)
{
    HANDLE queue = c->request ? c->request->queue->handle : NULL;
    if (c->dead) return;
    c->dead = 1;
    if (reset) { struct linger none = {1, 0}; setsockopt(c->socket, SOL_SOCKET, SO_LINGER, (char *)&none, sizeof(none)); }
    closesocket(c->socket);
    finish_all(queue, &c->senders, NO_SUCH);
    drop_request(c);
    SetEvent(wake);
}
/* 等着断开的：等它的那个队列记在 flags 后面放不下，所以照号到每个队列里试 */
static void tell_watchers(Connection *c)
{
    while (c->watchers) {
        Wait *w = c->watchers;
        Queue *q;
        c->watchers = w->next;
        for (q = queues; q; q = q->next) if (!tell(q->handle, NULL, FINISH, w->number, 0, 0, NULL, 0, NULL, 0)) break;
        free(w);
    }
}

/* 交给程序的那一块：一个 HTTP_REQUEST，后面跟着它指着的东西。指针照放到程序那块内存以后的地址写 */
typedef struct { Bytes b; BYTE *base; int bad; } Pack;
static ULONG add(Pack *p, const void *data, ULONG length, ULONG align)
{
    static const BYTE none[16];
    ULONG at;
    if (p->b.length % align && !put(&p->b, none, align - p->b.length % align)) p->bad = 1;
    at = p->b.length;
    if (!(data ? put(&p->b, data, length) : room_for(&p->b, length))) p->bad = 1;
    else if (!data) { memset(p->b.at + at, 0, length); p->b.length += length; }
    return at;
}
static ULONG add_text(Pack *p, const void *data, ULONG length) { ULONG at = add(p, data, length, 1); add(p, "", 1, 1); return at; }

static void more_body(Connection *c);

static Pack pack(Connection *c, BYTE *base, ULONG flags, ULONG size)
{
    Request *r = c->request;
    Head *h = &r->head;
    Pack p = {{0}, base, 0};
    HTTP_REQUEST_V2 q;
    HTTP_UNKNOWN_HEADER *unknown;
    char follows[MOST_FIELDS] = {0};
    ULONG strange, at, chunk = 0;
    int i, k, others = 0;
    memset(&q, 0, sizeof(q));
    add(&p, NULL, sizeof(q), 8);
    q.ConnectionId = c->id; q.RequestId = r->id; q.UrlContext = r->context; q.RawConnectionId = c->id;
    q.Version.MajorVersion = (USHORT)h->major; q.Version.MinorVersion = (USHORT)h->minor;
    q.Verb = HttpVerbUnknown;
    for (i = 0; i < (int)(sizeof(verbs) / sizeof(*verbs)); i++) if ((int)strlen(verbs[i]) == h->verb.length && !memcmp(verbs[i], h->verb.at, h->verb.length)) q.Verb = HttpVerbOPTIONS + i;
    if (q.Verb == HttpVerbUnknown) { q.UnknownVerbLength = (USHORT)h->verb.length; q.pUnknownVerb = (char *)base + add_text(&p, h->verb.at, h->verb.length); }
    q.RawUrlLength = (USHORT)h->raw.length; q.pRawUrl = (char *)base + add_text(&p, h->raw.at, h->raw.length);
    at = add(&p, r->cooked, (r->cooked_length + 1) * sizeof(WCHAR), sizeof(WCHAR));
    q.CookedUrl.FullUrlLength = (USHORT)(r->cooked_length * sizeof(WCHAR)); q.CookedUrl.pFullUrl = (WCHAR *)(base + at);
    q.CookedUrl.HostLength = (USHORT)(r->host_length * sizeof(WCHAR)); q.CookedUrl.pHost = q.CookedUrl.pFullUrl + 7;
    q.CookedUrl.AbsPathLength = (USHORT)(r->path_length * sizeof(WCHAR)); q.CookedUrl.pAbsPath = q.CookedUrl.pHost + r->host_length;
    q.CookedUrl.QueryStringLength = (USHORT)(q.CookedUrl.FullUrlLength - 7 * sizeof(WCHAR) - q.CookedUrl.HostLength - q.CookedUrl.AbsPathLength);
    q.CookedUrl.pQueryString = q.CookedUrl.QueryStringLength ? q.CookedUrl.pAbsPath + r->path_length : NULL;
    q.Address.pRemoteAddress = (SOCKADDR *)(base + add(&p, &c->peer, sizeof(c->peer), 8));
    q.Address.pLocalAddress = (SOCKADDR *)(base + add(&p, &c->here, sizeof(c->here), 8));
    /* 同名的几行并成一个，中间「, 」 */
    for (i = 0; i < h->fields; i++) if (h->field[i].next >= 0) follows[h->field[i].next] = 1;
    unknown = calloc(h->fields + 1, sizeof(*unknown));
    if (!unknown) p.bad = 1;
    for (i = 0; i < h->fields && unknown; i++) {
        ULONG value, length;
        if (follows[i]) continue;
        value = add(&p, NULL, 0, 1);
        /* 请求行里写着整个地址的，Host 照请求行的（absolute） */
        if (same(h->field[i].name, "Host")) add(&p, h->whole_host.at, h->whole_host.length, 1);
        else for (k = i; k >= 0; k = h->field[k].next) { if (k != i) add(&p, ", ", 2, 1); add(&p, h->field[k].value.at, h->field[k].value.length, 1); }
        length = p.b.length - value;
        add(&p, "", 1, 1);
        for (k = 0; k < HttpHeaderRequestMaximum; k++) if (same(h->field[i].name, request_names[k])) break;
        if (k < HttpHeaderRequestMaximum) { q.Headers.KnownHeaders[k].RawValueLength = (USHORT)length; q.Headers.KnownHeaders[k].pRawValue = (char *)base + value; continue; }
        unknown[others].RawValueLength = (USHORT)length; unknown[others].pRawValue = (char *)base + value;
        unknown[others].NameLength = (USHORT)h->field[i].name.length; unknown[others++].pName = (char *)base + add_text(&p, h->field[i].name.at, h->field[i].name.length);
    }
    if (others) { strange = add(&p, unknown, others * sizeof(*unknown), 8); q.Headers.UnknownHeaderCount = (USHORT)others; q.Headers.pUnknownHeaders = (HTTP_UNKNOWN_HEADER *)(base + strange); }
    free(unknown);
    /* 要一起给正文的：到了多少、还放得下多少，给多少 */
    if (flags & (HTTP_RECEIVE_REQUEST_FLAG_COPY_BODY | HTTP_RECEIVE_REQUEST_FLAG_FLUSH_BODY) && used(&r->body)) chunk = add(&p, NULL, sizeof(HTTP_DATA_CHUNK), 8);
    if (chunk && !p.bad && p.b.length < size) {
        HTTP_DATA_CHUNK d;
        ULONG n = used(&r->body) < size - p.b.length ? used(&r->body) : size - p.b.length;
        memset(&d, 0, sizeof(d));
        d.DataChunkType = HttpDataChunkFromMemory; d.FromMemory.BufferLength = n; d.FromMemory.pBuffer = base + add(&p, first(&r->body), n, 1);
        if (!p.bad) { memcpy(p.b.at + chunk, &d, sizeof(d)); eat(&r->body, n); more_body(c); }
        q.EntityChunkCount = 1; q.pEntityChunks = (HTTP_DATA_CHUNK *)(base + chunk);
    }
    q.BytesReceived = r->received;
    if (!r->ended || used(&r->body)) q.Flags = HTTP_REQUEST_FLAG_MORE_ENTITY_BODY_EXISTS;
    if (!p.bad) memcpy(p.b.at, &q, sizeof(q));
    return p;
}

/* 把 c 的请求给这一次调用（w 或 call）。放不下的只给号，程序拿着号再来要 */
static ULONG hand_over(Connection *c, Wait *w, Call *call, ULONG flags)
{
    Request *r = c->request;
    HANDLE queue = r->queue->handle;
    ULONG size = w ? w->room : call->size, result = 0;
    Pack p;
    more_body(c);
    p = pack(c, w ? w->at : call->at, flags, size);
    if (p.bad) { free(p.b.at); if (w) finish(queue, w, NO_ROOM, 0, NULL, 0); return ERROR_NOT_ENOUGH_MEMORY; }
    if (r->ready) { r->ready = 0; r->queue->ready--; }
    if (p.b.length > size) {
        HTTP_REQUEST_V2 q;
        memset(&q, 0, sizeof(q));
        q.ConnectionId = c->id; q.RequestId = r->id;
        if (w) result = finish(queue, w, TOO_SMALL, p.b.length, &q, sizeof(q)) ? 0 : ERROR_OPERATION_ABORTED;
        else result = now(call, TOO_SMALL, p.b.length, &q, sizeof(q));
    } else {
        if (w) result = finish(queue, w, 0, p.b.length, p.b.at, p.b.length) ? 0 : ERROR_OPERATION_ABORTED;
        else result = now(call, 0, p.b.length, p.b.at, p.b.length);
        r->fetched = !w || !result;
    }
    free(p.b.at);
    return result;
}

/* 正文：从 in 挪到 body，一块一块来的解开。step：0 一块的开头、1 一块里面、2 一块后面的换行、3 最后那几行 */
static void more_body(Connection *c)
{
    Request *r = c->request;
    while (r && !r->ended && used(&r->body) < MOST_BODY) {
        ULONG have = used(&c->in), n = 0;
        if (r->opaque) {
            if (!have) return;
            n = have < MOST_BODY ? have : MOST_BODY;
            if (!put(&r->body, first(&c->in), n)) return;
        } else if (!r->head.chunked || r->step == 1) {
            if (r->left > 0) {
                n = MOST_BODY - used(&r->body);
                if (n > have) n = have;
                if ((int64_t)n > r->left) n = (ULONG)r->left;
                if (!n) return;
                if (!r->answered && !put(&r->body, first(&c->in), n)) return;
                r->left -= n;
            }
            if (!r->left) { if (r->head.chunked) r->step = 2; else r->ended = 1; }
        } else if (r->step == 0) {
            uint64_t size;
            int line = chunk_line(first(&c->in), (int)have, &size);
            if (line < 0) { kill(c, 0); return; }
            if (!line) return;
            n = line; r->left = (int64_t)size; r->step = size ? 1 : 3;
        } else {
            /* 换行；最后那几行（trailer）不给程序，数着别太多 */
            const char *end = memchr(first(&c->in), '\n', have);
            if (!end) { if (have > MOST_HEAD) kill(c, 0); return; }
            n = (ULONG)(end - first(&c->in)) + 1;
            if (r->step == 2) { if (n > 2) { kill(c, 0); return; } r->step = 0; }
            else if (n == 1 || (n == 2 && *first(&c->in) == '\r')) r->ended = 1;
            else if (++r->left > MOST_LINES) { kill(c, 0); return; }
        }
        r->received += n;
        eat(&c->in, n);
    }
}

/* ---- 往外写 ---- */

static int push(Connection *c, const void *data, ULONG length)
{
    Out *o = calloc(1, sizeof(*o)), **end = &c->out;
    if (!o || !(o->data = malloc(length ? length : 1))) { free(o); return 0; }
    memcpy(o->data, data, length);
    o->length = length;
    while (*end) end = &(*end)->next;
    *end = o;
    return 1;
}
static void flush(Connection *c)
{
    while (c->out && !c->dead) {
        Out *o = c->out;
        int n;
        if (o->at == o->length && o->left) {
            OVERLAPPED place = {0};
            DWORD got = 0, want = o->left < MOST_BODY ? (DWORD)o->left : MOST_BODY;
            if (!o->data && !(o->data = malloc(MOST_BODY))) { kill(c, 1); return; }
            place.Offset = (DWORD)o->from; place.OffsetHigh = (DWORD)(o->from >> 32); place.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
            if (!ReadFile(o->file, o->data, want, &got, &place) && GetLastError() == ERROR_IO_PENDING) GetOverlappedResult(o->file, &place, &got, TRUE);
            CloseHandle(place.hEvent);
            /* 说好的长度给不出来了：断开，不能让对面以为收全了 */
            if (!got) { kill(c, 1); return; }
            o->from += got; o->left -= got; o->at = 0; o->length = got;
        }
        if (o->at < o->length) {
            n = send(c->socket, (char *)o->data + o->at, o->length - o->at, 0);
            if (n < 0) { if (WSAGetLastError() != WSAEWOULDBLOCK) kill(c, 0); return; }
            o->at += n; c->sent += n;
            c->until = GetTickCount64() + IDLE_FOR;
        }
        if (o->at == o->length && !o->left) { c->out = o->next; if (o->file) CloseHandle(o->file); free(o->data); free(o); }
    }
}
static void after_flush(Connection *c)
{
    while (!c->dead && c->senders && c->senders->until <= c->sent) {
        Wait *w = c->senders;
        Queue *q;
        c->senders = w->next;
        /* 请求可能已经答完、换了下一个，队列照号试 */
        for (q = queues; q; q = q->next) if (!tell(q->handle, NULL, FINISH, w->number, 0, w->bytes, NULL, 0, NULL, 0)) break;
        free(w);
    }
    if (!c->dead && c->closing && !c->out && !c->shut) {
        c->shut = 1;
        shutdown(c->socket, SD_SEND);
        c->until = GetTickCount64() + LINGER_FOR;
    }
}

static void date_line(Bytes *b)
{
    static const char *const days[] = {"Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"}, *const months[] = {"Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"};
    SYSTEMTIME t;
    char text[64];
    GetSystemTime(&t);
    snprintf(text, sizeof(text), "Date: %s, %02u %s %04u %02u:%02u:%02u GMT\r\n", days[t.wDayOfWeek], t.wDay, months[t.wMonth - 1], t.wYear, t.wHour, t.wMinute, t.wSecond);
    say(b, text);
}
#define SERVER "Microsoft-HTTPAPI/2.0"

/* 不交给程序、自己答的：哪种毛病答哪一页（tools/nt-answers/httpd.c 的 no_host 到 long_header、one_other、group_off） */
static const struct { const char *line, *title, *heading, *text; } refusals[] = {
    [BAD_VERB] = {"400 Bad Request", "Bad Request", "Bad Request - Invalid Verb", "HTTP Error 400. The request verb is invalid."},
    [BAD_URL] = {"400 Bad Request", "Bad Request", "Bad Request - Invalid URL", "HTTP Error 400. The request URL is invalid."},
    [BAD_HOST] = {"400 Bad Request", "Bad Request", "Bad Request - Invalid Hostname", "HTTP Error 400. The request hostname is invalid."},
    [BAD_FIELD] = {"400 Bad Request", "Bad Request", "Bad Request - Invalid Header", "HTTP Error 400. The request has an invalid header name."},
    [BAD_LENGTH] = {"400 Bad Request", "Bad Request", "Bad Request - Invalid Content Length", "HTTP Error 400. There is an invalid content length or chunk length in the request."},
    [BAD_CODING] = {"501 Not Implemented", "Not Implemented", "Not Implemented", "HTTP Error 501. The request transfer encoding type is not supported."},
    [NO_LENGTH] = {"411 Length Required", "Length Required", "Length Required", "HTTP Error 411. The request must be chunked or have a content length."},
    [BAD_VERSION] = {"505 HTTP Version Not Supported", "Service Unavailable", "Version Not Supported", "HTTP Error 505. The HTTP Version in the request is not supported."},
    [LONG_URL] = {"414 Request-URI Too Long", "Request URL Too Long", "Request URL Too Long", "HTTP Error 414. The request URL is too long."},
    [LONG_HEAD] = {"400 Bad Request", "Bad Request", "Bad Request - Request Too Long", "HTTP Error 400. The size of the request headers is too long."},
    [NOT_FOUND] = {"404 Not Found", "Not Found", "Not Found", "HTTP Error 404. The requested resource is not found."},
    [UNAVAILABLE] = {"503 Service Unavailable", "Service Unavailable", "Service Unavailable", "HTTP Error 503. The service is unavailable."},
    [OFFLINE] = {"503 Service Unavailable", "Service Unavailable", "Application Offline", "HTTP Error 503. The application is offline."},
    [NO_QUEUE] = {"400 Bad Request", "Bad Request", "Bad Request", "HTTP Error 400. The request is badly formed."},
};
static void refuse(Connection *c, enum Bad bad, int bare)
{
    char page[600], head[200];
    Bytes b = {0};
    snprintf(page, sizeof(page), "<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.01//EN\"\"http://www.w3.org/TR/html4/strict.dtd\">\r\n<HTML><HEAD><TITLE>%s</TITLE>\r\n"
        "<META HTTP-EQUIV=\"Content-Type\" Content=\"text/html; charset=us-ascii\"></HEAD>\r\n<BODY><h2>%s</h2>\r\n<hr><p>%s</p>\r\n</BODY></HTML>\r\n", refusals[bad].title, refusals[bad].heading, refusals[bad].text);
    if (!bare) {
        snprintf(head, sizeof(head), "HTTP/1.1 %s\r\nContent-Type: text/html; charset=us-ascii\r\nServer: " SERVER "\r\n", refusals[bad].line);
        say(&b, head);
        date_line(&b);
        snprintf(head, sizeof(head), "Connection: close\r\nContent-Length: %u\r\n\r\n", (unsigned)strlen(page));
        say(&b, head);
    }
    say(&b, page);
    if (!push(c, b.at, b.length)) kill(c, 1);
    free(b.at);
    c->closing = 1;
}

/* ---- 照地址分给谁 ---- */

static int same_wide(const WCHAR *a, int length, const WCHAR *b, int other) { return CompareStringOrdinal(a, length, b, other, TRUE) == CSTR_EQUAL; }
/* 真 Windows 的次序：+ 最先，写着这个名字的其次，写着数字地址的（连着的是这个地址就算，不看 Host），* 最后；同一级里路长的先。
 * 有地址管着这个名字、只是路不对的答 404；没有的答 400。组没绑队列的，交给别的管得着的那个队列（no_queue） */
static Url *route(Connection *c, const WCHAR *host, int host_length, const WCHAR *path, int path_length, int bound, enum Bad *bad)
{
    Url *u, *best = NULL;
    int best_kind = 0, best_length = -1, covered = 0;
    for (u = urls; u; u = u->next) {
        int kind = u->kind, length = lstrlenW(u->path);
        if (u->port != c->port || u->secure || (bound && !u->group->queue)) continue;
        if (kind == 3 && !same_wide(host, host_length, u->host, -1)) continue;
        if (kind == 2) {
            const SOCKADDR_IN *a = (void *)&u->address, *b = (void *)&c->here;
            const SOCKADDR_IN6 *a6 = (void *)&u->address, *b6 = (void *)&c->here;
            if (a->sin_family != b->sin_family || (a->sin_family == AF_INET ? a->sin_addr.s_addr != b->sin_addr.s_addr : memcmp(&a6->sin6_addr, &b6->sin6_addr, 16) != 0)) continue;
        }
        covered = 1;
        if (length > path_length || !same_wide(path, length, u->path, length) || (length < path_length && path[length] != '/')) continue;
        if (kind > best_kind || (kind == best_kind && length > best_length)) { best = u; best_kind = kind; best_length = length; }
    }
    *bad = best ? GOOD : covered ? NOT_FOUND : BAD_HOST;
    if (best && best->group->off) *bad = UNAVAILABLE;
    else if (best && bound && best->group->queue->off) *bad = OFFLINE;
    return best;
}

/* 一个请求的头到齐了 */
static void begin(Connection *c, int length)
{
    Request *r = calloc(1, sizeof(*r));
    char port[8];
    int i, n, room;
    enum Bad bad;
    Url *url;
    HTTP_URL_CONTEXT context = 0;
    if (!r || !(r->text = malloc(length))) { free(r); kill(c, 1); return; }
    memcpy(r->text, first(&c->in), length);
    eat(&c->in, length);
    bad = read_head(r->text, length, &r->head);
    if (bad) { int bare = !r->head.major && bad != BAD_VERB; free(r->text); free(r); refuse(c, bad, bare); return; }
    /* 整个地址：名字照 Host 写的，端口照真连着的那个 */
    room = 7 + r->head.host.length + 8 + r->head.path.length + 2 + r->head.query.length + 1;
    if (!(r->cooked = malloc(room * sizeof(WCHAR)))) { free(r->text); free(r); kill(c, 1); return; }
    memcpy(r->cooked, L"http://", 7 * sizeof(WCHAR));
    for (n = 7, i = 0; i < r->head.host.length; i++) r->cooked[n++] = (BYTE)r->head.host.at[i];
    snprintf(port, sizeof(port), ":%u", (USHORT)c->port);
    for (i = 0; port[i]; i++) r->cooked[n++] = port[i];
    r->host_length = n - 7;
    r->path_length = cook_path(r->head.path, r->cooked + n);
    url = route(c, r->cooked + 7, r->head.host.length, r->cooked + n, r->path_length, 0, &bad);
    if (!bad) { context = url->context; url = route(c, r->cooked + 7, r->head.host.length, r->cooked + n, r->path_length, 1, &bad); if (!url) bad = NO_QUEUE; }
    n += r->path_length;
    for (i = 0; i < r->head.query.length; i++) r->cooked[n++] = (BYTE)r->head.query.at[i];
    r->cooked[n] = 0;
    r->cooked_length = n;
    if (!bad && url->group->queue->ready >= queue_length(url->group->queue)) bad = UNAVAILABLE;
    if (bad) { free(r->cooked); free(r->text); free(r); refuse(c, bad, 0); return; }
    r->id = ++numbers;
    r->queue = url->group->queue;
    r->context = context;
    r->text_length = length;
    r->received = length;
    r->left = r->head.length > 0 ? r->head.length : 0;
    r->ended = !r->left && !r->head.chunked;
    r->close = r->head.close || (r->head.minor == 0 && !r->head.keep);
    c->request = r;
    more_body(c);
    if (c->dead) return;
    while (r->queue->waiting) {
        Wait *w = r->queue->waiting;
        r->queue->waiting = w->next;
        if (!hand_over(c, w, NULL, w->flags)) return;
    }
    r->ready = 1;
    r->queue->ready++;
}

/* 等正文的：有了就给；要「装满」的等到装满或者没了 */
static NTSTATUS body_now(Connection *c, ULONG room, ULONG flags, ULONG *n)
{
    Request *r = c->request;
    ULONG have = used(&r->body);
    *n = have < room ? have : room;
    if (have && (!(flags & HTTP_RECEIVE_REQUEST_ENTITY_BODY_FLAG_FILL_BUFFER) || have >= room || r->ended || have >= MOST_BODY)) return 0;
    if (r->ended && !have) return THE_END;
    return c->eof ? NO_SUCH : PENDING;
}
static void serve_readers(Connection *c)
{
    while (!c->dead && c->request && c->readers) {
        Wait *w = c->readers;
        ULONG n;
        NTSTATUS s = body_now(c, w->room, w->flags, &n);
        if (s == PENDING) return;
        c->readers = w->next;
        if (finish(c->request->queue->handle, w, s, s ? 0 : n, first(&c->request->body), s ? 0 : n) && !s) { eat(&c->request->body, n); more_body(c); }
    }
}

/* 这条连接现在能往前走多少走多少：读、拆、给、写 */
static void work(Connection *c)
{
    int moved = 1;
    while (moved && !c->dead) {
        moved = 0;
        while (!c->eof && used(&c->in) < MOST_IN) {
            int n;
            if (!room_for(&c->in, 16384)) { kill(c, 1); return; }
            n = recv(c->socket, (char *)c->in.at + c->in.length, c->in.room - c->in.length, 0);
            if (n > 0) { c->in.length += n; c->until = GetTickCount64() + IDLE_FOR; if (c->shut) c->in.from = c->in.length = 0; moved = 1; }
            else if (n == 0) { c->eof = 1; moved = 1; tell_watchers(c); }
            else if (WSAGetLastError() == WSAEWOULDBLOCK) break;
            else { kill(c, 0); return; }
        }
        if (c->shut || c->closing) {
            if (c->shut && c->eof) kill(c, 0);
        } else if (c->request) {
            Request *r = c->request;
            if (r->answered) r->body.from = r->body.length = 0;
            more_body(c);
            if (c->dead) return;
            serve_readers(c);
            if (c->dead) return;
            if (r->answered && r->ended) { drop_request(c); moved = 1; }
            /* 正文到一半对面就走了：这个请求没了（left） */
            else if (c->eof && !r->ended && !used(&c->in)) { kill(c, 0); return; }
        } else {
            const char *at = first(&c->in);
            int have = (int)used(&c->in), end, i;
            while (have && (*at == '\r' || *at == '\n')) { eat(&c->in, 1); at = first(&c->in); have--; }
            if (!have) { if (c->eof) { c->closing = 1; if (!c->out) { kill(c, 0); return; } } }
            else if ((end = head_end(at, have)) != 0) { if (end > MOST_HEAD) refuse(c, memchr(at, '\n', MOST_HEAD) ? LONG_HEAD : LONG_URL, 0); else begin(c, end); moved = 1; }
            else if (have > MOST_HEAD) { refuse(c, memchr(at, '\n', MOST_HEAD) ? LONG_HEAD : LONG_URL, 0); moved = 1; }
            else if (c->eof) { kill(c, 0); return; }
            else {
                /* 不是在说 HTTP 的（别的程序连错了、https 打到 http 上）：不用等一整个头 */
                for (i = 0; i < have && i < 256 && at[i] != ' ' && at[i] != '\r' && at[i] != '\n'; i++) {}
                if (i && !is_token((Text){at, i})) { refuse(c, BAD_VERB, 0); moved = 1; }
            }
        }
        if (c->dead) return;
        flush(c);
        if (c->dead) return;
        after_flush(c);
    }
}

/* ---- 听端口的那条线程 ---- */

static void release(Connection *c)
{
    tell_watchers(c);
    while (c->out) { Out *o = c->out; c->out = o->next; if (o->file) CloseHandle(o->file); free(o->data); free(o); }
    free(c->in.at);
    free(c);
}
static void welcome(SOCKET s, int port)
{
    Connection *c = calloc(1, sizeof(*c));
    int yes = 1, length = sizeof(c->here);
    if (!c) { closesocket(s); return; }
    c->socket = s; c->port = port; c->id = ++numbers; c->until = GetTickCount64() + IDLE_FOR;
    getsockname(s, (SOCKADDR *)&c->here, &length);
    length = sizeof(c->peer);
    getpeername(s, (SOCKADDR *)&c->peer, &length);
    setsockopt(s, IPPROTO_TCP, TCP_NODELAY, (char *)&yes, sizeof(yes));
    WSAEventSelect(s, wake, FD_READ | FD_WRITE | FD_CLOSE);
    c->next = connections;
    connections = c;
    work(c);
}
static DWORD WINAPI serve(void *unused)
{
    (void)unused;
    for (;;) {
        ULONGLONG at, until = ~0ULL;
        Connection *c, **from;
        Listener *l;
        Queue *q, *next;
        int i;
        enter();
        for (q = queues; q; q = next) {
            next = q->next;
            still_open(q);
        }
        for (l = listeners; l; l = l->next) for (i = 0; i < 2; i++) {
            SOCKET s;
            while (l->sockets[i] != INVALID_SOCKET && (s = accept(l->sockets[i], NULL, NULL)) != INVALID_SOCKET) welcome(s, l->port);
        }
        at = GetTickCount64();
        for (c = connections; c; c = c->next) {
            if (!c->dead) work(c);
            /* 请求在程序手上的不催；别的到点就关 */
            if (!c->dead && (!c->request || c->request->answered || c->out || c->readers)) { if (at >= c->until) kill(c, 1); else if (c->until < until) until = c->until; }
        }
        for (from = &connections; *from;) { c = *from; if (c->dead) { *from = c->next; release(c); } else from = &c->next; }
        LeaveCriticalSection(&lock);
        WaitForSingleObject(wake, until == ~0ULL ? INFINITE : (DWORD)(until - at));
    }
    return 0;
}

/* 盯着队列的句柄：挂一个请求在上面，句柄关了它就给撤掉。它的事件就是 wake（提的时候会把事件复原，所以再触发一下） */
static void watch_queue(Queue *q)
{
    ULONGLONG number = ++numbers;
    q->watch.Status = PENDING;
    if (NtDeviceIoControlFile(q->handle, wake, NULL, NULL, &q->watch, PARK, &number, sizeof(number), NULL, 0) != PENDING) q->watch.Status = CANCELLED;
    SetEvent(wake);
}

/* httpd.c 的 taken、takes。只听回环时，留给 Mac 占位的全地址套接字不独占，
 * 由真正监听的那一个在底座里独占整个端口。控制码见 base_nt::socket::BIND_LOOPBACK。 */
#define BIND_LOOPBACK (0x12u << 16 | 402u << 2)
enum Binding { HOLD, LOCAL_ONLY, EVERYWHERE };
static SOCKET bound_to(int family, const SOCKADDR *at, int size, enum Binding how)
{
    int yes = 1;
    SOCKET s = socket(family, SOCK_STREAM, IPPROTO_TCP);
    if (s == INVALID_SOCKET) return s;
    if (how != HOLD && setsockopt(s, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, (char *)&yes, sizeof(yes))) goto failed;
    if (family == AF_INET6) setsockopt(s, IPPROTO_IPV6, IPV6_V6ONLY, (char *)&yes, sizeof(yes));
    if (how == LOCAL_ONLY) {
        IO_STATUS_BLOCK io;
        if (!NtDeviceIoControlFile((HANDLE)s, NULL, NULL, NULL, &io, BIND_LOOPBACK, (void *)at, size, NULL, 0)) return s;
    } else if (!bind(s, at, size)) return s;
failed:
    closesocket(s);
    return INVALID_SOCKET;
}
/* 只听本机的，也把这个端口在所有地址上占住（只占不听）：真 Windows 上一个端口给了网页服务，别的程序就用不了，反过来也是（taken、takes） */
static int listen_on(Listener *l, int family, int loops)
{
    SOCKADDR_STORAGE at = {0};
    SOCKADDR_IN *a = (void *)&at;
    SOCKADDR_IN6 *a6 = (void *)&at;
    int six = family == AF_INET6, size = six ? sizeof(*a6) : sizeof(*a);
    SOCKET s;
    at.ss_family = (short)family;
    if (six) a6->sin6_port = htons((USHORT)l->port); else a->sin_port = htons((USHORT)l->port);
    if (loops) {
        l->holds[six] = bound_to(family, (SOCKADDR *)&at, size, HOLD);
        if (l->holds[six] == INVALID_SOCKET) return 0;
        if (six) a6->sin6_addr = in6addr_loopback; else a->sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    }
    s = bound_to(family, (SOCKADDR *)&at, size, loops ? LOCAL_ONLY : EVERYWHERE);
    if (s == INVALID_SOCKET || listen(s, SOMAXCONN) || WSAEventSelect(s, wake, FD_ACCEPT)) {
        if (s != INVALID_SOCKET) closesocket(s);
        if (loops) { closesocket(l->holds[six]); l->holds[six] = INVALID_SOCKET; }
        return 0;
    }
    l->sockets[six] = s;
    return 1;
}
static void hush(Listener *l)
{
    SOCKET *all[] = {&l->sockets[0], &l->sockets[1], &l->holds[0], &l->holds[1]};
    int i;
    for (i = 0; i < 4; i++) { if (*all[i] != INVALID_SOCKET) closesocket(*all[i]); *all[i] = INVALID_SOCKET; }
}
/* 照登记着的地址，这个端口该怎么听：没人要就不听，都只要本机的只听本机的（Mac 的防火墙也就不会来问）。听不了答 0 */
static int relisten(int port)
{
    Listener **from = &listeners, *l;
    Url *u;
    int wanted = 0, loops = 1;
    for (u = urls; u; u = u->next) if (u->port == port && !u->secure) { wanted = 1; loops &= u->loops; }
    while (*from && (*from)->port != port) from = &(*from)->next;
    l = *from;
    if (!wanted) { if (l) { hush(l); *from = l->next; free(l); } return 1; }
    if (l && l->loops == loops) return 1;
    if (!l) {
        if (!(l = calloc(1, sizeof(*l)))) return 0;
        l->port = port; l->sockets[0] = l->sockets[1] = l->holds[0] = l->holds[1] = INVALID_SOCKET; l->next = listeners; l->loops = -1;
        listeners = l;
    }
    hush(l);
    if (!listen_on(l, AF_INET, loops)) {
        if (l->loops >= 0 && listen_on(l, AF_INET, l->loops)) { listen_on(l, AF_INET6, l->loops); return 0; }
        for (from = &listeners; *from != l;) from = &(*from)->next;
        *from = l->next;
        hush(l);
        free(l);
        return 0;
    }
    listen_on(l, AF_INET6, loops);
    l->loops = loops;
    if (!serving) {
        HMODULE me;
        HANDLE thread;
        /* 线程一直在，dll 不能给卸掉 */
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN, (const WCHAR *)serve, &me);
        thread = CreateThread(NULL, 0, serve, NULL, 0, NULL);
        if (thread) { serving = 1; CloseHandle(thread); }
    }
    SetEvent(wake);
    return 1;
}

/* ---- 地址、组、队列 ---- */

static Url *read_url(const WCHAR *text)
{
    Url *u;
    const WCHAR *host, *end, *p;
    int port = 0, digits = 0, length;
    if (!text) return NULL;
    if (!(u = calloc(1, sizeof(*u)))) return NULL;
    if (same_wide(text, min(lstrlenW(text), 7), L"http://", 7)) host = text + 7;
    else if (same_wide(text, min(lstrlenW(text), 8), L"https://", 8)) { host = text + 8; u->secure = 1; }
    else goto bad;
    end = host;
    if (*end == '[') { while (*end && *end != ']') end++; if (*end) end++; }
    while (*end && *end != ':' && *end != '/') end++;
    if (end == host || *end != ':') goto bad;
    for (p = end + 1; *p >= '0' && *p <= '9' && digits < 6; p++, digits++) port = port * 10 + (*p - '0');
    if (!digits || port < 1 || port > 65535 || *p != '/') goto bad;
    length = lstrlenW(p);
    if (length > MOST_HEAD || wcspbrk(p, L"%?#\\") || wcsstr(p, L"//")) goto bad;
    u->port = port;
    if (length && p[length - 1] == '/') length--;
    u->path = calloc(length + 1, sizeof(WCHAR));
    u->host = calloc(end - host + 1, sizeof(WCHAR));
    if (!u->path || !u->host) goto bad;
    memcpy(u->path, p, length * sizeof(WCHAR));
    memcpy(u->host, host, (end - host) * sizeof(WCHAR));
    u->kind = 3;
    if (!wcscmp(u->host, L"+")) u->kind = 4;
    else if (!wcscmp(u->host, L"*")) u->kind = 1;
    else if (same_wide(u->host, -1, L"localhost", -1)) u->loops = 1;
    else {
        SOCKADDR_IN *a = (void *)&u->address;
        SOCKADDR_IN6 *a6 = (void *)&u->address;
        WCHAR six[64] = {0};
        if (InetPtonW(AF_INET, u->host, &a->sin_addr) == 1) { a->sin_family = AF_INET; u->kind = 2; u->loops = (ntohl(a->sin_addr.s_addr) >> 24) == 127; }
        else if (*u->host == '[' && end - host < 60) {
            memcpy(six, u->host + 1, (end - host - 2) * sizeof(WCHAR));
            if (InetPtonW(AF_INET6, six, &a6->sin6_addr) != 1) goto bad;
            a6->sin6_family = AF_INET6; u->kind = 2; u->loops = IN6_IS_ADDR_LOOPBACK(&a6->sin6_addr);
        }
    }
    return u;
bad:
    free(u->path); free(u->host); free(u);
    return NULL;
}
static void free_url(Url *u) { free(u->path); free(u->host); free(u); }
static int same_url(const Url *a, const Url *b) { return a->port == b->port && a->secure == b->secure && same_wide(a->host, -1, b->host, -1) && same_wide(a->path, -1, b->path, -1); }

static ULONG add_url(Group *g, const WCHAR *text, HTTP_URL_CONTEXT context)
{
    Url *u = read_url(text), *other;
    if (!u) return ERROR_INVALID_PARAMETER;
    for (other = urls; other; other = other->next) if (same_url(other, u)) { free_url(u); return ERROR_ALREADY_EXISTS; }
    u->group = g; u->context = context; u->next = urls;
    urls = u;
    if (!relisten(u->port)) { urls = u->next; free_url(u); return ERROR_SHARING_VIOLATION; }
    return 0;
}
static ULONG remove_url(Group *g, const WCHAR *text)
{
    Url *wanted = read_url(text), **from;
    if (!wanted) return ERROR_INVALID_PARAMETER;
    for (from = &urls; *from; from = &(*from)->next) if ((*from)->group == g && same_url(*from, wanted)) {
        Url *u = *from;
        *from = u->next;
        relisten(u->port);
        free_url(u); free_url(wanted);
        return 0;
    }
    free_url(wanted);
    return ERROR_FILE_NOT_FOUND;
}
static void remove_urls(Group *g)
{
    Url **from = &urls;
    while (*from) { Url *u = *from; if (u->group == g) { *from = u->next; relisten(u->port); free_url(u); } else from = &u->next; }
}
static Group *new_group(ULONGLONG session)
{
    Group *g = calloc(1, sizeof(*g));
    if (!g) return NULL;
    g->id = ++numbers; g->session = session; g->next = groups;
    groups = g;
    return g;
}
static void close_group(Group *g)
{
    Group **from = &groups;
    remove_urls(g);
    while (*from != g) from = &(*from)->next;
    *from = g->next;
    free(g);
}
/* HttpCreateRequestQueue、httpd.c 的 named 和 httpqueue.c：同名队列共用长度，各自关句柄。
 * CreateFileMappingW 建的匿名页初值是零。把默认的 1000 存成零，免得刚打开的一方
 * 赶在创建者填初值以前写入，随后丢掉那次设置。只共享一个 LONG，不共享进程里的地址。 */
#define DEFAULT_LENGTH 1000u
static ULONG queue_length(Queue *q)
{
    return (ULONG)InterlockedCompareExchange(q->length, 0, 0) ^ DEFAULT_LENGTH;
}
static ULONG share_length(Queue *q, const WCHAR *name, int existing)
{
    static const WCHAR prefix[] = L"Keainie.HttpQueue.";
    WCHAR *key;
    ULONG error;
    size_t n = lstrlenW(name);
    key = malloc(sizeof(prefix) + n * sizeof(WCHAR));
    if (!key) return ERROR_NOT_ENOUGH_MEMORY;
    memcpy(key, prefix, sizeof(prefix));
    memcpy(key + ARRAYSIZE(prefix) - 1, name, (n + 1) * sizeof(WCHAR));
    CharUpperBuffW(key + ARRAYSIZE(prefix) - 1, n);
    if (existing) q->mapping = OpenFileMappingW(FILE_MAP_WRITE, FALSE, key);
    else q->mapping = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, sizeof(LONG), key);
    error = GetLastError();
    free(key);
    if (!q->mapping) return error;
    if (!existing && error == ERROR_ALREADY_EXISTS) return error;
    q->length = MapViewOfFile(q->mapping, FILE_MAP_WRITE, 0, 0, sizeof(LONG));
    return q->length ? 0 : GetLastError();
}

static ULONG new_queue(const WCHAR *name, int existing, Queue **result)
{
    Queue *q, *next;
    ULONG error = 0;
    /* 程序也能用 CloseHandle 直接关。再开同名队列以前，先放下已经关掉的那份映射。 */
    if (name) for (q = queues; q; q = next) {
        next = q->next;
        if (q->mapping) still_open(q);
    }
    q = calloc(1, sizeof(*q));
    if (!q) return ERROR_NOT_ENOUGH_MEMORY;
    if (name) error = share_length(q, name, existing);
    else q->length = &q->local;
    if (error) goto failed;
    q->handle = CreateFileW(L"\\\\.\\KeainieParked", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, NULL);
    if (q->handle == INVALID_HANDLE_VALUE) { error = GetLastError(); goto failed; }
    q->next = queues;
    queues = q;
    watch_queue(q);
    *result = q;
    return 0;
failed:
    if (q->mapping) {
        if (q->length) UnmapViewOfFile(q->length);
        CloseHandle(q->mapping);
    }
    free(q);
    return error;
}
/* 队列没了：等着的撤掉，它手上的连接断开，地址还在组里、谁也不接 */
static void close_queue(Queue *q, int handle_too)
{
    Queue **from = &queues;
    Connection *c;
    Group *g;
    for (c = connections; c; c = c->next) if (!c->dead && c->request && c->request->queue == q) kill(c, 1);
    if (q->own) close_group(q->own);
    for (g = groups; g; g = g->next) if (g->queue == q) g->queue = NULL;
    while (q->waiting) { Wait *w = q->waiting; q->waiting = w->next; free(w); }
    while (*from != q) from = &(*from)->next;
    *from = q->next;
    /* 挂着的、盯着的那个，关句柄的时候底座都撤掉；写进 q 的那一下在关完以前 */
    if (handle_too) CloseHandle(q->handle);
    if (q->mapping) { UnmapViewOfFile(q->length); CloseHandle(q->mapping); }
    free(q);
}

/* ---- 导出的函数 ---- */

BOOL WINAPI DllMain(HINSTANCE module, DWORD reason, void *reserved)
{
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        DisableThreadLibraryCalls(module);
        InitializeCriticalSection(&lock);
        wake = CreateEventW(NULL, FALSE, FALSE, NULL);
    }
    return TRUE;
}

static int good_version(HTTPAPI_VERSION v) { return v.HttpApiMajorVersion == 1 || v.HttpApiMajorVersion == 2; }

ULONG WINAPI HttpInitialize(HTTPAPI_VERSION version, ULONG flags, void *reserved)
{
    WSADATA data;
    if (!good_version(version)) return ERROR_INVALID_DLL;
    if (reserved || flags & ~(ULONG)(HTTP_INITIALIZE_SERVER | HTTP_INITIALIZE_CONFIG)) return ERROR_INVALID_PARAMETER;
    if (flags & HTTP_INITIALIZE_CONFIG) InterlockedIncrement((LONG *)&configuring);
    return WSAStartup(0x202, &data);
}
ULONG WINAPI HttpTerminate(ULONG flags, void *reserved)
{
    if (reserved || flags & ~(ULONG)(HTTP_INITIALIZE_SERVER | HTTP_INITIALIZE_CONFIG)) return ERROR_INVALID_PARAMETER;
    if (flags & HTTP_INITIALIZE_CONFIG && InterlockedDecrement((LONG *)&configuring) < 0) configuring = 0;
    WSACleanup();
    return 0;
}

ULONG WINAPI HttpCreateServerSession(HTTPAPI_VERSION version, HTTP_SERVER_SESSION_ID *id, ULONG reserved)
{
    Session *s;
    if (!good_version(version)) return ERROR_REVISION_MISMATCH;
    if (!id || reserved) return ERROR_INVALID_PARAMETER;
    if (!(s = calloc(1, sizeof(*s)))) return ERROR_NOT_ENOUGH_MEMORY;
    enter();
    *id = s->id = ++numbers;
    s->next = sessions;
    sessions = s;
    return leave(NULL, 0);
}
ULONG WINAPI HttpCloseServerSession(HTTP_SERVER_SESSION_ID id)
{
    Session **from, *s;
    Group *g, *next;
    enter();
    for (from = &sessions; *from && (*from)->id != id;) from = &(*from)->next;
    if (!(s = *from)) return leave(NULL, ERROR_INVALID_PARAMETER);
    for (g = groups; g; g = next) { next = g->next; if (g->session == id) close_group(g); }
    *from = s->next;
    free(s);
    return leave(NULL, 0);
}
ULONG WINAPI HttpCreateUrlGroup(HTTP_SERVER_SESSION_ID session, HTTP_URL_GROUP_ID *id, ULONG reserved)
{
    Session *s;
    Group *g;
    if (!id || reserved) return ERROR_INVALID_PARAMETER;
    enter();
    for (s = sessions; s && s->id != session;) s = s->next;
    if (!s) return leave(NULL, ERROR_INVALID_PARAMETER);
    g = new_group(session);
    if (g) *id = g->id;
    return leave(NULL, g ? 0 : ERROR_NOT_ENOUGH_MEMORY);
}
ULONG WINAPI HttpCloseUrlGroup(HTTP_URL_GROUP_ID id)
{
    Group *g;
    enter();
    if ((g = group_of(id)) != NULL) close_group(g);
    return leave(NULL, g ? 0 : ERROR_INVALID_PARAMETER);
}
ULONG WINAPI HttpAddUrlToUrlGroup(HTTP_URL_GROUP_ID id, const WCHAR *url, HTTP_URL_CONTEXT context, ULONG reserved)
{
    Group *g;
    if (reserved) return ERROR_INVALID_PARAMETER;
    enter();
    g = group_of(id);
    return leave(NULL, g ? add_url(g, url, context) : ERROR_INVALID_PARAMETER);
}
ULONG WINAPI HttpRemoveUrlFromUrlGroup(HTTP_URL_GROUP_ID id, const WCHAR *url, ULONG flags)
{
    Group *g;
    ULONG r = 0;
    if (flags & ~(ULONG)HTTP_URL_FLAG_REMOVE_ALL || (flags && url)) return ERROR_INVALID_PARAMETER;
    enter();
    if (!(g = group_of(id))) r = ERROR_INVALID_PARAMETER;
    else if (flags) remove_urls(g);
    else r = remove_url(g, url);
    return leave(NULL, r);
}

ULONG WINAPI HttpCreateRequestQueue(HTTPAPI_VERSION version, const WCHAR *name, SECURITY_ATTRIBUTES *security, ULONG flags, HANDLE *handle)
{
    Queue *q;
    ULONG r = 0;
    if (!good_version(version)) return ERROR_REVISION_MISMATCH;
    if (!handle || flags & ~3u) return ERROR_INVALID_PARAMETER;
    enter();
    if (!name && (flags & OPEN_NAMED)) r = ERROR_FILE_NOT_FOUND;
    else r = new_queue(name, flags & OPEN_NAMED, &q);
    if (!r) {
        *handle = q->handle;
        if (security && security->bInheritHandle) SetHandleInformation(q->handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    }
    return leave(NULL, r);
}
ULONG WINAPI HttpCloseRequestQueue(HANDLE handle)
{
    Queue *q;
    enter();
    if ((q = queue_of(handle)) != NULL) close_queue(q, 1);
    return leave(NULL, q ? 0 : ERROR_INVALID_HANDLE);
}
ULONG WINAPI HttpShutdownRequestQueue(HANDLE handle)
{
    Queue *q;
    enter();
    if ((q = queue_of(handle)) != NULL) { q->down = 1; finish_all(handle, &q->waiting, CANCELLED); }
    return leave(NULL, q ? 0 : ERROR_INVALID_HANDLE);
}

ULONG WINAPI HttpCreateHttpHandle(HANDLE *handle, ULONG reserved)
{
    Queue *q;
    ULONG error;
    if (!handle || reserved) return ERROR_INVALID_PARAMETER;
    enter();
    error = new_queue(NULL, 0, &q);
    if (!error) { *handle = q->handle; if ((q->own = new_group(0)) != NULL) q->own->queue = q; }
    return leave(NULL, error);
}
ULONG WINAPI HttpAddUrl(HANDLE handle, const WCHAR *url, void *reserved)
{
    Queue *q;
    if (reserved) return ERROR_INVALID_PARAMETER;
    enter();
    q = queue_of(handle);
    return leave(NULL, !q ? ERROR_INVALID_HANDLE : !q->own ? ERROR_INVALID_PARAMETER : add_url(q->own, url, 0));
}
ULONG WINAPI HttpRemoveUrl(HANDLE handle, const WCHAR *url)
{
    Queue *q;
    enter();
    q = queue_of(handle);
    return leave(NULL, !q ? ERROR_INVALID_HANDLE : !q->own ? ERROR_INVALID_PARAMETER : remove_url(q->own, url));
}

ULONG WINAPI HttpReceiveHttpRequest(HANDLE handle, HTTP_REQUEST_ID id, ULONG flags, HTTP_REQUEST *buffer, ULONG size, ULONG *got, OVERLAPPED *over)
{
    Call call = call_of(handle, over, buffer, size, got);
    Connection *c, *oldest = NULL;
    Queue *q;
    if (!buffer || size < sizeof(HTTP_REQUEST_V1)) return ERROR_INVALID_PARAMETER;
    enter();
    q = queue_of(handle);
    if (!q || q->down) return leave(NULL, ERROR_INVALID_HANDLE);
    if (id) {
        c = connection_of(q, id);
        if (c && !c->request->fetched) return leave(NULL, hand_over(c, NULL, &call, flags));
        /* 拿过了又来拿的，真 Windows 把连接断了（thrice） */
        if (c) kill(c, 1);
        return leave(NULL, ERROR_CONNECTION_INVALID);
    }
    /* 号是一个个往上加的：最小的先来 */
    if (q->ready) for (c = connections; c; c = c->next) if (!c->dead && c->request && c->request->ready && c->request->queue == q && (!oldest || c->request->id < oldest->request->id)) oldest = c;
    if (oldest) { ULONG r = hand_over(oldest, NULL, &call, flags); if (!oldest->dead) work(oldest); return leave(NULL, r); }
    return leave(&call, later(&call, &q->waiting, flags, 0, 0));
}

ULONG WINAPI HttpReceiveRequestEntityBody(HANDLE handle, HTTP_REQUEST_ID id, ULONG flags, void *buffer, ULONG size, ULONG *got, OVERLAPPED *over)
{
    Call call = call_of(handle, over, buffer, size, got);
    Connection *c;
    Queue *q;
    Request *r;
    NTSTATUS s;
    ULONG n, result;
    if (got) *got = 0;
    enter();
    if (!(q = queue_of(handle))) return leave(NULL, ERROR_INVALID_HANDLE);
    if (!(c = connection_of(q, id))) return leave(NULL, ERROR_CONNECTION_INVALID);
    if (!buffer || !size) return leave(NULL, ERROR_INVALID_PARAMETER);
    more_body(c);
    if (c->dead) return leave(NULL, ERROR_CONNECTION_INVALID);
    r = c->request;
    s = c->readers ? PENDING : body_now(c, size, flags, &n);
    if (s != PENDING) {
        result = now(&call, s, s ? 0 : n, first(&r->body), s ? 0 : n);
        if (!s) { eat(&r->body, n); work(c); }
        return leave(NULL, result);
    }
    result = later(&call, &c->readers, flags, 0, 0);
    /* 对面在等我们点头才发正文（Expect: 100-continue） */
    if (r->head.expects && !r->continued && !r->begun && r->received == (ULONGLONG)r->text_length) { r->continued = 1; if (!push(c, "HTTP/1.1 100 Continue\r\n\r\n", 25)) kill(c, 1); }
    c->until = GetTickCount64() + IDLE_FOR;
    SetEvent(wake);
    work(c);
    return leave(&call, result);
}

/* 几块正文：量一共多长；写到 out 后面 */
static ULONG measure(const HTTP_DATA_CHUNK *chunks, USHORT count, ULONGLONG *total)
{
    USHORT i;
    for (*total = 0, i = 0; i < count; i++) {
        if (chunks[i].DataChunkType == HttpDataChunkFromMemory) *total += chunks[i].FromMemory.BufferLength;
        else if (chunks[i].DataChunkType == HttpDataChunkFromFileHandle) {
            const HTTP_BYTE_RANGE *b = &chunks[i].FromFileHandle.ByteRange;
            LARGE_INTEGER size;
            if (b->Length.QuadPart != HTTP_BYTE_RANGE_TO_EOF) { *total += b->Length.QuadPart; continue; }
            if (!GetFileSizeEx(chunks[i].FromFileHandle.FileHandle, &size)) return GetLastError();
            if ((ULONGLONG)size.QuadPart < b->StartingOffset.QuadPart) return ERROR_HANDLE_EOF;
            *total += size.QuadPart - b->StartingOffset.QuadPart;
        } else return ERROR_NOT_SUPPORTED;
    }
    return 0;
}
static int push_chunks(Connection *c, const HTTP_DATA_CHUNK *chunks, USHORT count)
{
    USHORT i;
    for (i = 0; i < count; i++) {
        Out **end;
        ULONGLONG length;
        if (chunks[i].DataChunkType == HttpDataChunkFromMemory) { if (chunks[i].FromMemory.BufferLength && !push(c, chunks[i].FromMemory.pBuffer, chunks[i].FromMemory.BufferLength)) return 0; continue; }
        if (measure(chunks + i, 1, &length)) return 0;
        if (!length) continue;
        if (!push(c, "", 0)) return 0;
        for (end = &c->out; (*end)->next;) end = &(*end)->next;
        free((*end)->data);
        (*end)->data = NULL;
        (*end)->from = chunks[i].FromFileHandle.ByteRange.StartingOffset.QuadPart;
        (*end)->left = length;
        if (!DuplicateHandle(GetCurrentProcess(), chunks[i].FromFileHandle.FileHandle, GetCurrentProcess(), &(*end)->file, 0, FALSE, DUPLICATE_SAME_ACCESS)) return 0;
    }
    return 1;
}
static void header(Bytes *b, const char *name, ULONG name_length, const char *value, ULONG length) { put(b, name, name_length); say(b, ": "); put(b, value, length); say(b, "\r\n"); }

/* 答的头。次序也照真 Windows：认得的照号来，Server 在它们后面，再是程序自己起名的，WWW-Authenticate、Date、Connection、Content-Length 最后。
 * 程序自己写的 Date、Connection 不算数（drop、shut），关不关看 HTTP_SEND_RESPONSE_FLAG_DISCONNECT 和请求 */
static Bytes heading(Request *r, const HTTP_RESPONSE *a, ULONG flags, ULONGLONG body)
{
    const HTTP_KNOWN_HEADER *k = a->Headers.KnownHeaders;
    Bytes b = {0};
    char text[64];
    int i;
    snprintf(text, sizeof(text), "HTTP/1.1 %u ", a->StatusCode);
    say(&b, text); put(&b, a->pReason, a->pReason ? a->ReasonLength : 0); say(&b, "\r\n");
    for (i = 0; i < HttpHeaderWwwAuthenticate; i++) if (k[i].RawValueLength && i != HttpHeaderConnection && i != HttpHeaderDate && i != HttpHeaderServer) {
        const char *name = i < HttpHeaderAcceptRanges ? request_names[i] : response_names[i - HttpHeaderAcceptRanges];
        header(&b, name, (ULONG)strlen(name), k[i].pRawValue, k[i].RawValueLength);
    }
    say(&b, "Server: ");
    if (k[HttpHeaderServer].RawValueLength) { put(&b, k[HttpHeaderServer].pRawValue, k[HttpHeaderServer].RawValueLength); say(&b, " "); }
    say(&b, SERVER "\r\n");
    for (i = 0; i < a->Headers.UnknownHeaderCount; i++) { const HTTP_UNKNOWN_HEADER *u = a->Headers.pUnknownHeaders + i; header(&b, u->pName, u->NameLength, u->pRawValue, u->RawValueLength); }
    if (k[HttpHeaderWwwAuthenticate].RawValueLength) header(&b, "WWW-Authenticate", 16, k[HttpHeaderWwwAuthenticate].pRawValue, k[HttpHeaderWwwAuthenticate].RawValueLength);
    date_line(&b);
    if (r->opaque) header(&b, "Connection", 10, "Upgrade", 7);
    else if (r->close) say(&b, "Connection: close\r\n");
    else if (r->head.minor == 0) say(&b, "Connection: keep-alive\r\n");
    if (!(flags & HTTP_SEND_RESPONSE_FLAG_MORE_DATA) && !k[HttpHeaderContentLength].RawValueLength && !k[HttpHeaderTransferEncoding].RawValueLength && a->StatusCode >= 200 && a->StatusCode != 204
        && a->StatusCode != 304 && !same(r->head.verb, "HEAD")) { snprintf(text, sizeof(text), "Content-Length: %llu\r\n", body); say(&b, text); }
    say(&b, "\r\n");
    return b;
}

/* 答一段：a 是空的就是接着上一段。写完了才算完；一时写不出去的挂着 */
static ULONG respond(HANDLE handle, HTTP_REQUEST_ID id, ULONG flags, const HTTP_RESPONSE *a, USHORT count, const HTTP_DATA_CHUNK *chunks, ULONG *sent, OVERLAPPED *over)
{
    Call call = call_of(handle, over, NULL, 0, sent);
    Connection *c;
    Queue *q;
    Request *r;
    Bytes head = {0};
    ULONGLONG total;
    ULONG result;
    HTTP_CONNECTION_ID line;
    if (sent) *sent = 0;
    if (count && !chunks) return ERROR_INVALID_PARAMETER;
    if ((result = measure(chunks, count, &total)) != 0) return result;
    enter();
    if (!(q = queue_of(handle))) return leave(NULL, ERROR_INVALID_HANDLE);
    if (!(c = connection_of(q, id))) return leave(NULL, ERROR_CONNECTION_INVALID);
    r = c->request;
    if (r->ready || (a ? r->begun : !r->begun)) return leave(NULL, ERROR_INVALID_PARAMETER);
    if (flags & HTTP_SEND_RESPONSE_FLAG_DISCONNECT) r->close = 1;
    if (a) {
        /* 换成别的协议（WebSocket）：以后两边的字节都原样 */
        if (flags & OPAQUE_FROM_NOW && a->StatusCode == 101) { r->opaque = 1; r->ended = 0; flags |= HTTP_SEND_RESPONSE_FLAG_MORE_DATA; }
        head = heading(r, a, flags, total);
        if (!push(c, head.at, head.length)) { kill(c, 1); free(head.at); return leave(NULL, ERROR_NOT_ENOUGH_MEMORY); }
        free(head.at);
        r->begun = 1;
    }
    if (!push_chunks(c, chunks, count)) { kill(c, 1); return leave(NULL, ERROR_NOT_ENOUGH_MEMORY); }
    total += head.length;
    c->queued += total;
    if (r->continued) { c->queued += 25; r->continued = 0; r->head.expects = 0; }
    c->until = GetTickCount64() + IDLE_FOR;
    flush(c);
    if (c->dead) return leave(NULL, ERROR_CONNECTION_INVALID);
    line = c->queued;
    if (c->sent >= line || flags & HTTP_SEND_RESPONSE_FLAG_BUFFER_DATA) result = now(&call, 0, (ULONG)total, NULL, 0);
    else { result = later(&call, &c->senders, 0, (ULONG)total, line); SetEvent(wake); }
    if (!(flags & HTTP_SEND_RESPONSE_FLAG_MORE_DATA)) { r->answered = 1; if (r->close || r->opaque) c->closing = 1; }
    after_flush(c);
    work(c);
    return leave(&call, result);
}
ULONG WINAPI HttpSendHttpResponse(HANDLE handle, HTTP_REQUEST_ID id, ULONG flags, HTTP_RESPONSE *a, void *policy, ULONG *sent, void *reserved, ULONG reserved_length, OVERLAPPED *over, void *log)
{
    (void)policy; (void)reserved; (void)reserved_length; (void)log;
    if (!a) return ERROR_INVALID_PARAMETER;
    return respond(handle, id, flags, a, a->EntityChunkCount, a->pEntityChunks, sent, over);
}
ULONG WINAPI HttpSendResponseEntityBody(HANDLE handle, HTTP_REQUEST_ID id, ULONG flags, USHORT count, HTTP_DATA_CHUNK *chunks, ULONG *sent, void *reserved, ULONG reserved_length, OVERLAPPED *over, void *log)
{
    (void)reserved; (void)reserved_length; (void)log;
    return respond(handle, id, flags, NULL, count, chunks, sent, over);
}
ULONG WINAPI HttpCancelHttpRequest(HANDLE handle, HTTP_REQUEST_ID id, OVERLAPPED *over)
{
    Call call = call_of(handle, over, NULL, 0, NULL);
    Connection *c;
    Queue *q;
    enter();
    if (!(q = queue_of(handle))) return leave(NULL, ERROR_INVALID_HANDLE);
    if (!(c = connection_of(q, id))) return leave(NULL, ERROR_CONNECTION_INVALID);
    kill(c, 1);
    return leave(NULL, now(&call, 0, 0, NULL, 0));
}
ULONG WINAPI HttpWaitForDisconnectEx(HANDLE handle, HTTP_CONNECTION_ID id, ULONG reserved, OVERLAPPED *over)
{
    Call call = call_of(handle, over, NULL, 0, NULL);
    Connection *c;
    (void)reserved;
    enter();
    if (!queue_of(handle)) return leave(NULL, ERROR_INVALID_HANDLE);
    for (c = connections; c && (c->dead || c->id != id);) c = c->next;
    if (!c) return leave(NULL, ERROR_CONNECTION_INVALID);
    if (c->eof) return leave(NULL, now(&call, 0, 0, NULL, 0));
    return leave(&call, later(&call, &c->watchers, 0, 0, 0));
}
ULONG WINAPI HttpWaitForDisconnect(HANDLE handle, HTTP_CONNECTION_ID id, OVERLAPPED *over) { return HttpWaitForDisconnectEx(handle, id, 0, over); }

/* ---- 属性。有多大、默认是多少照真 Windows（query_*） ---- */

static ULONG give(const void *value, ULONG size, void *out, ULONG room, ULONG *got)
{
    if (got) *got = size;
    if (!out || room < size) return ERROR_MORE_DATA;
    memcpy(out, value, size);
    return 0;
}
ULONG WINAPI HttpQueryRequestQueueProperty(HANDLE handle, HTTP_SERVER_PROPERTY property, void *out, ULONG room, ULONG reserved, ULONG *got, void *more)
{
    Queue *q;
    ULONG value = 0;
    (void)reserved; (void)more;
    enter();
    if (!(q = queue_of(handle))) return leave(NULL, ERROR_INVALID_HANDLE);
    if (property == HttpServerQueueLengthProperty) value = queue_length(q);
    else if (property == HttpServerStateProperty) value = q->off ? HttpEnabledStateInactive : HttpEnabledStateActive;
    else if (property == HttpServer503VerbosityProperty) value = q->verbosity;
    else return leave(NULL, ERROR_INVALID_PARAMETER);
    return leave(NULL, give(&value, sizeof(value), out, room, got));
}
ULONG WINAPI HttpSetRequestQueueProperty(HANDLE handle, HTTP_SERVER_PROPERTY property, void *in, ULONG size, ULONG reserved, void *more)
{
    Queue *q;
    (void)reserved; (void)more;
    enter();
    if (!(q = queue_of(handle))) return leave(NULL, ERROR_INVALID_HANDLE);
    if (property != HttpServerQueueLengthProperty && property != HttpServerStateProperty && property != HttpServer503VerbosityProperty) return leave(NULL, ERROR_INVALID_PARAMETER);
    if (!in || size < sizeof(ULONG)) return leave(NULL, ERROR_INSUFFICIENT_BUFFER);
    if (property == HttpServerQueueLengthProperty) InterlockedExchange(q->length, *(ULONG *)in ^ DEFAULT_LENGTH);
    else if (property == HttpServerStateProperty) q->off = *(HTTP_ENABLED_STATE *)in == HttpEnabledStateInactive;
    else q->verbosity = *(ULONG *)in;
    return leave(NULL, 0);
}
/* 组和会话都有的几样：收下；只有开关、超时真管用（超时记着，不照它改） */
static ULONG set_property(Group *g, HTTP_SERVER_PROPERTY property, const void *in, ULONG size)
{
    static const ULONG sizes[] = {[HttpServerAuthenticationProperty] = 16, [HttpServerLoggingProperty] = 16, [HttpServerQosProperty] = 8, [HttpServerTimeoutsProperty] = sizeof(HTTP_TIMEOUT_LIMIT_INFO),
        [HttpServerStateProperty] = sizeof(HTTP_STATE_INFO), [HttpServerBindingProperty] = sizeof(HTTP_BINDING_INFO), [HttpServerExtendedAuthenticationProperty] = 16, [HttpServerListenEndpointProperty] = 8, [HttpServerChannelBindProperty] = 8};
    if ((ULONG)property >= sizeof(sizes) / sizeof(*sizes) || !sizes[property] || (!g && property == HttpServerBindingProperty)) return ERROR_INVALID_PARAMETER;
    if (!in || size < sizes[property]) return ERROR_INSUFFICIENT_BUFFER;
    if (!g) return 0;
    if (property == HttpServerTimeoutsProperty) g->times = *(HTTP_TIMEOUT_LIMIT_INFO *)in;
    if (property == HttpServerStateProperty) g->off = ((HTTP_STATE_INFO *)in)->State == HttpEnabledStateInactive;
    if (property == HttpServerBindingProperty) {
        const HTTP_BINDING_INFO *bind = in;
        Queue *q = bind->Flags.Present ? queue_of(bind->RequestQueueHandle) : NULL;
        if (bind->Flags.Present && !q) return ERROR_INVALID_PARAMETER;
        g->queue = q;
    }
    return 0;
}
static ULONG query_property(Group *g, HTTP_SERVER_PROPERTY property, void *out, ULONG room, ULONG *got)
{
    static const BYTE wide[] = {64, 0, 24, 20, 0, 8, 0, 0, 64, 8, 24}, narrow[] = {36, 0, 16, 20, 0, 8, 0, 0, 36, 8, 16};
    BYTE value[64] = {0};
    ULONG size = (ULONG)property < sizeof(wide) ? (sizeof(void *) == 8 ? wide : narrow)[property] : 0;
    if (!size) return ERROR_INVALID_PARAMETER;
    if (property == HttpServerTimeoutsProperty && g) memcpy(value, &g->times, size);
    if (property == HttpServerStateProperty) { ULONG state[2] = {1, g && g->off ? HttpEnabledStateInactive : HttpEnabledStateActive}; memcpy(value, state, sizeof(state)); }
    if (property == HttpServerChannelBindProperty) value[0] = 1;
    return give(value, size, out, room, got);
}
ULONG WINAPI HttpSetUrlGroupProperty(HTTP_URL_GROUP_ID id, HTTP_SERVER_PROPERTY property, void *in, ULONG size)
{
    Group *g;
    enter();
    g = group_of(id);
    return leave(NULL, g ? set_property(g, property, in, size) : ERROR_INVALID_PARAMETER);
}
ULONG WINAPI HttpQueryUrlGroupProperty(HTTP_URL_GROUP_ID id, HTTP_SERVER_PROPERTY property, void *out, ULONG room, ULONG *got)
{
    Group *g;
    enter();
    g = group_of(id);
    return leave(NULL, g ? query_property(g, property, out, room, got) : ERROR_INVALID_PARAMETER);
}
static int is_session(ULONGLONG id) { Session *s; int found = 0; enter(); for (s = sessions; s; s = s->next) found |= s->id == id; LeaveCriticalSection(&lock); return found; }
ULONG WINAPI HttpSetServerSessionProperty(HTTP_SERVER_SESSION_ID id, HTTP_SERVER_PROPERTY property, void *in, ULONG size) { return is_session(id) ? set_property(NULL, property, in, size) : ERROR_INVALID_PARAMETER; }
ULONG WINAPI HttpQueryServerSessionProperty(HTTP_SERVER_SESSION_ID id, HTTP_SERVER_PROPERTY property, void *out, ULONG room, ULONG *got) { return is_session(id) ? query_property(NULL, property, out, room, got) : ERROR_INVALID_PARAMETER; }

/* ---- 这里没有的：证书、谁能用哪个地址（都能用）、存着的回答 ---- */

ULONG WINAPI HttpSetServiceConfiguration(HANDLE service, HTTP_SERVICE_CONFIG_ID id, void *in, ULONG size, OVERLAPPED *over) { (void)service; (void)id; (void)in; (void)size; (void)over; return 0; }
ULONG WINAPI HttpDeleteServiceConfiguration(HANDLE service, HTTP_SERVICE_CONFIG_ID id, void *in, ULONG size, OVERLAPPED *over) { (void)service; (void)id; (void)in; (void)size; (void)over; return ERROR_FILE_NOT_FOUND; }
ULONG WINAPI HttpQueryServiceConfiguration(HANDLE service, HTTP_SERVICE_CONFIG_ID id, void *in, ULONG in_size, void *out, ULONG room, ULONG *got, OVERLAPPED *over)
{
    (void)service; (void)in_size; (void)out; (void)room; (void)over;
    if (got) *got = 0;
    if (!configuring) return ERROR_INVALID_HANDLE;
    /* 一个个往下问的（QueryNext）：没有了；问某一个的：没有它。几种查法头一格都是问法 */
    if (id != HttpServiceConfigIPListenList && in && *(HTTP_SERVICE_CONFIG_QUERY_TYPE *)in == HttpServiceConfigQueryNext) return ERROR_NO_MORE_ITEMS;
    return ERROR_FILE_NOT_FOUND;
}
ULONG WINAPI HttpFlushResponseCache(HANDLE handle, const WCHAR *url, ULONG flags, OVERLAPPED *over) { (void)handle; (void)url; (void)flags; (void)over; return ERROR_FILE_NOT_FOUND; }
/* httpcache.c：没登记 URL 时添加答 87。已登记的地址还没测过，仍报不支持。 */
ULONG WINAPI HttpAddFragmentToCache(HANDLE handle, const WCHAR *url, HTTP_DATA_CHUNK *chunk, HTTP_CACHE_POLICY *policy, OVERLAPPED *over)
{
    Queue *q;
    Url *u;
    (void)url; (void)chunk; (void)policy; (void)over;
    enter();
    if (!(q = queue_of(handle))) return leave(NULL, ERROR_INVALID_HANDLE);
    for (u = urls; u; u = u->next)
        if (u->group->queue == q) return leave(NULL, ERROR_NOT_SUPPORTED);
    return leave(NULL, ERROR_INVALID_PARAMETER);
}

/* httpcache.c 的 missing：同步读不到时写回零字节，缓冲区不动。 */
ULONG WINAPI HttpReadFragmentFromCache(HANDLE handle, const WCHAR *url, HTTP_BYTE_RANGE *range, void *out, ULONG room, ULONG *got, OVERLAPPED *over)
{
    (void)url; (void)range; (void)out; (void)room;
    enter();
    if (!queue_of(handle)) return leave(NULL, ERROR_INVALID_HANDLE);
    if (!over && got) *got = 0;
    return leave(NULL, ERROR_PATH_NOT_FOUND);
}
ULONG WINAPI HttpReceiveClientCertificate(HANDLE handle, HTTP_CONNECTION_ID id, ULONG flags, HTTP_SSL_CLIENT_CERT_INFO *info, ULONG size, ULONG *got, OVERLAPPED *over) { (void)handle; (void)id; (void)flags; (void)info; (void)size; (void)got; (void)over; return ERROR_NOT_FOUND; }
ULONG WINAPI HttpWaitForDemandStart(HANDLE handle, OVERLAPPED *over) { (void)handle; (void)over; return ERROR_NOT_SUPPORTED; }
