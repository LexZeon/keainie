/* SPDX-License-Identifier: MIT */
/* ALPC 端口：建、连、收发、答复、拒绝、断开、等，同一个进程里两条线程走一遍。
 * 名字和结构照 Wine 的 include/winternl.h（LGPL-2.1-or-later，提交 fe75abc98），行为一律问真 Windows。
 * 号码、句柄每回不同，只打印它们之间的关系。每一处等都有时限。 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

typedef struct { USHORT data, total, type, info; HANDLE pid, tid; ULONG id; SIZE_T view; } PM;
typedef struct { ULONG allocated, valid; } MA;
typedef struct { ULONG len; int level; BOOLEAN tracking, effective; } QOS;
typedef struct { ULONG flags; QOS qos; SIZE_T max, bandwidth, pool, section, vw, sections; ULONG dup;
#ifdef _WIN64
    ULONG reserved;
#endif
} PA;
typedef struct { void *port, *msg; ULONG seq, id, callback; } CTX;
typedef struct { ULONG flags, seq; void *port; } BASIC;
typedef struct { PM h; char d[600]; } MSG_;

static NTSTATUS (NTAPI *create)(HANDLE *, OBJECT_ATTRIBUTES *, PA *);
static NTSTATUS (NTAPI *conn)(HANDLE *, UNICODE_STRING *, OBJECT_ATTRIBUTES *, PA *, ULONG, void *, PM *, SIZE_T *, MA *, MA *, LARGE_INTEGER *);
static NTSTATUS (NTAPI *acc)(HANDLE *, HANDLE, ULONG, OBJECT_ATTRIBUTES *, PA *, void *, PM *, MA *, BOOLEAN);
static NTSTATUS (NTAPI *xfer)(HANDLE, ULONG, PM *, MA *, PM *, SIZE_T *, MA *, LARGE_INTEGER *);
static NTSTATUS (NTAPI *disc)(HANDLE, ULONG);
static NTSTATUS (NTAPI *query)(HANDLE, ULONG, void *, ULONG, ULONG *);
static SIZE_T (NTAPI *hsize)(ULONG);
static void *(NTAPI *getattr)(MA *, ULONG);
static NTSTATUS (NTAPI *initattr)(ULONG, MA *, SIZE_T, SIZE_T *);

#define SYNC 0x20000
#define REPLY 0x10000

static LARGE_INTEGER *in(LARGE_INTEGER *t, int ms) { t->QuadPart = -10000LL * ms; return t; }
static void pa(PA *p, ULONG flags, SIZE_T max)
{
    memset(p, 0, sizeof *p); p->flags = flags; p->qos.len = sizeof(QOS); p->qos.level = 2; p->qos.tracking = 0; p->qos.effective = 0;
    p->max = max; p->pool = p->section = p->vw = p->sections = 0xffffffff;
}
static void msg(MSG_ *m, const char *text)
{
    memset(m, 0, sizeof *m); m->h.data = (USHORT)(text ? strlen(text) + 1 : 0); m->h.total = (USHORT)(sizeof(PM) + m->h.data);
    if (text) memcpy(m->d, text, m->h.data);
}
static ULONG last, lastcb;               /* 上一条收到的号码、叫号 */
static const char *rel(ULONG v, ULONG was) { return !v ? "0" : v == was ? "same" : "new"; }
static DWORD client_tid;
static void show(const char *what, NTSTATUS st, const MSG_ *m, SIZE_T size)
{
    if (st) { printf("%s: %08lx, size %ld\n", what, (long)st, size == (SIZE_T)-1 ? -1L : (long)(size > sizeof(PM) ? size - sizeof(PM) : 0)); return; }
    printf("%s: 0, type %04x, data %u, total %d, info %u, pid %s, tid %s, id %s, call %s, size %ld, text %.40s\n", what, m->h.type, m->h.data,
           (int)m->h.total - (int)sizeof(PM), m->h.info, m->h.pid == (HANDLE)(ULONG_PTR)GetCurrentProcessId() ? "self" : m->h.pid ? "other" : "0",
           m->h.tid == (HANDLE)(ULONG_PTR)client_tid ? "client" : m->h.tid == (HANDLE)(ULONG_PTR)GetCurrentThreadId() ? "server" : m->h.tid ? "other" : "0",
           rel(m->h.id, last), rel((ULONG)m->h.view, lastcb), (long)size - (long)sizeof(PM), !m->h.data ? "-" : (m->h.type & 0xff) == 5 ? "(when it was made)" : m->d);
    last = m->h.id; lastcb = (ULONG)m->h.view;
}

/* 在客户那条线程上叫一回 */
struct call { int kind; HANDLE port; UNICODE_STRING *name; ULONG flags; int ms; int recv; PA *pa; MSG_ out, back; SIZE_T size; NTSTATUS st; HANDLE go, done; };
static struct call c;
static DWORD WINAPI client(void *arg)
{
    LARGE_INTEGER t;
    (void)arg;
    for (;;) {
        WaitForSingleObject(c.go, INFINITE);
        if (c.kind == 0) return 0;
        if (c.kind == 1) { c.size = sizeof c.out; c.st = conn(&c.port, c.name, NULL, c.pa, c.flags, NULL, c.out.h.total ? &c.out.h : NULL, c.out.h.total ? &c.size : NULL, NULL, NULL, in(&t, c.ms)); }
        if (c.kind == 2) { c.size = sizeof c.back; memset(&c.back, 0, sizeof c.back); c.st = xfer(c.port, c.flags, c.out.h.total ? &c.out.h : NULL, NULL, c.recv ? &c.back.h : NULL, c.recv ? &c.size : NULL, NULL, in(&t, c.ms)); }
        SetEvent(c.done);
    }
}
static void begin(int kind, ULONG flags, int recv, int ms) { c.kind = kind; c.flags = flags; c.recv = recv; c.ms = ms; last = lastcb = 0; SetEvent(c.go); }
static void end(const char *what, int kind)
{
    if (WaitForSingleObject(c.done, 6000)) { printf("%s: never came back\n", what); fflush(stdout); ExitProcess(1); }
    if (kind == 2 && !c.recv) { printf("%s: %08lx, id %d, type %04x\n", what, (long)c.st, c.out.h.id != 0, c.out.h.type); return; }
    show(what, c.st, kind == 1 ? &c.out : &c.back, c.size);
}
static void ready(const char *what, HANDLE h) { printf("%s: wait %08lx\n", what, WaitForSingleObject(h, 0)); }

static NTSTATUS take(const char *what, HANDLE h, ULONG flags, MSG_ *m, int ms)
{
    LARGE_INTEGER t; SIZE_T n = sizeof *m; NTSTATUS st;
    memset(m, 0, sizeof *m); st = xfer(h, flags, NULL, NULL, &m->h, &n, NULL, in(&t, ms)); show(what, st, m, n); return st;
}

/* 收到没有为止 */
static void drain(const char *what, HANDLE h) { MSG_ m; int i; for (i = 0; i < 6 && !take(what, h, 0, &m, 0); i++) ; }
static const char *ctxname(void *p) { return p == (void *)0x1234 ? "1234" : p ? "other" : "0"; }

/* 连上：答三个句柄 */
static HANDLE join(HANDLE port, UNICODE_STRING *name, const char *hello, void *ctx)
{
    MSG_ m; HANDLE s = NULL; NTSTATUS st; PA p;
    c.name = name; c.port = NULL; c.pa = NULL; msg(&c.out, hello); if (!hello) c.out.h.total = 0;
    begin(1, SYNC, 1, 3000);
    { LARGE_INTEGER t; SIZE_T n = sizeof m; st = xfer(port, 0, NULL, NULL, &m.h, &n, NULL, in(&t, 3000)); }
    if (st) printf("join: %08lx\n", (long)st);
    last = m.h.id; pa(&p, 0, 0x400);
    st = acc(&s, port, 0, NULL, &p, ctx, &m.h, NULL, TRUE); if (st) printf("join accept: %08lx\n", (long)st);
    WaitForSingleObject(c.done, 6000); if (c.st) printf("join connect: %08lx\n", (long)c.st);
    return s;
}

int main(void)
{
    HMODULE n = GetModuleHandleW(L"ntdll"); HANDLE port, port2, srv, th; UNICODE_STRING name, none; OBJECT_ATTRIBUTES oa; PA p; NTSTATUS st; MSG_ m, r; LARGE_INTEGER t; SIZE_T sz; ULONG got, i;
    static const ULONG bits[] = { 1u << 25, 1u << 26, 1u << 27, 1u << 28, 1u << 29, 1u << 30, 1u << 31 };
    ULONG_PTR buf[64]; MA *a = (MA *)buf; BASIC b; NTSTATUS (NTAPI *qo)(HANDLE, int, void *, ULONG, ULONG *);
#define F(v, s) *(void **)&v = (void *)GetProcAddress(n, s); if (!v) printf("no %s\n", s)
    F(create, "NtAlpcCreatePort"); F(conn, "NtAlpcConnectPort"); F(acc, "NtAlpcAcceptConnectPort"); F(xfer, "NtAlpcSendWaitReceivePort");
    F(disc, "NtAlpcDisconnectPort"); F(query, "NtAlpcQueryInformation"); F(hsize, "AlpcGetHeaderSize"); F(getattr, "AlpcGetMessageAttribute");
    F(initattr, "AlpcInitializeMessageAttribute"); F(qo, "NtQueryObject");
    if (!create || !conn || !acc || !xfer || !disc) return 1;
    setvbuf(stdout, NULL, _IONBF, 0);
    c.go = CreateEventW(NULL, 0, 0, NULL); c.done = CreateEventW(NULL, 0, 0, NULL); th = CreateThread(NULL, 0, client, NULL, 0, &client_tid);

    /* 附件的大小和位置 */
    printf("sizes %u %u, header 0: %lu", (unsigned)sizeof(PM), (unsigned)sizeof(PA), (unsigned long)hsize(0));
    for (i = 0; i < 7; i++) printf(" %lu", (unsigned long)hsize(bits[i]));
    printf(" all %lu low %lu\n", (unsigned long)hsize(0xffffffff), (unsigned long)hsize(0x1ffffff));
    sz = 0; st = initattr(0xffffffff, a, 7, &sz); printf("init small: %08lx %lu\n", (long)st, (unsigned long)sz);
    sz = 0; st = initattr(0xfe000000, a, sizeof buf, &sz); printf("init: %08lx %lu, %08lx %08lx\n", (long)st, (unsigned long)sz, a->allocated, a->valid);
    printf("at"); for (i = 0; i < 7; i++) printf(" %ld", getattr(a, bits[i]) ? (long)((char *)getattr(a, bits[i]) - (char *)a) : -1L);
    printf(", two %d, none %d\n", getattr(a, bits[0] | bits[1]) != NULL, getattr(a, 1) != NULL);

    /* 建 */
    RtlInitUnicodeString(&name, L"\\BaseNamedObjects\\keainie alpc one"); RtlInitUnicodeString(&none, L"\\BaseNamedObjects\\keainie alpc none");
    InitializeObjectAttributes(&oa, &name, 0, NULL, NULL); pa(&p, 0, 0x400);
    st = create(NULL, &oa, &p); printf("create nowhere: %08lx\n", (long)st);
    st = create(&port, &oa, &p); printf("create: %08lx\n", (long)st);
    st = create(&port2, &oa, &p); printf("create again: %08lx\n", (long)st);
    { OBJECT_ATTRIBUTES o2 = oa; o2.Attributes = OBJ_OPENIF; port2 = NULL; st = create(&port2, &o2, &p); printf("create openif: %08lx %d\n", (long)st, port2 != NULL); if (!NT_ERROR(st) && port2) CloseHandle(port2); }
    { SIZE_T sizes[] = { 0, 1, 40, 0x400, 0xffff, 0x10000, 0xffffffff }; for (i = 0; i < 7; i++) { pa(&p, 0, sizes[i]); st = create(&port2, NULL, &p); printf("create max %lx: %08lx\n", (unsigned long)sizes[i], (long)st); if (!st) CloseHandle(port2); } }
    st = create(&port2, NULL, NULL); printf("create plain: %08lx\n", (long)st);
    ready("plain port", port2); take("plain port", port2, 0, &m, 0); take("plain port 30", port2, 0, &m, 30); CloseHandle(port2);
    memset(buf, 0, sizeof buf); st = qo(port, 0, buf, 56, &got); printf("object: %08lx access %08lx\n", (long)st, ((ULONG *)buf)[1]);
    memset(&b, 0xcc, sizeof b); got = 0; st = query(port, 0, &b, sizeof b, &got); printf("basic: %08lx %lu, flags %lx seq %lx ctx %s\n", (long)st, got, b.flags, b.seq, ctxname(b.port));
    ready("empty port", port);
    st = acc(&srv, port, 0, NULL, NULL, NULL, NULL, NULL, TRUE); printf("accept nothing: %08lx\n", (long)st);
    msg(&m, "to nobody"); st = xfer(port, 0, &m.h, NULL, NULL, NULL, NULL, in(&t, 0)); printf("send on listener: %08lx\n", (long)st); drain("own mail", port);

    /* 连不上的 */
    c.name = &none; c.pa = NULL; c.out.h.total = 0; begin(1, SYNC, 1, 200); end("connect none", 1);
    c.name = &none; begin(1, 0, 1, 200); end("connect none later", 1);
    c.name = &name; msg(&c.out, "hi"); begin(1, SYNC, 1, 200); end("connect unheard", 1); printf("left a handle %d\n", c.port != NULL);
    ready("after unheard", port); drain("after unheard", port);

    /* 拒绝 */
    c.port = NULL; msg(&c.out, "let me in"); begin(1, SYNC, 1, 3000); take("asked", port, 0, &m, 3000);
    printf("reply later: "); srv = NULL; msg(&r, "go away"); r.h.id = m.h.id; r.h.pid = m.h.pid; r.h.tid = m.h.tid;
    st = acc(&srv, port, 0, NULL, NULL, NULL, &r.h, NULL, FALSE); printf("%08lx, handle %d\n", (long)st, srv != NULL);
    end("refused", 1); printf("left a handle %d\n", c.port != NULL); ready("after refusal", port); drain("after refusal", port);

    /* 答应，带话 */
    c.port = NULL; msg(&c.out, "let me in"); begin(1, SYNC, 1, 3000); take("asked", port, 0, &m, 3000);
    srv = NULL; pa(&p, 0, 0x400); msg(&r, "welcome"); r.h.id = m.h.id;
    st = acc(&srv, port, 0, NULL, &p, (void *)0x1234, &r.h, NULL, TRUE); printf("accept: %08lx, handle %d, id %s, type %04x\n", (long)st, srv != NULL, r.h.id == m.h.id ? "same" : "new", r.h.type);
    end("connected", 1);
    if (!srv || !c.port) return 1;
    st = acc(&port2, port, 0, NULL, &p, NULL, &r.h, NULL, TRUE); printf("accept twice: %08lx\n", (long)st);
    memset(&b, 0xcc, sizeof b); st = query(srv, 0, &b, sizeof b, &got); printf("basic server: %08lx, flags %lx seq %lx ctx %s\n", (long)st, b.flags, b.seq, ctxname(b.port));
    memset(&b, 0xcc, sizeof b); st = query(c.port, 0, &b, sizeof b, &got); printf("basic client: %08lx, flags %lx seq %lx\n", (long)st, b.flags, b.seq);
    ready("quiet listener", port); ready("quiet server", srv); ready("quiet client", c.port);

    /* 问一句答一句 */
    msg(&c.out, "question"); begin(2, SYNC, 1, 3000);
    { MSG_ q; SIZE_T z = sizeof q; ULONG_PTR ab[64]; MA *ra = (MA *)ab; CTX *x; memset(ab, 0, sizeof ab); initattr(0xfe000000, ra, sizeof ab, &sz); memset(&q, 0, sizeof q);
      st = xfer(port, 0, NULL, NULL, &q.h, &z, ra, in(&t, 3000)); show("request", st, &q, z); x = getattr(ra, 1u << 29);
      printf("attributes %08lx %08lx, port %s, msg %s, seq %lu, id %s, call %s\n", ra->allocated, ra->valid, ctxname(x->port), ctxname(x->msg), x->seq, x->id == q.h.id ? "same" : x->id ? "other" : "0", x->callback == (ULONG)q.h.view ? "same" : x->callback ? "other" : "0");
      msg(&r, "answer"); r.h.id = q.h.id; st = xfer(port, REPLY, &r.h, NULL, NULL, NULL, NULL, in(&t, 0)); printf("reply: %08lx, type %04x\n", (long)st, r.h.type);
      end("answered", 2);
      msg(&r, "again"); r.h.id = q.h.id; st = xfer(port, REPLY, &r.h, NULL, NULL, NULL, NULL, in(&t, 0)); printf("reply twice: %08lx\n", (long)st);
      r.h.id = 0x7654321; st = xfer(port, REPLY, &r.h, NULL, NULL, NULL, NULL, in(&t, 0)); printf("reply to nothing: %08lx\n", (long)st); }
    /* 从通信口上收、答 */
    msg(&c.out, "second"); begin(2, SYNC, 1, 3000); take("on server port", srv, 0, &m, 300); if (!m.h.id) take("on listener", port, 0, &m, 3000);
    msg(&r, "second answer"); r.h.id = m.h.id; st = xfer(srv, REPLY, &r.h, NULL, NULL, NULL, NULL, in(&t, 0)); printf("reply on server port: %08lx\n", (long)st); end("answered", 2);
    /* 一回叫：答了接着收 */
    msg(&c.out, "third"); begin(2, SYNC, 1, 3000); take("request", port, 0, &m, 3000); msg(&r, "third answer"); r.h.id = m.h.id;
    sz = sizeof m; st = xfer(port, REPLY, &r.h, NULL, &m.h, &sz, NULL, in(&t, 50)); show("reply and wait", st, &m, sz); end("answered", 2);
    /* 没人答：时限到 */
    msg(&c.out, "lost"); begin(2, SYNC, 1, 100); end("unanswered", 2); take("late", port, 0, &m, 0); msg(&r, "too late"); r.h.id = m.h.id;
    st = xfer(port, REPLY, &r.h, NULL, NULL, NULL, NULL, in(&t, 0)); printf("late reply: %08lx\n", (long)st); ready("client after", c.port); drain("left over", port);

    /* 不等答的 */
    msg(&c.out, "datagram"); begin(2, 0, 0, 0); end("sent", 2); ready("listener has mail", port); take("one way", port, 0, &m, 0);
    msg(&r, "to datagram"); r.h.id = m.h.id; st = xfer(port, REPLY, &r.h, NULL, NULL, NULL, NULL, in(&t, 0)); printf("reply to it: %08lx\n", (long)st);
    ready("client", c.port); c.out.h.total = 0; begin(2, 0, 1, 50); end("client gets", 2);
    msg(&c.out, "one"); begin(2, 0, 0, 0); end("sent", 2); msg(&c.out, "two"); begin(2, 0, 0, 0); end("sent", 2);
    take("first", port, 0, &m, 0); take("second", port, 0, &m, 0); take("third", port, 0, &m, 0);
    /* 服务那边先说 */
    msg(&m, "news"); st = xfer(srv, 0, &m.h, NULL, NULL, NULL, NULL, in(&t, 0)); printf("server sends: %08lx, id %d, type %04x\n", (long)st, m.h.id != 0, m.h.type);
    ready("client has mail", c.port); c.out.h.total = 0; begin(2, 0, 1, 50); end("client gets", 2); ready("client empty", c.port);
    /* 地方不够 */
    msg(&c.out, "a longer line than the room"); begin(2, 0, 0, 0); end("sent", 2);
    sz = sizeof(PM) + 4; memset(&m, 0, sizeof m); st = xfer(port, 0, NULL, NULL, &m.h, &sz, NULL, in(&t, 0)); show("no room", st, &m, sz); drain("still there", port);
    /* 写得不对的头 */
    { static const struct { int d, t; const char *w; } bad[] = { { 0, 0, "bare" }, { 8, 0, "same" }, { 9, 0, "data over" }, { 4, 0, "data under" }, { 0, -8, "short total" }, { 600, 600, "over max" }, { 984, 984, "at max" }, { 985, 985, "past max" } };
      static struct { PM h; char d[2000]; } big;
      for (i = 0; i < 8; i++) { memset(&big, 0, sizeof big); big.h.data = (USHORT)bad[i].d; big.h.total = (USHORT)(sizeof(PM) + (i == 1 || i == 2 || i == 3 ? 8 : 0) + bad[i].t);
        st = xfer(c.port, 0, &big.h, NULL, NULL, NULL, NULL, in(&t, 0)); printf("%s: %08lx", bad[i].w, (long)st);
        if (!st) { static struct { PM h; char d[2000]; } g; sz = sizeof g; st = xfer(port, 0, NULL, NULL, &g.h, &sz, NULL, in(&t, 0)); printf(", got %08lx data %u total %d", (long)st, g.h.data, (int)g.h.total - (int)sizeof(PM)); }
        printf("\n"); } }

    /* 断开：客户说 */
    st = disc(c.port, 0); printf("client disconnects: %08lx\n", (long)st); ready("listener", port); drain("told", port);
    msg(&c.out, "anyone"); begin(2, 0, 0, 0); end("send after", 2); c.out.h.total = 0; begin(2, 0, 1, 50); end("receive after", 2);
    msg(&m, "hello"); st = xfer(srv, 0, &m.h, NULL, NULL, NULL, NULL, in(&t, 0)); printf("server sends after: %08lx\n", (long)st);
    st = disc(c.port, 0); printf("again: %08lx\n", (long)st); st = disc(srv, 0); printf("server too: %08lx\n", (long)st);
    CloseHandle(c.port); drain("after close", port); CloseHandle(srv); drain("after both", port);
    /* 只关句柄 */
    srv = join(port, &name, "again", (void *)0x55); msg(&c.out, "left behind"); begin(2, 0, 0, 0); end("sent", 2); CloseHandle(c.port);
    drain("left", port); CloseHandle(srv);
    srv = join(port, &name, "quiet", (void *)0x55); CloseHandle(c.port); drain("quiet end", port); msg(&m, "hello"); st = xfer(srv, 0, &m.h, NULL, NULL, NULL, NULL, in(&t, 0)); printf("server sends to the gone: %08lx\n", (long)st); CloseHandle(srv);
    /* 服务那边关了通信口，客户在等答 */
    srv = join(port, &name, NULL, NULL); msg(&c.out, "wait for me"); begin(2, SYNC, 1, 2000); take("request", port, 0, &m, 3000); CloseHandle(srv); end("server closed", 2);
    ready("client", c.port); c.out.h.total = 0; begin(2, 0, 1, 50); end("client gets", 2); begin(2, 0, 1, 50); end("client gets", 2); CloseHandle(c.port); drain("listener", port);
    /* 整个监听口关了，连着的还能说话吗 */
    srv = join(port, &name, NULL, NULL); CloseHandle(port); msg(&c.out, "still"); begin(2, 0, 0, 0); end("sent without listener", 2); take("on server port", srv, 0, &m, 50);
    msg(&m, "still here"); st = xfer(srv, 0, &m.h, NULL, NULL, NULL, NULL, in(&t, 0)); printf("server sends: %08lx\n", (long)st); c.out.h.total = 0; begin(2, 0, 1, 50); end("client gets", 2);
    st = create(&port, &oa, &p); printf("name free: %08lx\n", (long)st);
    ready("old name", port); CloseHandle(srv); CloseHandle(c.port); drain("nothing from before", port);
    c.kind = 0; SetEvent(c.go); WaitForSingleObject(th, 2000);
    printf("done\n");
    return 0;
}
