/* SPDX-License-Identifier: MIT */
/* ALPC 端口第六份：跟着信寄的「安全」附件，带着它才能从监听口扮成来连的人。前五份在 alpc.c 到 alpc5.c。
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

typedef struct { ULONG flags; QOS *qos; HANDLE context; } SEC;
static MA *carried;   /* 客户寄的附件 */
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
        if (c.kind == 1) { c.size = sizeof c.out; c.st = conn(&c.port, c.name, NULL, c.pa, c.flags, NULL, c.out.h.total ? &c.out.h : NULL, c.out.h.total ? &c.size : NULL, carried, NULL, in(&t, c.ms)); }
        if (c.kind == 2) { c.size = sizeof c.back; memset(&c.back, 0, sizeof c.back); c.st = xfer(c.port, c.flags, c.out.h.total ? &c.out.h : NULL, carried, c.recv ? &c.back.h : NULL, c.recv ? &c.size : NULL, NULL, in(&t, c.ms)); }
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
static const char *kind(HANDLE h) { static char b[4][24]; static int n; char *o = b[n++ & 3]; if ((LONG_PTR)h <= 0 && (LONG_PTR)h > -100) sprintf(o, "%ld", (long)(LONG_PTR)h); else strcpy(o, "a handle"); return o; }
/* 收一封，看安全附件里有什么，再扮一回 */
static NTSTATUS see(const char *what, MSG_ *m, HANDLE *context)
{
    ULONG_PTR ab[64]; MA *a = (MA *)ab; SEC *s; NTSTATUS st = 0xc0000001; int i;
    for (i = 0; i < 60 && (st = getall(port, m, a, ab, sizeof ab, 0xfe000000)) == (NTSTATUS)0xc0000001; i++) Sleep(10);
    s = getattr(a, 0x80000000); *context = s->context;
    printf("%s: %08lx %04x valid %08lx, security flags %lx qos %d context %s, ", what, (long)st, m->h.type, a->valid, s->flags, s->qos != NULL, kind(s->context)); wear("wears", port, &m->h); return st;
}

int main(void)
{
    HMODULE n = GetModuleHandleW(L"ntdll"); HANDLE th, got, more; PA p, q; MSG_ m, r; SIZE_T sz; ULONG i, k; ULONG_PTR sb[64]; MA *s = (MA *)sb; SEC *x; QOS qos = { sizeof(QOS), 2, 0, 0 };
#define F(v, s) *(void **)&v = (void *)GetProcAddress(n, s); if (!v) printf("no %s\n", s)
    F(create, "NtAlpcCreatePort"); F(conn, "NtAlpcConnectPort"); F(acc, "NtAlpcAcceptConnectPort"); F(xfer, "NtAlpcSendWaitReceivePort"); F(imp, "NtAlpcImpersonateClientOfPort");
    F(disc, "NtAlpcDisconnectPort"); F(query, "NtAlpcQueryInformation"); F(hsize, "AlpcGetHeaderSize"); F(getattr, "AlpcGetMessageAttribute"); F(initattr, "AlpcInitializeMessageAttribute");
    if (!create || !conn || !acc || !xfer || !disc || !imp) return 1;
    setvbuf(stdout, NULL, _IONBF, 0); (void)take; (void)drain; (void)ready; (void)hsize; (void)join; (void)flags_of; (void)ctxname; (void)end; (void)waits; (void)all; (void)pair;
    RtlInitUnicodeString(&name, L"\\BaseNamedObjects\\keainie alpc six"); InitializeObjectAttributes(&oa, &name, 0, NULL, NULL);
    c.go = CreateEventW(NULL, 0, 0, NULL); c.done = CreateEventW(NULL, 0, 0, NULL); th = CreateThread(NULL, 0, client, NULL, 0, &client_tid);


    for (k = 0; k < 3; k++) for (i = 0; i < 12; i++) {
        /* 连、问时带的附件：没有；句柄填 -2、0、-1、4；标志；自己给级别 */
        static const LONG_PTR handles[] = { 0, -2, 0, -1, 4, -2, -2, -2, -2, 0, -2, -2 }; static const ULONG flags[] = { 0, 0, 0, 0, 0, 0x10000, 0x20000, 0x40000, 0, 0x20000, 1, 0 };
        if (k && i > 2 && i != 8) continue;
        pa(&p, k == 0 ? 0x10000 : k == 1 ? 0 : 0x70000, 0x400); create(&port, &oa, &p); pa(&q, i == 11 ? 0 : 0x10000, 0x400); q.qos.level = 1; c.name = &name; c.port = NULL; c.pa = &q; msg(&c.out, "hi"); carried = NULL;
        if (i) { memset(sb, 0, sizeof sb); initattr(0x80000000, s, sizeof sb, &sz); s->valid = 0x80000000; x = getattr(s, 0x80000000); x->flags = flags[i]; x->context = (HANDLE)handles[i]; x->qos = i == 8 || i == 9 ? &qos : NULL; carried = s; }
        printf("-- listener %lx, attribute %s, flags %lx context %ld qos %d\n", k == 0 ? 0x10000ul : k == 1 ? 0ul : 0x70000ul, i ? "sent" : "none", flags[i], (long)handles[i], i == 8 || i == 9);
        begin(1, SYNC, 1, 600); if (see("  connect", &m, &got)) { WaitForSingleObject(c.done, 3000); printf("  client: %08lx\n", (long)c.st); carried = NULL; part(); CloseHandle(port); continue; }
        msg(&r, NULL); r.h.id = m.h.id; srv = NULL; pa(&p, 0, 0x400); acc(&srv, port, 0, NULL, &p, NULL, &r.h, NULL, TRUE); WaitForSingleObject(c.done, 3000); printf("  client: %08lx\n", (long)c.st);
        msg(&c.out, "x"); begin(2, SYNC, 1, 600); see("  ask", &m, &more); if (got && more && got == more) printf("  same context\n"); wear("  server wears", srv, &m.h); sendto_(port, REPLY, "y", m.h.id); WaitForSingleObject(c.done, 3000); if (c.st) printf("  asked: %08lx\n", (long)c.st);
        carried = NULL; part(); CloseHandle(port);
    }
    c.kind = 0; SetEvent(c.go); WaitForSingleObject(th, 1000);
    return 0;
}
