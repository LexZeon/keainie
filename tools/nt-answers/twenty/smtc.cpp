// SPDX-License-Identifier: LGPL-2.1-or-later
// Windows.Media.SystemMediaTransportControls：播放器把正在放什么告诉系统、系统把媒体键交给播放器的那一类。
// 段 life 谁拿得到；props 每个开关；display 歌名这些；genres 流派；timeline 时间轴；events 登记和取消；keys 按媒体键
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <initializer_list>
#include <roapi.h>
#include <winstring.h>
#include <inspectable.h>
#ifdef __GNUC__
extern "C" { void *_ZTVN10__cxxabiv120__si_class_type_infoE[8]; void *_ZTVN10__cxxabiv117__class_type_infoE[8]; void *_ZTVN10__cxxabiv121__vmi_class_type_infoE[8]; void __cxa_pure_virtual() {} }
#endif
typedef long long I64;
static HSTRING str(const WCHAR *w) { HSTRING h = 0; WindowsCreateString(w, lstrlenW(w), &h); return h; }
static GUID guid(const char *s) { WCHAR w[64]; wsprintfW(w, L"{%hs}", s); GUID g; IIDFromString(w, &g); return g; }
static void *slot(void *p, int n) { return (*(void ***)p)[n]; }
static HRESULT get(void *p, int n, void *v) { return ((HRESULT (WINAPI *)(void *, void *))slot(p, n))(p, v); }
static HRESULT putb(void *p, int n, boolean v) { return ((HRESULT (WINAPI *)(void *, boolean))slot(p, n))(p, v); }
static HRESULT puti(void *p, int n, int v) { return ((HRESULT (WINAPI *)(void *, int))slot(p, n))(p, v); }
static HRESULT putd(void *p, int n, double v) { return ((HRESULT (WINAPI *)(void *, double))slot(p, n))(p, v); }
static HRESULT putq(void *p, int n, I64 v) { return ((HRESULT (WINAPI *)(void *, I64))slot(p, n))(p, v); }
static HRESULT putp(void *p, int n, void *v) { return ((HRESULT (WINAPI *)(void *, void *))slot(p, n))(p, v); }
static HRESULT call(void *p, int n) { return ((HRESULT (WINAPI *)(void *))slot(p, n))(p); }
static HRESULT puts_(void *p, int n, const WCHAR *w) { HSTRING h = w ? str(w) : 0; HRESULT hr = putp(p, n, h); WindowsDeleteString(h); return hr; }
static void *as(void *p, const char *iid, HRESULT *hr = 0) { void *o = 0; GUID g = guid(iid); HRESULT r = ((IUnknown *)p)->QueryInterface(g, &o); if (hr) *hr = r; return SUCCEEDED(r) ? o : 0; }
static void drop(void *p) { if (p) ((IUnknown *)p)->Release(); }
static void text(const char *what, void *p, int n) { HSTRING h = (HSTRING)0; HRESULT hr = get(p, n, &h); UINT32 k = 0; const WCHAR *w = WindowsGetStringRawBuffer(h, &k); printf("  %s\t%08lx [%ls] %s\n", what, hr, w, h ? "string" : "null"); WindowsDeleteString(h); }
static void name(void *p) { HSTRING h = 0; HRESULT hr = ((IInspectable *)p)->GetRuntimeClassName(&h); TrustLevel t = (TrustLevel)9; ((IInspectable *)p)->GetTrustLevel(&t); UINT32 n = 0; printf(" %08lx [%ls] trust %d", hr, WindowsGetStringRawBuffer(h, &n), t); WindowsDeleteString(h); }
#define SMTC "99fa3ff4-1742-42a6-902e-087d41f965ec"
#define SMTC2 "ea98d2f6-7f3c-4af2-a586-72889808efb1"
static void *factory(const WCHAR *cls, const char *iid, HRESULT *out = 0) { HSTRING h = str(cls); void *f = 0; GUID g = guid(iid); HRESULT hr = RoGetActivationFactory(h, g, &f); WindowsDeleteString(h); if (out) *out = hr; return f; }
static void *interop;
static HRESULT window_controls(HWND w, const char *iid, void **out) { GUID g = guid(iid); *out = (void *)7; return ((HRESULT (WINAPI *)(void *, HWND, const GUID &, void **))slot(interop, 6))(interop, w, g, out); }
static HWND make(DWORD style, HWND parent, const WCHAR *cls = L"KSmtc") { WNDCLASSW c = {}; c.lpfnWndProc = DefWindowProcW; c.lpszClassName = L"KSmtc"; c.hInstance = GetModuleHandleW(0); RegisterClassW(&c); return CreateWindowExW(0, cls, L"smtc", style, 50, 50, 300, 200, parent, 0, c.hInstance, 0); }
static void *controls(HWND w) { void *c = 0; HRESULT hr = window_controls(w, SMTC, &c); if (FAILED(hr)) { printf("  no controls %08lx\n", hr); return 0; } return c; }
static void pump(int ms) { DWORD end = GetTickCount() + ms; MSG m; while ((int)(end - GetTickCount()) > 0) { while (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); } Sleep(5); } }

static const char *const faces[][2] = {{"IInspectable", "af86e2e0-b12d-4c6a-9c5a-d7aa65101e90"}, {"Agile", "94ea2b94-e9cc-49e0-c0ff-ee64ca8f5b90"}, {"Marshal", "00000003-0000-0000-c000-000000000046"}, {"WeakSource", "00000038-0000-0000-c000-000000000046"}, {"Closable", "30d5a829-7fa4-4026-83bb-d75bae4ea99e"}};
static void describe(const char *what, void *p)
{
    printf("  %s", what); if (!p) { printf("\tnull\n"); return; } name(p); ULONG n = 0; IID *ids = 0; HRESULT hr = ((IInspectable *)p)->GetIids(&n, &ids); printf(" iids %08lx %lu", hr, n);
    for (ULONG i = 0; i < n && hr == S_OK; i++) printf(" %08lx", ids[i].Data1); CoTaskMemFree(ids); for (auto &f : faces) { void *o = as(p, f[1]); printf(" %s=%d", f[0], o != 0); drop(o); } printf("\n");
}
static DWORD WINAPI other(void *arg) { RoInitialize(RO_INIT_MULTITHREADED); HWND w = *(HWND *)arg; void *c = 0; HRESULT hr = window_controls(w, SMTC, &c); *(HRESULT *)((char *)arg + sizeof(HWND)) = hr; if (SUCCEEDED(hr)) drop(c); return 0; }
static void life(void)
{
    HWND top = make(WS_OVERLAPPEDWINDOW, 0), shown = make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0), child = make(WS_CHILD, top), msg = make(0, HWND_MESSAGE), dead = make(WS_OVERLAPPEDWINDOW, 0); DestroyWindow(dead); void *a = 0, *b = 0; HRESULT hr;
    struct { const char *n; HWND w; } all[] = {{"none", 0}, {"bad", (HWND)0x1234}, {"dead", dead}, {"desktop", GetDesktopWindow()}, {"shell", GetShellWindow()}, {"hidden", top}, {"shown", shown}, {"child", child}, {"message", msg}};
    for (auto &x : all) { hr = window_controls(x.w, SMTC, &a); printf("  %s\t%08lx %s\n", x.n, hr, a == (void *)7 ? "untouched" : a ? "object" : "null"); if (SUCCEEDED(hr)) drop(a); }
    hr = window_controls(top, SMTC, &a); HRESULT h2 = window_controls(top, SMTC, &b); printf("  twice\t%08lx %08lx same %d\n", hr, h2, a == b); drop(b); window_controls(shown, SMTC, &b); printf("  other window\tsame %d\n", a == b); drop(b);
    hr = window_controls(top, "af86e2e0-b12d-4c6a-9c5a-d7aa65101e90", &b); printf("  as inspectable\t%08lx same %d\n", hr, a == b); if (SUCCEEDED(hr)) drop(b); hr = window_controls(top, SMTC2, &b); printf("  as second\t%08lx same %d\n", hr, a == b); if (SUCCEEDED(hr)) drop(b);
    hr = window_controls(top, "5125316a-c3a2-475b-8507-93534dc88f15", &b); printf("  as wrong\t%08lx %s\n", hr, b == (void *)7 ? "untouched" : b ? "object" : "null"); describe("controls", a);
    putb(a, 13, 1); boolean v = 9; drop(a); hr = window_controls(top, SMTC, &a); get(a, 12, &v); printf("  after release\t%08lx kept %d\n", hr, v);
    DestroyWindow(top); v = 9; hr = get(a, 12, &v); printf("  window gone\t%08lx %d\n", hr, v); hr = putb(a, 13, 0); printf("  window gone put\t%08lx\n", hr); drop(a);
    struct { HWND w; HRESULT hr; } arg = {shown, 0x55}; HANDLE t = CreateThread(0, 0, other, &arg, 0, 0); WaitForSingleObject(t, 5000); printf("  other thread\t%08lx\n", arg.hr);
    void *f = factory(L"Windows.Media.SystemMediaTransportControls", "00000035-0000-0000-c000-000000000046", &hr); printf("  activation\t%08lx", hr); if (f) { b = (void *)7; hr = get(f, 6, &b); printf(" activate %08lx %s", hr, b == (void *)7 ? "untouched" : b ? "object" : "null"); } printf("\n"); describe("factory", f); drop(f);
    f = factory(L"Windows.Media.SystemMediaTransportControls", "43ba380a-eca4-4832-91ab-d415fae484c6", &hr); printf("  statics\t%08lx", hr); if (f) { b = (void *)7; hr = get(f, 6, &b); printf(" current view %08lx %s", hr, b == (void *)7 ? "untouched" : b ? "object" : "null"); } printf("\n"); drop(f);
}
static void props(void)
{
    static const char *const n[] = {"enabled", "play", "stop", "pause", "record", "forward", "rewind", "previous", "next", "up", "down"}; void *a = controls(make(WS_OVERLAPPEDWINDOW, 0)); if (!a) return; int i, v = 77; HRESULT hr, h2; boolean b, c, d;
    hr = get(a, 6, &v); printf("  status\t%08lx %d\n", hr, v); v = 77; hr = get(a, 9, &v); printf("  sound\t%08lx %d\n", hr, v);
    for (i = 0; i < 11; i++) { b = c = d = 9; hr = get(a, 10 + i * 2, &b); h2 = putb(a, 11 + i * 2, 1); get(a, 10 + i * 2, &c); printf("  %s\t%08lx %d put %08lx %d", n[i], hr, b, h2, c); h2 = putb(a, 11 + i * 2, 2); get(a, 10 + i * 2, &c); putb(a, 11 + i * 2, 0); get(a, 10 + i * 2, &d); printf(" two %08lx %d off %d\n", h2, c, d); }
    for (i = -1; i < 7; i++) { hr = puti(a, 7, i); v = 77; get(a, 6, &v); printf("  put status %d\t%08lx %d\n", i, hr, v); }
    void *two = as(a, SMTC2); if (!two) { printf("  no second\n"); return; } v = 77; hr = get(two, 6, &v); printf("  repeat\t%08lx %d\n", hr, v); for (i = -1; i < 5; i++) { hr = puti(two, 7, i); v = 77; get(two, 6, &v); printf("  put repeat %d\t%08lx %d\n", i, hr, v); }
    b = 9; hr = get(two, 8, &b); h2 = putb(two, 9, 1); c = 9; get(two, 8, &c); printf("  shuffle\t%08lx %d put %08lx %d\n", hr, b, h2, c); double r = 77; hr = get(two, 10, &r); printf("  rate\t%08lx %g\n", hr, r);
    for (double x : {0.0, 1.5, -1.0, -0.5, 100.0, 1e300}) { hr = putd(two, 11, x); r = 77; get(two, 10, &r); printf("  put rate %g\t%08lx %g\n", x, hr, r); } printf("  back\tsame %d\n", as(two, SMTC) == a); void *u = as(two, "00000000-0000-0000-c000-000000000046"), *w = as(a, "00000000-0000-0000-c000-000000000046"); printf("  unknown\tsame %d first %d\n", u == w, u == a); drop(two); drop(a);
}
static void display(void)
{
    void *a = controls(make(WS_OVERLAPPEDWINDOW, 0)); if (!a) return; void *u = 0, *v = 0, *m[3] = {}, *q; HRESULT hr = get(a, 8, &u); get(a, 8, &v); printf("  updater\t%08lx same %d\n", hr, u == v); drop(v); if (!u) return; describe("updater", u); int t = 77, i, k; hr = get(u, 6, &t); printf("  type\t%08lx %d\n", hr, t); text("app id", u, 8); q = (void *)7; hr = get(u, 10, &q); printf("  thumbnail\t%08lx %s\n", hr, q == (void *)7 ? "untouched" : q ? "object" : "null");
    for (i = -1; i < 5; i++) { hr = puti(u, 7, i); t = 77; get(u, 6, &t); printf("  put type %d\t%08lx %d update %08lx", i, hr, t, call(u, 17)); for (k = 0; k < 3; k++) { q = (void *)7; hr = get(u, 12 + k, &q); printf(" %08lx %s", hr, q == (void *)7 ? "untouched" : q ? "object" : "null"); if (SUCCEEDED(hr) && q) { if (!m[k]) m[k] = q; else { printf("(%d)", m[k] == q); drop(q); } } } printf("\n"); }
    hr = puti(u, 7, 1); q = 0; hr = get(u, 12, &q); if (q)
    {
        describe("music", q); text("title", q, 6); text("album artist", q, 8); text("artist", q, 10); hr = puts_(q, 7, L"Song"); printf("  put\t%08lx\n", hr); text("title", q, 6); puts_(q, 9, L"Band"); puts_(q, 11, L"Singer"); text("album artist", q, 8); text("artist", q, 10); hr = puts_(q, 11, 0); printf("  put none\t%08lx\n", hr); text("artist", q, 10); puts_(q, 11, L"Singer");
        void *m2 = as(q, "00368462-97d3-44b9-b00f-008afcefaf18"), *m3 = as(q, "4db51ac1-0681-4e8c-9401-b8159d9eefc7"); UINT32 n = 77; if (m2) { text("album", m2, 6); puts_(m2, 7, L"Record"); text("album", m2, 6); hr = get(m2, 8, &n); printf("  track\t%08lx %u", hr, n); hr = puti(m2, 9, 5); n = 77; get(m2, 8, &n); printf(" put %08lx %u", hr, n); hr = puti(m2, 9, -1); n = 77; get(m2, 8, &n); printf(" most %08lx %u\n", hr, n); puti(m2, 9, 5); }
        printf("  third\t%d", m3 != 0); if (m3) { n = 77; hr = get(m3, 6, &n); printf(" count %08lx %u", hr, n); hr = puti(m3, 7, 12); n = 77; get(m3, 6, &n); printf(" put %08lx %u", hr, n); } printf("\n"); hr = call(u, 17); printf("  update\t%08lx\n", hr); text("title", q, 6);
        puts_(u, 9, L"my.app"); text("app id", u, 8); hr = call(u, 16); printf("  clear\t%08lx\n", hr); t = 77; get(u, 6, &t); printf("  type\t%d\n", t); text("app id", u, 8); text("old title", q, 6); puts_(q, 7, L"Later"); text("old title", q, 6); puti(u, 7, 1); void *n2 = 0; get(u, 12, &n2); printf("  music again\tsame %d\n", n2 == q); if (n2) { text("new title", n2, 6); void *x = as(n2, "00368462-97d3-44b9-b00f-008afcefaf18"); if (x) { text("new album", x, 6); n = 77; get(x, 8, &n); printf("  new track\t%u\n", n); } drop(n2); } drop(m2); drop(m3); drop(q);
    }
    hr = puti(u, 7, 2); q = 0; hr = get(u, 13, &q); if (q) { describe("video", q); text("title", q, 6); text("subtitle", q, 8); puts_(q, 7, L"Film"); puts_(q, 9, L"Part"); text("title", q, 6); text("subtitle", q, 8); drop(q); }
    hr = puti(u, 7, 3); q = 0; hr = get(u, 14, &q); if (q) { describe("image", q); text("title", q, 6); text("subtitle", q, 8); puts_(q, 7, L"Photo"); puts_(q, 9, L"Trip"); text("title", q, 6); text("subtitle", q, 8); drop(q); }
    puti(u, 7, 2); q = 0; get(u, 13, &q); if (q) { text("film still", q, 6); drop(q); } hr = putp(u, 11, 0); printf("  put no thumbnail\t%08lx\n", hr); q = (void *)7; hr = ((HRESULT (WINAPI *)(void *, int, void *, void **))slot(u, 15))(u, 1, 0, &q); printf("  copy from none\t%08lx %s\n", hr, q == (void *)7 ? "untouched" : q ? "object" : "null"); drop(u); drop(a);
}
static void genre(const char *what, void *q, const char *iid, int n)
{
    void *m = as(q, iid), *v = 0, *w = 0; if (!m) { printf("  %s\tnone\n", what); return; } HRESULT hr = get(m, n, &v); get(m, n, &w); printf("  %s\t%08lx same %d\n", what, hr, v == w); drop(w); if (!v) return; describe(what, v); UINT32 k = 77; hr = get(v, 7, &k); printf("  size\t%08lx %u\n", hr, k); hr = puts_(v, 13, L"Rock"); HRESULT h2 = puts_(v, 13, L"Jazz"); k = 77; get(v, 7, &k); printf("  append\t%08lx %08lx %u\n", hr, h2, k);
    HSTRING h = 0; hr = ((HRESULT (WINAPI *)(void *, UINT32, HSTRING *))slot(v, 6))(v, 1, &h); UINT32 l; printf("  at 1\t%08lx [%ls]\n", hr, WindowsGetStringRawBuffer(h, &l)); WindowsDeleteString(h); h = 0; hr = ((HRESULT (WINAPI *)(void *, UINT32, HSTRING *))slot(v, 6))(v, 2, &h); printf("  at 2\t%08lx\n", hr); hr = call(v, 15); k = 77; get(v, 7, &k); printf("  clear\t%08lx %u\n", hr, k); puts_(v, 13, L"Folk"); drop(v); v = 0; get(m, n, &v); k = 77; get(v, 7, &k); printf("  kept\t%u\n", k); drop(v); drop(m);
}
static void genres(void)
{
    void *a = controls(make(WS_OVERLAPPEDWINDOW, 0)), *u = 0, *q = 0; if (!a) return; get(a, 8, &u); puti(u, 7, 1); get(u, 12, &q); if (q) genre("music", q, "00368462-97d3-44b9-b00f-008afcefaf18", 10); drop(q); q = 0; HRESULT hr = call(u, 17); printf("  update\t%08lx\n", hr); puti(u, 7, 2); get(u, 13, &q); if (q) genre("video", q, "b410e1ce-ab52-41ab-a486-cc10fab152f9", 6);
}
static void timeline(void)
{
    static const char *const n[] = {"start", "end", "least seek", "most seek", "position"}; HSTRING c = str(L"Windows.Media.SystemMediaTransportControlsTimelineProperties"); IInspectable *o = 0; HRESULT hr = RoActivateInstance(c, &o), h2; int i; I64 v; printf("  make\t%08lx\n", hr); if (!o) return; describe("timeline", o); void *t = as(o, "5125316a-c3a2-475b-8507-93534dc88f15"); if (!t) return; printf("  same\t%d\n", t == o);
    for (i = 0; i < 5; i++) { v = 77; hr = get(t, 6 + i * 2, &v); h2 = putq(t, 7 + i * 2, 10000000ll * (i + 1)); printf("  %s\t%08lx %lld put %08lx", n[i], hr, v, h2); v = 77; get(t, 6 + i * 2, &v); printf(" %lld", v); h2 = putq(t, 7 + i * 2, -5); v = 77; get(t, 6 + i * 2, &v); printf(" less %08lx %lld\n", h2, v); }
    void *a = controls(make(WS_OVERLAPPEDWINDOW, 0)); if (!a) return; void *two = as(a, SMTC2); struct { const char *n; I64 v[5]; } all[] = {{"plain", {0, 100, 0, 100, 50}}, {"zero", {0, 0, 0, 0, 0}}, {"past", {0, 100, 0, 100, 500}}, {"backward", {100, 0, 0, 0, 0}}, {"negative", {-5, 100, -5, 100, -5}}, {"seek outside", {0, 100, -50, 900, 5}}};
    for (auto &x : all) { for (i = 0; i < 5; i++) putq(t, 7 + i * 2, x.v[i] * 10000000); hr = putp(two, 12, t); printf("  update %s\t%08lx\n", x.n, hr); } drop(two); drop(a);
}
struct Hand { void **vt; LONG refs; const char *tag; int asked; };
static LONG fired; static char heard[40][120];
static HRESULT WINAPI h_qi(Hand *h, REFIID iid, void **out) { h->asked++; if (iid == guid("00000000-0000-0000-c000-000000000046") || iid == guid("94ea2b94-e9cc-49e0-c0ff-ee64ca8f5b90") || (iid.Data1 != 0x3 && iid.Data1 != 0x38 && iid.Data1 != 0x1b && iid.Data1 != 0xecc8691b && iid.Data4[0] != 0xc0)) { *out = h; h->refs++; return S_OK; } *out = 0; return E_NOINTERFACE; }
static ULONG WINAPI h_add(Hand *h) { return InterlockedIncrement(&h->refs); }
static ULONG WINAPI h_rel(Hand *h) { return InterlockedDecrement(&h->refs); }
static HRESULT WINAPI h_call(Hand *h, IInspectable *from, IInspectable *args) { LONG k = InterlockedIncrement(&fired) - 1; HSTRING s = 0; int v = 77; if (args) { args->GetRuntimeClassName(&s); get(args, 6, &v); } UINT32 l; if (k < 40) wsprintfA(heard[k], "%s from %d %ls %d", h->tag, from != 0, WindowsGetStringRawBuffer(s, &l), v); WindowsDeleteString(s); return S_OK; }
static void *h_vt[] = {(void *)h_qi, (void *)h_add, (void *)h_rel, (void *)h_call};
static HRESULT add(void *p, int n, void *h, I64 *t) { return ((HRESULT (WINAPI *)(void *, void *, I64 *))slot(p, n))(p, h, t); }
static void events(void)
{
    void *a = controls(make(WS_OVERLAPPEDWINDOW, 0)); if (!a) return; void *two = as(a, SMTC2); struct { const char *n; void *p; int at; } all[] = {{"button", a, 32}, {"property", a, 34}, {"position", two, 13}, {"rate", two, 15}, {"shuffle", two, 17}, {"repeat", two, 19}};
    for (auto &x : all) { static Hand hs[6]; static int k; Hand *h = &hs[k++]; h->vt = h_vt; h->refs = 1; h->tag = x.n; I64 t = 0, t2 = 0; HRESULT hr = add(x.p, x.at, h, &t); LONG held = h->refs; HRESULT h2 = add(x.p, x.at, h, &t2); printf("  %s\t%08lx token %d held %d second %08lx differ %d", x.n, hr, t != 0, held > 1, h2, t != t2); hr = putq(x.p, x.at + 1, t); h2 = putq(x.p, x.at + 1, t); HRESULT h3 = putq(x.p, x.at + 1, 0), h4 = putq(x.p, x.at + 1, 12345); printf(" remove %08lx again %08lx zero %08lx wrong %08lx", hr, h2, h3, h4); putq(x.p, x.at + 1, t2); printf(" let go %d\n", h->refs == 1); t = 5; hr = add(x.p, x.at, 0, &t); printf("  %s none\t%08lx %d\n", x.n, hr, (int)t); }
    static Hand h = {h_vt, 1, "property"}; I64 t; add(a, 34, &h, &t); putb(a, 11, 1); puti(a, 7, 3); putb(a, 13, 1); pump(500); printf("  own changes told\t%ld\n", fired);
}
static void key(WORD vk) { keybd_event((BYTE)vk, 0, 0, 0); keybd_event((BYTE)vk, 0, KEYEVENTF_KEYUP, 0); pump(700); }
static void keys(void)
{
    HWND w = make(WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0); SetForegroundWindow(w); void *a = controls(w), *u = 0, *q = 0; if (!a) return; static Hand h = {h_vt, 1, "button"}; I64 t; add(a, 32, &h, &t); get(a, 8, &u); puti(u, 7, 1); get(u, 12, &q); puts_(q, 7, L"Song"); puts_(q, 11, L"Singer"); HRESULT hr = call(u, 17); printf("  update\t%08lx\n", hr);
    struct { const char *n; int vk; } all[] = {{"play", VK_MEDIA_PLAY_PAUSE}, {"next", VK_MEDIA_NEXT_TRACK}, {"previous", VK_MEDIA_PREV_TRACK}, {"stop", VK_MEDIA_STOP}}; auto round = [&](const char *what) { printf("  -- %s\n", what); for (auto &x : all) { fired = 0; key(x.vk); printf("  %s\t%ld", x.n, fired); for (int i = 0; i < fired && i < 4; i++) printf(" {%s}", heard[i]); printf("\n"); } };
    pump(500); round("nothing on"); putb(a, 11, 1); putb(a, 13, 1); putb(a, 17, 1); putb(a, 27, 1); putb(a, 25, 1); putb(a, 15, 1); pump(300); round("closed"); puti(a, 7, 3); pump(500); round("playing"); puti(a, 7, 4); pump(300); round("paused"); puti(a, 7, 2); pump(300); round("stopped"); puti(a, 7, 3); putb(a, 27, 0); pump(300); round("no next"); putb(a, 11, 0); pump(300); round("not enabled"); putb(a, 11, 1); ShowWindow(w, SW_MINIMIZE); pump(300); round("minimized");
}
/* who gets a key: the window, its procedure's answer, the controls */
static int eats; static LONG downs, ups, commands, last_command; static UINT shell_hook; static LONG shells, last_shell;
static LRESULT CALLBACK listening(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_KEYDOWN) { downs++; if (eats == 2) return 0; } if (m == WM_KEYUP) ups++; if (m == WM_APPCOMMAND) { commands++; last_command = (LONG)b; if (eats == 1) return TRUE; } if (shell_hook && m == shell_hook && a == 12) { shells++; last_shell = (LONG)b; } return DefWindowProcW(w, m, a, b);
}
static HWND listens(DWORD style) { static int k; WCHAR n[20]; wsprintfW(n, L"listens%d", k++); WNDCLASSW c = {}; c.lpfnWndProc = listening; c.hInstance = GetModuleHandleW(0); c.lpszClassName = n; RegisterClassW(&c); return CreateWindowExW(0, n, n, style, 10, 10, 300, 200, 0, 0, c.hInstance, 0); }
static const struct { const char *n; int vk; } media_keys[] = {{"play", VK_MEDIA_PLAY_PAUSE}, {"next", VK_MEDIA_NEXT_TRACK}, {"previous", VK_MEDIA_PREV_TRACK}, {"stop", VK_MEDIA_STOP}};
static void *ready(HWND w, Hand *h, int status) { void *a = controls(w), *u = 0; if (!a) return 0; I64 t; add(a, 32, h, &t); get(a, 8, &u); puti(u, 7, 1); call(u, 17); for (int i = 11; i <= 31; i += 2) putb(a, i, 1); puti(a, 7, status); pump(300); return a; }
static void told(void) { printf("%ld", fired); for (int i = 0; i < fired && i < 4; i++) printf(" {%s}", heard[i]); }
static void taken(void)
{
    HWND w = listens(WS_OVERLAPPEDWINDOW | WS_VISIBLE); SetForegroundWindow(w); static Hand h = {h_vt, 1, "button"}; if (!ready(w, &h, 3)) return;
    for (eats = 0; eats < 3; eats++) { printf("  -- %s\n", eats == 2 ? "eats the key" : eats ? "answers the command" : "default"); for (auto &x : media_keys) { fired = downs = ups = commands = last_command = 0; key(x.vk); printf("  %s\tdown %ld up %ld command %ld %08lx button ", x.n, downs, ups, commands, last_command); told(); printf("\n"); } } eats = 0;
    HWND other = listens(WS_OVERLAPPEDWINDOW | WS_VISIBLE); SetForegroundWindow(other); pump(300); printf("  -- another window in front\n"); for (auto &x : media_keys) { fired = downs = ups = commands = last_command = 0; key(x.vk); printf("  %s\tdown %ld up %ld command %ld %08lx button ", x.n, downs, ups, commands, last_command); told(); printf("\n"); }
    eats = 1; printf("  -- and it answers\n"); for (auto &x : media_keys) { fired = downs = ups = commands = last_command = 0; key(x.vk); printf("  %s\tdown %ld up %ld command %ld %08lx button ", x.n, downs, ups, commands, last_command); told(); printf("\n"); }
}
static void direct(void)
{
    HWND w = listens(WS_OVERLAPPEDWINDOW | WS_VISIBLE), bare = listens(WS_OVERLAPPEDWINDOW | WS_VISIBLE); SetForegroundWindow(w); static Hand h = {h_vt, 1, "button"}; void *a = ready(w, &h, 3); if (!a) return;
    for (int status = 0; status < 5; status++) { puti(a, 7, status); pump(300); printf("  -- status %d\n", status); for (int c : {11, 12, 13, 14, 46, 47, 48, 49, 50, 51, 52}) { fired = 0; LRESULT r = SendMessageW(w, WM_APPCOMMAND, (WPARAM)w, c << 16); pump(200); printf("  command %d\tanswer %ld button ", c, (long)r); told(); printf("\n"); } }
    puti(a, 7, 3); pump(300); fired = 0; LRESULT r = SendMessageW(bare, WM_APPCOMMAND, (WPARAM)bare, 14 << 16); pump(300); printf("  to a window without\tanswer %ld button ", (long)r); told(); printf("\n"); HWND kid = CreateWindowExW(0, L"static", 0, WS_CHILD | WS_VISIBLE, 0, 0, 20, 20, w, 0, 0, 0); fired = commands = 0; r = SendMessageW(kid, WM_APPCOMMAND, (WPARAM)kid, 14 << 16); pump(300); printf("  to a child\tanswer %ld parent %ld button ", (long)r, commands); told(); printf("\n");
}
static void two(void)
{
    HWND w = listens(WS_OVERLAPPEDWINDOW | WS_VISIBLE), v = listens(WS_OVERLAPPEDWINDOW | WS_VISIBLE); SetForegroundWindow(w); static Hand h = {h_vt, 1, "first"}, k = {h_vt, 1, "second"}; void *a = ready(w, &h, 3), *b = ready(v, &k, 4); if (!a || !b) return;
    struct { const char *n; HWND front; int first, second; } all[] = {{"first plays, first in front", w, 3, 4}, {"first plays, second in front", v, 3, 4}, {"second plays, first in front", w, 4, 3}, {"both play, first in front", w, 3, 3}, {"both play, second in front", v, 3, 3}, {"both wait, first in front", w, 4, 4}, {"both wait, second in front", v, 4, 4}, {"first stopped, first in front", w, 2, 4}, {"first closed, first in front", w, 0, 4}};
    for (auto &x : all) { puti(a, 7, x.first); puti(b, 7, x.second); SetForegroundWindow(x.front); pump(500); fired = 0; key(VK_MEDIA_NEXT_TRACK); printf("  %s\t", x.n); told(); printf("\n"); }
    puti(a, 7, 3); pump(300); DestroyWindow(w); SetForegroundWindow(v); pump(500); fired = 0; key(VK_MEDIA_NEXT_TRACK); printf("  first window gone\t"); told(); printf("\n");
}
static void shell(void)
{
    HWND w = listens(WS_OVERLAPPEDWINDOW | WS_VISIBLE), s = listens(WS_OVERLAPPEDWINDOW); SetForegroundWindow(w); shell_hook = RegisterWindowMessageW(L"SHELLHOOK"); BOOL (WINAPI *reg)(HWND) = (BOOL (WINAPI *)(HWND))GetProcAddress(GetModuleHandleW(L"user32"), "RegisterShellHookWindow"), (WINAPI *dereg)(HWND) = (BOOL (WINAPI *)(HWND))GetProcAddress(GetModuleHandleW(L"user32"), "DeregisterShellHookWindow"); SetLastError(77); BOOL ok = reg(s); printf("  register\t%d again %d null %d\n", ok, reg(s), reg(0)); pump(300);
    for (eats = 0; eats < 3; eats++) { printf("  -- %s\n", eats == 2 ? "eats the key" : eats ? "answers the command" : "default"); for (auto &x : media_keys) { shells = last_shell = commands = 0; key(x.vk); printf("  %s\tcommand %ld shell %ld %08lx\n", x.n, commands, shells, last_shell); } } eats = 0; for (int c : {1, 8, 14, 17, 50}) { shells = last_shell = 0; LRESULT r = SendMessageW(w, WM_APPCOMMAND, (WPARAM)w, c << 16); pump(100); printf("  sent %d\tanswer %ld shell %ld %08lx\n", c, (long)r, shells, last_shell); }
    printf("  deregister\t%d again %d\n", dereg(s), dereg(s)); shells = 0; key(VK_MEDIA_NEXT_TRACK); printf("  after\tshell %ld\n", shells);
}
int main(int argc, char **argv)
{
    const char *p = argc > 1 ? argv[1] : "life"; setvbuf(stdout, 0, _IONBF, 0); RoInitialize(strstr(p, "sta") ? RO_INIT_SINGLETHREADED : RO_INIT_MULTITHREADED); HRESULT hr; printf("%s\n", p); interop = factory(L"Windows.Media.SystemMediaTransportControls", "ddb0472d-c911-4a1f-86d9-dc3d71a95f5a", &hr); if (!interop) { printf("  no interop %08lx\n", hr); TerminateProcess(GetCurrentProcess(), 0); }
    if (!strcmp(p, "life")) life(); else if (!strcmp(p, "props")) props(); else if (!strcmp(p, "display")) display(); else if (!strcmp(p, "genres")) genres(); else if (!strcmp(p, "timeline")) timeline(); else if (!strcmp(p, "events")) events(); else if (!strcmp(p, "taken")) taken(); else if (!strcmp(p, "direct")) direct(); else if (!strcmp(p, "two")) two(); else if (!strcmp(p, "shell")) shell(); else if (!strcmp(p, "keys") || !strcmp(p, "stakeys")) keys(); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
