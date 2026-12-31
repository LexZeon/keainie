/* SPDX-License-Identifier: MIT */
/* ALPC 端口第二份：端口的、连的、发的标志一位一位试，先连后答，附件，传句柄，查别的类。第一份在 alpc.c。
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

int main(void)
{
    HMODULE n = GetModuleHandleW(L"ntdll"); HANDLE srv, th, h; PA p, q; NTSTATUS st; MSG_ m, r; LARGE_INTEGER t; SIZE_T sz; ULONG i, got; ULONG_PTR ab[64], sb[64]; MA *a = (MA *)ab, *s = (MA *)sb; CTX *x;
    NTSTATUS (NTAPI *imp)(HANDLE, PM *, void *);
#define F(v, s) *(void **)&v = (void *)GetProcAddress(n, s); if (!v) printf("no %s\n", s)
    F(create, "NtAlpcCreatePort"); F(conn, "NtAlpcConnectPort"); F(acc, "NtAlpcAcceptConnectPort"); F(xfer, "NtAlpcSendWaitReceivePort");
    F(disc, "NtAlpcDisconnectPort"); F(query, "NtAlpcQueryInformation"); F(hsize, "AlpcGetHeaderSize"); F(getattr, "AlpcGetMessageAttribute");
    F(initattr, "AlpcInitializeMessageAttribute"); F(imp, "NtAlpcImpersonateClientOfPort");
    if (!create || !conn || !acc || !xfer || !disc) return 1;
    setvbuf(stdout, NULL, _IONBF, 0); (void)take; (void)drain; (void)ready; (void)hsize;
    c.go = CreateEventW(NULL, 0, 0, NULL); c.done = CreateEventW(NULL, 0, 0, NULL); th = CreateThread(NULL, 0, client, NULL, 0, &client_tid);
    RtlInitUnicodeString(&name, L"\\BaseNamedObjects\\keainie alpc two"); InitializeObjectAttributes(&oa, &name, 0, NULL, NULL);

    /* 监听口的标志：查到的、空着等、有信等 */
    for (i = 0; i < 32; i++) {
        pa(&p, 1u << i, 0x400); st = create(&h, NULL, &p); printf("listener %08lx: %08lx", 1ul << i, (long)st);
        if (!st) { DWORD w = WaitForSingleObject(h, 0); LONG s1 = sendto_(h, 0, "x", 0); printf(", flags %lx, empty %lx, send %08lx, mail %lx", flags_of(h), w, s1, WaitForSingleObject(h, 0));
            st = get(h, &m, NULL, 0); printf(", got %08lx, then %lx", (long)st, WaitForSingleObject(h, 0)); CloseHandle(h); }
        printf("\n");
    }
    /* 客户口、通信口的标志：一头一位 */
    pa(&p, 0, 0x400); st = create(&port, &oa, &p); if (st) return 2;
    for (i = 0; i < 64; i++) {
        ULONG f = 1u << (i & 31); int mine = i < 32; c.name = &name; c.port = NULL; srv = NULL; pa(&p, mine ? f : 0, 0x400); pa(&q, mine ? 0 : f, 0x400); c.pa = &p; msg(&c.out, NULL); begin(1, SYNC, 1, 1000);
        printf("%s %08lx:", mine ? "client" : "server", f); st = get(port, &m, NULL, 300);
        if (!st) { r = m; r.h.data = 0; r.h.total = sizeof(PM); st = acc(&srv, port, 0, NULL, &q, NULL, &r.h, NULL, TRUE); } if (st) printf(" (%08lx)", (long)st);
        WaitForSingleObject(c.done, 3000); printf(" %08lx", (long)c.st);
        if (!c.st && srv) {
            printf(", flags %lx %lx, empty %lx %lx", flags_of(c.port), flags_of(srv), WaitForSingleObject(c.port, 0), WaitForSingleObject(srv, 0));
            st = sendto_(srv, 0, "news", 0); printf(", down %08lx %lx", (long)st, WaitForSingleObject(c.port, 0)); st = get(c.port, &m, NULL, 0); printf(" %08lx %04x", (long)st, st ? 0 : m.h.type);
            st = sendto_(c.port, 0, "up", 0); printf(", up %08lx %lx %lx", (long)st, WaitForSingleObject(srv, 0), WaitForSingleObject(port, 0)); st = get(port, &m, NULL, 0); printf(" %08lx %04x", (long)st, st ? 0 : m.h.type);
        }
        printf("\n"); if (srv) CloseHandle(srv); if (c.port) CloseHandle(c.port); quiet();
    }
    /* 连的标志 */
    for (i = 0; i < 32; i++) {
        pa(&p, 0, 0x400); c.name = &name; c.port = NULL; c.pa = &p; msg(&c.out, NULL); begin(1, SYNC | 1u << i, 1, 100); WaitForSingleObject(c.done, 3000); st = get(port, &m, NULL, 0);
        printf("connect %08lx: %08lx, seen %08lx %04x\n", 1ul << i, (long)c.st, (long)st, st ? 0 : m.h.type); if (c.port) CloseHandle(c.port); quiet();
    }

    /* 先连后答 */
    pa(&p, 0, 0x400); c.name = &name; c.port = NULL; c.pa = &p; msg(&c.out, "soon"); begin(1, 0, 1, 1000); end("connect later", 1); printf("handle %d, flags %lx\n", c.port != NULL, flags_of(c.port));
    printf("too early: %08lx\n", (long)sendto_(c.port, 0, "early", 0)); st = get(c.port, &m, NULL, 0); printf("nothing yet: %08lx\n", (long)st);
    st = get(port, &m, NULL, 100); show("asked", st, &m, sizeof m); msg(&r, "come in"); r.h.id = m.h.id; pa(&q, 0, 0x400); srv = NULL; st = acc(&srv, port, 0, NULL, &q, (void *)0x1234, &r.h, NULL, TRUE); printf("accept: %08lx\n", (long)st);
    st = get(c.port, &m, NULL, 100); show("told", st, &m, sizeof m); printf("now: %08lx\n", (long)sendto_(c.port, 0, "now", 0)); st = get(port, &m, NULL, 0); show("up", st, &m, sizeof m); CloseHandle(srv);
    st = get(c.port, &m, NULL, 0); show("server left", st, &m, sizeof m); printf("send: %08lx\n", (long)sendto_(c.port, 0, "now", 0)); CloseHandle(c.port); quiet();
    c.port = NULL; msg(&c.out, "soon"); begin(1, 0, 1, 1000); WaitForSingleObject(c.done, 3000); get(port, &m, NULL, 100); msg(&r, "no"); r.h.id = m.h.id; srv = NULL; st = acc(&srv, port, 0, NULL, &q, NULL, &r.h, NULL, FALSE); printf("refuse: %08lx %d\n", (long)st, srv != NULL);
    st = get(c.port, &m, NULL, 100); show("told no", st, &m, sizeof m); printf("send: %08lx\n", (long)sendto_(c.port, 0, "now", 0)); st = get(c.port, &m, NULL, 0); show("and", st, &m, sizeof m); CloseHandle(c.port); quiet();
    /* 没答就走了 */
    c.port = NULL; msg(&c.out, "soon"); begin(1, 0, 1, 1000); WaitForSingleObject(c.done, 3000); CloseHandle(c.port); st = get(port, &m, NULL, 0); show("changed their mind", st, &m, sizeof m);
    msg(&r, NULL); r.h.id = m.h.id; srv = NULL; st = acc(&srv, port, 0, NULL, &q, NULL, &r.h, NULL, TRUE); printf("accept the gone: %08lx %d\n", (long)st, srv != NULL); if (srv) CloseHandle(srv); quiet();

    /* 发的标志 */
    srv = join(port, &name, NULL, (void *)0x1234);
    for (i = 0; i < 32; i++) {
        ULONG id; if ((1u << i) == SYNC) continue;
        st = sendto_(c.port, 1u << i, "flag", 0); printf("send %08lx: %08lx", 1ul << i, (long)st); st = get(port, &m, NULL, 0); id = m.h.id; printf(", got %08lx %04x call %d", (long)st, st ? 0 : m.h.type, m.h.view != 0);
        if (!st) { st = sendto_(port, REPLY, "back", id); printf(", reply %08lx", (long)st); st = get(c.port, &m, NULL, 0); printf(", back %08lx %04x %s", (long)st, st ? 0 : m.h.type, st ? "-" : m.h.id == id ? "same" : "new"); }
        printf("\n"); quiet();
    }
    /* 答的标志 */
    for (i = 0; i < 32; i++) {
        if (1u << i == REPLY) continue;
        sendto_(c.port, 0, "ask", 0); get(port, &m, NULL, 0); st = sendto_(port, REPLY | 1u << i, "back", m.h.id); printf("reply %08lx: %08lx", 1ul << i, (long)st); st = get(c.port, &r, NULL, 0); printf(", back %08lx %04x", (long)st, st ? 0 : r.h.type);
        st = sendto_(port, REPLY, "more", m.h.id); printf(", more %08lx", (long)st); while (!get(c.port, &r, NULL, 0)) printf(" %04x", r.h.type);
        printf("\n"); quiet();
    }
    /* 附件：带上自己的记号 */
    memset(sb, 0, sizeof sb); initattr(1u << 29, s, sizeof sb, &sz); s->valid = 1u << 29; x = getattr(s, 1u << 29); x->port = (void *)0x77; x->msg = (void *)0x99; msg(&m, "marked");
    st = xfer(c.port, 0, &m.h, s, NULL, NULL, NULL, in(&t, 0)); printf("send marked: %08lx\n", (long)st);
    memset(ab, 0, sizeof ab); initattr(1u << 29, a, sizeof ab, &sz); st = get(port, &m, a, 0); x = getattr(a, 1u << 29); printf("server sees: %08lx, valid %08lx, port %s, msg %lx, seq %lu\n", (long)st, a->valid, ctxname(x->port), (unsigned long)(ULONG_PTR)x->msg, x->seq);
    memset(sb, 0, sizeof sb); initattr(1u << 29, s, sizeof sb, &sz); s->valid = 1u << 29; x = getattr(s, 1u << 29); x->msg = (void *)0x55; msg(&r, "marked back"); r.h.id = m.h.id;
    st = xfer(port, REPLY, &r.h, s, NULL, NULL, NULL, in(&t, 0)); printf("reply marked: %08lx\n", (long)st);
    memset(ab, 0, sizeof ab); initattr(1u << 29, a, sizeof ab, &sz); st = get(c.port, &m, a, 0); x = getattr(a, 1u << 29); printf("client sees: %08lx, valid %08lx, port is its handle %d, msg %lx, seq %lu\n", (long)st, a->valid, x->port == (void *)c.port, (unsigned long)(ULONG_PTR)x->msg, x->seq);
    /* 一样一样要 */
    for (i = 25; i < 32; i++) { sendto_(c.port, 0, "each", 0); memset(ab, 0, sizeof ab); initattr(1u << i, a, sizeof ab, &sz); st = get(port, &m, a, 0); printf("ask for %08lx: %08lx, valid %08lx\n", 1ul << i, (long)st, a->valid); quiet(); }
    /* 扮成对方 */
    sendto_(c.port, 0, "who", 0); get(port, &m, NULL, 0); st = imp ? imp(port, &m.h, NULL) : -1; printf("impersonate: %08lx", (long)st); { HANDLE tk = NULL; BOOL b = OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &tk); DWORD level = 99, l; if (b) { GetTokenInformation(tk, TokenImpersonationLevel, &level, 4, &l); CloseHandle(tk); } printf(", token %d level %lu\n", b, level); RevertToSelf(); }
    m.h.id = 0x7654321; st = imp ? imp(port, &m.h, NULL) : -1; printf("impersonate nobody: %08lx\n", (long)st); quiet();
    /* 查 */
    for (i = 0; i < 16; i++) { ULONG_PTR out[64]; memset(out, 0, sizeof out); got = 0; st = query(srv, i, out, sizeof out, &got); printf("query %lu: %08lx %lu", i, (long)st, got); st = query(srv, i, out, 2, &got); printf(", small %08lx %lu\n", (long)st, got); }
    /* 断开的标志 */
    CloseHandle(srv); CloseHandle(c.port); quiet();
    for (i = 0; i < 6; i++) { static const ULONG f[] = { 0, 1, 2, 4, 0x10000, 0x80000000 }; srv = join(port, &name, NULL, NULL); sendto_(c.port, 0, "waiting", 0); st = disc(c.port, f[i]); printf("disconnect %lx: %08lx", f[i], (long)st); while (!(st = get(port, &m, NULL, 0))) printf(" %04x", m.h.type); printf(" %08lx, send %08lx", (long)st, (long)sendto_(srv, 0, "x", 0)); CloseHandle(c.port); while (!(st = get(port, &m, NULL, 0))) printf(" %04x", m.h.type); printf(", server %08lx\n", (long)disc(srv, f[i])); CloseHandle(srv); quiet(); }

    /* 传一个句柄：两头都许，哪一种算事件，标志哪位行 */
    CloseHandle(port); pa(&p, 0x80000, 0x400); p.dup = 0xffffffff; st = create(&port, &oa, &p); printf("listener takes handles: %08lx\n", (long)st);
    { HANDLE ev = CreateEventW(NULL, TRUE, FALSE, NULL); HATTR *ha; int k;
      c.name = &name; c.port = NULL; pa(&q, 0x80000, 0x400); q.dup = 0xffffffff; c.pa = &q; msg(&c.out, NULL); begin(1, SYNC, 1, 1000); get(port, &m, NULL, 500); r = m; srv = NULL; acc(&srv, port, 0, NULL, &p, NULL, &r.h, NULL, TRUE); WaitForSingleObject(c.done, 3000); printf("joined %08lx, flags %lx %lx\n", (long)c.st, flags_of(c.port), flags_of(srv));
      for (k = 0; k < 2; k++) for (i = 0; i < 33; i++) {
        memset(sb, 0, sizeof sb); initattr(1u << 28, s, sizeof sb, &sz); s->valid = 1u << 28; ha = getattr(s, 1u << 28); ha->h = ev; ha->flags = k ? (i < 32 ? 1u << i : 0) : 0x10000; ha->type = k ? 0 : i < 32 ? 1u << i : 0; ha->access = 0;
        msg(&m, "take this"); st = xfer(c.port, 0, &m.h, s, NULL, NULL, NULL, in(&t, 0)); printf("%s %08lx: %08lx", k ? "handle flag" : "handle type", i < 32 ? 1ul << i : 0ul, (long)st);
        if (!st) { memset(ab, 0, sizeof ab); initattr(1u << 28, a, sizeof ab, &sz); st = get(port, &m, a, 0); ha = getattr(a, 1u << 28); printf(", got %08lx valid %08lx flags %lx type %lx access %lx", (long)st, a->valid, ha->flags, ha->type, (ULONG)ha->access);
          if (ha->h) { ResetEvent(ev); SetEvent(ha->h); printf(", works %d, same %d", WaitForSingleObject(ev, 0) == 0, ha->h == ev); if (ha->h != ev) CloseHandle(ha->h); } }
        printf("\n"); quiet();
      } }
    CloseHandle(srv); CloseHandle(c.port); CloseHandle(port); c.kind = 0; SetEvent(c.go); WaitForSingleObject(th, 2000); printf("done\n");
    return 0;
}
