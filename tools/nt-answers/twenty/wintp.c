/* 问 Windows.System.Threading 的 ThreadPool、ThreadPoolTimer（公开文档同名的类）：异步动作的状态、完成回叫、取消、关掉，
 * 定时器的间隔、取消、销毁回叫各是什么次序。接口的摆法照公开的 windows.system.threading.idl 自己写。
 * SPDX-License-Identifier: MIT */
#define COBJMACROS
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct HSTRING__ *HS;
typedef struct { void **v; } obj;   /* 按第几格叫 */
#define C0(o, n) ((HRESULT (WINAPI *)(obj *))(o)->v[n])(o)
#define C1(o, n, a) ((HRESULT (WINAPI *)(obj *, void *))(o)->v[n])(o, (void *)(a))
#define C2(o, n, a, b) ((HRESULT (WINAPI *)(obj *, void *, void *))(o)->v[n])(o, (void *)(a), (void *)(b))
#define REL(o) ((ULONG (WINAPI *)(obj *))(o)->v[2])(o)
static const GUID unk = {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, insp = {0xaf86e2e0, 0xb12d, 0x4c6a, {0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90}},
    agile = {0x94ea2b94, 0xe9cc, 0x49e0, {0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}}, pool = {0xb6bf67dd, 0x84bd, 0x44f8, {0xac, 0x1c, 0x93, 0xeb, 0xcb, 0x9d, 0xba, 0x91}},
    timers = {0x1a8a9d02, 0xe482, 0x461b, {0xb8, 0xc7, 0x8e, 0xfa, 0xd1, 0xcc, 0xe5, 0x90}}, info = {0x36, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, action = {0x5a648006, 0x843a, 0x4da9, {0x86, 0x5b, 0x9d, 0x26, 0xe5, 0xdf, 0xad, 0x7b}};
static HRESULT (WINAPI *factory)(HS, const GUID *, void **); static HRESULT (WINAPI *mk)(const WCHAR *, UINT32, HS *); static const WCHAR *(WINAPI *raw)(HS, UINT32 *); static HRESULT (WINAPI *apart)(APTTYPE *, APTTYPEQUALIFIER *);

/* 程序交进去的回叫：一共叫了几回、最后一回的参数 */
struct call { void **v; LONG refs, times; HANDLE ran, hold; HRESULT answer; obj *with; int second, more; DWORD thread; int kind; const char *order; };
static char order[64]; static LONG ordered;
static HRESULT WINAPI cq(struct call *c, const GUID *i, void **o) { if (!memcmp(i, &unk, 16) || !memcmp(i, &agile, 16) || i->Data1 == 0x1d1a8b8b || i->Data1 == 0xa4ed5c81 || i->Data1 == 0xfaaea667 || i->Data1 == 0x34ed19fa) { *o = c; c->refs++; return S_OK; } *o = NULL; return E_NOINTERFACE; }
static ULONG WINAPI ca(struct call *c) { return InterlockedIncrement(&c->refs); }
static ULONG WINAPI cr(struct call *c) { return InterlockedDecrement(&c->refs); }
static HRESULT WINAPI c2(struct call *c, obj *a, int b) { APTTYPE t = -1; APTTYPEQUALIFIER q; if (c->order) order[InterlockedIncrement(&ordered) - 1] = *c->order; c->with = a; c->second = (int)b; c->thread = GetCurrentThreadId(); if (apart) apart(&t, &q); c->kind = t; InterlockedIncrement(&c->times); SetEvent(c->ran); if (c->hold) WaitForSingleObject(c->hold, 5000); return c->answer; }
static HRESULT WINAPI c1(struct call *c, obj *a) { return c2(c, a, 0); }
static void *cv[] = { cq, ca, cr, c1 }, *cv2[] = { cq, ca, cr, c2 };
static struct call *call(void) { static struct call store[200]; static int n; struct call *c = &store[n++]; c->v = cv; c->refs = 1; c->ran = CreateEventA(0, 0, 0, 0); return c; } /* 别的线程可能还在用，不收回 */
static struct call *two(void) { struct call *c = call(); c->v = cv2; return c; } /* 完成回叫多一个参数：到了哪一步 */
static const char *came(struct call *c, int ms) { return WaitForSingleObject(c->ran, ms) ? "not called" : "called"; }
static int same(obj *a, obj *b) { void *p = NULL, *q = NULL; if (!a || !b) return a == b; C2(a, 0, &unk, &p); C2(b, 0, &unk, &q); return p == q; }
static obj *klass(const WCHAR *name, const GUID *i) { HS h; void *o = NULL; HRESULT hr; mk(name, lstrlenW(name), &h); hr = factory(h, i, &o); printf("%ls: %08lx\n", name, hr); return o; }
static void named(const char *what, obj *o) { HS h = NULL; int t = -1; HRESULT a = C1(o, 4, &h), b = C1(o, 5, &t); void *p = NULL; HRESULT c = C2(o, 0, &agile, &p); printf("%s: name %08lx %ls, trust %08lx %d, agile %08lx\n", what, a, h ? raw(h, NULL) : L"-", b, t, c); }
static void faces(const char *what, obj *o) { ULONG n = 0, i; GUID *g = NULL; HRESULT hr = C2(o, 3, &n, &g); printf("%s: faces %08lx %lu", what, hr, n); for (i = 0; i < n; i++) printf(" %08lx-%04x-%04x-%02x%02x-%02x%02x%02x%02x%02x%02x", g[i].Data1, g[i].Data2, g[i].Data3, g[i].Data4[0], g[i].Data4[1], g[i].Data4[2], g[i].Data4[3], g[i].Data4[4], g[i].Data4[5], g[i].Data4[6], g[i].Data4[7]); printf("\n"); }
static void about(const char *what, obj *a)
{
    obj *i = NULL; int st = -1; HRESULT err = 0x77, r; HRESULT q = C2(a, 0, &info, &i); if (q) { printf("%s: no info %08lx\n", what, q); return; }
    r = C1(i, 7, &st); printf("%s: status %08lx %d", what, r, st); r = C1(i, 8, &err); printf(", error %08lx %08lx", r, err); r = C0(a, 8); printf(", results %08lx\n", r); REL(i);
}

static void actions(obj *f)
{
    struct call *w = call(), *d = two(), *d2 = two(); obj *a = NULL, *i, *p = NULL; HRESULT hr; HANDLE hold = CreateEventA(0, 1, 0, 0); UINT id = 0, id2 = 0; int k;
    printf("nothing to run: %08lx\n", C2(f, 6, NULL, &a)); a = NULL;
    for (k = -3; k < 4; k++) { struct call *x = call(); obj *b = (obj *)0x77; hr = ((HRESULT (WINAPI *)(obj *, void *, int, obj **))f->v[7])(f, x, k, &b); printf("priority %d: %08lx %s\n", k, hr, FAILED(hr) ? b ? "left alone" : "null" : came(x, 2000)); }
    for (k = 0; k < 4; k++) { struct call *x = call(); obj *b = (obj *)0x77; hr = ((HRESULT (WINAPI *)(obj *, void *, int, int, obj **))f->v[8])(f, x, 0, k, &b); printf("options %d: %08lx %s\n", k, hr, FAILED(hr) ? b ? "left alone" : "null" : came(x, 2000)); }
    w->hold = hold; hr = C2(f, 6, w, &a); { const char *s = came(w, 2000); printf("run: %08lx %s, apartment %d, another thread %d\n", hr, s, w->kind, w->thread != GetCurrentThreadId()); }
    named("the action", a); faces("the action", a); C2(a, 0, &action, &p); printf("given its own action: %d\n", same(a, w->with)); about("while it runs", a);
    hr = C1(a, 7, &p); printf("completed handler before: %08lx %s\n", hr, p ? "one" : "none"); C2(a, 0, &info, &i); C1(i, 6, &id); printf("id %s", id ? "not zero" : "zero"); printf("; close while it runs %08lx\n", C0(i, 10));
    hr = C1(a, 6, d); printf("set completed: %08lx, %s\n", hr, came(d, 100)); hr = C1(a, 6, d2); printf("set it again: %08lx\n", hr); p = NULL; hr = C1(a, 7, &p); printf("get it: %08lx %s\n", hr, p == (void *)d ? "the same" : p ? "another" : "none");
    SetEvent(hold); { const char *s = came(d, 2000); printf("done: %s, status %d, with the action %d\n", s, d->second, same(d->with, a)); } about("after", a); printf("its references: %ld\n", w->refs);
    p = (obj *)0x77; hr = C1(a, 7, &p); printf("get it after: %08lx %s\n", hr, p == (void *)d ? "the same" : p ? "another" : "none"); printf("cancel after: %08lx\n", C0(i, 9)); about("then", a); printf("close: %08lx\n", C0(i, 10)); about("closed", a); id2 = 0; hr = C1(i, 6, &id2); printf("closed, id %08lx %s; close again %08lx", hr, id2 == id ? "the same" : id2 ? "another" : "zero", C0(i, 10)); printf("; cancel %08lx\n", C0(i, 9)); hr = C1(a, 6, d2); printf("closed, set completed %08lx %s\n", hr, came(d2, 100));
    { struct call *x = call(), *late = two(); obj *b = NULL; C2(f, 6, x, &b); came(x, 2000); Sleep(200); hr = C1(b, 6, late); { const char *s = came(late, 2000); printf("set completed late: %08lx %s, on this thread %d, status %d\n", hr, s, late->thread == GetCurrentThreadId(), late->second); } hr = C1(b, 6, late); printf("again: %08lx %s\n", hr, came(late, 100)); hr = C1(b, 6, NULL); printf("and none: %08lx\n", hr); }
    { struct call *x = call(), *e = two(); obj *b = NULL; hold = CreateEventA(0, 1, 0, 0); x->answer = E_ACCESSDENIED; x->hold = hold; C2(f, 6, x, &b); came(x, 2000); C1(b, 6, e); SetEvent(hold); { const char *s = came(e, 2000); printf("work that fails: %s status %d\n", s, e->second); } about("failed", b); }
    { struct call *x = call(), *e = two(); obj *b = NULL, *j; hold = CreateEventA(0, 1, 0, 0); x->hold = hold; C2(f, 6, x, &b); came(x, 2000); C1(b, 6, e); C2(b, 0, &info, &j); printf("cancel while it runs: %08lx", C0(j, 9)); printf(", %s\n", came(e, 200)); about("cancelled, still running", b); SetEvent(hold); { const char *s = came(e, 2000); printf("then %s status %d\n", s, e->second); } about("cancelled", b); }
}

static HRESULT make(obj *f, int slot, void *h, LONGLONG t, void *gone, obj **o) { if (slot < 8) return ((HRESULT (WINAPI *)(obj *, void *, LONGLONG, obj **))f->v[slot])(f, h, t, o); return ((HRESULT (WINAPI *)(obj *, void *, LONGLONG, void *, obj **))f->v[slot])(f, h, t, gone, o); }
static void when(const char *what, obj *t) { LONGLONG p = 0x77, d = 0x77; HRESULT a = C1(t, 6, &p), b = C1(t, 7, &d); printf("%s: period %08lx %lld, delay %08lx %lld\n", what, a, p, b, d); }

static void clocks(obj *f)
{
    struct call *w = call(), *g = call(); obj *t = NULL; HRESULT hr; int k, n; static const LONGLONG odd[] = { 0, 1, 9999, 10000, 15000, 200000, -1, -200000, 0x7fffffffffffffffll, 36000000000ll * 24 * 60 };
    hr = make(f, 7, w, 200000, NULL, &t); { const char *s = came(w, 2000); printf("once: %08lx %s, apartment %d, given itself %d\n", hr, s, w->kind, same(w->with, t)); } named("the timer", t); faces("the timer", t); when("once", t); printf("once more: %s\n", came(w, 200)); hr = C0(t, 8); printf("cancel after: %08lx, again %08lx\n", hr, C0(t, 8));
    w = call(); t = NULL; hr = make(f, 6, w, 200000, NULL, &t); printf("periodic: %08lx %s", hr, came(w, 2000)); printf(" %s", came(w, 2000)); printf(" %s\n", came(w, 2000)); when("periodic", t); printf("cancel: %08lx\n", C0(t, 8)); Sleep(100); n = w->times; Sleep(200); printf("after that: %s\n", w->times == n ? "quiet" : "goes on");
    for (k = 0; k < 10; k++) { int s; for (s = 6; s < 8; s++) { struct call *x = call(); obj *b = (obj *)0x77; hr = make(f, s, x, odd[k], NULL, &b); printf("%s %lld: %08lx %s", s == 6 ? "every" : "after", odd[k], hr, FAILED(hr) ? b == (obj *)0x77 ? "left alone" : b ? "another" : "null" : came(x, 300)); if (SUCCEEDED(hr)) { printf(" "); Sleep(30); when("", b); C0(b, 8); Sleep(30); } else printf("\n"); } }
    for (k = 0; k < 8; k++) { struct call *x = call(), *e = call(); obj *b = NULL; make(f, 8, x, odd[k], e, &b); Sleep(400); n = x->times; printf("every %lld for a while: %s, %s", odd[k], n == 0 ? "never" : n == 1 ? "once" : n < 5 ? "a few" : "many", came(e, 0)); hr = C0(b, 8); printf(", cancel %08lx %s\n", hr, came(e, 500)); }
    t = (obj *)0x77; printf("no handler: %08lx", make(f, 6, NULL, 200000, NULL, &t)); printf(" %08lx\n", make(f, 7, NULL, 200000, NULL, &t));
    w = call(); g = call(); w->order = "w"; g->order = "g"; ordered = 0; memset(order, 0, sizeof order); t = NULL; hr = make(f, 9, w, 200000, g, &t); printf("once, told when gone: %08lx %s", hr, came(w, 2000)); printf(", %s", came(g, 2000)); printf(", order %s, given itself %d\n", order, same(g->with, t)); hr = C0(t, 8); printf("cancel after: %08lx, %s\n", hr, came(g, 200));
    w = call(); g = call(); t = NULL; make(f, 9, w, 100000000, g, &t); when("before", t); hr = C0(t, 8); printf("cancelled before: %08lx, %s", hr, came(g, 1000)); printf(", %s\n", came(w, 100)); when("cancelled", t); hr = C0(t, 8); printf("again: %08lx %s\n", hr, came(g, 200));
    w = call(); g = call(); t = NULL; make(f, 8, w, 200000, g, &t); came(w, 2000); printf("periodic, told when gone: %s", came(g, 100)); hr = C0(t, 8); printf(", cancel %08lx %s\n", hr, came(g, 1000)); when("cancelled", t);
    { HANDLE hold = CreateEventA(0, 1, 0, 0); w = call(); g = call(); w->hold = hold; w->order = "w"; g->order = "g"; ordered = 0; memset(order, 0, sizeof order); t = NULL; make(f, 9, w, 100000, g, &t); came(w, 2000); when("while it runs", t); hr = C0(t, 8); printf("cancelled while it runs: %08lx, gone %s", hr, came(g, 200)); SetEvent(hold); printf(", then %s\n", came(g, 1000)); }
    { HANDLE hold = CreateEventA(0, 1, 0, 0); w = call(); w->hold = hold; t = NULL; make(f, 6, w, 200000, NULL, &t); came(w, 2000); Sleep(200); printf("a slow one: %s", w->times > 1 ? "runs on top of itself" : "waits for itself"); C0(t, 8); SetEvent(hold); printf("\n"); Sleep(50); }
    w = call(); t = NULL; make(f, 7, w, 300000, NULL, &t); REL(t); printf("let go before: %s\n", came(w, 1000)); w = call(); t = NULL; make(f, 6, w, 200000, NULL, &t); REL(t); printf("let go, periodic: %s", came(w, 1000)); printf(" %s\n", came(w, 1000));
    w = call(); w->answer = E_FAIL; t = NULL; make(f, 6, w, 200000, NULL, &t); printf("one that fails: %s", came(w, 1000)); printf(" %s\n", came(w, 1000)); C0(t, 8);
}

int main(int argc, char **argv)
{
    HMODULE c = LoadLibraryA("combase.dll"); HRESULT (WINAPI *init)(int) = (void *)GetProcAddress(c, "RoInitialize"); obj *f, *g; void *q;
    factory = (void *)GetProcAddress(c, "RoGetActivationFactory"); mk = (void *)GetProcAddress(c, "WindowsCreateString"); raw = (void *)GetProcAddress(c, "WindowsGetStringRawBuffer"); apart = (void *)GetProcAddress(c, "CoGetApartmentType");
    setvbuf(stdout, NULL, _IONBF, 0); init(1); f = klass(L"Windows.System.Threading.ThreadPool", &pool); g = klass(L"Windows.System.Threading.ThreadPoolTimer", &timers);
    if (f) { printf("the factory: agile %08lx, activation %08lx\n", C2(f, 0, &agile, &q), C2(f, 0, &unk, &q)); named("the factory", f); faces("the factory", f); if (argc < 2 || argv[1][0] != 't') actions(f); }
    if (g) { named("the factory", g); faces("the factory", g); clocks(g); }
    (void)insp; return 0;
}
