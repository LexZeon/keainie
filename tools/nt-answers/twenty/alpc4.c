/* SPDX-License-Identifier: MIT */
/* ALPC 端口第四份：有信才触发的口等一次用掉几份，服务那头先问，走了以后谁收到什么。前三份在 alpc.c、alpc2.c、alpc3.c。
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

typedef struct { ULONG flags; HANDLE h; ULONG type; ACCESS_MASK access; } HATTR;
static HANDLE port; static UNICODE_STRING name; static OBJECT_ATTRIBUTES oa;
static NTSTATUS sendto_(HANDLE h, ULONG flags, const char *text, ULONG id) { MSG_ m; LARGE_INTEGER t; msg(&m, text); m.h.id = id; return xfer(h, flags, &m.h, NULL, NULL, NULL, NULL, in(&t, 0)); }
static NTSTATUS get(HANDLE h, MSG_ *m, MA *a, int ms) { LARGE_INTEGER t; SIZE_T n = sizeof *m; memset(m, 0, sizeof *m); return xfer(h, 0, NULL, NULL, &m->h, &n, a, in(&t, ms)); }
static void quiet(void) { MSG_ m; int i; for (i = 0; i < 10 && !get(port, &m, NULL, 0); i++) ; }
static ULONG flags_of(HANDLE h) { BASIC b; memset(&b, 0, sizeof b); return query(h, 0, &b, sizeof b, NULL) ? 0xffffffff : b.flags; }

static HANDLE srv;
/* 连一回：客户、监听那头的端口属性自己给 */
static NTSTATUS pair(PA *mine, PA *theirs, void *ctx)
{
    MSG_ m, r; NTSTATUS st; c.name = &name; c.port = NULL; c.pa = mine; msg(&c.out, NULL); begin(1, SYNC, 1, 2000); { int i; for (i = 0; i < 60 && (st = get(port, &m, NULL, 50)) == (NTSTATUS)0xc0000001; i++) Sleep(20); }
    srv = NULL; if (!st) { r = m; r.h.data = 0; r.h.total = sizeof(PM); st = acc(&srv, port, 0, NULL, theirs, ctx, &r.h, NULL, TRUE); } WaitForSingleObject(c.done, 4000); return st ? st : c.st;
}
static void part(void) { if (srv) CloseHandle(srv); if (c.port) CloseHandle(c.port); srv = c.port = NULL; quiet(); }
static void waits(const char *what, HANDLE h, int n) { printf("%s:", what); while (n--) printf(" %lx", WaitForSingleObject(h, 0)); printf("\n"); }
static void all(const char *what, HANDLE h) { MSG_ m; NTSTATUS st; int i; printf("%s:", what); for (i = 0; i < 9 && !(st = get(h, &m, NULL, 0)); i++) printf(" %04x%s%s", m.h.type, m.h.data && (m.h.type & 0xff) != 5 ? "=" : "", m.h.data && (m.h.type & 0xff) != 5 ? m.d : ""); printf(" %08lx\n", (long)st); }

int main(void)
{
    HMODULE n = GetModuleHandleW(L"ntdll"); HANDLE th, h; PA p, q; NTSTATUS st; MSG_ m, r; LARGE_INTEGER t; SIZE_T sz; ULONG i, id; ULONG_PTR ab[64], sb[64]; MA *a = (MA *)ab, *s = (MA *)sb; CTX *x;
#define F(v, s) *(void **)&v = (void *)GetProcAddress(n, s); if (!v) printf("no %s\n", s)
    F(create, "NtAlpcCreatePort"); F(conn, "NtAlpcConnectPort"); F(acc, "NtAlpcAcceptConnectPort"); F(xfer, "NtAlpcSendWaitReceivePort");
    F(disc, "NtAlpcDisconnectPort"); F(query, "NtAlpcQueryInformation"); F(hsize, "AlpcGetHeaderSize"); F(getattr, "AlpcGetMessageAttribute"); F(initattr, "AlpcInitializeMessageAttribute");
    if (!create || !conn || !acc || !xfer || !disc) return 1;
    setvbuf(stdout, NULL, _IONBF, 0); (void)take; (void)drain; (void)ready; (void)hsize; (void)join; (void)flags_of; (void)ctxname; (void)end; (void)query;
    RtlInitUnicodeString(&name, L"\\BaseNamedObjects\\keainie alpc four"); InitializeObjectAttributes(&oa, &name, 0, NULL, NULL);
    c.go = CreateEventW(NULL, 0, 0, NULL); c.done = CreateEventW(NULL, 0, 0, NULL); th = CreateThread(NULL, 0, client, NULL, 0, &client_tid);

    /* 等一次用掉几份 */
    pa(&p, 0x40000, 0x400); create(&port, &oa, &p); sendto_(port, REPLY, "a", 0); sendto_(port, REPLY, "b", 0); waits("two letters", port, 4); all("still there", port); waits("read", port, 2);
    sendto_(port, REPLY, "a", 0); sendto_(port, REPLY, "b", 0); all("unwaited", port); waits("after reading", port, 4);
    sendto_(port, REPLY, "a", 0); get(port, &m, NULL, 0); sendto_(port, REPLY, "b", 0); waits("one of two read", port, 3); all("left", port);
    { HANDLE two[2]; two[0] = CreateEventW(NULL, 0, 0, NULL); two[1] = port; sendto_(port, REPLY, "a", 0); printf("any: %lx", WaitForMultipleObjects(2, two, FALSE, 0)); printf(" %lx\n", WaitForMultipleObjects(2, two, FALSE, 0)); CloseHandle(two[0]); all("left", port); }
    /* 客户、通信口有信才触发：连上、拒绝、对方走了 */
    for (i = 0; i < 4; i++) {
        static const ULONG f[] = { 0x40000, 0x60000, 0x20000, 0 }; pa(&q, f[i], 0x400); printf("-- %lx\n", f[i]);
        c.name = &name; c.port = NULL; c.pa = &q; msg(&c.out, "hi"); begin(1, 0, 1, 1000); WaitForSingleObject(c.done, 3000); waits("connecting", c.port, 1); st = get(port, &m, NULL, 0); r = m; msg(&r, "in"); r.h.id = m.h.id; srv = NULL; acc(&srv, port, 0, NULL, &q, NULL, &r.h, NULL, TRUE); waits("accepted", c.port, 2); all("told", c.port); waits("told", c.port, 1); waits("server side", srv, 1);
        st = sendto_(c.port, 0, "ask", 0); waits("server side has none", srv, 1); get(port, &m, NULL, 0); id = m.h.id; sendto_(port, 0, "part", id); waits("part", c.port, 2); get(c.port, &m, NULL, 0); printf("part %04x\n", m.h.type); sendto_(c.port, 0, "more", id); get(port, &m, NULL, 0); sendto_(port, REPLY, "end", id); all("end", c.port); waits("quiet", c.port, 1);
        CloseHandle(srv); srv = NULL; waits("server gone", c.port, 3); all("says", c.port); waits("then", c.port, 3); part();
        c.port = NULL; msg(&c.out, "hi"); begin(1, 0, 1, 1000); WaitForSingleObject(c.done, 3000); get(port, &m, NULL, 0); msg(&r, NULL); r.h.id = m.h.id; acc(&h, port, 0, NULL, &q, NULL, &r.h, NULL, FALSE); waits("refused", c.port, 3); part();
        pair(&q, &q, NULL); st = disc(srv, 0); printf("server hangs up: %08lx\n", (long)st); waits("client", c.port, 2); waits("server", srv, 2); all("client", c.port); all("server", srv); all("listener", port); st = disc(c.port, 0); printf("client hangs up: %08lx\n", (long)st); all("listener", port); part();
        pair(&q, &q, NULL); st = disc(c.port, 0); printf("client hangs up: %08lx\n", (long)st); waits("client", c.port, 2); waits("server", srv, 2); waits("listener", port, 1); all("client", c.port); all("listener", port); part(); waits("rest", port, 3);
    }
    /* 服务那头先问：回信进哪 */
    pa(&q, 0x20000, 0x400); pair(&q, &q, (void *)0x1234); st = sendto_(srv, 0, "you?", 0); st = get(c.port, &m, NULL, 0); printf("asked: %08lx %04x call %d, reply %08lx\n", (long)st, m.h.type, m.h.view != 0, (long)sendto_(c.port, REPLY, "me", m.h.id)); all("on server port", srv); all("on listener", port); all("on client", c.port);
    /* 服务那头等着答：另一条线程替客户答 */
    c.kind = 2; { HANDLE mine = c.port; c.port = srv; msg(&c.out, "wait for you"); begin(2, SYNC, 1, 2000); for (i = 0; i < 50 && get(mine, &m, NULL, 0); i++) Sleep(20); printf("asked by a waiting server: %04x %s", m.h.type, m.d); st = sendto_(mine, REPLY, "here", m.h.id); WaitForSingleObject(c.done, 3000); printf(", reply %08lx, server has %08lx %04x %s\n", (long)st, (long)c.st, c.back.h.type, c.back.d); c.port = mine; }
    /* 往下传一个句柄：看客户那头许不许 */
    { typedef struct { ULONG flags; HANDLE h; ULONG type; ACCESS_MASK access; } HA; HA *ha; HANDLE ev = CreateEventW(NULL, 0, 0, NULL); for (i = 0; i < 2; i++) { part(); pa(&q, i ? 0xa0000 : 0x20000, 0x400); q.dup = 0xffffffff; pa(&p, 0, 0x400); pair(&q, &p, NULL); memset(sb, 0, sizeof sb); initattr(1u << 28, s, sizeof sb, &sz); s->valid = 1u << 28; ha = getattr(s, 1u << 28); ha->h = ev; ha->flags = 0x10000; msg(&m, "take"); st = xfer(srv, REPLY, &m.h, s, NULL, NULL, NULL, in(&t, 0)); printf("down %d: %08lx", (int)i, (long)st); memset(ab, 0, sizeof ab); initattr(1u << 28, a, sizeof ab, &sz); st = get(c.port, &m, a, 0); ha = getattr(a, 1u << 28); printf(", got %08lx valid %08lx type %lx access %lx\n", (long)st, a->valid, ha->type, (ULONG)ha->access); if (ha->h) CloseHandle(ha->h); }
      /* 只要一半权限 */
      part(); pa(&q, 0, 0x400); pa(&p, 0x80000, 0x400); p.dup = 0xffffffff; pair(&q, &p, NULL); memset(sb, 0, sizeof sb); initattr(1u << 28, s, sizeof sb, &sz); s->valid = 1u << 28; ha = getattr(s, 1u << 28); ha->h = ev; ha->flags = 0; ha->access = SYNCHRONIZE; msg(&m, "take"); st = xfer(c.port, 0, &m.h, s, NULL, NULL, NULL, in(&t, 0)); memset(ab, 0, sizeof ab); initattr(1u << 28, a, sizeof ab, &sz); get(port, &m, a, 0); ha = getattr(a, 1u << 28); printf("less: %08lx access %lx\n", (long)st, (ULONG)ha->access); CloseHandle(ev); }
    /* 号码牌什么时候有：等不等答、只要它还是全要、同一条线程还是另一条发的 */
    part(); pa(&q, 0, 0x400); pair(&q, &q, NULL); for (i = 0; i < 6; i++) { int k; ULONG how = i & 1 ? SYNC : 0; msg(&c.out, "x"); if (i < 4) { begin(2, how, i & 1, 2000); if (!how) WaitForSingleObject(c.done, 3000); } else sendto_(c.port, 0, "x", 0); memset(ab, 0, sizeof ab); initattr(i == 2 || i == 3 || i == 5 ? 0xfe000000 : 1u << 27, a, sizeof ab, &sz); for (k = 0; k < 60 && (st = get(port, &m, a, 0)) == (NTSTATUS)0xc0000001; k++) Sleep(20); printf("token %s %s: %08lx %04x valid %08lx\n", i < 4 ? (how ? "sync" : "async") : "own thread", i == 2 || i == 3 || i == 5 ? "with all" : "alone", (long)st, m.h.type, a->valid); st = sendto_(port, REPLY, "y", m.h.id); if (how && i < 4) WaitForSingleObject(c.done, 3000); }
    /* 连接请求上的附件；不等答的那条上的号码牌；一份附件地方不够 */
    part(); pa(&q, 0, 0x400); c.pa = &q; msg(&c.out, "hi"); begin(1, 0, 1, 1000); WaitForSingleObject(c.done, 3000); memset(ab, 0, sizeof ab); initattr(0xfe000000, a, sizeof ab, &sz); st = get(port, &m, a, 0); x = getattr(a, 1u << 29); printf("connect carries: valid %08lx, port %d\n", a->valid, x->port != NULL); msg(&r, NULL); r.h.id = m.h.id; srv = NULL; acc(&srv, port, 0, NULL, &q, (void *)0x1234, &r.h, NULL, TRUE); memset(ab, 0, sizeof ab); initattr(0xfe000000, a, sizeof ab, &sz); st = get(c.port, &m, a, 0); x = getattr(a, 1u << 29); printf("accept carries: valid %08lx, port %d, seq %lu\n", a->valid, x->port != NULL, x->seq);
    CloseHandle(c.port); c.port = NULL; memset(ab, 0, sizeof ab); initattr(0xfe000000, a, sizeof ab, &sz); st = get(port, &m, a, 0); x = getattr(a, 1u << 29); printf("goodbye carries: %04x valid %08lx, port %s, seq %lu, id %d\n", m.h.type, a->valid, x->port == (void *)0x1234 ? "1234" : "other", x->seq, m.h.id != 0); printf("answer it: %08lx\n", (long)sendto_(port, REPLY, "x", m.h.id)); part();
    CloseHandle(port); c.kind = 0; SetEvent(c.go); WaitForSingleObject(th, 2000); printf("done\n");
    return 0;
}
