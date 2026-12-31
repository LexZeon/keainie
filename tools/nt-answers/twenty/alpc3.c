/* SPDX-License-Identifier: MIT */
/* ALPC 端口第三份：长度、分段答、等不及的、扮成对方、各类句柄、配等待完成包、别的进程连上来。前两份在 alpc.c、alpc2.c。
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
static const char *who(DWORD pid) { return !pid ? "0" : pid == GetCurrentProcessId() ? "self" : "child"; }

static int child(const char *how)
{
    HANDLE h = NULL; LARGE_INTEGER t; MSG_ m; NTSTATUS st; SIZE_T n; PA p;
    pa(&p, 0, 0x400); msg(&m, "from a child"); n = sizeof m; st = conn(&h, &name, NULL, &p, SYNC, NULL, &m.h, &n, NULL, NULL, in(&t, 5000)); if (st) return 100;
    if (how[0] == 'e') { sendto_(h, 0, "leaving", 0); return 7; }
    msg(&m, "stuck"); n = sizeof m; st = xfer(h, SYNC, &m.h, NULL, &m.h, &n, NULL, in(&t, 20000)); return st ? 101 : 8;
}

int main(int argc, char **argv)
{
    HMODULE n = GetModuleHandleW(L"ntdll"); HANDLE th, h; PA p, q; NTSTATUS st; MSG_ m, r; LARGE_INTEGER t; SIZE_T sz; ULONG i, k, id; ULONG_PTR ab[64], sb[64]; MA *a = (MA *)ab, *s = (MA *)sb; CTX *x;
    NTSTATUS (NTAPI *imp)(HANDLE, PM *, void *); NTSTATUS (NTAPI *mkp)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *); NTSTATUS (NTAPI *tie)(HANDLE, HANDLE, HANDLE, void *, void *, NTSTATUS, ULONG_PTR, BOOLEAN *);
#define F(v, s) *(void **)&v = (void *)GetProcAddress(n, s); if (!v) printf("no %s\n", s)
    F(create, "NtAlpcCreatePort"); F(conn, "NtAlpcConnectPort"); F(acc, "NtAlpcAcceptConnectPort"); F(xfer, "NtAlpcSendWaitReceivePort");
    F(disc, "NtAlpcDisconnectPort"); F(query, "NtAlpcQueryInformation"); F(hsize, "AlpcGetHeaderSize"); F(getattr, "AlpcGetMessageAttribute");
    F(initattr, "AlpcInitializeMessageAttribute"); F(imp, "NtAlpcImpersonateClientOfPort"); F(mkp, "NtCreateWaitCompletionPacket"); F(tie, "NtAssociateWaitCompletionPacket");
    if (!create || !conn || !acc || !xfer || !disc) return 1;
    setvbuf(stdout, NULL, _IONBF, 0); (void)take; (void)drain; (void)ready; (void)hsize; (void)join; (void)flags_of;
    RtlInitUnicodeString(&name, L"\\BaseNamedObjects\\keainie alpc three"); InitializeObjectAttributes(&oa, &name, 0, NULL, NULL);
    if (argc > 1 && argv[1][0]) return child(argv[1]);
    c.go = CreateEventW(NULL, 0, 0, NULL); c.done = CreateEventW(NULL, 0, 0, NULL); th = CreateThread(NULL, 0, client, NULL, 0, &client_tid);
    pa(&p, 0, 0x400); st = create(&port, &oa, &p); if (st) return 2;

    /* 最多发多少：客户的、通信口的、没给属性的 */
    for (k = 0; k < 9; k++) {
        static const SIZE_T cs[] = { 0, 0x400, 0x800 }; ULONG up = 0, down = 0; static struct { PM h; char d[3000]; } big; pa(&p, 0x20000, cs[k % 3]); pa(&q, 0, cs[k / 3]);
        st = pair(k % 3 ? &p : NULL, k / 3 ? &q : NULL, NULL);
        for (i = 0; !st && i < 2600; i += 4) { memset(&big, 0, sizeof big); big.h.data = (USHORT)i; big.h.total = (USHORT)(i + sizeof(PM)); if (!xfer(c.port, REPLY, &big.h, NULL, NULL, NULL, NULL, in(&t, 0))) up = i + 1;
          if (k % 3) { memset(&big, 0, sizeof big); big.h.data = (USHORT)i; big.h.total = (USHORT)(i + sizeof(PM)); if (!xfer(srv, REPLY, &big.h, NULL, NULL, NULL, NULL, in(&t, 0))) down = i + 1; } }
        printf("longest, client %lx server %lx: %08lx, up %ld down %ld\n", (unsigned long)cs[k % 3], (unsigned long)cs[k / 3], (long)st, (long)up - 1, (long)down - 1); part(); while (!get(port, &m, NULL, 0) ) ; CloseHandle(port); pa(&p, 0, 0x400); create(&port, &oa, &p);
    }
    pa(&p, 0, 0x400); pair(&p, &p, (void *)0x1234);
    /* 全长比话长多少还行 */
    printf("slack:"); for (i = 0; i < 12; i++) { msg(&m, NULL); m.h.data = 5; m.h.total = (USHORT)(sizeof(PM) + 5 + i); st = xfer(c.port, 0, &m.h, NULL, NULL, NULL, NULL, in(&t, 0)); printf(" %lx", (long)st & 0xffff); if (!st) { get(port, &r, NULL, 0); printf("(%d)", (int)r.h.total - (int)sizeof(PM)); } } printf("\n"); quiet();
    /* 什么都不发不收，给不给地方 */
    st = xfer(c.port, 0, NULL, NULL, NULL, NULL, NULL, in(&t, 0)); printf("nothing at all: %08lx\n", (long)st);
    sendto_(c.port, 0, "no size", 0); memset(&m, 0, sizeof m); st = xfer(port, 0, NULL, NULL, &m.h, NULL, NULL, in(&t, 0)); printf("no size: %08lx %04x\n", (long)st, m.h.type); quiet();
    /* 收到以后客户等不及了 */
    msg(&c.out, "impatient"); begin(2, SYNC, 1, 150); last = lastcb = 0; st = get(port, &m, NULL, 1000); show("got it", st, &m, sizeof m); id = m.h.id; WaitForSingleObject(c.done, 3000); printf("client: %08lx\n", (long)c.st);
    st = get(port, &m, NULL, 0); show("word of it", st, &m, sizeof m); printf("reply anyway: %08lx\n", (long)sendto_(port, REPLY, "late", id)); st = get(c.port, &m, NULL, 0); printf("client later: %08lx\n", (long)st); quiet();
    /* 带着号码、不带答复的标志 */
    sendto_(c.port, 0, "first", 0); get(port, &m, NULL, 0); id = m.h.id; last = id; lastcb = 0; printf("partial: %08lx", (long)sendto_(port, 0, "part", id)); st = get(c.port, &r, NULL, 0); printf(", client %08lx %04x %s", (long)st, st ? 0 : r.h.type, rel(r.h.id, id));
    printf(", client goes on %08lx", (long)sendto_(c.port, 0, "go on", id)); st = get(port, &m, NULL, 0); printf(", server %08lx %04x %s", (long)st, st ? 0 : m.h.type, rel(m.h.id, id)); printf(", close %08lx", (long)sendto_(port, REPLY, "done", id)); st = get(c.port, &r, NULL, 0); printf(", client %08lx %04x\n", (long)st, st ? 0 : r.h.type); quiet();
    sendto_(c.port, 0, "one", 0); st = get(port, &m, NULL, 0); printf("client pushes its own: %08lx, answers its own: %08lx\n", (long)sendto_(c.port, 0, "more", m.h.id), (long)sendto_(c.port, REPLY, "me", m.h.id)); while (!get(port, &r, NULL, 0)) printf(" server has %04x %s\n", r.h.type, rel(r.h.id, m.h.id)); while (!get(c.port, &r, NULL, 0)) printf(" client has %04x\n", r.h.type);
    /* 没答的有几条，断开时按什么次序退回来 */
    for (i = 0; i < 4; i++) { char w[2] = { (char)('a' + i), 0 }; sendto_(c.port, 0, w, 0); } get(port, &m, NULL, 0); id = m.h.id; get(port, &r, NULL, 0); k = r.h.id; CloseHandle(srv); srv = NULL; printf("back:"); while (!get(c.port, &m, NULL, 0)) printf(" %04x%s", m.h.type, m.h.id == id ? "(a)" : m.h.id == k ? "(b)" : ""); printf("\nserver keeps:"); while (!get(port, &m, NULL, 0)) printf(" %04x", m.h.type); printf("\n"); part();
    pair(&p, &p, NULL); for (i = 0; i < 4; i++) { char w[2] = { (char)('a' + i), 0 }; sendto_(c.port, 0, w, 0); } get(port, &m, NULL, 0); id = m.h.id; CloseHandle(c.port); c.port = NULL; printf("client gone:"); while (!get(port, &m, NULL, 0)) printf(" %04x%s", m.h.type, m.h.id == id ? "(a)" : ""); printf(", reply %08lx\n", (long)sendto_(port, REPLY, "x", id)); part();

    /* 客户的端口上下文、号码牌 */
    pair(&p, &p, (void *)0x1234); msg(&c.out, "sync"); begin(2, SYNC, 1, 1000); memset(ab, 0, sizeof ab); initattr(0xfe000000, a, sizeof ab, &sz); st = get(port, &m, a, 500); { ULONGLONG *tk = getattr(a, 1u << 27); printf("sync token: valid %08lx, id %d auth %d modified %d\n", a->valid, tk[0] != 0, tk[1] != 0, tk[2] != 0); }
    sendto_(port, REPLY, "ok", m.h.id); WaitForSingleObject(c.done, 3000); sendto_(c.port, 0, "x", 0); get(port, &m, NULL, 0); sendto_(port, REPLY, "y", m.h.id); memset(ab, 0, sizeof ab); initattr(0xfe000000, a, sizeof ab, &sz); st = get(c.port, &m, a, 0); x = getattr(a, 1u << 29); printf("client context is its handle %d, valid %08lx\n", x->port == (void *)c.port, a->valid);
    { BASIC b; memset(&b, 0, sizeof b); query(c.port, 0, &b, sizeof b, NULL); printf("query says so too %d, seq %lu\n", b.port == (void *)c.port, b.seq); } part();

    /* 扮成对方：标志、级别 */
    for (k = 0; k < 8; k++) { pa(&p, k & 4 ? 0x10000 : 0, 0x400); p.qos.level = k & 3; pa(&q, 0, 0x400); st = pair(&p, &q, NULL); printf("impersonate flag %d level %lu: %08lx", k >> 2, k & 3, (long)st); if (!st) { sendto_(c.port, 0, "who", 0); get(port, &m, NULL, 0); st = imp(port, &m.h, NULL); printf(" %08lx", (long)st);
        { HANDLE tk = NULL; BOOL b = OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &tk); DWORD level = 99, l; if (b) { GetTokenInformation(tk, TokenImpersonationLevel, &level, 4, &l); CloseHandle(tk); } printf(" token %d level %lu", b, level); } RevertToSelf(); } printf("\n"); part(); }

    /* 有信才算触发的口：空着时收要不要等 */
    CloseHandle(port); pa(&p, 0x40000, 0x400); create(&port, &oa, &p); { ULONGLONG t0 = GetTickCount64(); st = get(port, &m, NULL, 300); printf("waitable empty: %08lx, waited %d\n", (long)st, (int)(GetTickCount64() - t0 > 200)); }
    pa(&p, 0x60000, 0x400); st = pair(&p, &p, NULL); printf("waitable pair: %08lx\n", (long)st); msg(&c.out, "sync"); begin(2, SYNC, 1, 1000); printf("listener wakes: %08lx\n", WaitForSingleObject(port, 1000)); for (i = 0; i < 60 && (st = get(port, &m, NULL, 0)) == (NTSTATUS)0xc0000001; i++) Sleep(10); sendto_(port, REPLY, "ok", m.h.id); WaitForSingleObject(c.done, 3000); printf("sync through it: %08lx %04x, client then %lx\n", (long)c.st, c.back.h.type, WaitForSingleObject(c.port, 0));
    sendto_(srv, REPLY, "news", 0); printf("client wakes: %lx", WaitForSingleObject(c.port, 0)); st = get(c.port, &m, NULL, 0); printf(" %08lx %04x, then %lx\n", (long)st, st ? 0 : m.h.type, WaitForSingleObject(c.port, 0));
    /* 配等待完成包 */
    { HANDLE pk = NULL, io = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 0); BOOLEAN now = 9; DWORD bytes; ULONG_PTR key; OVERLAPPED *ov; st = mkp(&pk, 1, NULL); st = tie(pk, io, port, (void *)5, (void *)6, 0, 7, &now); printf("packet: %08lx already %d, before %d", (long)st, now, GetQueuedCompletionStatus(io, &bytes, &key, &ov, 0)); sendto_(c.port, 0, "ding", 0); printf(", after %d", GetQueuedCompletionStatus(io, &bytes, &key, &ov, 500)); printf(" key %d\n", (int)key);
      now = 9; st = tie(pk, io, port, (void *)5, (void *)6, 0, 7, &now); printf("packet again with mail: %08lx already %d, %d\n", (long)st, now, GetQueuedCompletionStatus(io, &bytes, &key, &ov, 0)); CloseHandle(pk); CloseHandle(io); } quiet();
    CloseHandle(srv); srv = NULL; printf("server gone, client %lx", WaitForSingleObject(c.port, 0)); st = get(c.port, &m, NULL, 0); printf(" %08lx %04x, then %lx\n", (long)st, st ? 0 : m.h.type, WaitForSingleObject(c.port, 0)); printf("send: %08lx\n", (long)sendto_(c.port, 0, "x", 0)); part();
    pair(&p, &p, NULL); CloseHandle(c.port); c.port = NULL; printf("client gone, listener %lx server %lx", WaitForSingleObject(port, 0), WaitForSingleObject(srv, 0)); st = get(port, &m, NULL, 0); printf(" %08lx %04x, then %lx\n", (long)st, st ? 0 : m.h.type, WaitForSingleObject(port, 0)); part();

    /* 监听口没答就关了 */
    c.name = &name; c.port = NULL; c.pa = NULL; msg(&c.out, "hello?"); begin(1, SYNC, 1, 1000); Sleep(100); CloseHandle(port); WaitForSingleObject(c.done, 3000); printf("listener closed on me: %08lx\n", (long)c.st);
    pa(&p, 0, 0x400); create(&port, &oa, &p); c.port = NULL; msg(&c.out, "hello?"); begin(1, 0, 1, 1000); WaitForSingleObject(c.done, 3000); CloseHandle(port); st = get(c.port, &m, NULL, 0); printf("and later: %08lx %04x, send %08lx\n", (long)st, st ? 0 : m.h.type, (long)sendto_(c.port, 0, "x", 0)); CloseHandle(c.port);
    pa(&p, 0, 0x400); create(&port, &oa, &p); st = pair(&p, NULL, NULL); printf("accept without attributes: %08lx, flags %lx\n", (long)st, flags_of(srv)); part();
    msg(&r, NULL); r.h.id = 0; h = NULL; st = acc(&h, port, 0, NULL, &p, NULL, &r.h, NULL, TRUE); printf("accept nobody: %08lx\n", (long)st);
    pair(&p, &p, NULL); sendto_(c.port, 0, "x", 0); get(port, &m, NULL, 0); msg(&r, NULL); r.h.id = m.h.id; h = NULL; st = acc(&h, port, 0, NULL, &p, NULL, &r.h, NULL, TRUE); printf("accept a request: %08lx, reply still %08lx\n", (long)st, (long)sendto_(port, REPLY, "y", m.h.id));
    /* 两个客户：拿错通信口答 */
    { HANDLE s1 = srv, c1 = c.port; pair(&p, &p, NULL); sendto_(c1, 0, "x", 0); get(port, &m, NULL, 0); printf("reply on the other one's port: %08lx", (long)sendto_(srv, REPLY, "y", m.h.id)); printf(", right one %08lx\n", (long)sendto_(s1, REPLY, "y", m.h.id)); CloseHandle(s1); CloseHandle(c1); } part();

    /* 各类句柄 */
    CloseHandle(port); pa(&p, 0x80000, 0x400); p.dup = 0xffffffff; create(&port, &oa, &p);
    for (k = 0; k < 5; k++) {
        HANDLE hs[11]; static const char *names[] = { "event", "semaphore", "mutex", "process", "thread", "file", "section", "token", "key", "timer", "port" }; HATTR *ha; HKEY key; WCHAR tmp[MAX_PATH];
        PA e; pa(&q, k == 1 ? 0 : 0x80000, 0x400); q.dup = k == 3 ? 0x10 : 0xffffffff; pa(&e, k == 2 ? 0 : 0x80000, 0x400); e.dup = k == 4 ? 0x10 : 0xffffffff; st = pair(&q, &e, NULL); printf("handles, %s: %08lx\n", k == 0 ? "both" : k == 1 ? "client may not" : k == 2 ? "server may not" : k == 3 ? "client only events" : "server only events", (long)st);
        hs[0] = CreateEventW(NULL, 0, 0, NULL); hs[1] = CreateSemaphoreW(NULL, 0, 1, NULL); hs[2] = CreateMutexW(NULL, 0, NULL); hs[3] = OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, GetCurrentProcessId()); hs[4] = OpenThread(SYNCHRONIZE, 0, GetCurrentThreadId());
        GetWindowsDirectoryW(tmp, MAX_PATH); lstrcatW(tmp, L"\\win.ini"); hs[5] = CreateFileW(tmp, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL); hs[6] = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, NULL); OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &hs[7]); RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"Software", 0, KEY_READ, &key); hs[8] = key; hs[9] = CreateWaitableTimerW(NULL, 0, NULL); hs[10] = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 0);
        for (i = 0; i < (k ? 2 : 11); i++) {
            memset(sb, 0, sizeof sb); initattr(1u << 28, s, sizeof sb, &sz); s->valid = 1u << 28; ha = getattr(s, 1u << 28); ha->h = hs[i]; ha->flags = 0x10000; msg(&m, "take this"); st = xfer(c.port, 0, &m.h, s, NULL, NULL, NULL, in(&t, 0)); printf("  %s: %08lx", names[i], (long)st);
            if (!st) { memset(ab, 0, sizeof ab); initattr(1u << 28, a, sizeof ab, &sz); st = get(port, &m, a, 0); ha = getattr(a, 1u << 28); printf(", got %08lx valid %08lx type %lx access %lx", (long)st, a->valid, ha->type, (ULONG)ha->access); if (ha->h) CloseHandle(ha->h); } printf("\n"); quiet();
        }
        for (i = 0; i < 11; i++) if (i != 8) CloseHandle(hs[i]); RegCloseKey(key);
        if (!k) { HANDLE ev = CreateEventW(NULL, 0, 0, NULL); memset(sb, 0, sizeof sb); initattr(1u << 28, s, sizeof sb, &sz); s->valid = 1u << 28; ha = getattr(s, 1u << 28); ha->h = (HANDLE)(ULONG_PTR)0x7f0; ha->flags = 0x10000; msg(&m, "bad"); st = xfer(c.port, 0, &m.h, s, NULL, NULL, NULL, in(&t, 0)); printf("  no such handle: %08lx\n", (long)st); quiet();
            ha->h = ev; msg(&m, "unasked"); st = xfer(c.port, 0, &m.h, s, NULL, NULL, NULL, in(&t, 0)); printf("  not asked for: %08lx", (long)st); st = get(port, &m, NULL, 0); printf(" %08lx %04x\n", (long)st, st ? 0 : m.h.type); quiet(); CloseHandle(ev); }
        part();
    }

    /* 别的进程连上来，说完就走；等着答的时候被杀 */
    for (k = 0; k < 2; k++) {
        STARTUPINFOA si; PROCESS_INFORMATION pi; char cmd[MAX_PATH + 8], self[MAX_PATH]; memset(&si, 0, sizeof si); si.cb = sizeof si; GetModuleFileNameA(NULL, self, MAX_PATH); snprintf(cmd, sizeof cmd, "\"%s\" %s", self, k ? "stuck" : "exit"); CloseHandle(port); pa(&p, 0, 0x400); create(&port, &oa, &p);
        if (!CreateProcessA(NULL, cmd, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) { printf("no child\n"); break; }
        st = get(port, &m, NULL, 8000); printf("%s: %08lx %04x from %s, %s", k ? "stuck" : "exit", (long)st, st ? 0 : m.h.type, who((DWORD)(ULONG_PTR)m.h.pid), m.d); r = m; r.h.data = 0; r.h.total = sizeof(PM); srv = NULL; st = acc(&srv, port, 0, NULL, &p, (void *)0x1234, &r.h, NULL, TRUE); printf(", accept %08lx\n", (long)st);
        st = get(port, &m, NULL, 5000); printf("  then %08lx %04x from %s %s\n", (long)st, st ? 0 : m.h.type, who((DWORD)(ULONG_PTR)m.h.pid), st ? "-" : m.d); if (k) TerminateProcess(pi.hProcess, 9); WaitForSingleObject(pi.hProcess, 5000);
        for (i = 0; i < 4 && !(st = get(port, &r, NULL, 500)); i++) printf("  after: %04x from %s, data %u\n", r.h.type, who((DWORD)(ULONG_PTR)r.h.pid), r.h.data); printf("  reply: %08lx, send %08lx\n", (long)sendto_(port, REPLY, "x", m.h.id), (long)sendto_(srv, REPLY, "x", 0)); if (srv) CloseHandle(srv); srv = NULL; CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
    }
    CloseHandle(port); c.kind = 0; SetEvent(c.go); WaitForSingleObject(th, 2000); printf("done\n");
    return 0;
}
