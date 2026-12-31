/* SPDX-License-Identifier: MIT */
/* ALPC 端口第五份：关口时退回和告别谁先谁后，号码牌什么时候有，扮成对方扮到几级，关口时有人正等着。前四份在 alpc.c 到 alpc4.c。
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

static NTSTATUS (NTAPI *imp)(HANDLE, PM *, void *);
/* 先脱下来再打印：扮得低的时候往外写会失败。打不开令牌的说为什么：1008 没扮，1347 扮成了匿名 */
static void wear(const char *what, HANDLE h, PM *m)
{
    NTSTATUS st = imp(h, m, NULL); HANDLE tk = NULL; BOOL b = OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &tk); DWORD level = 99, l, err = b ? 0 : GetLastError();
    if (b) { GetTokenInformation(tk, TokenImpersonationLevel, &level, 4, &l); CloseHandle(tk); }
    RevertToSelf(); if (b) printf("%s: %08lx level %ld\n", what, (long)st, (long)level); else printf("%s: %08lx error %lu\n", what, (long)st, err);
}
static NTSTATUS getall(HANDLE h, MSG_ *m, MA *a, ULONG_PTR *ab, SIZE_T size, ULONG want) { SIZE_T sz; memset(ab, 0, size); initattr(want, a, size, &sz); return get(h, m, a, 500); }
static DWORD WINAPI shut(void *h) { Sleep(150); CloseHandle(h); return 0; }
static DWORD WINAPI hang(void *h) { Sleep(150); disc(h, 0); return 0; }

int main(void)
{
    HMODULE n = GetModuleHandleW(L"ntdll"); HANDLE th, h; PA p, q; NTSTATUS st; MSG_ m, r; LARGE_INTEGER t; ULONG i, k, id; ULONG_PTR ab[64], sb[64]; MA *a = (MA *)ab, *s = (MA *)sb; CTX *x;
#define F(v, s) *(void **)&v = (void *)GetProcAddress(n, s); if (!v) printf("no %s\n", s)
    F(create, "NtAlpcCreatePort"); F(conn, "NtAlpcConnectPort"); F(acc, "NtAlpcAcceptConnectPort"); F(xfer, "NtAlpcSendWaitReceivePort"); F(imp, "NtAlpcImpersonateClientOfPort");
    F(disc, "NtAlpcDisconnectPort"); F(query, "NtAlpcQueryInformation"); F(hsize, "AlpcGetHeaderSize"); F(getattr, "AlpcGetMessageAttribute"); F(initattr, "AlpcInitializeMessageAttribute");
    if (!create || !conn || !acc || !xfer || !disc || !imp) return 1;
    setvbuf(stdout, NULL, _IONBF, 0); (void)take; (void)drain; (void)ready; (void)hsize; (void)join; (void)flags_of; (void)ctxname; (void)end; (void)waits; (void)s; (void)sb; (void)x;
    RtlInitUnicodeString(&name, L"\\BaseNamedObjects\\keainie alpc five"); InitializeObjectAttributes(&oa, &name, 0, NULL, NULL);
    c.go = CreateEventW(NULL, 0, 0, NULL); c.done = CreateEventW(NULL, 0, 0, NULL); th = CreateThread(NULL, 0, client, NULL, 0, &client_tid);
    pa(&p, 0, 0x400); create(&port, &oa, &p);

    /* 通信口走了：排着的、收走了的、答复还排着的、不用答的，加上告别，次序是什么 */
    for (i = 0; i < 4; i++) {
        pa(&q, (i & 1 ? 0x20000 : 0) | (i & 2 ? 0x40000 : 0), 0x400); pair(&q, &q, NULL);
        for (k = 0; k < 4; k++) { char w[2] = { (char)('a' + k), 0 }; sendto_(c.port, 0, w, 0); }
        sendto_(c.port, REPLY, "plain", 0); get(port, &m, NULL, 0); id = m.h.id; get(port, &m, NULL, 0); sendto_(port, REPLY, "to b", m.h.id);
        if (i & 1) sendto_(srv, REPLY, "news", 0);
        CloseHandle(srv); srv = NULL; printf("server gone %lu:", i); while (!get(c.port, &m, NULL, 0)) printf(" %04x%s%s", m.h.type, m.h.id == id ? "(a)" : "", m.h.type == 0xc || (m.h.type & 0xff) == 5 ? "" : m.d); printf("\n"); all("listener has", port); part();
    }
    /* 客户走了：不用答的那些还在不在，答复过的 */
    for (i = 0; i < 2; i++) { pa(&q, 0, 0x400); pair(&q, &q, NULL); sendto_(c.port, REPLY, "plain", 0); sendto_(c.port, 0, "ask", 0); sendto_(c.port, REPLY, "plain two", 0); if (i) disc(c.port, 0); CloseHandle(c.port); c.port = NULL; all(i ? "client hung up, gone" : "client gone", port); part(); }
    /* 服务那头问了没人答就走 */
    for (i = 0; i < 3; i++) { pa(&q, 0x20000, 0x400); pair(&q, &q, NULL); sendto_(srv, 0, "you?", 0); sendto_(srv, 0, "and you?", 0); if (i == 2) get(c.port, &m, NULL, 0); if (i) { CloseHandle(srv); srv = NULL; } else disc(srv, 0); all(i ? "asker gone, client" : "asker hung up, client", c.port); all("listener", port); part(); }
    for (i = 0; i < 2; i++) { pa(&q, 0x20000, 0x400); pair(&q, &q, NULL); sendto_(srv, 0, "you?", 0); sendto_(srv, 0, "and you?", 0); if (i) get(c.port, &m, NULL, 0); CloseHandle(c.port); c.port = NULL; all("asked is gone, listener", port); part(); }

    /* 号码牌：客户没给属性、给了属性跟踪不跟踪 */
    for (i = 0; i < 12; i++) {
        if (i == 6) i = 8;
        pa(&q, i & 8 ? 0x10000 : 0, 0x400); q.qos.tracking = i & 1; q.qos.effective = (i & 2) != 0; if (i == 5) q.qos.len = 0; pa(&p, 0, 0x400);
        c.name = &name; c.port = NULL; c.pa = i == 4 ? NULL : &q; msg(&c.out, "hi"); begin(1, 0, 1, 1000); WaitForSingleObject(c.done, 3000); st = getall(port, &m, a, ab, sizeof ab, 0xfe000000); printf("badge %lu: connect %08lx valid %08lx", i, (long)c.st, a->valid);
        if (st) { printf(", none %08lx\n", (long)st); part(); continue; }
        printf(", "); wear("listener wears", port, &m.h);
        msg(&r, NULL); r.h.id = m.h.id; srv = NULL; acc(&srv, port, 0, NULL, &p, NULL, &r.h, NULL, TRUE); sendto_(c.port, 0, "x", 0); getall(port, &m, a, ab, sizeof ab, 0xfe000000); printf("  ask %08lx", a->valid); sendto_(port, REPLY, "y", m.h.id); getall(c.port, &m, a, ab, sizeof ab, 0xfe000000);
        CloseHandle(c.port); c.port = NULL; st = getall(port, &m, a, ab, sizeof ab, 0xfe000000); printf(", goodbye %04x %08lx\n", m.h.type, a->valid); part();
    }

    /* 同样的，客户坐着等的时候；不给属性的口是什么标志 */
    for (i = 0; i < 6; i++) {
        pa(&q, 0x10000, 0x400); q.qos.tracking = i & 1; q.qos.level = i < 2 ? 2 : 1; pa(&p, 0, 0x400);
        c.name = &name; c.port = NULL; c.pa = i >= 4 ? NULL : &q; msg(&c.out, "hi"); begin(1, SYNC, 1, 1000); st = getall(port, &m, a, ab, sizeof ab, 0xfe000000); printf("waiting %lu: connect %08lx, ", i, a->valid); wear("listener wears", port, &m.h);
        msg(&r, NULL); r.h.id = m.h.id; srv = NULL; acc(&srv, port, 0, NULL, i == 5 ? NULL : &p, NULL, &r.h, NULL, TRUE); WaitForSingleObject(c.done, 3000); printf("  flags %lx %lx, ", flags_of(c.port), flags_of(srv)); wear("after accepting", port, &m.h);
        msg(&c.out, "x"); begin(2, SYNC, 1, 2000); getall(port, &m, a, ab, sizeof ab, 0xfe000000); printf("  ask %08lx, ", a->valid); wear("wear", srv, &m.h); sendto_(port, REPLY, "y", m.h.id); WaitForSingleObject(c.done, 3000);
        CloseHandle(c.port); c.port = NULL; getall(port, &m, a, ab, sizeof ab, 0xfe000000); printf("  goodbye %04x %08lx\n", m.h.type, a->valid); part();
    }
    /* 监听口自己带着 0x10000：从监听口也扮得成么 */
    CloseHandle(port); for (i = 0; i < 12; i++) {
        /* 后四回看监听口自己的级别管不管用 */
        pa(&p, 0x10000, 0x400); if (i >= 8) { p.qos.level = i & 3; if (i == 11) p.qos.tracking = 1; } create(&port, &oa, &p);
        ULONG how = i < 8 && i & 4 ? 0 : SYNC; pa(&q, i & 1 || i >= 8 ? 0x10000 : 0, 0x400); q.qos.tracking = i < 8 && i & 2; pa(&p, 0, 0x400);
        c.name = &name; c.port = NULL; c.pa = &q; msg(&c.out, "hi"); begin(1, how, 1, 1000); getall(port, &m, a, ab, sizeof ab, 0xfe000000); printf("open listener %lu: connect %08lx, ", i, a->valid); wear("listener wears", port, &m.h);
        msg(&r, NULL); r.h.id = m.h.id; srv = NULL; acc(&srv, port, 0, NULL, &p, NULL, &r.h, NULL, TRUE); WaitForSingleObject(c.done, 3000);
        msg(&c.out, "x"); begin(2, how, how != 0, 2000); getall(port, &m, a, ab, sizeof ab, 0xfe000000); printf("  ask %08lx, ", a->valid); wear("listener wears", port, &m.h); printf("  "); wear("server wears", srv, &m.h); sendto_(port, REPLY, "y", m.h.id); WaitForSingleObject(c.done, 3000); part(); CloseHandle(port);
    }
    pa(&p, 0, 0x400); create(&port, &oa, &p);
    st = create(&h, NULL, NULL); printf("plain listener: %08lx, flags %lx\n", (long)st, flags_of(h)); CloseHandle(h);

    /* 扮成对方扮到几级 */
    for (k = 0; k < 16; k++) { pa(&q, k & 4 ? 0x10000 : 0, 0x400); q.qos.level = k & 3; q.qos.tracking = k >> 3; pa(&p, 0, 0x400); if (pair(&q, &p, NULL)) { printf("no pair %lu\n", k); part(); continue; }
        sendto_(c.port, 0, "who", 0); get(port, &m, NULL, 0); { char what[64]; sprintf(what, "flag %lu level %lu tracking %lu", k >> 2 & 1, k & 3, k >> 3); wear(what, srv, &m.h); } if (k == 6) { wear("listener", port, &m.h); m.h.id += 1000; wear("no such message", srv, &m.h); } part(); }
    c.pa = NULL; { pa(&p, 0, 0x400); pair(NULL, &p, NULL); sendto_(c.port, 0, "who", 0); get(port, &m, NULL, 0); wear("no attributes", srv, &m.h); part(); }

    /* 第 12 类 */
    pa(&q, 0, 0x400); pair(&q, &q, NULL); for (i = 0; i < 3; i++) { ULONG v[4] = { 0x55555555, 0x55555555, 0x55555555, 0x55555555 }, got = 0; DWORD session = 0; ProcessIdToSessionId(GetCurrentProcessId(), &session); h = i == 0 ? c.port : i == 1 ? srv : port; st = query(h, 12, v, sizeof v, &got);
        printf("query 12 %s: %08lx %lu,", i == 0 ? "client" : i == 1 ? "server" : "listener", (long)st, got); for (k = 0; k < 4; k++) printf(" %s", v[k] == 0x55555555 ? "untouched" : v[k] == GetCurrentProcessId() ? "pid" : v[k] == session ? "session" : v[k] ? "other" : "0"); printf("\n"); }

    /* 监听口自己断开 */
    st = disc(port, 0); printf("listener hangs up: %08lx, again %08lx", (long)st, (long)disc(port, 0)); printf(", client sends %08lx", (long)sendto_(c.port, 0, "still?", 0)); all(", listener", port); all("client", c.port); part();
    CloseHandle(port); pa(&p, 0, 0x400); st = create(&port, &oa, &p); printf("again: %08lx\n", (long)st);

    /* 正等着的时候：自己这头的句柄关了、断开了，对方关了、断开了，监听口关了 */
    for (i = 0; i < 6; i++) {
        static const char *const what[] = { "own handle closed", "own hung up", "server closed", "server hung up", "listener closed", "listener's own closed" }; ULONGLONG t0; HANDLE by;
        pa(&q, 0, 0x400); pair(&q, &q, NULL); h = i < 2 ? c.port : i < 4 ? srv : port; by = CreateThread(NULL, 0, i & 1 && i < 4 ? hang : shut, h, 0, NULL); t0 = GetTickCount64();
        { SIZE_T size = sizeof m; memset(&m, 0, sizeof m); st = xfer(i == 5 ? port : c.port, 0, NULL, NULL, &m.h, &size, NULL, in(&t, 700)); } printf("%s while waiting: %08lx %04x, %s\n", what[i], (long)st, st ? 0 : m.h.type, GetTickCount64() - t0 > 500 ? "at the end" : "at once");
        WaitForSingleObject(by, 2000); CloseHandle(by); if (i == 0) c.port = NULL; if (i == 2) srv = NULL; if (i >= 4) port = NULL;
        part(); if (!port) { pa(&p, 0, 0x400); st = create(&port, &oa, &p); if (st) { printf("create: %08lx\n", (long)st); Sleep(300); create(&port, &oa, &p); } }
    }
    /* 两条线程等着同一个信箱 */
    pa(&q, 0, 0x400); pair(&q, &q, NULL); { struct call keep = c; msg(&c.out, NULL); c.out.h.total = 0; c.port = port; begin(2, 0, 1, 500); Sleep(100); sendto_(keep.port, REPLY, "one", 0); sendto_(keep.port, REPLY, "two", 0); WaitForSingleObject(c.done, 2000); printf("the waiting one has %08lx %s\n", (long)c.st, c.back.d); all("left", port); c.port = keep.port; } part();
    CloseHandle(port); c.kind = 0; SetEvent(c.go); WaitForSingleObject(th, 1000);
    return 0;
}
