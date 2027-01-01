// SPDX-License-Identifier: LGPL-2.1-or-later
// Windows.Graphics.Imaging 一整类：内存里的图（SoftwareBitmap）、读图（BitmapDecoder）、缩放转向（BitmapTransform）、存图（BitmapEncoder）
// 段：soft lock copy convert codecs decode pixels trans scale typed enc-bmp enc-png enc-tiff enc-gif enc-jpeg enc-odd
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <initializer_list>
#include <new>
#include <roapi.h>
#include <winstring.h>
#include <inspectable.h>
#include <wincodec.h>
#include <d3d11.h>
#include <shcore.h>

#ifdef __GNUC__
extern "C" { void *_ZTVN10__cxxabiv120__si_class_type_infoE[8]; void *_ZTVN10__cxxabiv117__class_type_infoE[8]; void *_ZTVN10__cxxabiv121__vmi_class_type_infoE[8]; void __cxa_pure_virtual() {} }
#endif
typedef void *O;
#define UNTOUCHED ((O)7)
static HSTRING str(const WCHAR *w) { HSTRING h = 0; WindowsCreateString(w, lstrlenW(w), &h); return h; }
static GUID guid(const char *s) { WCHAR w[64]; wsprintfW(w, L"{%hs}", s); GUID g; IIDFromString(w, &g); return g; }
static const GUID Info = {0x00000036, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
static const GUID Any = {0xaf86e2e0, 0xb12d, 0x4c6a, {0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90}}, Agile = {0x94ea2b94, 0xe9cc, 0x49e0, {0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}};
static const GUID ByteAccess = {0x5b0d3235, 0x4dba, 0x4d44, {0x86, 0x5e, 0x8f, 0x1d, 0x0e, 0x4f, 0xd0, 0x4d}};
#define SOFT "689e0708-7eef-483f-963f-da938818e073"
#define SOFT_FACTORY "c99feb69-2d62-4d47-a6b3-4fdb6a07fdf8"
#define SOFT_STATICS "df0385db-672f-4a9d-806e-c2442f343e86"
#define CLOSABLE "30d5a829-7fa4-4026-83bb-d75bae4ea99e"
#define MEMORY "fbc4dd2a-245b-11e4-af98-689423260cf8"
#define DECODER_STATICS "438ccb26-bcef-4e95-bad6-23a822e58d01"
#define DECODER_STATICS2 "50ba68ea-99a1-40c4-80d9-aef0dafa6c3f"
#define ENCODER_STATICS "a74356a7-a4e4-4eb9-8e40-564de7e1ccb2"
#define ENCODER_STATICS2 "33cbc259-fe31-41b1-b812-086d21e87e16"
#define ENCODER_SOFT "686cd241-4330-4c77-ace4-0334968b1768"
#define FRAME "72a49a1c-8081-438d-91bc-94ecfc8185c6"
#define FRAME_SOFT "fe287c9a-420c-4963-87ad-691436e08383"
#define PROPS "7e0fe87a-3a70-48f8-9c55-196cf5a545f5"
#define TRANSFORM "ae755344-e268-4d35-adcf-e995d31a8d34"
#define STREAM "905a0fe1-bc53-11df-8c49-001e4fc686da"
#define BYTES "905a0fef-bc53-11df-8c49-001e4fc686da"

template <class... A> static HRESULT call(O p, int slot, A... a) { return ((HRESULT (WINAPI *)(O, A...))(*(void ***)p)[slot])(p, a...); }
static O qi(O p, const char *iid) { O out = 0; if (p) ((IUnknown *)p)->QueryInterface(guid(iid), &out); return out; }
static void drop(O p) { if (p && p != UNTOUCHED) ((IUnknown *)p)->Release(); }
static O fact(const WCHAR *cls, const char *iid) { O out = 0; HSTRING h = str(cls); HRESULT hr = RoGetActivationFactory(h, guid(iid), &out); WindowsDeleteString(h); if (hr) printf("factory %ls %08lx\n", cls, hr); return out; }
static O activate(const WCHAR *cls, const char *iid) { IInspectable *i = 0; HSTRING h = str(cls); HRESULT hr = RoActivateInstance(h, &i); WindowsDeleteString(h); if (hr) printf("activate %ls %08lx\n", cls, hr); O out = qi(i, iid); drop(i); return out; }
static void show(HSTRING h) { UINT32 n; printf("\"%ls\"", WindowsGetStringRawBuffer(h, &n)); WindowsDeleteString(h); }
static void name(O i) { HSTRING h = 0; HRESULT hr = ((IInspectable *)i)->GetRuntimeClassName(&h); if (hr) printf(" class %08lx", hr); else { printf(" "); show(h); } }
static const char *what(O p) { return p == UNTOUCHED ? "untouched" : p ? "object" : "null"; }
// 等一个操作做完，把结果拿出来；nothing：这是没有结果的那种
static O wait(HRESULT hr, O const &place, bool nothing = false, bool tell = true)
{
    O p = place; if (tell || hr) printf("%08lx %s", hr, what(p)); if (!p || p == UNTOUCHED) { printf("\n"); return 0; }
    if (tell) name(p);
    IUnknown *info = 0; int status = -1; HRESULT code = 0;
    if (SUCCEEDED(((IUnknown *)p)->QueryInterface(Info, (O *)&info)))
    {
        for (int i = 0; i < 1000; i++) { call(info, 7, &status); if (status) break; Sleep(5); }
        call(info, 8, &code); info->Release();
    }
    O out = UNTOUCHED; hr = nothing ? call(p, 8) : call(p, 8, &out);
    if (tell || hr) { printf(" status %d code %08lx results %08lx", status, code, hr); if (!nothing) { printf(" %s", what(out)); if (out && out != UNTOUCHED) name(out); } printf("\n"); }
    drop(p); return hr || out == UNTOUCHED ? 0 : out;
}
static void dump(const BYTE *b, UINT n, UINT row = 0) { if (!b) { printf(" none\n"); return; } for (UINT i = 0; i < n; i++) printf("%s%02x", row && i % row == 0 ? "\n    " : i % 4 ? "" : " ", b[i]); printf("\n"); }

static IWICImagingFactory *wic;
static const struct { const char *word; int format, bytes; } formats[] = {
    {"rgba16", 12, 8}, {"rgba8", 30, 4}, {"gray16", 57, 2}, {"gray8", 62, 1}, {"bgra8", 87, 4}, {"nv12", 103, 1}, {"p010", 104, 2}, {"yuy2", 107, 2}, {"unknown", 0, 1}, {"odd", 5, 1} };
static O memory_stream(const BYTE *data, UINT n)
{
    IStream *s = 0; CreateStreamOnHGlobal(0, TRUE, &s); ULONG wrote; if (n) s->Write(data, n, &wrote); LARGE_INTEGER zero = {}; s->Seek(zero, STREAM_SEEK_SET, 0);
    O out = 0; HRESULT hr = CreateRandomAccessStreamOverStream(s, BSOS_DEFAULT, guid(STREAM), &out); if (hr) printf("stream %08lx\n", hr); s->Release(); return out;
}
// 锁住一张图，把里面的字节拿出来看
static BYTE *bytes(O soft, int mode, UINT32 *n, O *buffer, O *reference)
{
    BYTE *data = 0; *buffer = *reference = 0; *n = 0; HRESULT hr = call(soft, 15, mode, buffer); if (hr) { printf("lock %08lx", hr); return 0; }
    O m = qi(*buffer, MEMORY); hr = call(m, 6, reference); drop(m); IUnknown *b = 0;
    if (!hr && SUCCEEDED(((IUnknown *)*reference)->QueryInterface(ByteAccess, (O *)&b))) { call(b, 3, &data, n); b->Release(); }
    return data;
}
static void unlock(O buffer, O reference)
{
    O c = qi(reference, CLOSABLE); if (c) { call(c, 6); drop(c); } drop(reference); c = qi(buffer, CLOSABLE); if (c) { call(c, 6); drop(c); } drop(buffer);
}
static void fill(O soft, int seed = 0)
{
    UINT32 n; O b, r; BYTE *p = bytes(soft, 2, &n, &b, &r); for (UINT i = 0; p && i < n; i++) p[i] = (BYTE)(seed + i * 37 + (i >> 3) * 11); unlock(b, r);
}
// 只看有用的字节：一行后面垫的真机不清零，是什么都有
static void planes(O b, BYTE *p, int format)
{
    INT32 n = 0; call(b, 6, &n); for (int i = 0; i < n; i++)
    {
        INT32 d[4] = {}; call(b, 7, i, d); int each = format == 12 ? 8 : format == 30 || format == 87 ? 4 : format == 57 || format == 107 ? 2 : format == 62 ? 1 : (i + 1) * (format == 104 ? 2 : 1), row = d[1] * each; if (format == 107) row = (row + 3) & ~3;
        for (int y = 0; y < d[2] && y < 8; y++) { printf(" |"); for (int x = 0; x < row && x < 100; x++) printf("%s%02x", x % 4 ? "" : " ", p[d[0] + y * d[3] + x]); }
    }
    printf("\n");
}
static void tell(O soft, bool pixels = true)
{
    int f = -1, a = -1, w = -1, h = -1; boolean ro = 9; double x = -1, y = -1; HRESULT hr = call(soft, 6, &f); call(soft, 7, &a); call(soft, 8, &w); call(soft, 9, &h); call(soft, 10, &ro); call(soft, 12, &x); call(soft, 14, &y);
    printf("  %08lx format %d alpha %d %dx%d readonly %d dpi %g %g", hr, f, a, w, h, ro, x, y);
    if (pixels) { UINT32 n; O b, r; BYTE *p = bytes(soft, 0, &n, &b, &r); printf(" bytes %u", n); if (p) planes(b, p, f); else printf(" none\n"); unlock(b, r); } else printf("\n");
}
static O soft_new(int format, int w, int h, int alpha)
{
    O f = fact(L"Windows.Graphics.Imaging.SoftwareBitmap", SOFT_FACTORY), out = 0; if (f) call(f, 7, format, w, h, alpha, &out); drop(f); return out;
}

static void soft()
{
    O f = fact(L"Windows.Graphics.Imaging.SoftwareBitmap", SOFT_FACTORY); if (!f) return; name(f); printf("\n");
    for (auto &k : formats)
    {
        static const int sizes[][2] = {{3, 2}, {4, 2}, {2, 3}, {0, 2}, {2, 0}, {-1, 2}, {1, 1}};
        for (auto &z : sizes) { O o = UNTOUCHED; HRESULT hr = call(f, 6, k.format, z[0], z[1], &o); printf("%s %dx%d %08lx %s\n", k.word, z[0], z[1], hr, what(o)); if (!hr && o) tell(o, false); drop(o); }
        for (int a : {-1, 0, 1, 2, 3}) { O o = UNTOUCHED; HRESULT hr = call(f, 7, k.format, 4, 2, a, &o); printf("%s alpha %d %08lx %s\n", k.word, a, hr, what(o)); if (!hr && o) tell(o, false); drop(o); }
    }
    for (int w : {16384, 32768, 65536, 1 << 20, 1 << 28, 0x7fffffff}) { O o = UNTOUCHED; HRESULT hr = call(f, 6, 62, w, 1, &o); printf("wide %d %08lx %s", w, hr, what(o)); drop(o); o = UNTOUCHED; hr = call(f, 6, 87, 1, w, &o); printf(" tall %08lx %s\n", hr, what(o)); drop(o); }
    O o = 0; call(f, 6, 87, 3, 2, &o); name(o); printf("\n"); IUnknown *q = 0; printf("agile %08lx", ((IUnknown *)o)->QueryInterface(Agile, (O *)&q)); drop(q); printf(" closable %s\n", what(qi(o, CLOSABLE)));
    ULONG n = 0; IID *ids = 0; ((IInspectable *)o)->GetIids(&n, &ids); for (ULONG i = 0; i < n; i++) printf("iid %08lx\n", ids[i].Data1); CoTaskMemFree(ids);
    for (double d : {0.0, -5.0, 1e9, 144.5}) { HRESULT a = call(o, 11, d), b = call(o, 13, d + 1); printf("set dpi %g %08lx %08lx", d, a, b); tell(o, false); }
    O view = UNTOUCHED; HRESULT hr = call(o, 19, &view); printf("view %08lx %s\n", hr, what(view));
    if (!hr && view)
    {
        tell(view); printf("same object %d\n", view == o); printf("view dpi %08lx\n", call(view, 11, 50.0)); O b = UNTOUCHED;
        for (int m : {0, 1, 2}) { b = UNTOUCHED; hr = call(view, 15, m, &b); printf("lock view %d %08lx %s\n", m, hr, what(b)); if (!hr) unlock(b, 0); }
        fill(o, 5); tell(view); O twice = UNTOUCHED; hr = call(view, 19, &twice); printf("view of view %08lx %s same %d\n", hr, what(twice), twice == view); drop(twice);
        O c = qi(o, CLOSABLE); printf("close %08lx again", call(c, 6)); printf(" %08lx\n", call(c, 6)); drop(c); tell(o); tell(view);
        b = UNTOUCHED; hr = call(o, 15, 0, &b); printf("lock closed %08lx %s\n", hr, what(b)); b = UNTOUCHED; hr = call(o, 19, &b); printf("view closed %08lx %s\n", hr, what(b)); printf("dpi closed %08lx\n", call(o, 11, 96.0));
    }
    printf("null out %08lx\n", call(f, 6, 87, 0, 0, (O *)&view));
}
static void lock()
{
    for (auto &k : formats)
    {
        if (!k.format || k.format == 5) continue;
        for (int w : {2, 3, 4, 7, 16, 18, 33, 65, 130, 1003}) for (int tall : {4, 3, 1})
        {
            if (tall != 4 && w != 7 && w != 130) continue;
            O o = soft_new(k.format, w, tall, k.bytes == 4 || k.bytes == 8 ? 0 : 2); if (!o) { printf("%s %d none\n", k.word, w); continue; }
            O b = UNTOUCHED; HRESULT hr = call(o, 15, 0, &b); INT32 n = -1; printf("%s %dx%d lock %08lx", k.word, w, tall, hr); if (hr) { printf("\n"); drop(o); continue; }
            hr = call(b, 6, &n); printf(" planes %08lx %d", hr, n);
            for (int i = 0; i < n + 1; i++) { INT32 d[4] = {-1, -1, -1, -1}; hr = call(b, 7, i, d); printf(" [%08lx %d %d %d %d]", hr, d[0], d[1], d[2], d[3]); }
            INT32 d[4] = {-1, -1, -1, -1}; printf(" under %08lx", call(b, 7, -1, d));
            O m = qi(b, MEMORY), r = UNTOUCHED; hr = call(m, 6, &r); UINT32 cap = 99; if (!hr) call(r, 6, &cap); printf(" reference %08lx capacity %u\n", hr, cap); drop(m); unlock(b, r); drop(o);
        }
    }
    O o = soft_new(87, 3, 2, 0), b = 0, r = 0; for (int m : {-1, 0, 1, 2, 3}) { O one = soft_new(87, 3, 2, 0); b = UNTOUCHED; HRESULT hr = call(one, 15, m, &b); printf("mode %d %08lx %s", m, hr, what(b)); if (!hr) unlock(b, 0); b = UNTOUCHED; hr = call(one, 15, 0, &b); printf(" then %08lx\n", hr); if (!hr) unlock(b, 0); drop(one); }
    for (int one : {0, 1, 2}) for (int two : {0, 1, 2})
    {
        O x = UNTOUCHED, y = UNTOUCHED; HRESULT p = call(o, 15, one, &x), q = call(o, 15, two, &y); printf("twice %d %d: %08lx %08lx", one, two, p, q); if (!q) unlock(y, 0); if (!p) unlock(x, 0);
        y = UNTOUCHED; q = call(o, 15, two, &y); printf(" after %08lx\n", q); if (!q) unlock(y, 0);
    }
    call(o, 15, 2, &b); name(b); printf("\n"); O m = qi(b, MEMORY); printf("reference %08lx\n", call(m, 6, &r)); name(r); printf("\n"); O r2 = 0; printf("second %08lx same %d\n", call(m, 6, &r2), r == r2);
    O c = qi(b, CLOSABLE); printf("close buffer %08lx", call(c, 6)); printf(" again %08lx\n", call(c, 6)); drop(c);
    INT32 n = -1, d[4] = {-1, -1, -1, -1}; printf("planes after %08lx %d", call(b, 6, &n), n); printf(" description %08lx", call(b, 7, 0, d)); O r3 = UNTOUCHED; HRESULT hr = call(m, 6, &r3); printf(" reference %08lx %s\n", hr, what(r3));
    O x = UNTOUCHED; hr = call(o, 15, 2, &x); printf("lock while the reference lives %08lx\n", hr); if (!hr) unlock(x, 0);
    BYTE *p = (BYTE *)1; UINT32 cap = 99; IUnknown *a = 0; ((IUnknown *)r)->QueryInterface(ByteAccess, (O *)&a); hr = call(a, 3, &p, &cap); printf("bytes after %08lx %s %u\n", hr, p == (BYTE *)1 ? "untouched" : p ? "there" : "none", cap);
    c = qi(r, CLOSABLE); printf("close reference %08lx", call(c, 6)); drop(c); p = (BYTE *)1; cap = 99; hr = call(a, 3, &p, &cap); printf(" bytes %08lx %s %u", hr, p == (BYTE *)1 ? "untouched" : p ? "there" : "none", cap); hr = call(r, 6, &cap); printf(" capacity %08lx %u\n", hr, cap);
    x = UNTOUCHED; hr = call(o, 15, 2, &x); printf("lock with the second %08lx\n", hr); if (!hr) unlock(x, 0); c = qi(r2, CLOSABLE); call(c, 6); drop(c); x = UNTOUCHED; hr = call(o, 15, 2, &x); printf("lock with none %08lx\n", hr); if (!hr) unlock(x, 0);
    // 锁着的时候别的事做不做得了
    call(o, 15, 2, &b); O view = UNTOUCHED, st = fact(L"Windows.Graphics.Imaging.SoftwareBitmap", SOFT_STATICS), copy = UNTOUCHED; hr = call(o, 19, &view); printf("view while locked %08lx %s\n", hr, what(view)); hr = call(st, 6, o, &copy); printf("copy while locked %08lx %s\n", hr, what(copy));
    c = qi(o, CLOSABLE); printf("close while locked %08lx\n", call(c, 6)); n = -1; printf("planes then %08lx %d\n", call(b, 6, &n), n);
}
static O buffer(UINT32 cap, UINT32 used, int seed)
{
    O f = fact(L"Windows.Storage.Streams.Buffer", "71af914d-c10f-484b-bc50-14bc623b3a27"), b = 0; if (!f) return 0; call(f, 6, cap, &b); drop(f); call(b, 8, used); O a = qi(b, BYTES); BYTE *p = 0; if (a) { call(a, 3, &p); drop(a); } for (UINT i = 0; p && i < cap; i++) p[i] = (BYTE)(seed + i * 29); return b;
}
static void tell_buffer(O b, UINT32 cap) { UINT32 len = 99; call(b, 7, &len); BYTE *p = 0; O a = qi(b, BYTES); call(a, 3, &p); drop(a); printf("  length %u", len); dump(p, cap); }
static void copy()
{
    O st = fact(L"Windows.Graphics.Imaging.SoftwareBitmap", SOFT_STATICS); if (!st) return;
    for (auto &k : formats)
    {
        if (!k.format || k.format == 5) continue;
        O o = soft_new(k.format, 4, 2, k.bytes == 4 || k.bytes == 8 ? 0 : 2); if (!o) { printf("%s none\n", k.word); continue; } fill(o, 1); printf("%s\n", k.word); tell(o);
        for (UINT32 n : {0u, 8u, 15u, 16u, 24u, 31u, 32u, 33u, 64u, 100u}) { O b = buffer(100, n, 3); printf("  from %u %08lx\n", n, call(o, 17, b)); drop(b); } tell(o);
        for (UINT32 n : {0u, 8u, 12u, 16u, 32u, 64u, 100u}) { O b = buffer(n, 0, 3); printf("  to %u %08lx", n, call(o, 18, b)); tell_buffer(b, n); drop(b); }
        O c = UNTOUCHED; HRESULT hr = call(st, 6, o, &c); printf("  copy %08lx %s\n", hr, what(c)); if (!hr) tell(c); drop(c);
        for (UINT32 n : {8u, 32u, 100u}) { O b = buffer(100, n, 9), m = UNTOUCHED; hr = call(st, 9, b, k.format, 4, 2, &m); printf("  made from %u %08lx %s\n", n, hr, what(m)); if (!hr && m) tell(m); drop(m); drop(b); }
        drop(o);
    }
    O a = soft_new(87, 4, 2, 0), b = soft_new(87, 4, 3, 0), c = soft_new(30, 4, 2, 0), d = soft_new(87, 4, 2, 2), e = soft_new(87, 4, 2, 0), v = 0; fill(a, 7); call(a, 11, 120.0); call(a, 13, 60.0);
    printf("to taller %08lx\n", call(a, 16, b)); printf("to another format %08lx\n", call(a, 16, c)); printf("to another alpha %08lx\n", call(a, 16, d)); tell(d); printf("to the same kind %08lx\n", call(a, 16, e)); tell(e); // 抄给自己：真机两把锁互相等，不问
   
    call(e, 19, &v); printf("to a view %08lx\n", call(a, 16, v)); printf("to nothing %08lx\n", call(a, 16, (O)0)); O bf = buffer(32, 32, 1); printf("buffer to a view %08lx\n", call(v, 17, bf)); printf("nothing from %08lx to %08lx\n", call(a, 17, (O)0), call(a, 18, (O)0));
    O m = UNTOUCHED; HRESULT hr = call(st, 6, v, &m); printf("copy of a view %08lx\n", hr); if (!hr) tell(m); m = UNTOUCHED; hr = call(st, 6, a, &m); printf("copy keeps dpi %08lx\n", hr); if (!hr) tell(m); m = UNTOUCHED; hr = call(st, 6, (O)0, &m); printf("copy of nothing %08lx %s\n", hr, what(m));
    for (int al : {0, 1, 2}) { m = UNTOUCHED; hr = call(st, 10, bf, 87, 4, 2, al, &m); printf("made with alpha %d %08lx %s\n", al, hr, what(m)); if (!hr) tell(m); } m = UNTOUCHED; hr = call(st, 9, bf, 87, 0, 2, &m); printf("made with no width %08lx %s\n", hr, what(m));
}
static void convert()
{
    O st = fact(L"Windows.Graphics.Imaging.SoftwareBitmap", SOFT_STATICS); if (!st) return;
    static const int alphas[] = {0, 1, 2};
    for (auto &k : formats) for (int from : alphas)
    {
        if (!k.format || k.format == 5) continue;
        bool transparent = k.bytes == 4 || k.bytes == 8; if (!transparent && from != 2) continue;
        O o = soft_new(k.format, 4, 2, from); if (!o) { printf("%s none\n", k.word); continue; } fill(o, 20); call(o, 11, 72.0); printf("from %s alpha %d\n", k.word, from); tell(o);
        for (auto &t : formats)
        {
            O m = UNTOUCHED; HRESULT hr = call(st, 7, o, t.format, &m); printf(" to %s %08lx %s\n", t.word, hr, what(m)); if (!hr && m) tell(m); drop(m);
            if (t.bytes == 4 || t.bytes == 8) for (int to : alphas) { m = UNTOUCHED; hr = call(st, 8, o, t.format, to, &m); printf(" to %s alpha %d %08lx %s\n", t.word, to, hr, what(m)); if (!hr && m) tell(m); drop(m); }
        }
        drop(o);
    }
    O m = UNTOUCHED; HRESULT hr = call(st, 7, (O)0, 87, &m); printf("nothing %08lx %s\n", hr, what(m));
}

// 手写的几张小图
static UINT put(BYTE *b, UINT at, UINT v, int n) { for (int i = 0; i < n; i++) b[at + i] = (BYTE)(v >> (8 * i)); return at + n; }
static void colour(int x, int y, BYTE *c) { c[0] = (BYTE)(x * 40 + 10); c[1] = (BYTE)(y * 60 + 20); c[2] = (BYTE)(255 - x * 30 - y * 10); c[3] = (BYTE)(255 - x * 25 - y * 50); }
static UINT bmp(BYTE *b, int w, int h, int bits, int dpi)
{
    int row = (w * bits / 8 + 3) & ~3, head = bits == 32 ? 124 : 40; memset(b, 0, 14 + head); UINT size = 14 + head + row * h, at = 0;
    b[0] = 'B'; b[1] = 'M'; put(b, 2, size, 4); put(b, 10, 14 + head, 4); at = put(b, 14, head, 4); at = put(b, at, w, 4); at = put(b, at, h, 4); at = put(b, at, 1, 2); at = put(b, at, bits, 2); at = put(b, at, bits == 32 ? 3 : 0, 4); at = put(b, at, row * h, 4); at = put(b, at, dpi * 10000 / 254, 4); at = put(b, at, dpi * 10000 / 254, 4); at += 8;
    if (bits == 32) { at = put(b, at, 0xff0000, 4); at = put(b, at, 0xff00, 4); at = put(b, at, 0xff, 4); at = put(b, at, 0xff000000, 4); put(b, at, 0x73524742, 4); }
    BYTE *p = b + 14 + head; memset(p, 0, row * h); for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) { BYTE c[4]; colour(x, h - 1 - y, c); BYTE *q = p + y * row + x * (bits / 8); q[0] = c[2]; q[1] = c[1]; q[2] = c[0]; if (bits == 32) q[3] = c[3]; }
    return size;
}
static UINT tiff(BYTE *b, int w, int h, int orientation)
{
    UINT at = 0, n = 0; memcpy(b, "II*\0", 4); at = put(b, 4, 8, 4); BYTE *count = b + at; at += 2; UINT pixels = 200, bitsat = 180, res = 188;
    auto tag = [&](int id, int type, int c, UINT v) { at = put(b, at, id, 2); at = put(b, at, type, 2); at = put(b, at, c, 4); at = put(b, at, v, 4); n++; };
    tag(256, 4, 1, w); tag(257, 4, 1, h); tag(258, 3, 3, bitsat); tag(259, 3, 1, 1); tag(262, 3, 1, 2); tag(273, 4, 1, pixels); tag(274, 3, 1, orientation); tag(277, 3, 1, 3); tag(278, 4, 1, h); tag(279, 4, 1, w * h * 3); tag(282, 5, 1, res); tag(283, 5, 1, res); tag(296, 3, 1, 2);
    put(b, at, 0, 4); put(count, 0, n, 2); for (int i = 0; i < 3; i++) put(b, bitsat + 2 * i, 8, 2); put(b, res, 144, 4); put(b, res + 4, 1, 4);
    for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) { BYTE c[4]; colour(x, y, c); memcpy(b + pixels + (y * w + x) * 3, c, 3); } return pixels + w * h * 3;
}
static UINT gif(BYTE *b)
{
    memcpy(b, "GIF89a", 6); UINT at = 6; at = put(b, at, 4, 2); at = put(b, at, 3, 2); b[at++] = 0x91; b[at++] = 0; b[at++] = 0; static const BYTE pal[12] = {10, 20, 30, 200, 100, 50, 0, 255, 0, 255, 255, 255}; memcpy(b + at, pal, 12); at += 12;
    for (int f = 0; f < 2; f++)
    {
        static const BYTE control[8] = {0x21, 0xf9, 4, 9, 10, 0, 2, 0}; memcpy(b + at, control, 8); at += 8; int l = f, t = f, w = f ? 2 : 4, h = f ? 2 : 3; b[at++] = 0x2c; at = put(b, at, l, 2); at = put(b, at, t, 2); at = put(b, at, w, 2); at = put(b, at, h, 2); b[at++] = 0; b[at++] = 2;
        // 每两个点前面清一次表，码长就一直是 3 位
        BYTE *len = b + at++; UINT bits = 0, have = 0, start = at; auto code = [&](UINT c) { bits |= c << have; have += 3; while (have >= 8) { b[at++] = (BYTE)bits; bits >>= 8; have -= 8; } };
        for (int i = 0; i < w * h; i++) { if (i % 2 == 0) code(4); code((i + f) % 4); } code(5); if (have) b[at++] = (BYTE)bits; *len = (BYTE)(at - start); b[at++] = 0;
    }
    b[at++] = 0x3b; return at;
}
// 用系统自己的图像库存一张
static UINT made(BYTE *b, UINT cap, REFGUID container, REFGUID format, int w, int h, int bytes, bool two = false)
{
    IStream *s = 0; CreateStreamOnHGlobal(0, TRUE, &s); IWICBitmapEncoder *e = 0; wic->CreateEncoder(container, 0, &e); e->Initialize(s, WICBitmapEncoderNoCache);
    for (int f = 0; f < (two ? 2 : 1); f++)
    {
        IWICBitmapFrameEncode *fr = 0; e->CreateNewFrame(&fr, 0); fr->Initialize(0); fr->SetSize(w, h); fr->SetResolution(120, 72); WICPixelFormatGUID g = format; fr->SetPixelFormat(&g); BYTE px[4096] = {}; for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) { BYTE c[4]; colour(x + f, y, c); BYTE *q = px + (y * w + x) * bytes;
            if (bytes == 1) q[0] = c[0]; else if (bytes == 2) { q[0] = c[1]; q[1] = c[0]; } else if (bytes == 3) { q[0] = c[2]; q[1] = c[1]; q[2] = c[0]; } else if (bytes == 4) { q[0] = c[2]; q[1] = c[1]; q[2] = c[0]; q[3] = c[3]; } else for (int i = 0; i < 4; i++) { q[2 * i] = c[3 - i]; q[2 * i + 1] = c[i]; } }
        HRESULT hr = fr->WritePixels(h, w * bytes, w * h * bytes, px); if (hr) printf("write %08lx\n", hr); fr->Commit(); fr->Release();
    }
    e->Commit(); e->Release(); STATSTG st; s->Stat(&st, STATFLAG_NONAME); LARGE_INTEGER z = {}; s->Seek(z, STREAM_SEEK_SET, 0); ULONG got = 0; s->Read(b, st.cbSize.LowPart < cap ? st.cbSize.LowPart : cap, &got); s->Release(); return got;
}
static const char *const pictures[] = {"bmp24", "bmp32", "gif", "tiff1", "tiff6", "tiff3", "tiff5", "png32", "png24", "pnggray", "png16", "pnggray16", "tifftwo", "jpeg"};
static UINT picture(const char *k, BYTE *b, int w = 3, int h = 2)
{
    if (!strcmp(k, "bmp24")) return bmp(b, w, h, 24, 120); if (!strcmp(k, "bmp32")) return bmp(b, w, h, 32, 0); if (!strcmp(k, "gif")) return gif(b);
    if (!strcmp(k, "tifftwo")) return made(b, 8192, GUID_ContainerFormatTiff, GUID_WICPixelFormat24bppBGR, w, h, 3, true); if (!strncmp(k, "tiff", 4)) return tiff(b, w, h, k[4] - '0');
    if (!strcmp(k, "png32")) return made(b, 8192, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, w, h, 4); if (!strcmp(k, "png24")) return made(b, 8192, GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR, w, h, 3);
    if (!strcmp(k, "pnggray")) return made(b, 8192, GUID_ContainerFormatPng, GUID_WICPixelFormat8bppGray, w, h, 1); if (!strcmp(k, "pnggray16")) return made(b, 8192, GUID_ContainerFormatPng, GUID_WICPixelFormat16bppGray, w, h, 2);
    if (!strcmp(k, "png16")) return made(b, 8192, GUID_ContainerFormatPng, GUID_WICPixelFormat64bppRGBA, w, h, 8); return made(b, 8192, GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR, 16, 8, 3);
}
static O open(const char *k, bool say = false, int w = 3, int h = 2)
{
    static BYTE b[8192]; UINT n = picture(k, b, w, h); O s = memory_stream(b, n), st = fact(L"Windows.Graphics.Imaging.BitmapDecoder", DECODER_STATICS); if (!st) { drop(s); return 0; } O op = UNTOUCHED; HRESULT hr = call(st, 14, s, &op); O d = wait(hr, op, false, say); drop(st); drop(s); return d;
}
static void strings(O view) { UINT32 n = 0; call(view, 7, &n); for (UINT i = 0; i < n; i++) { HSTRING h = 0; call(view, 6, i, &h); printf(i ? "," : ""); show(h); } drop(view); }
static void info(O i) { GUID g = {}; call(i, 6, &g); printf("  codec %08lx", g.Data1); O v = 0; HRESULT hr = call(i, 7, &v); printf(" ext %08lx ", hr); if (v) strings(v); HSTRING h = 0; hr = call(i, 8, &h); printf(" name %08lx ", hr); show(h); v = 0; hr = call(i, 9, &v); printf(" mime %08lx ", hr); if (v) strings(v); printf("\n"); }
static void codecs()
{
    O d = fact(L"Windows.Graphics.Imaging.BitmapDecoder", DECODER_STATICS), d2 = fact(L"Windows.Graphics.Imaging.BitmapDecoder", DECODER_STATICS2), e = fact(L"Windows.Graphics.Imaging.BitmapEncoder", ENCODER_STATICS), e2 = fact(L"Windows.Graphics.Imaging.BitmapEncoder", ENCODER_STATICS2);
    auto id = [](O o, int slot) { GUID g = {}; HRESULT hr = call(o, slot, &g); WCHAR w[64]; StringFromGUID2(g, w, 64); printf("%d %08lx %ls\n", slot, hr, w); };
    if (d) { name(d); printf("\n"); for (int i = 6; i < 13; i++) id(d, i); } if (d2) for (int i : {6, 7}) id(d2, i); if (e) for (int i = 6; i < 12; i++) id(e, i); if (e2) id(e2, 6);
    for (O o : {d, e}) { if (!o) continue; O v = 0; HRESULT hr = call(o, o == d ? 13 : 12, &v); UINT32 n = 0; if (v) call(v, 7, &n); printf("list %08lx at least seven %d\n", hr, n >= 6); for (UINT i = 0; i < n; i++) { O c = 0; call(v, 6, i, &c); GUID g = {}; call(c, 6, &g); if (!i) { name(c); printf("\n"); } static const DWORD known[] = {0x6b462062, 0x381dda3c, 0x9456a480, 0x389ea17b, 0xb54e85d9, 0xa26cec36, 0xc61bfcdf, 0x69be8bb4, 0x1a34f5c1, 0x27949969, 0x0131be10, 0x114f5598, 0xac4ce3cb}; for (DWORD k : known) if (k == g.Data1) info(c); drop(c); } }
}
static void frame(O f)
{
    int p = -1, a = -1; double x = -1, y = -1; UINT32 w = 99, h = 99, ow = 99, oh = 99; HRESULT hr = call(f, 8, &p); call(f, 9, &a); call(f, 10, &x); call(f, 11, &y); call(f, 12, &w); call(f, 13, &h); call(f, 14, &ow); call(f, 15, &oh);
    printf("  frame %08lx format %d alpha %d dpi %.2f %.2f %ux%u oriented %ux%u\n", hr, p, a, x, y, w, h, ow, oh);
}
static void decode()
{
    for (const char *k : pictures)
    {
        printf("%s ", k); O d = open(k, true); if (!d) continue; UINT32 n = 99; HRESULT hr = call(d, 8, &n); printf("  frames %08lx %u\n", hr, n); O i = 0; hr = call(d, 7, &i); if (i) { info(i); drop(i); } else printf("  info %08lx\n", hr);
        O f = qi(d, FRAME); if (f) frame(f); O op = UNTOUCHED; hr = call(d, 9, &op); printf("  preview "); drop(wait(hr, op)); op = UNTOUCHED; if (f) { hr = call(f, 6, &op); printf("  thumbnail "); drop(wait(hr, op)); } drop(f);
        for (UINT at = 0; at <= n && at < 4; at++) { op = UNTOUCHED; hr = call(d, 10, at, &op); printf("  get %u ", at); O one = wait(hr, op); if (one) { f = qi(one, FRAME); frame(f); drop(f); drop(one); } }
        O p = UNTOUCHED; hr = call(d, 6, &p); printf("  container %08lx %s", hr, what(p)); if (!hr && p) name(p); printf("\n"); drop(p); drop(d);
    }
    O st = fact(L"Windows.Graphics.Imaging.BitmapDecoder", DECODER_STATICS); if (!st) return; static const BYTE junk[40] = "this is not a picture at all, is it"; BYTE cut[8192]; UINT n = picture("png32", cut);
    O op = UNTOUCHED, s = memory_stream(junk, 40); HRESULT hr = call(st, 14, s, &op); printf("junk "); drop(wait(hr, op)); op = UNTOUCHED; s = memory_stream(junk, 0); hr = call(st, 14, s, &op); printf("empty "); drop(wait(hr, op)); op = UNTOUCHED; hr = call(st, 14, (O)0, &op); printf("nothing "); drop(wait(hr, op));
    op = UNTOUCHED; s = memory_stream(cut, n / 2); hr = call(st, 14, s, &op); printf("half "); O d = wait(hr, op); if (d) { O f = qi(d, FRAME); frame(f); op = UNTOUCHED; hr = call(f, 16, &op); printf("  pixels "); drop(wait(hr, op)); drop(f); drop(d); }
    for (const char *g : {"389ea17b-5078-4cde-b6ef-25c15175c751", "e018945b-aa86-4008-9bd4-6777a1e40c11", "6b462062-7cbf-400d-9fdb-813dd10f2778", "11111111-2222-3333-4444-555555555555"}) { op = UNTOUCHED; s = memory_stream(cut, n); hr = call(st, 15, guid(g), s, &op); printf("as %.8s ", g); drop(wait(hr, op)); }
}
struct Bounds { UINT32 x, y, w, h; };
static O transform(UINT w = 0, UINT h = 0, int mode = 0, int flip = 0, int turn = 0, Bounds b = {0, 0, 0, 0}) { O t = activate(L"Windows.Graphics.Imaging.BitmapTransform", TRANSFORM); if (!t) return 0; call(t, 7, w); call(t, 9, h); call(t, 11, mode); call(t, 13, flip); call(t, 15, turn); call(t, 17, b); return t; }
static void provider(O p, UINT row = 0) { if (!p) return; UINT32 n = 99; BYTE *b = (BYTE *)1; HRESULT hr = call(p, 6, &n, &b); printf("  data %08lx %u", hr, n); if (hr || !b || b == (BYTE *)1) { printf(" %s\n", b == (BYTE *)1 ? "untouched" : "none"); return; } dump(b, n, row); CoTaskMemFree(b); n = 99; b = (BYTE *)1; hr = call(p, 6, &n, &b); printf("  again %08lx %u %s\n", hr, n, b == (BYTE *)1 ? "untouched" : b ? "there" : "none"); drop(p); }
static void pixels()
{
    for (const char *k : pictures)
    {
        if (!strcmp(k, "jpeg")) continue; O d = open(k), f = qi(d, FRAME), fs = qi(d, FRAME_SOFT), op = UNTOUCHED; if (!f) continue; printf("%s ", k); HRESULT hr = call(f, 16, &op); provider(wait(hr, op));
        op = UNTOUCHED; hr = call(fs, 6, &op); printf("  bitmap "); O s = wait(hr, op); if (s) tell(s); drop(s);
        for (auto &t : formats) for (int a : {0, 1, 2})
        {
            printf(" %s %d ", t.word, a); O tr = transform(); op = UNTOUCHED; hr = call(f, 17, t.format, a, tr, 1, 0, &op); O p = wait(hr, op, false, false); if (p) { UINT32 n = 0; BYTE *b = 0; hr = call(p, 6, &n, &b); printf("%08lx %u", hr, n); dump(b, n); CoTaskMemFree(b); drop(p); }
            op = UNTOUCHED; hr = call(fs, 7, t.format, a, &op); printf("  bitmap "); s = wait(hr, op, false, false); if (s) tell(s); drop(s); drop(tr);
        }
        drop(f); drop(fs); drop(d);
    }
}
static void trans()
{
    O t = activate(L"Windows.Graphics.Imaging.BitmapTransform", TRANSFORM); if (!t) return; name(t); printf("\n"); UINT32 w = 9, h = 9; int m = 9, f = 9, r = 9; Bounds b = {9, 9, 9, 9}; call(t, 6, &w); call(t, 8, &h); call(t, 10, &m); call(t, 12, &f); call(t, 14, &r); call(t, 16, &b); printf("default %u %u mode %d flip %d turn %d bounds %u %u %u %u\n", w, h, m, f, r, b.x, b.y, b.w, b.h);
    for (int v : {-1, 0, 1, 2, 3, 4, 9}) { HRESULT x = call(t, 11, v), y = call(t, 13, v), z = call(t, 15, v); call(t, 10, &m); call(t, 12, &f); call(t, 14, &r); printf("set %d: %08lx %08lx %08lx now %d %d %d\n", v, x, y, z, m, f, r); }
    printf("big %08lx\n", call(t, 7, 0xffffffffu)); Bounds huge = {0xffffffff, 1, 0, 0xffffffff}; printf("bounds %08lx\n", call(t, 17, huge)); call(t, 16, &b); printf("now %u %u %u %u\n", b.x, b.y, b.w, b.h);
    O d = open("bmp24", false, 4, 3), g = qi(d, FRAME); if (!g) return;
    static const struct { const char *word; UINT w, h; int flip, turn; Bounds b; } rows[] = {{"as is", 0, 0, 0, 0, {0, 0, 0, 0}}, {"across", 0, 0, 1, 0, {0, 0, 0, 0}}, {"down", 0, 0, 2, 0, {0, 0, 0, 0}}, {"90", 0, 0, 0, 1, {0, 0, 0, 0}}, {"180", 0, 0, 0, 2, {0, 0, 0, 0}}, {"270", 0, 0, 0, 3, {0, 0, 0, 0}}, {"across 90", 0, 0, 1, 1, {0, 0, 0, 0}}, {"down 270", 0, 0, 2, 3, {0, 0, 0, 0}},
        {"cut", 0, 0, 0, 0, {1, 1, 2, 2}}, {"cut 90", 0, 0, 0, 1, {1, 0, 2, 1}}, {"cut across", 0, 0, 1, 0, {0, 0, 1, 3}}, {"cut too wide", 0, 0, 0, 0, {2, 0, 3, 1}}, {"cut no width", 0, 0, 0, 0, {1, 1, 0, 2}}, {"cut outside", 0, 0, 0, 0, {4, 0, 1, 1}}, {"twice", 8, 6, 0, 0, {0, 0, 0, 0}}, {"half", 2, 2, 0, 0, {0, 0, 0, 0}}, {"only wide", 8, 0, 0, 0, {0, 0, 0, 0}}, {"only tall", 0, 6, 0, 0, {0, 0, 0, 0}}, {"twice cut", 8, 6, 0, 0, {5, 4, 2, 2}}, {"twice cut 90 across", 8, 6, 1, 1, {1, 0, 3, 2}} };
    for (auto &q : rows) { O x = transform(q.w, q.h, 0, q.flip, q.turn, q.b), op = UNTOUCHED; HRESULT hr = call(g, 17, 87, 2, x, 0, 0, &op); printf("%s ", q.word); O p = wait(hr, op, false, false); if (p) provider(p, 0); drop(x); }
    O op = UNTOUCHED; HRESULT hr = call(g, 17, 87, 2, (O)0, 0, 0, &op); printf("no transform "); drop(wait(hr, op)); for (int e : {-1, 2}) { op = UNTOUCHED; O x = transform(); hr = call(g, 17, 87, 2, x, e, 0, &op); printf("exif %d ", e); drop(wait(hr, op)); op = UNTOUCHED; hr = call(g, 17, 87, 2, x, 0, e, &op); printf("colour %d ", e); drop(wait(hr, op)); op = UNTOUCHED; hr = call(g, 17, 87, e + 1 ? 3 : -1, x, 0, 0, &op); printf("alpha %d ", e); drop(wait(hr, op)); }
    for (const char *k : {"tiff1", "tiff3", "tiff5", "tiff6"}) for (int e : {0, 1}) { O dd = open(k), ff = qi(dd, FRAME), fs = qi(dd, FRAME_SOFT); printf("%s exif %d ", k, e); op = UNTOUCHED; O x = transform(0, 0, 0, 0, 0, {1, 0, 1, 2}); hr = call(ff, 17, 30, 2, transform(), e, 0, &op); O p = wait(hr, op, false, false); if (p) provider(p); printf("  cut "); op = UNTOUCHED; hr = call(ff, 17, 30, 2, x, e, 0, &op); p = wait(hr, op, false, false); if (p) provider(p); printf("  bitmap "); op = UNTOUCHED; hr = call(fs, 8, 87, 2, transform(4, 6), e, 0, &op); O s = wait(hr, op, false, false); if (s) tell(s); }
}
static void scale()
{
    O d = open("bmp24", false, 8, 6), g = qi(d, FRAME); if (!g) return;
    for (int m : {0, 1, 2, 3}) for (auto &z : {Bounds{0, 0, 4, 3}, {0, 0, 3, 2}, {0, 0, 5, 4}, {0, 0, 12, 9}, {0, 0, 2, 12}, {0, 0, 1, 1}}) { O x = transform(z.w, z.h, m), op = UNTOUCHED; HRESULT hr = call(g, 17, 87, 2, x, 0, 0, &op); printf("mode %d to %ux%u ", m, z.w, z.h); O p = wait(hr, op, false, false); if (!p) continue; UINT32 n = 0; BYTE *b = 0; call(p, 6, &n, &b); printf("%u:", n); for (UINT i = 0; i < n; i++) if (i % 4 != 3) printf(" %d", b[i]); printf("\n"); CoTaskMemFree(b); drop(p); drop(x); }
}
static void typed()
{
    O f = fact(L"Windows.Graphics.Imaging.BitmapTypedValue", "92dbb599-ce13-46bb-9545-cb3a3f63eb8b"), pv = fact(L"Windows.Foundation.PropertyValue", "629bdbc8-d932-4ff4-96b9-8d96c5c1e858"); if (!f || !pv) return; O v = 0; call(pv, 11, 7u, &v); int kind = 0;
    for (int t : {5, 1, 12, 0, 99}) { O o = UNTOUCHED; HRESULT hr = call(f, 6, v, t, &o); printf("type %d %08lx %s", t, hr, what(o)); if (!hr) { name(o); O back = 0; call(o, 6, &back); call(o, 7, &kind); printf(" same %d type %d", back == v, kind); } printf("\n"); }
    O o = UNTOUCHED; HRESULT hr = call(f, 6, (O)0, 5, &o); printf("nothing %08lx %s\n", hr, what(o)); O set = activate(L"Windows.Graphics.Imaging.BitmapPropertySet", "af86e2e0-b12d-4c6a-9c5a-d7aa65101e90"); if (set) { name(set); printf("\n"); }
}
static const char *const encoders[][2] = {{"bmp", "69be8bb4-d66d-47c8-865a-ed1589433782"}, {"png", "27949969-876a-41d7-9447-568f6a35a4dc"}, {"tiff", "0131be10-2001-4c5f-a9b0-cc88fab64ce8"}, {"gif", "114f5598-0b22-40a0-86a1-c83ea495adbd"}, {"jpeg", "1a34f5c1-4a5a-46dc-b644-1f4567e7a676"}, {"odd", "11111111-2222-3333-4444-555555555555"}};
static void reread(O s, bool pixels)
{
    call(s, 11, (UINT64)0); O st = fact(L"Windows.Graphics.Imaging.BitmapDecoder", DECODER_STATICS), op = UNTOUCHED; HRESULT hr = call(st, 14, s, &op); O d = wait(hr, op, false, false); if (!d) return; UINT32 n = 0; call(d, 8, &n); O f = qi(d, FRAME); printf("  %u frames", n); frame(f);
    if (pixels) { op = UNTOUCHED; O t = transform(); hr = call(f, 17, 87, 1, t, 0, 0, &op); O p = wait(hr, op, false, false); if (p) { BYTE *b = 0; UINT32 m = 0; call(p, 6, &m, &b); printf("  %u", m); dump(b, m); CoTaskMemFree(b); drop(p); } drop(t); } drop(f); drop(d);
}
static const char *only;
static void encode()
{
    O st = fact(L"Windows.Graphics.Imaging.BitmapEncoder", ENCODER_STATICS); if (!st) return; BYTE px[32 * 2]; for (UINT i = 0; i < sizeof(px); i++) px[i] = (BYTE)(i * 7 + 40);
    for (auto &k : encoders)
    {
        if (strcmp(k[0], only)) continue; bool many = !strcmp(only, "tiff") || !strcmp(only, "gif") || !strcmp(only, "bmp"), exact = strcmp(k[0], "jpeg") && strcmp(k[0], "gif"); O s = memory_stream(px, 0), op = UNTOUCHED; HRESULT hr = call(st, 13, guid(k[1]), s, &op); printf("%s ", k[0]); O e = wait(hr, op); if (!e) continue; O i = 0; hr = call(e, 6, &i); if (i) { info(i); drop(i); } boolean th = 9; UINT32 tw = 9, tall = 9; call(e, 9, &th); call(e, 11, &tw); call(e, 13, &tall); printf("  thumbnail %d %u %u\n", th, tw, tall);
        op = UNTOUCHED; hr = call(e, 19, &op); printf("  flush first "); wait(hr, op, true); drop(e);
        for (auto &q : formats) for (int a : {0, 1, 2})
        {
            if (q.format == 12 && a) continue; s = memory_stream(px, 0); op = UNTOUCHED; hr = call(st, 13, guid(k[1]), s, &op); e = wait(hr, op, false, false); if (!e) break; UINT n = 3 * 2 * q.bytes; if (q.format == 103 || q.format == 104) n = n * 3 / 2; hr = call(e, 16, q.format, a, 3u, 2u, 120.0, 72.0, (UINT32)n, px); printf(" %s %d set %08lx", q.word, a, hr); if (hr) { printf("\n"); drop(e); drop(s); continue; }
            op = UNTOUCHED; hr = call(e, 19, &op); printf(" flush "); wait(hr, op, true); op = UNTOUCHED; if (q.format == 87 && a == 1) { hr = call(e, 19, &op); printf("  flush again "); wait(hr, op, true); } drop(e); reread(s, exact); drop(s);
        }
        for (UINT n : {23u, 25u, 0u}) { s = memory_stream(px, 0); op = UNTOUCHED; hr = call(st, 13, guid(k[1]), s, &op); e = wait(hr, op, false, false); printf("  short %u %08lx\n", n, call(e, 16, 87, 0, 3u, 2u, 96.0, 96.0, n, px)); drop(e); }
        s = memory_stream(px, 0); op = UNTOUCHED; hr = call(st, 13, guid(k[1]), s, &op); e = wait(hr, op, false, false); O es = qi(e, ENCODER_SOFT), b = soft_new(87, 4, 2, 0), tr = 0; fill(b, 30); hr = call(es, 6, b); printf("  from a bitmap %08lx\n", hr); hr = call(e, 15, &tr); printf("  transform %08lx %s\n", hr, what(tr)); call(tr, 13, 1); call(tr, 15, 1); if (!many) { op = UNTOUCHED; hr = call(e, 19, &op); printf("  flush "); wait(hr, op, true); reread(s, exact); drop(e); continue; } op = UNTOUCHED; hr = call(e, 17, &op); printf("  next "); wait(hr, op, true); if (!hr) { hr = call(e, 16, 87, 1, 3u, 2u, 96.0, 96.0, 24u, px); printf("  second %08lx\n", hr); } op = UNTOUCHED; hr = call(e, 19, &op); printf("  flush "); wait(hr, op, true); reread(s, exact); drop(e);
    }
    if (strcmp(only, "odd")) return; O op = UNTOUCHED; HRESULT hr = call(st, 13, guid(encoders[1][1]), (O)0, &op); printf("no stream "); drop(wait(hr, op));
}
// 一串字，给要 IIterable<HSTRING> 的用
struct Words : IInspectable
{
    const WCHAR *const *w; UINT n; Words(const WCHAR *const *w, UINT n) noexcept : w(w), n(n) {}
    STDMETHODIMP QueryInterface(REFIID i, void **o) { *o = i == guid("e2fcc7c1-3bfc-5a0b-b2b0-72e769d1cb7e") || i == Any || i == Agile || i.Data1 == 0 ? this : 0; return *o ? S_OK : E_NOINTERFACE; }
    STDMETHODIMP_(ULONG) AddRef() { return 2; } STDMETHODIMP_(ULONG) Release() { return 1; } STDMETHODIMP GetIids(ULONG *, IID **) { return E_NOTIMPL; } STDMETHODIMP GetRuntimeClassName(HSTRING *h) { *h = 0; return S_OK; } STDMETHODIMP GetTrustLevel(TrustLevel *) { return E_NOTIMPL; }
    struct Walk : IInspectable
    {
        const Words *of; UINT at = 0; LONG ref = 1; Walk(const Words *of) noexcept : of(of) {}
        STDMETHODIMP QueryInterface(REFIID i, void **o) { *o = i == guid("8c304ebb-6615-50a4-8829-879ecd443236") || i == Any || i == Agile || i.Data1 == 0 ? this : 0; if (*o) AddRef(); return *o ? S_OK : E_NOINTERFACE; }
        STDMETHODIMP_(ULONG) AddRef() { return InterlockedIncrement(&ref); } STDMETHODIMP_(ULONG) Release() { return InterlockedDecrement(&ref); } STDMETHODIMP GetIids(ULONG *, IID **) { return E_NOTIMPL; } STDMETHODIMP GetRuntimeClassName(HSTRING *h) { *h = 0; return S_OK; } STDMETHODIMP GetTrustLevel(TrustLevel *) { return E_NOTIMPL; }
        virtual HRESULT WINAPI Current(HSTRING *h) { *h = 0; if (at >= of->n) return E_BOUNDS; *h = str(of->w[at]); return S_OK; } virtual HRESULT WINAPI Has(boolean *b) { *b = at < of->n; return S_OK; } virtual HRESULT WINAPI Move(boolean *b) { if (at < of->n) at++; *b = at < of->n; return S_OK; }
        virtual HRESULT WINAPI Many(UINT32 cap, HSTRING *h, UINT32 *got) { *got = 0; while (*got < cap && at < of->n) h[(*got)++] = str(of->w[at++]); return S_OK; }
    };
    virtual HRESULT WINAPI First(void **o) { *o = new (HeapAlloc(GetProcessHeap(), 0, sizeof(Walk))) Walk(this); return S_OK; }
};
static void value(O typed)
{
    O v = 0; int t = -1; call(typed, 6, &v); call(typed, 7, &t); printf("type %d", t); O pv = qi(v, "4bd682dd-7554-40e9-9a9b-82654ede7e62"); if (!pv) { printf(" no value\n"); return; } int k = -1; call(pv, 6, &k); printf(" kind %d ", k);
    BYTE b = 0; UINT16 w = 0; UINT32 u = 0; INT32 i = 0; HSTRING h = 0; boolean yes = 0; double d = 0; UINT32 n = 0; BYTE *a = 0;
    if (k == 1) { call(pv, 8, &b); printf("%d", b); } else if (k == 3) { call(pv, 10, &w); printf("%d", w); } else if (k == 5) { call(pv, 12, &u); printf("%u", u); } else if (k == 4) { call(pv, 11, &i); printf("%d", i); } else if (k == 9) { call(pv, 16, &d); printf("%g", d); } else if (k == 11) { call(pv, 18, &yes); printf("%d", yes); } else if (k == 12) { call(pv, 19, &h); show(h); } else if (k == 1025) { call(pv, 26, &n, &a); printf("%u bytes", n); for (UINT j = 0; j < n && j < 24; j++) printf(" %02x", a[j]); } printf("\n"); drop(pv); drop(v);
}
static void ask(O view, std::initializer_list<const WCHAR *> names)
{
    Words *w = new (HeapAlloc(GetProcessHeap(), 0, sizeof(Words))) Words(names.begin(), (UINT)names.size()); O p = qi(view, PROPS), op = UNTOUCHED; HRESULT hr = call(p, 6, (O)w, &op); O set = wait(hr, op); drop(p); if (!set) return; O map = qi(set, "ced6b6a1-4a13-5a2e-8d0f-5e2c4a0d5c5f"); (void)map;
    UINT32 n = 99; call(set, 7, &n); printf("    %u found\n", n); for (auto x : names) { HSTRING h = str(x); O v = 0; HRESULT r = call(set, 6, h, &v); printf("    %ls %08lx ", x, r); if (v) { value(v); drop(v); } else printf("none\n"); WindowsDeleteString(h); } drop(set);
}
static void props()
{
    for (const char *k : {"gif", "tiff6", "png32", "bmp24", "jpeg"})
    {
        O d = open(k), f = qi(d, FRAME), p = UNTOUCHED, whole = UNTOUCHED; HRESULT hr = call(d, 6, &whole); printf("%s container %08lx\n", k, hr); if (!hr && !strcmp(k, "gif")) { ask(whole, {L"/logscrdesc/Width", L"/logscrdesc/Height", L"/logscrdesc/GlobalColorTableFlag", L"/logscrdesc/BackgroundColorIndex"}); ask(whole, {L"/appext/Application"}); ask(whole, {L"/logscrdesc"}); ask(whole, {L"Width"}); }
        hr = call(f, 7, &p); printf("  frame %08lx %s", hr, what(p)); if (!hr) name(p); printf("\n"); if (hr) continue;
        if (!strcmp(k, "gif")) { ask(p, {L"/grctlext/Delay", L"/grctlext/Disposal", L"/grctlext/TransparencyFlag", L"/grctlext/TransparentColorIndex", L"/imgdesc/Left", L"/imgdesc/Width"}); O op = UNTOUCHED; hr = call(d, 10, 1, &op); O two = wait(hr, op, false, false), p2 = 0; call(qi(two, FRAME), 7, &p2); ask(p2, {L"/imgdesc/Left", L"/imgdesc/Top"}); }
        ask(p, {L"System.Photo.Orientation"}); ask(p, {L"/ifd/{ushort=274}", L"/ifd/{ushort=256}"}); ask(p, {L"/nothing/here"}); ask(p, {L"not a name"}); ask(p, {L"System.Image.HorizontalSize"}); ask(p, {}); O op = UNTOUCHED; O pp = qi(p, PROPS); hr = call(pp, 6, (O)0, &op); printf("  nothing "); drop(wait(hr, op));
    }
}
static void more()
{
    O st = fact(L"Windows.Graphics.Imaging.SoftwareBitmap", SOFT_STATICS);
    for (auto &k : formats) { if (!k.format || k.format == 5 || k.bytes == 4 || k.bytes == 8) continue; for (auto &z : {SIZE{3, 3}, {5, 2}}) { O b = buffer(100, 100, 3), m = UNTOUCHED; HRESULT hr = call(st, 9, b, k.format, (int)z.cx, (int)z.cy, &m); printf("%s %ldx%ld made %08lx\n", k.word, z.cx, z.cy, hr); if (hr) continue; tell(m); O c = buffer(100, 0, 0); hr = call(m, 18, c); printf("  out %08lx", hr); tell_buffer(c, 40); } }
    O o = soft_new(87, 2, 1, 1), v = 0; call(o, 19, &v); call(o, 11, 50.0); tell(v); fill(o, 3); O rgba = soft_new(30, 2, 1, 1); printf("another format, same alpha %08lx\n", call(o, 16, rgba)); O wide = soft_new(87, 3, 1, 1); printf("wider %08lx\n", call(o, 16, wide)); O g = soft_new(62, 2, 1, 2), g2 = soft_new(62, 2, 1, 2); fill(g, 9); printf("gray %08lx\n", call(g, 16, g2)); tell(g2); O nv = soft_new(103, 4, 2, 2), nv2 = soft_new(103, 4, 2, 2); fill(nv, 9); printf("nv12 %08lx\n", call(nv, 16, nv2)); tell(nv2);
    for (const char *k : {"tiff6", "tiff5", "tiff3"}) for (auto &q : {Bounds{1, 0, 0, 0}, {0, 1, 0, 0}, {1, 1, 0, 0}, {2, 3, 0, 0}, {1, 0, 1, 1}}) { O d = open(k), f = qi(d, FRAME), op = UNTOUCHED, t = transform(0, 0, 0, q.x, q.y, {q.w, q.h, q.w ? 1u : 0u, q.h ? 2u : 0u}); HRESULT hr = call(f, 17, 30, 2, t, 1, 0, &op); printf("%s flip %u turn %u cut %u", k, q.x, q.y, q.w); O p = wait(hr, op, false, false); if (p) provider(p); }
    O d = open("tiff6"), f = qi(d, FRAME), fs = qi(d, FRAME_SOFT), op = UNTOUCHED; HRESULT hr = call(fs, 6, &op); O s = wait(hr, op, false, false); tell(s); op = UNTOUCHED; hr = call(f, 16, &op); provider(wait(hr, op, false, false)); op = UNTOUCHED; hr = call(fs, 7, 87, 1, &op); s = wait(hr, op, false, false); tell(s);
    op = UNTOUCHED; hr = call(f, 17, 30, 2, transform(3, 4), 1, 0, &op); printf("scaled 3x4 "); O p = wait(hr, op, false, false); if (p) { UINT32 n = 0; BYTE *b = 0; call(p, 6, &n, &b); printf("%u", n); dump(b, n); }
}
static void transcode()
{
    O st = fact(L"Windows.Graphics.Imaging.BitmapEncoder", ENCODER_STATICS); BYTE px[64]; for (UINT i = 0; i < sizeof(px); i++) px[i] = (BYTE)(i * 7 + 40);
    for (const char *k : {"png32", "bmp24", "tifftwo", "tiff6", "gif", "jpeg"}) for (int how : {0, 1, 2})
    {
        O d = open(k), s = memory_stream(px, 0), op = UNTOUCHED; HRESULT hr = call(st, 15, s, d, &op); printf("%s %d ", k, how); O e = wait(hr, op); if (!e) continue; O i = 0; call(e, 6, &i); if (!how) info(i); if (how == 1) { O t = 0; call(e, 15, &t); call(t, 15, 1); } if (how == 2) printf("  set %08lx\n", call(e, 16, 87, 1, 3u, 1u, 96.0, 96.0, 12u, px)); op = UNTOUCHED; hr = call(e, 19, &op); printf("  flush "); wait(hr, op, true); reread(s, strcmp(k, "gif") && strcmp(k, "jpeg"));
    }
    O d = open("png32"), op = UNTOUCHED, s = memory_stream(px, 0); HRESULT hr = call(st, 15, (O)0, d, &op); printf("no stream %08lx %s\n", hr, what(op)); op = UNTOUCHED; hr = call(st, 15, s, (O)0, &op); printf("no decoder %08lx %s\n", hr, what(op)); op = UNTOUCHED; hr = call(st, 16, d, &op); printf("in place "); O e = wait(hr, op); if (e) { op = UNTOUCHED; hr = call(e, 19, &op); printf("  flush "); wait(hr, op, true); }
    op = UNTOUCHED; hr = call(st, 14, guid(encoders[1][1]), s, (O)0, &op); printf("no options "); drop(wait(hr, op));
}
static void native()
{
    O o = soft_new(87, 3, 2, 1); fill(o, 4); O n = qi(o, "94bc8415-04ea-4b2e-af13-4de95aa898eb"); printf("native %s\n", what(n)); O w = UNTOUCHED; HRESULT hr;
    if (n) for (auto &k : {IID_IWICBitmap, IID_IWICBitmapSource, IID_IUnknown, IID_IStream}) { w = UNTOUCHED; hr = call(n, 6, &k, &w); printf("  get %08lx %08lx %s\n", k.Data1, hr, what(w)); if (!hr && w) { IWICBitmapSource *b = 0; ((IUnknown *)w)->QueryInterface(IID_IWICBitmapSource, (O *)&b); if (b) { UINT x, y; WICPixelFormatGUID g; double dx, dy; b->GetSize(&x, &y); b->GetPixelFormat(&g); b->GetResolution(&dx, &dy); BYTE out[24] = {}; printf("  %ux%u %02x %g %g copy %08lx", x, y, g.Data4[7], dx, dy, b->CopyPixels(0, 12, 24, out)); dump(out, 24); b->Release(); } drop(w); } }
    O f = fact(L"Windows.Graphics.Imaging.SoftwareBitmap", "c3c181ec-2914-4791-af02-02d224a10b43"); printf("factory %s\n", what(f)); if (!f) return; const GUID soft_iid = guid(SOFT);
    for (auto g : {&GUID_WICPixelFormat32bppPBGRA, &GUID_WICPixelFormat32bppBGRA, &GUID_WICPixelFormat32bppBGR, &GUID_WICPixelFormat24bppBGR, &GUID_WICPixelFormat8bppGray, &GUID_WICPixelFormat16bppGray, &GUID_WICPixelFormat64bppRGBA, &GUID_WICPixelFormat32bppRGBA}) for (BOOL ro : {FALSE, TRUE}) { BYTE px[64] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17}; IWICBitmap *b = 0; UINT bits = g == &GUID_WICPixelFormat24bppBGR ? 24 : g == &GUID_WICPixelFormat8bppGray ? 8 : g == &GUID_WICPixelFormat16bppGray ? 16 : g == &GUID_WICPixelFormat64bppRGBA ? 64 : 32; wic->CreateBitmapFromMemory(2, 2, *g, (2 * bits / 8 + 3) & ~3, ((2 * bits / 8 + 3) & ~3) * 2, px, &b); b->SetResolution(50, 60); w = UNTOUCHED; hr = call(f, 6, b, ro, &soft_iid, &w); printf("from %02x %d %08lx %s\n", g->Data4[7], ro, hr, what(w)); if (!hr && w) tell(w); }
}
#define MAP "2c70ef8d-5d4c-5185-8db7-fed87728165d"
#define PAIRS "05f9430c-2f22-5638-aa89-8c9abcd54ff9"
static O pv_make(int slot, double d) { O pv = fact(L"Windows.Foundation.PropertyValue", "629bdbc8-d932-4ff4-96b9-8d96c5c1e858"), v = 0; if (slot == 7) call(pv, 7, (BYTE)d, &v); if (slot == 9) call(pv, 9, (UINT16)d, &v); if (slot == 11) call(pv, 11, (UINT32)d, &v); if (slot == 14) call(pv, 14, (float)d, &v); if (slot == 17) call(pv, 17, (boolean)(d != 0), &v); if (slot == 18) call(pv, 18, str(L"words"), &v); drop(pv); return v; }
static O typed_make(int slot, double d, int type) { O f = fact(L"Windows.Graphics.Imaging.BitmapTypedValue", "92dbb599-ce13-46bb-9545-cb3a3f63eb8b"), v = pv_make(slot, d), o = 0; HRESULT hr = call(f, 6, v, type, &o); if (hr) printf("typed %08lx\n", hr); drop(v); drop(f); return o; }
static O set_make() { return activate(L"Windows.Graphics.Imaging.BitmapPropertySet", MAP); }
static void put_in(O set, const WCHAR *k, O v) { boolean was = 9; HSTRING h = str(k); HRESULT hr = call(set, 10, h, v, &was); if (hr || was) printf("insert %ls %08lx %d\n", k, hr, was); WindowsDeleteString(h); }
static void length(O s) { UINT64 n = 99, at = 99; call(s, 6, &n); call(s, 10, &at); printf("  stream %u at %u\n", (UINT)n, (UINT)at); }
static void place()
{
    O st = fact(L"Windows.Graphics.Imaging.BitmapDecoder", DECODER_STATICS), en = fact(L"Windows.Graphics.Imaging.BitmapEncoder", ENCODER_STATICS), op; static BYTE b[8192]; HRESULT hr; BYTE px[64]; for (UINT i = 0; i < sizeof(px); i++) px[i] = (BYTE)(i * 7 + 40);
    for (const char *k : {"png32", "bmp24", "tiff1", "gif", "jpeg"}) { UINT n = picture(k, b); memmove(b + 16, b, n); memset(b, 0xee, 16); for (int at : {0, 1, 2}) { O s = memory_stream(at == 1 ? b : b + 16, at == 1 ? n + 16 : n); call(s, 11, (UINT64)(at == 0 ? n : at == 1 ? 16 : 1)); op = UNTOUCHED; hr = call(st, 14, s, &op); printf("%s %s ", k, at == 0 ? "at the end" : at == 1 ? "behind junk" : "one in"); O d = wait(hr, op, false, false); if (d) { O f = qi(d, FRAME); frame(f); op = UNTOUCHED; hr = call(f, 16, &op); O p = wait(hr, op, false, false); if (p) printf("  has pixels\n"); } length(s); } }
    for (const char *id : {encoders[0][1], encoders[1][1], encoders[2][1], encoders[3][1]}) for (int at : {0, 16, 64}) { O s = memory_stream(px, 64); call(s, 11, (UINT64)at); op = UNTOUCHED; hr = call(en, 13, guid(id), s, &op); printf("onto %.8s from %d ", id, at); O e = wait(hr, op, false, false); if (!e) continue; length(s); printf("  set %08lx\n", call(e, 16, 87, 1, 3u, 1u, 96.0, 96.0, 12u, px)); op = UNTOUCHED; hr = call(e, 19, &op); wait(hr, op, true, false); length(s); drop(e); call(s, 11, (UINT64)0); BYTE *raw = 0; O bf = buffer(8, 0, 0), in = qi(s, "905a0fe2-bc53-11df-8c49-001e4fc686da"); (void)raw; op = UNTOUCHED; if (in) { hr = call(in, 6, bf, 8u, 0, &op); Sleep(50); printf("  begins"); tell_buffer(bf, 8); } }
}
static void opts()
{
    O en = fact(L"Windows.Graphics.Imaging.BitmapEncoder", ENCODER_STATICS); static BYTE px[64 * 64 * 4]; for (UINT i = 0; i < sizeof(px); i++) px[i] = (BYTE)((i * 7919) >> 5);
    struct { const char *word; int encoder; const WCHAR *key; int slot; double v; int type; } rows[] = {{"none", 4, 0, 0, 0, 0}, {"quality .1", 4, L"ImageQuality", 14, .1, 8}, {"quality 1", 4, L"ImageQuality", 14, 1, 8}, {"quality 2", 4, L"ImageQuality", 14, 2, 8}, {"quality as u32", 4, L"ImageQuality", 11, 1, 5}, {"subsampling", 4, L"JpegYCrCbSubsampling", 7, 3, 1}, {"unknown", 4, L"NoSuchThing", 14, .1, 8}, {"lower case", 4, L"imagequality", 14, .1, 8}, {"png none", 1, 0, 0, 0, 0}, {"png interlace", 1, L"InterlaceOption", 17, 1, 11}, {"png filter", 1, L"FilterOption", 7, 1, 1}, {"png quality", 1, L"ImageQuality", 14, .1, 8}, {"tiff none", 2, 0, 0, 0, 0}, {"tiff raw", 2, L"TiffCompressionMethod", 7, 1, 1}, {"bmp v5", 0, L"EnableV5Header32bppBGRA", 17, 1, 11}, {"bmp none", 0, 0, 0, 0, 0}};
    for (auto &r : rows) { O set = set_make(), it = 0; if (r.key) put_in(set, r.key, typed_make(r.slot, r.v, r.type)); it = qi(set, PAIRS); O s = memory_stream(px, 0), op = UNTOUCHED; HRESULT hr = call(en, 14, guid(encoders[r.encoder][1]), s, it, &op); printf("%s ", r.word); O e = wait(hr, op, false, false); if (!e) continue; hr = call(e, 16, 87, 1, 64u, 64u, 96.0, 96.0, (UINT32)sizeof(px), px); op = UNTOUCHED; HRESULT h2 = call(e, 19, &op); printf("set %08lx ", hr); wait(h2, op, true, false); length(s); call(s, 11, (UINT64)0); reread(s, false); }
}
static void metas()
{
    O en = fact(L"Windows.Graphics.Imaging.BitmapEncoder", ENCODER_STATICS); BYTE px[64]; for (UINT i = 0; i < sizeof(px); i++) px[i] = (BYTE)(i * 7 + 40);
    for (int k : {0, 1, 2, 3, 4}) for (const WCHAR *key : {L"System.Photo.Orientation", L"/ifd/{ushort=274}", L"/app1/ifd/{ushort=274}", L"/nope/x", L"/tEXt/{str=Title}", L"/grctlext/Delay", L"System.Title"})
    {
        O s = memory_stream(px, 0), op = UNTOUCHED, p = UNTOUCHED, c = UNTOUCHED; HRESULT hr = call(en, 13, guid(encoders[k][1]), s, &op); O e = wait(hr, op, false, false); if (!e) continue; hr = call(e, 7, &p); HRESULT hc = call(e, 8, &c); printf("%s %ls %08lx %s container %08lx %s", encoders[k][0], key, hr, what(p), hc, what(c)); if (!hr && p) name(p); printf("\n"); if (hr) break;
        bool text = key[0] == 'S' && key[7] == 'T' || key[1] == 't'; O set = set_make(); put_in(set, key, text ? typed_make(18, 0, 12) : typed_make(9, 6, 3)); O pr = qi(p, "ea9f4f1b-b505-4450-a4d1-e8ca94529d8d"); op = UNTOUCHED; hr = call(pr, 6, qi(set, PAIRS), &op); printf("  write "); wait(hr, op, true); printf("  set %08lx ", call(e, 16, 87, 1, 3u, 2u, 96.0, 96.0, 24u, px)); op = UNTOUCHED; hr = call(e, 19, &op); wait(hr, op, true, false); reread(s, false);
        call(s, 11, (UINT64)0); O st = fact(L"Windows.Graphics.Imaging.BitmapDecoder", DECODER_STATICS); op = UNTOUCHED; hr = call(st, 14, s, &op); O d = wait(hr, op, false, false); if (!d) continue; O v = UNTOUCHED; hr = call(qi(d, FRAME), 7, &v); if (!hr && v) ask(v, {key}); else printf("  no view %08lx\n", hr);
    }
}
static void late()
{
    O en = fact(L"Windows.Graphics.Imaging.BitmapEncoder", ENCODER_STATICS); BYTE px[64]; for (UINT i = 0; i < sizeof(px); i++) px[i] = (BYTE)(i * 7 + 40);
    for (int k : {1, 2, 4}) for (const WCHAR *key : {L"System.Photo.Orientation", L"/ifd/{ushort=274}", L"/app1/ifd/{ushort=274}", L"System.Title"}) for (int way : {0, 1, 2})
    {
        bool text = key[7] == 'T'; O s = memory_stream(px, 0), op = UNTOUCHED, p = UNTOUCHED; HRESULT hr = call(en, 13, guid(encoders[k][1]), s, &op); O e = wait(hr, op, false, false); if (!e) continue; if (way == 2) { O tr = 0; call(e, 15, &tr); call(tr, 15, 1); } printf("%s %ls %d set %08lx", encoders[k][0], key, way, call(e, 16, 87, 1, 3u, 2u, 96.0, 96.0, 24u, px)); hr = call(e, 7, &p); if (hr) { printf(" %08lx\n", hr); continue; }
        O set = set_make(); put_in(set, key, text ? typed_make(18, 0, 12) : typed_make(way == 1 ? 11 : 9, 6, way == 1 ? 5 : 3)); O pr = qi(p, "ea9f4f1b-b505-4450-a4d1-e8ca94529d8d"); op = UNTOUCHED; hr = call(pr, 6, qi(set, PAIRS), &op); printf(" write "); wait(hr, op, true); op = UNTOUCHED; hr = call(e, 19, &op); wait(hr, op, true, false); reread(s, false);
        call(s, 11, (UINT64)0); O st = fact(L"Windows.Graphics.Imaging.BitmapDecoder", DECODER_STATICS); op = UNTOUCHED; hr = call(st, 14, s, &op); O d = wait(hr, op, false, false); if (!d) continue; O v = UNTOUCHED; hr = call(qi(d, FRAME), 7, &v); if (!hr && v) ask(v, {key}); else printf("  no view %08lx\n", hr);
    }
}
/* Where a png has what was said of it: its chunks, and what is in those that are not the picture */
static void chunks()
{
    O en = fact(L"Windows.Graphics.Imaging.BitmapEncoder", ENCODER_STATICS); BYTE px[64]; for (UINT i = 0; i < sizeof(px); i++) px[i] = (BYTE)(i * 7 + 40);
    for (const WCHAR *key : {L"System.Photo.Orientation", L"System.Title", L"/tEXt/{str=Title}"})
    {
        bool text = key[0] == '/' || key[7] == 'T'; O s = memory_stream(px, 0), op = UNTOUCHED, p = UNTOUCHED; HRESULT hr = call(en, 13, guid(encoders[1][1]), s, &op); O e = wait(hr, op, false, false); if (!e) continue; call(e, 16, 87, 1, 3u, 2u, 96.0, 96.0, 24u, px); if (call(e, 7, &p)) continue;
        O set = set_make(); put_in(set, key, text ? typed_make(18, 0, 12) : typed_make(9, 6, 3)); O pr = qi(p, "ea9f4f1b-b505-4450-a4d1-e8ca94529d8d"); op = UNTOUCHED; hr = call(pr, 6, qi(set, PAIRS), &op); printf("%ls\n", key); wait(hr, op, true, false); op = UNTOUCHED; hr = call(e, 19, &op); wait(hr, op, true, false); call(s, 11, (UINT64)0);
        IStream *file = 0; if (FAILED(CreateStreamOverRandomAccessStream((IUnknown *)s, IID_IStream, (void **)&file))) continue; static BYTE b[65536]; ULONG n = 0; file->Read(b, sizeof(b), &n);
        for (ULONG at = 8; at + 12 <= n;) { ULONG size = b[at] << 24 | b[at + 1] << 16 | b[at + 2] << 8 | b[at + 3]; if (size > n - at - 12) break; printf("  %.4s %lu", (char *)b + at + 4, size); if (memcmp(b + at + 4, "IHDR", 4) && memcmp(b + at + 4, "IDAT", 4) && memcmp(b + at + 4, "pHYs", 4)) { printf(" "); for (ULONG i = 0; i < size && i < 900; i++) { BYTE c = b[at + 8 + i]; if (c >= 32 && c < 127) printf("%c", c); else printf("<%02x>", c); } } printf("\n"); at += size + 12; }
    }
}
static void thumbs()
{
    O en = fact(L"Windows.Graphics.Imaging.BitmapEncoder", ENCODER_STATICS); static BYTE px[64 * 48 * 4]; for (UINT i = 0; i < sizeof(px); i++) px[i] = (BYTE)((i * 7919) >> 9);
    for (int k : {4, 2, 1, 0}) for (int w : {160, 16, 0})
    {
        O s = memory_stream(px, 0), op = UNTOUCHED; HRESULT hr = call(en, 13, guid(encoders[k][1]), s, &op); O e = wait(hr, op, false, false); if (!e) continue; printf("%s %d: %08lx", encoders[k][0], w, call(e, 10, (boolean)1)); printf(" %08lx", call(e, 12, (UINT32)w)); printf(" %08lx\n", call(e, 14, (UINT32)(w * 3 / 4))); call(e, 16, 87, 2, 64u, 48u, 96.0, 96.0, (UINT32)sizeof(px), px); op = UNTOUCHED; hr = call(e, 19, &op); printf("  flush "); wait(hr, op, true); call(s, 11, (UINT64)0);
        O st = fact(L"Windows.Graphics.Imaging.BitmapDecoder", DECODER_STATICS); op = UNTOUCHED; hr = call(st, 14, s, &op); O d = wait(hr, op, false, false); if (!d) continue; O f = qi(d, FRAME); for (int which : {0, 1}) { op = UNTOUCHED; hr = which ? call(d, 9, &op) : call(f, 6, &op); printf("  %s ", which ? "preview" : "thumbnail"); O t = wait(hr, op); if (!t) continue; O ct = qi(t, "97d098a5-3b99-4de9-88a5-e11d2f50c795"); HSTRING h = 0; if (ct) { hr = call(ct, 6, &h); printf("  type %08lx ", hr); show(h); printf("\n"); } O rs = qi(t, STREAM); UINT64 at = 9; if (rs) { call(rs, 10, &at); printf("  at %u\n", (UINT)at); op = UNTOUCHED; hr = call(st, 14, rs, &op); O td = wait(hr, op, false, false); if (td) { O i = 0; call(td, 7, &i); info(i); frame(qi(td, FRAME)); } } }
    }
}
static const char *const SURFACE_IID = "0bf4a146-13c1-4694-bee3-7abf15eaf586";
static void surface()
{
    typedef HRESULT (WINAPI *make_fn)(IDXGISurface *, IInspectable **); typedef HRESULT (WINAPI *dev_fn)(IDXGIDevice *, IInspectable **); HMODULE dll = LoadLibraryA("d3d11.dll"); make_fn make = (make_fn)GetProcAddress(dll, "CreateDirect3D11SurfaceFromDXGISurface"); dev_fn dev = (dev_fn)GetProcAddress(dll, "CreateDirect3D11DeviceFromDXGIDevice");
    typedef HRESULT (WINAPI *create_fn)(IDXGIAdapter *, D3D_DRIVER_TYPE, HMODULE, UINT, const D3D_FEATURE_LEVEL *, UINT, UINT, ID3D11Device **, D3D_FEATURE_LEVEL *, ID3D11DeviceContext **); create_fn create = (create_fn)GetProcAddress(dll, "D3D11CreateDevice"); ID3D11Device *d3d = 0; ID3D11DeviceContext *ctx = 0; HRESULT hr = create(0, D3D_DRIVER_TYPE_HARDWARE, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &d3d, 0, &ctx); if (hr) hr = create(0, D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &d3d, 0, &ctx); if (hr) { printf("device %08lx\n", hr); return; }
    IDXGIDevice *gi = 0; d3d->QueryInterface(IID_IDXGIDevice, (O *)&gi); IInspectable *wd = (IInspectable *)UNTOUCHED; hr = dev(gi, &wd); printf("device %08lx %s", hr, what(wd)); name(wd); printf("\n"); ULONG n = 0; IID *ids = 0; wd->GetIids(&n, &ids); for (ULONG i = 0; i < n; i++) printf("  iid %08lx\n", ids[i].Data1); IInspectable *wd2 = 0; dev(gi, &wd2); printf("again the same %d\n", wd == wd2); O rd = qi(wd, "a37624ab-8d5f-4650-9d3e-9eae3d9bc670"); printf("trim %08lx\n", rd ? call(rd, 6) : 1);
    O acc = qi(wd, "a9b3d012-3df2-4ee3-b8d1-8695f457d3c1"); if (acc) for (const IID &i : {IID_ID3D11Device, IID_IDXGIDevice, IID_IDXGIAdapter, IID_ID3D11DeviceContext, IID_IUnknown}) { O q = UNTOUCHED; hr = call(acc, 3, &i, &q); printf("  get %08lx %08lx %s\n", i.Data1, hr, what(q)); } O cl = qi(wd, CLOSABLE); if (cl) { printf("close %08lx", call(cl, 6)); printf(" %08lx", call(cl, 6)); O q = UNTOUCHED; hr = call(acc, 3, &IID_ID3D11Device, &q); printf(" get %08lx %s trim %08lx\n", hr, what(q), call(rd, 6)); }
    wd = (IInspectable *)UNTOUCHED; printf("device of nothing %08lx", dev(0, &wd)); printf(" %s\n", what(wd)); wd = (IInspectable *)UNTOUCHED; printf("surface of nothing %08lx", make(0, &wd)); printf(" %s\n", what(wd));
    O st = fact(L"Windows.Graphics.Imaging.SoftwareBitmap", SOFT_STATICS), op = UNTOUCHED; BYTE px[256]; for (UINT i = 0; i < 256; i++) px[i] = (BYTE)(i * 7 + 40);
    static const struct { const char *word; DXGI_FORMAT f; UINT bytes; D3D11_USAGE u; UINT bind, mips, arr, samples; } rows[] = {{"bgra", DXGI_FORMAT_B8G8R8A8_UNORM, 4, D3D11_USAGE_DEFAULT, 8, 1, 1, 1}, {"bgrx", DXGI_FORMAT_B8G8R8X8_UNORM, 4, D3D11_USAGE_DEFAULT, 8, 1, 1, 1}, {"bgra srgb", DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, 4, D3D11_USAGE_DEFAULT, 8, 1, 1, 1}, {"rgba", DXGI_FORMAT_R8G8B8A8_UNORM, 4, D3D11_USAGE_DEFAULT, 8, 1, 1, 1}, {"rgba16", DXGI_FORMAT_R16G16B16A16_UNORM, 8, D3D11_USAGE_DEFAULT, 8, 1, 1, 1}, {"float16", DXGI_FORMAT_R16G16B16A16_FLOAT, 8, D3D11_USAGE_DEFAULT, 8, 1, 1, 1}, {"r8", DXGI_FORMAT_R8_UNORM, 1, D3D11_USAGE_DEFAULT, 8, 1, 1, 1}, {"r16", DXGI_FORMAT_R16_UNORM, 2, D3D11_USAGE_DEFAULT, 8, 1, 1, 1}, {"ten", DXGI_FORMAT_R10G10B10A2_UNORM, 4, D3D11_USAGE_DEFAULT, 8, 1, 1, 1}, {"typeless", DXGI_FORMAT_B8G8R8A8_TYPELESS, 4, D3D11_USAGE_DEFAULT, 8, 1, 1, 1}, {"target", DXGI_FORMAT_B8G8R8A8_UNORM, 4, D3D11_USAGE_DEFAULT, 32, 1, 1, 1}, {"immutable", DXGI_FORMAT_B8G8R8A8_UNORM, 4, D3D11_USAGE_IMMUTABLE, 8, 1, 1, 1}, {"staging", DXGI_FORMAT_B8G8R8A8_UNORM, 4, D3D11_USAGE_STAGING, 0, 1, 1, 1}, {"multisampled", DXGI_FORMAT_B8G8R8A8_UNORM, 4, D3D11_USAGE_DEFAULT, 32, 1, 1, 4}};
    for (auto &r : rows)
    {
        D3D11_TEXTURE2D_DESC t = {}; t.Width = 3; t.Height = 2; t.MipLevels = r.mips; t.ArraySize = r.arr; t.Format = r.f; t.SampleDesc.Count = r.samples; t.Usage = r.u; t.BindFlags = r.bind; if (r.u == D3D11_USAGE_STAGING) t.CPUAccessFlags = D3D11_CPU_ACCESS_READ; D3D11_SUBRESOURCE_DATA data = {px, 32, 0}; ID3D11Texture2D *tex = 0; hr = d3d->CreateTexture2D(&t, r.samples > 1 ? 0 : &data, &tex); printf("%s %08lx\n", r.word, hr); if (hr) continue; IDXGISurface *sf = 0; hr = tex->QueryInterface(IID_IDXGISurface, (O *)&sf); IInspectable *ws = (IInspectable *)UNTOUCHED; hr = make(sf, &ws); printf("  surface %08lx %s", hr, what(ws)); if (hr || !ws) { printf("\n"); continue; } name(ws); O rs = qi(ws, SURFACE_IID); int d[5] = {-1, -1, -1, -1, -1}; hr = call(rs, 6, d); printf(" description %08lx %dx%d format %d samples %d %d\n", hr, d[0], d[1], d[2], d[3], d[4]);
        op = UNTOUCHED; hr = call(st, 11, rs, &op); printf("  copy "); O s = wait(hr, op, false, true); if (s) tell(s); for (int a : {0, 1, 2, 3}) { op = UNTOUCHED; hr = call(st, 12, rs, a, &op); printf("  alpha %d ", a); s = wait(hr, op, false, false); if (s) tell(s); }
        if (!strcmp(r.word, "bgra")) { IInspectable *w2 = 0; make(sf, &w2); printf("  again the same %d\n", ws == w2); acc = qi(ws, "a9b3d012-3df2-4ee3-b8d1-8695f457d3c1"); for (const IID &i : {IID_ID3D11Texture2D, IID_IDXGISurface, IID_ID3D11Resource, IID_IUnknown}) { O q = UNTOUCHED; hr = call(acc, 3, &i, &q); printf("  get %08lx %08lx %s\n", i.Data1, hr, what(q)); } cl = qi(ws, CLOSABLE); printf("  close %08lx", call(cl, 6)); O q = UNTOUCHED; hr = call(acc, 3, &IID_ID3D11Texture2D, &q); printf(" get %08lx %s", hr, what(q)); hr = call(rs, 6, d); printf(" description %08lx\n", hr); }
    }
}
static void map()
{
    O m = set_make(), v = UNTOUCHED, a = typed_make(11, 7, 5), b = typed_make(9, 8, 3); if (!m) return; boolean yes = 9; UINT32 n = 99; HSTRING one = str(L"one"), two = str(L"Two"), no = str(L"ONE"); ULONG c = 0; IID *ids = 0; ((IInspectable *)m)->GetIids(&c, &ids); for (ULONG i = 0; i < c; i++) printf("iid %08lx\n", ids[i].Data1);
    HRESULT hr = call(m, 6, one, &v); printf("lookup %08lx %s\n", hr, what(v)); hr = call(m, 11, one); printf("remove %08lx\n", hr); hr = call(m, 10, one, a, &yes); printf("insert %08lx %d\n", hr, yes); hr = call(m, 10, one, b, &yes); printf("replace %08lx %d\n", hr, yes); hr = call(m, 10, two, a, &yes); hr = call(m, 10, (HSTRING)0, b, &yes); printf("empty name %08lx %d\n", hr, yes); hr = call(m, 10, str(L"nil"), (O)0, &yes); printf("nothing %08lx %d\n", hr, yes); hr = call(m, 7, &n); printf("size %08lx %u\n", hr, n); hr = call(m, 8, no, &yes); printf("has other case %08lx %d\n", hr, yes); v = UNTOUCHED; hr = call(m, 6, one, &v); printf("lookup %08lx same %d\n", hr, v == b);
    O it = qi(m, PAIRS), at = 0; hr = call(it, 6, &at); printf("first %08lx", hr); if (at) { name(at); printf("\n"); for (int i = 0; i < 6; i++) { boolean has = 9; call(at, 7, &has); O p = UNTOUCHED; hr = call(at, 6, &p); printf("  has %d current %08lx %s", has, hr, what(p)); if (!hr && p) { name(p); HSTRING h = 0; call(p, 6, &h); printf(" "); show(h); O x = 0; call(p, 7, &x); printf(" %s", x == a ? "a" : x == b ? "b" : what(x)); } hr = call(at, 8, &has); printf(" move %08lx %d\n", hr, has); if (!has && i > 3) break; } }
    O view = UNTOUCHED; hr = call(m, 9, &view); printf("view %08lx %s", hr, what(view)); if (!hr && view && view != UNTOUCHED) { name(view); hr = call(view, 7, &n); printf(" size %u\n", n); } O at2 = 0; call(it, 6, &at2); hr = call(m, 12); printf("clear %08lx\n", hr); call(m, 7, &n); printf("size %u\n", n); boolean has = 9; hr = at2 ? call(at2, 7, &has) : 1; printf("an iterator afterwards %08lx %d\n", hr, has);
}
static void tall()
{
    O st = fact(L"Windows.Graphics.Imaging.SoftwareBitmap", SOFT_STATICS);
    for (int f : {103, 104}) for (auto &z : {SIZE{2, 8}, {4, 6}, {5, 5}, {2, 2}}) { O o = soft_new(f, z.cx, z.cy, 2); UINT32 n; O b, r; BYTE *p = bytes(o, 2, &n, &b, &r); INT32 d[4] = {}, e[4] = {}; if (p) { call(b, 7, 0, d); call(b, 7, 1, e); for (int y = 0; y < d[2]; y++) for (int x = 0; x < d[3]; x++) p[y * d[3] + x] = f == 104 ? (x & 1 ? 0x80 : 0) : 0x80; for (int y = 0; y < e[2]; y++) for (int x = 0; x < e[3]; x++) p[e[0] + y * e[3] + x] = f == 104 ? (x & 1 ? (x & 2 ? 0x80 : (BYTE)(0x60 + y * 32)) : 0) : x & 1 ? 0x80 : (BYTE)(0x60 + y * 32 + x * 8); } unlock(b, r); O m = UNTOUCHED; HRESULT hr = call(st, 7, o, 87, &m); printf("%d %ldx%ld %08lx\n", f, z.cx, z.cy, hr); if (!hr) tell(m); }
    for (int f : {87, 30}) for (auto &z : {SIZE{3, 3}, {5, 2}, {4, 4}, {2, 1}}) for (int t : {103, 107}) { O o = soft_new(f, z.cx, z.cy, 2); fill(o, 50); O m = UNTOUCHED; HRESULT hr = call(st, 7, o, t, &m); printf("%d %ldx%ld to %d %08lx\n", f, z.cx, z.cy, t, hr); if (!hr) { tell(o); tell(m); } }
    for (auto &z : {SIZE{3, 2}, {5, 2}}) { O o = soft_new(107, z.cx, z.cy, 2); fill(o, 50); O m = UNTOUCHED; HRESULT hr = call(st, 7, o, 87, &m); printf("yuy2 %ldx%ld %08lx\n", z.cx, z.cy, hr); tell(o); if (!hr) tell(m); }
}
int main(int argc, char **argv)
{
    setvbuf(stdout, 0, _IONBF, 0); RoInitialize(RO_INIT_MULTITHREADED); CoCreateInstance(CLSID_WICImagingFactory, 0, CLSCTX_INPROC_SERVER, IID_IWICImagingFactory, (O *)&wic); const char *k = argc > 1 ? argv[1] : "soft";
    static const struct { const char *word; void (*go)(); } all[] = {{"soft", soft}, {"lock", lock}, {"copy", copy}, {"convert", convert}, {"codecs", codecs}, {"decode", decode}, {"pixels", pixels}, {"trans", trans}, {"scale", scale}, {"typed", typed}, {"props", props}, {"more", more}, {"transcode", transcode}, {"native", native}, {"place", place}, {"opts", opts}, {"metas", metas}, {"thumbs", thumbs}, {"late", late}, {"chunks", chunks}, {"surface", surface}, {"map", map}, {"tall", tall}};
    if (!strncmp(k, "enc-", 4)) { only = k + 4; encode(); }
    for (auto &a : all) if (!strcmp(k, a.word)) a.go(); printf("end\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0);
}
