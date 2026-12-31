// SPDX-License-Identifier: MIT
// 数字格式一整类（Windows.Globalization.NumberFormatting）：小数、百分比、千分比、货币、数字写法、两种取整。
// WinUI 3 的数字输入框一出来就要。接口都是公开的，格子照系统自己的元数据。
#include <windows.h>
#include <roapi.h>
#include <winstring.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <initializer_list>
#define SLOT(u, k, ...) ((HRESULT(STDMETHODCALLTYPE *)(void *, ##__VA_ARGS__))(*(void ***)(u))[k])
#define NF L"Windows.Globalization.NumberFormatting."
static const GUID kActivation = {0x00000035, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, kInspectable = {0xaf86e2e0, 0xb12d, 0x4c6a, {0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90}};
static const GUID kFormatter = {0xa5007c49, 0x7676, 0x4db7, {0x86, 0x31, 0x1b, 0x6f, 0xf2, 0x65, 0xca, 0xa9}}, kFormatter2 = {0xd4a8c1f0, 0x80d0, 0x4b0d, {0xa8, 0x9e, 0x88, 0x2c, 0x1e, 0x8f, 0x83, 0x10}};
static const GUID kOptions = {0x80332d21, 0xaee1, 0x4a39, {0xba, 0xa2, 0x07, 0xed, 0x8c, 0x96, 0xda, 0xf6}}, kParser = {0xe6659412, 0x4a13, 0x4a53, {0x83, 0xa1, 0x39, 0x2f, 0xbe, 0x4c, 0xff, 0x9f}};
static const GUID kRounder = {0x5473c375, 0x38ed, 0x4631, {0xb8, 0x0c, 0xef, 0x34, 0xfc, 0x48, 0xb7, 0xf5}}, kRounderOption = {0x3b088433, 0x646f, 0x4efe, {0x8d, 0x48, 0x66, 0xeb, 0x2e, 0x49, 0xe7, 0x36}};
static const GUID kZero = {0xfd1cdd31, 0x0a3c, 0x49c4, {0xa6, 0x42, 0x96, 0xa1, 0x56, 0x4f, 0x4f, 0x30}}, kDigits = {0x1d4dfcdd, 0x2d43, 0x4ee8, {0xbb, 0xf1, 0xc1, 0xb2, 0x6a, 0x71, 0x1a, 0x58}};
static const GUID kDigitsRounder = {0xf5941bca, 0x6646, 0x4913, {0x8c, 0x76, 0x1b, 0x19, 0x1f, 0xf9, 0x4d, 0xfd}}, kStepRounder = {0x70a64ff8, 0x66ab, 0x4155, {0x9d, 0xa1, 0x73, 0x9e, 0x46, 0x76, 0x45, 0x43}};
static const GUID kCurrency = {0x11730ca5, 0x4b00, 0x41b2, {0xb3, 0x32, 0x73, 0xb1, 0x2a, 0x49, 0x7d, 0x54}}, kCurrency2 = {0x072c2f1d, 0xe7ba, 0x4197, {0x92, 0x0e, 0x24, 0x7c, 0x92, 0xf7, 0xde, 0xa6}};
static const GUID kTranslator = {0x28f5bc2c, 0x8c23, 0x4234, {0xad, 0x2e, 0xfa, 0x5a, 0x3a, 0x42, 0x6e, 0x9b}};
static const GUID kDecimalFactory = {0x0d018c9a, 0xe393, 0x46b8, {0xb8, 0x30, 0x7a, 0x69, 0xc8, 0xf8, 0x9f, 0xbb}}, kPercentFactory = {0xb7828aef, 0xfed4, 0x4018, {0xa6, 0xe2, 0xe0, 0x99, 0x61, 0xe0, 0x37, 0x65}};
static const GUID kPermilleFactory = {0x2b37b4ac, 0xe638, 0x4ed5, {0xa9, 0x98, 0x62, 0xf6, 0xb0, 0x6a, 0x49, 0xae}};
static const GUID kCurrencyFactory = {0x86c7537e, 0xb938, 0x4aa2, {0x84, 0xb0, 0x2c, 0x33, 0xdc, 0x5b, 0x14, 0x50}}, kTranslatorFactory = {0x9630c8da, 0x36ef, 0x4d88, {0xa8, 0x5c, 0x6f, 0x0d, 0x98, 0xd6, 0x20, 0xa6}};
static const GUID kIterable = {0xe2fcc7c1, 0x3bfc, 0x5a0b, {0xb2, 0xb0, 0x72, 0xe7, 0x69, 0xd1, 0xcb, 0x7e}}, kIterator = {0x8c304ebb, 0x6615, 0x50a4, {0x88, 0x29, 0x87, 0x9e, 0xcd, 0x44, 0x32, 0x36}};
static const GUID kAgile = {0x94ea2b94, 0xe9cc, 0x49e0, {0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}}, kMarshal = {3, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, kWeak = {0x38, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};

static HSTRING str(const wchar_t *s) { HSTRING h = 0; WindowsCreateString(s, (UINT32)wcslen(s), &h); return h; }
// 字：平常的字照打，别的写成 \u 号
static const char *say(HSTRING h) { static char b[8][400]; static int n; char *o = b[n = (n + 1) & 7], *p = o; UINT32 l = 0; const wchar_t *s = WindowsGetStringRawBuffer(h, &l); *p++ = '"'; for (UINT32 i = 0; i < l && p < o + 380; i++) p += s[i] >= 32 && s[i] < 127 ? sprintf(p, "%c", s[i]) : sprintf(p, "\\u%04x", s[i]); *p++ = '"'; *p = 0; return o; }

// 一串语言名
struct Langs {
    void **table; LONG refs; const wchar_t *names[4]; int count, at; bool walk;
    static HRESULT STDMETHODCALLTYPE qi(Langs *t, REFIID i, void **o) { if (i == IID_IUnknown || i == kInspectable || i == kAgile || i == (t->walk ? kIterator : kIterable)) { *o = t; t->refs++; return S_OK; } *o = 0; return E_NOINTERFACE; }
    static ULONG STDMETHODCALLTYPE add(Langs *t) { return ++t->refs; }
    static ULONG STDMETHODCALLTYPE rel(Langs *t) { return --t->refs; }
    static HRESULT STDMETHODCALLTYPE none(Langs *) { return E_NOTIMPL; }
    static HRESULT STDMETHODCALLTYPE first(Langs *t, void **o);
    static HRESULT STDMETHODCALLTYPE current(Langs *t, HSTRING *o) { if (t->at >= t->count) return E_BOUNDS; *o = str(t->names[t->at]); return S_OK; }
    static HRESULT STDMETHODCALLTYPE has(Langs *t, boolean *o) { *o = t->at < t->count; return S_OK; }
    static HRESULT STDMETHODCALLTYPE next(Langs *t, boolean *o) { if (t->at < t->count) t->at++; *o = t->at < t->count; return S_OK; }
    static HRESULT STDMETHODCALLTYPE many(Langs *t, UINT32 n, HSTRING *o, UINT32 *got) { *got = 0; while (*got < n && t->at < t->count) o[(*got)++] = str(t->names[t->at++]); return S_OK; }
};
static void *listTable[] = {(void *)Langs::qi, (void *)Langs::add, (void *)Langs::rel, (void *)Langs::none, (void *)Langs::none, (void *)Langs::none, (void *)Langs::first};
static void *walkTable[] = {(void *)Langs::qi, (void *)Langs::add, (void *)Langs::rel, (void *)Langs::none, (void *)Langs::none, (void *)Langs::none, (void *)Langs::current, (void *)Langs::has, (void *)Langs::next, (void *)Langs::many};
HRESULT STDMETHODCALLTYPE Langs::first(Langs *t, void **o) { Langs *n = (Langs *)calloc(1, sizeof *n); *n = *t; n->table = walkTable; n->walk = true; n->at = 0; n->refs = 1; *o = n; return S_OK; }
static Langs *list(std::initializer_list<const wchar_t *> names) { Langs *l = (Langs *)calloc(1, sizeof *l); l->table = listTable; l->refs = 1; for (auto n : names) l->names[l->count++] = n; return l; }

static void *factory(const wchar_t *name, const GUID &iid) { wchar_t full[128]; wcscpy(full, NF); wcscat(full, name); HSTRING h = str(full); void *f = 0; HRESULT hr = RoGetActivationFactory(h, iid, &f); if (hr) printf("%ls: no factory %08lx\n", name, hr); return hr ? 0 : f; }
static void *plain(const wchar_t *name) { void *f = factory(name, kActivation), *o = 0; if (!f) return 0; HRESULT hr = SLOT(f, 6, void **)(f, &o); if (hr) printf("%ls: not made %08lx\n", name, hr); return hr ? 0 : o; }
static void *as(void *o, const GUID &iid) { void *r = 0; return o && !((IUnknown *)o)->QueryInterface(iid, &r) ? r : 0; }
static void *made(const wchar_t *name, Langs *l, const wchar_t *region, HRESULT *why = 0)
{
    void *f = factory(name, !wcscmp(name, L"PercentFormatter") ? kPercentFactory : !wcscmp(name, L"PermilleFormatter") ? kPermilleFactory : kDecimalFactory), *o = 0; if (!f) return 0;
    HRESULT hr = SLOT(f, 6, void *, HSTRING, void **)(f, l, region ? str(region) : 0, &o); if (why) *why = hr; return hr ? 0 : o;
}
static void *money(const wchar_t *code, Langs *l, const wchar_t *region, HRESULT *why = 0)
{
    void *f = factory(L"CurrencyFormatter", kCurrencyFactory), *o = 0; if (!f) return 0; HSTRING h = str(code);
    HRESULT hr = l ? SLOT(f, 7, HSTRING, void *, HSTRING, void **)(f, h, l, region ? str(region) : 0, &o) : SLOT(f, 6, HSTRING, void **)(f, h, &o); if (why) *why = hr; return hr ? 0 : o;
}
static void number(void *o, double v) { void *f = as(o, kFormatter); HSTRING h = 0; HRESULT hr = SLOT(f, 8, double, HSTRING *)(f, v, &h); if (hr) printf(" %08lx", hr); else printf(" %s", say(h)); }
static void whole(void *o, INT64 v) { void *f = as(o, kFormatter); HSTRING h = 0; HRESULT hr = SLOT(f, 6, INT64, HSTRING *)(f, v, &h); if (hr) printf(" %08lx", hr); else printf(" %s", say(h)); }
static HRESULT setInt(void *o, int digits, int fraction, int grouped, int point) { void *p = as(o, kOptions); HRESULT hr = S_OK, r; if (digits >= -1 && (r = SLOT(p, 9, INT32)(p, digits))) hr = r; if (fraction >= -1 && (r = SLOT(p, 11, INT32)(p, fraction))) hr = r; if (grouped >= 0 && (r = SLOT(p, 13, boolean)(p, (boolean)grouped))) hr = r; if (point >= 0 && (r = SLOT(p, 15, boolean)(p, (boolean)point))) hr = r; return hr; }
static void options(void *o)
{
    void *p = as(o, kOptions), *v = 0; if (!p) { printf("  no options\n"); return; } HSTRING r = 0, n = 0, l = 0, g = 0; INT32 i = -9, f = -9; boolean a = 9, b = 9; UINT32 c = 0;
    SLOT(p, 7, HSTRING *)(p, &r); SLOT(p, 8, INT32 *)(p, &i); SLOT(p, 10, INT32 *)(p, &f); SLOT(p, 12, boolean *)(p, &a); SLOT(p, 14, boolean *)(p, &b); SLOT(p, 16, HSTRING *)(p, &n); SLOT(p, 18, HSTRING *)(p, &l); SLOT(p, 19, HSTRING *)(p, &g);
    printf("  region %s digits %d.%d grouped %d point %d numerals %s resolved %s %s languages", say(r), (int)i, (int)f, a, b, say(n), say(l), say(g));
    HRESULT hr = SLOT(p, 6, void **)(p, &v); if (hr || !v) printf(" %08lx", hr); else { SLOT(v, 7, UINT32 *)(v, &c); for (UINT32 k = 0; k < c && k < 6; k++) { HSTRING h = 0; SLOT(v, 6, UINT32, HSTRING *)(v, k, &h); printf(" %s", say(h)); } } printf("\n");
    void *z = as(o, kZero), *d = as(o, kDigits), *q = as(o, kRounderOption), *w = 0; boolean s = 9; INT32 sd = -9; if (z) SLOT(z, 6, boolean *)(z, &s); if (d) SLOT(d, 6, INT32 *)(d, &sd); if (q) hr = SLOT(q, 6, void **)(q, &w); printf("  zero signed %d significant %d rounder %s %08lx\n", s, (int)sd, w ? "some" : "none", q ? hr : 1);
}
static void *parse(void *o) { return as(o, kParser); }
static void read(void *o, const wchar_t *s)
{
    void *p = parse(o); HSTRING h = str(s); void *a = (void *)1, *b = (void *)1, *c = (void *)1; HRESULT x = SLOT(p, 6, HSTRING, void **)(p, h, &a), y = SLOT(p, 7, HSTRING, void **)(p, h, &b), z = SLOT(p, 8, HSTRING, void **)(p, h, &c);
    printf("  %s:", say(h)); INT64 i = 0; UINT64 u = 0; double d = 0;
    if (x) printf(" %08lx", x); else if (a) { SLOT(a, 6, INT64 *)(a, &i); printf(" %lld", i); } else printf(" none");
    if (y) printf(" %08lx", y); else if (b) { SLOT(b, 6, UINT64 *)(b, &u); printf(" %llu", u); } else printf(" none");
    if (z) printf(" %08lx", z); else if (c) { SLOT(c, 6, double *)(c, &d); printf(" %.17g", d); } else printf(" none"); printf("\n");
}

static void who()
{
    static const struct { const char *n; const GUID *g; } all[] = {{"formatter", &kFormatter}, {"formatter2", &kFormatter2}, {"options", &kOptions}, {"parser", &kParser}, {"rounder", &kRounder}, {"rounder option", &kRounderOption}, {"zero", &kZero}, {"significant", &kDigits}, {"digits rounder", &kDigitsRounder}, {"step rounder", &kStepRounder}, {"currency", &kCurrency}, {"currency2", &kCurrency2}, {"translator", &kTranslator}, {"agile", &kAgile}, {"marshal", &kMarshal}, {"weak", &kWeak}};
    for (auto n : {L"DecimalFormatter", L"PercentFormatter", L"PermilleFormatter", L"CurrencyFormatter", L"NumeralSystemTranslator", L"SignificantDigitsNumberRounder", L"IncrementNumberRounder"})
    {
        void *o = plain(n); if (!o && !wcscmp(n, L"CurrencyFormatter")) o = money(L"USD", 0, 0); if (!o) continue; HSTRING h = 0; TrustLevel t = (TrustLevel)9; SLOT(o, 4, HSTRING *)(o, &h); SLOT(o, 5, TrustLevel *)(o, &t); printf("%ls: %s trust %d:", n, say(h), t);
        for (auto &i : all) if (void *q = as(o, *i.g)) { printf(" %s,", i.n); ((IUnknown *)q)->Release(); } printf("\n"); if (as(o, kOptions)) options(o);
    }
    void *r = plain(L"SignificantDigitsNumberRounder"), *p = as(r, kDigitsRounder); int a = -1; UINT32 d = 99; if (p) { SLOT(p, 6, int *)(p, &a); SLOT(p, 8, UINT32 *)(p, &d); printf("digits rounder starts %d %u\n", a, d); for (UINT32 v : {0u, 1u, 15u, 100u, 0xffffffffu}) printf(" digits %u: %08lx", v, SLOT(p, 9, UINT32)(p, v)); for (int v : {-1, 0, 1, 10, 11}) printf(" way %d: %08lx", v, SLOT(p, 7, int)(p, v)); printf("\n"); }
    r = plain(L"IncrementNumberRounder"), p = as(r, kStepRounder); double s = -1; a = -1; if (p) { SLOT(p, 6, int *)(p, &a); SLOT(p, 8, double *)(p, &s); printf("step rounder starts %d %g\n", a, s); for (double v : {0., -1., 1., .1, .25, .3, 1.5, 3., 1e-10, 1e-11, 1e300, (double)INFINITY, (double)NAN}) printf(" step %g: %08lx", v, SLOT(p, 9, double)(p, v)); for (int v : {-1, 0, 1, 10, 11}) printf(" way %d: %08lx", v, SLOT(p, 7, int)(p, v)); printf("\n"); }
}
static void made_with()
{
    struct { const char *n; Langs *l; const wchar_t *r; } ways[] = {{"nothing", 0, L"US"}, {"empty list", list({}), L"US"}, {"en-US", list({L"en-US"}), L"US"}, {"en-US, no region", list({L"en-US"}), 0}, {"en-US, XX", list({L"en-US"}), L"XX"}, {"en-US, ZZ", list({L"en-US"}), L"ZZ"}, {"en-US, USA", list({L"en-US"}), L"USA"}, {"en-US, 840", list({L"en-US"}), L"840"}, {"en-US, us", list({L"en-US"}), L"us"}, {"en-US, nonsense", list({L"en-US"}), L"nonsense"},
        {"en", list({L"en"}), L"DE"}, {"de, US", list({L"de"}), L"US"}, {"de-CH", list({L"de-CH"}), L"CH"}, {"xx", list({L"xx"}), L"US"}, {"xx, fr-FR", list({L"xx", L"fr-FR"}), L"FR"}, {"not a tag", list({L"not a tag"}), L"US"}, {"empty name", list({L""}), L"US"}, {"zh-CN", list({L"zh-CN"}), L"CN"}, {"zh-Hans-CN", list({L"zh-Hans-CN", L"en-US"}), L"CN"}, {"ar-SA", list({L"ar-SA"}), L"SA"}, {"hi-IN", list({L"hi-IN"}), L"IN"}, {"en-US-u-nu-arab", list({L"en-US-u-nu-arab"}), L"US"}, {"EN-us", list({L"EN-us"}), L"US"}};
    for (auto &w : ways) { HRESULT hr = 0; void *o = made(L"DecimalFormatter", w.l, w.r, &hr); printf("%s: %08lx\n", w.n, hr); if (o) options(o); }
    for (auto c : {L"USD", L"usd", L"EUR", L"JPY", L"XXX", L"ZZZ", L"US", L"", L"DOLLAR"}) { HRESULT hr = 0; void *o = money(c, list({L"en-US"}), L"US", &hr); printf("money \"%ls\": %08lx\n", c, hr); if (o) { options(o); void *m = as(o, kCurrency), *m2 = as(o, kCurrency2); HSTRING h = 0; int mode = -1; SLOT(m, 6, HSTRING *)(m, &h); SLOT(m2, 6, int *)(m2, &mode); printf("  %s mode %d put %08lx mode 1 %08lx mode 2 %08lx\n", say(h), mode, SLOT(m, 7, HSTRING)(m, str(L"GBP")), SLOT(m2, 7, int)(m2, 1), SLOT(m2, 7, int)(m2, 2)); } }
}
static void format()
{
    static const wchar_t *langs[][2] = {{L"en-US", L"US"}, {L"de-DE", L"DE"}, {L"fr-FR", L"FR"}, {L"zh-CN", L"CN"}, {L"ja-JP", L"JP"}, {L"ru-RU", L"RU"}, {L"hi-IN", L"IN"}, {L"ar-SA", L"SA"}, {L"de-CH", L"CH"}, {L"es-ES", L"ES"}, {L"pl-PL", L"PL"}, {L"sv-SE", L"SE"}, {L"fa-IR", L"IR"}, {L"tr-TR", L"TR"}, {L"pt-BR", L"BR"}, {L"en-IN", L"IN"}, {L"ko-KR", L"KR"}, {L"he-IL", L"IL"}, {L"it-IT", L"IT"}, {L"en-US", L"DE"}};
    for (auto n : {L"DecimalFormatter", L"PercentFormatter", L"PermilleFormatter"}) for (auto &l : langs)
    {
        printf("%ls %ls %ls:", n, l[0], l[1]); void *o = made(n, list({l[0]}), l[1]); if (!o) { printf(" none\n"); continue; } for (double v : {0., -0., 1234.5, -1234567.891, .005}) number(o, v); setInt(o, -9, -9, 1, -9); for (double v : {1234.5, -1234567.891, 123.}) number(o, v); whole(o, -1234567); printf("\n");
    }
    void *o = made(L"DecimalFormatter", list({L"en-US"}), L"US");
    for (double v : {(double)NAN, (double)-NAN, (double)INFINITY, (double)-INFINITY, 1e15, 1e16, 1e20, 1.7976931348623157e308, 5e-324, 1e-7, .1, .3, 1. / 3, 2. / 3, 123456789012345678., 0.30000000000000004, 100., 1.005, 2.675, 9007199254740993., 1e21, 4.35, .000123456789012345678}) number(o, v); printf("\n");
    for (INT64 v : {(INT64)0, (INT64)-1, INT64_MAX, INT64_MIN}) whole(o, v); { void *f = as(o, kFormatter); HSTRING h = 0; SLOT(f, 7, UINT64, HSTRING *)(f, UINT64_MAX, &h); printf(" %s\n", say(h)); }
    for (int digits : {0, 1, 3, 20}) for (int fraction : {0, 1, 2, 5, 20}) { o = made(L"DecimalFormatter", list({L"en-US"}), L"US"); HRESULT hr = setInt(o, digits, fraction, 1, -9); printf("%d.%d %08lx:", digits, fraction, hr); for (double v : {0., .5, 1234.5678, -.004, 12345678.}) number(o, v); whole(o, 7); printf("\n"); }
    for (int bad : {-1, 100, 1000, 0x7fffffff}) { o = made(L"DecimalFormatter", list({L"en-US"}), L"US"); void *p = as(o, kOptions), *d = as(o, kDigits); printf("bad %d: %08lx %08lx %08lx\n", bad, SLOT(p, 9, INT32)(p, bad), SLOT(p, 11, INT32)(p, bad), SLOT(d, 7, INT32)(d, bad)); }
    for (int point : {0, 1}) for (int zero : {0, 1}) for (int sig : {0, 1, 3, 10}) { o = made(L"DecimalFormatter", list({L"en-US"}), L"US"); setInt(o, 1, 0, 0, point); void *z = as(o, kZero), *d = as(o, kDigits); SLOT(z, 7, boolean)(z, (boolean)zero); SLOT(d, 7, INT32)(d, sig); printf("point %d zero %d significant %d:", point, zero, sig); for (double v : {0., -0., 5., -.4, 1234.5, .00012345}) number(o, v); whole(o, 0); printf("\n"); }
    for (int digits : {0, 1, 5}) for (int fraction : {0, 2, 6}) for (int sig : {0, 2, 8}) { o = made(L"DecimalFormatter", list({L"en-US"}), L"US"); setInt(o, digits, fraction, 0, 0); void *d = as(o, kDigits); SLOT(d, 7, INT32)(d, sig); printf("mix %d.%d significant %d:", digits, fraction, sig); for (double v : {0., .07, 3.14159, 1500., 12345.678}) number(o, v); whole(o, 12); printf("\n"); }
}
static void moneys()
{
    static const wchar_t *langs[][2] = {{L"en-US", L"US"}, {L"de-DE", L"DE"}, {L"fr-FR", L"FR"}, {L"zh-CN", L"CN"}, {L"ja-JP", L"JP"}, {L"hi-IN", L"IN"}, {L"ar-SA", L"SA"}, {L"de-CH", L"CH"}, {L"en-GB", L"GB"}, {L"pt-BR", L"BR"}, {L"ru-RU", L"RU"}, {L"sv-SE", L"SE"}};
    for (auto &l : langs) for (auto c : {L"USD", L"EUR", L"JPY", L"CNY", L"GBP", L"INR", L"KWD", L"CHF", L"RUB", L"SAR"}) { void *o = money(c, list({l[0]}), l[1]); printf("%ls %ls:", l[0], c); if (!o) { printf(" none\n"); continue; } number(o, 1234567.891); number(o, -5.5); number(o, 0.); void *m = as(o, kCurrency2); SLOT(m, 7, int)(m, 1); setInt(o, -9, -9, 1, -9); number(o, 1234567.891); number(o, -5.5); printf("\n"); }
    static const wchar_t *codes = L"AED ALL AMD ARS AUD AZN BAM BDT BGN BHD BIF BND BOB BRL BYN CAD CLF CLP COP CRC CZK DJF DKK DZD EGP ETB GEL GNF HKD HRK HUF IDR ILS IQD IRR ISK JOD KES KHR KMF KRW KZT LAK LBP LKR LYD MAD MKD MNT MOP MXN MYR NGN NOK NPR NZD OMR PEN PHP PKR PLN PYG QAR RON RSD RWF SEK SGD SYP THB TND TRY TWD UAH UGX UYU UZS VND VUV XAF XOF XPF YER ZAR";
    for (const wchar_t *c = codes; *c; c += c[3] ? 4 : 3) { wchar_t code[4] = {c[0], c[1], c[2], 0}; void *o = money(code, list({L"en-US"}), L"US"); printf("%ls", code); if (!o) { printf(" none\n"); continue; } number(o, 1.5); void *m = as(o, kCurrency2); SLOT(m, 8, int)(m, 8); number(o, 1234.5678); options(o); }
}
static void texts()
{
    static const wchar_t *us[] = {L"", L" ", L"1", L"+1", L"-1", L"- 1", L"1-", L"(1)", L" 1 ", L"1.", L".5", L"-.5", L"1,234", L"1,234.5", L"12,34", L"1,2,3", L",1", L"1,", L"1.2.3", L"1e3", L"1E+3", L"0x10", L"abc", L"1a", L"a1", L"1 2", L"1 234", L"00012", L"1234567890123456789", L"9223372036854775807", L"9223372036854775808", L"18446744073709551615", L"18446744073709551616", L"-9223372036854775808", L"0.1", L"0.30000000000000004", L"123456789012345678901234567890", L"NaN", L"\x221e", L"-\x221e", L"Infinity", L"$1", L"1%", L"\x661\x662", L"\xff11\xff12", L"\x2212" L"5", L"1.50", L"-0", L"1\x00a0" L"234", L"\x200e" L"5"};
    for (int grouped : {0, 1}) { void *o = made(L"DecimalFormatter", list({L"en-US"}), L"US"); setInt(o, -9, -9, grouped, -9); printf("en-US grouped %d\n", grouped); for (auto s : us) read(o, s); }
    struct { const wchar_t *k, *l, *r; std::initializer_list<const wchar_t *> s; } others[] = {{L"DecimalFormatter", L"de-DE", L"DE", {L"1,5", L"1.234,5", L"1.5", L"1234"}}, {L"DecimalFormatter", L"fr-FR", L"FR", {L"1,5", L"1 234,5", L"1\x202f" L"234,5", L"1\x00a0" L"234,5"}}, {L"DecimalFormatter", L"ar-SA", L"SA", {L"1.5", L"\x661\x66b\x665", L"12"}}, {L"DecimalFormatter", L"hi-IN", L"IN", {L"12,34,567", L"\x967\x968"}}, {L"PercentFormatter", L"en-US", L"US", {L"50%", L"50", L"50 %", L"%50", L"12.5%", L"-5%", L"50\x2030"}}, {L"PermilleFormatter", L"en-US", L"US", {L"50\x2030", L"50%", L"50"}}};
    for (auto &t : others) { void *o = made(t.k, list({t.l}), t.r); printf("%ls %ls\n", t.k, t.l); if (o) { setInt(o, -9, -9, 1, -9); for (auto s : t.s) read(o, s); } }
    void *o = money(L"USD", list({L"en-US"}), L"US"); printf("money\n"); setInt(o, -9, -9, 1, -9); for (auto s : {L"$1.50", L"1.50", L"-$1.50", L"($1.50)", L"$-1.50", L"$ 1", L"1$", L"USD 1", L"USD1.50", L"\x20ac" L"1", L"$1,234.50"}) read(o, s);
}
static void rounding()
{
    static const double vs[] = {2.5, -2.5, 3.5, 2.4, -2.6, 0., -0., .125, 1234.5678, 1e15, 1.005, NAN, INFINITY}; void *none = 0;
    for (int way = 0; way <= 10; way++) for (double step : {1., .5, .1, 5.}) { void *r = plain(L"IncrementNumberRounder"), *s = as(r, kStepRounder), *q = as(r, kRounder); HRESULT a = SLOT(s, 7, int)(s, way), b = SLOT(s, 9, double)(s, step); printf("way %d step %g %08lx %08lx:", way, step, a, b); for (double v : vs) { double o = -9; HRESULT hr = SLOT(q, 11, double, double *)(q, v, &o); if (hr) printf(" %08lx", hr); else printf(o != o ? " nan" : " %.17g", o); } float f = -9; INT32 i = -9; UINT32 u = 9; INT64 l = -9; UINT64 m = 9; SLOT(q, 10, float, float *)(q, 2.55f, &f); SLOT(q, 6, INT32, INT32 *)(q, -7, &i); SLOT(q, 7, UINT32, UINT32 *)(q, 7, &u); SLOT(q, 8, INT64, INT64 *)(q, -1234567, &l); SLOT(q, 9, UINT64, UINT64 *)(q, 1234568, &m); printf(" | %.9g %d %u %lld %llu\n", f, (int)i, (unsigned)u, l, m); }
    for (int way = 1; way <= 10; way++) for (UINT32 n : {1u, 3u, 0u}) { void *r = plain(L"SignificantDigitsNumberRounder"), *s = as(r, kDigitsRounder), *q = as(r, kRounder); HRESULT a = SLOT(s, 7, int)(s, way), b = SLOT(s, 9, UINT32)(s, n); printf("way %d digits %u %08lx %08lx:", way, n, a, b); for (double v : vs) { double o = -9; HRESULT hr = SLOT(q, 11, double, double *)(q, v, &o); if (hr) printf(" %08lx", hr); else printf(o != o ? " nan" : " %.17g", o); } INT32 i = -9; INT64 l = -9; UINT64 m = 9; HRESULT h1 = SLOT(q, 6, INT32, INT32 *)(q, INT_MAX, &i), h2 = SLOT(q, 8, INT64, INT64 *)(q, -1234567, &l), h3 = SLOT(q, 9, UINT64, UINT64 *)(q, UINT64_MAX, &m); printf(" | %08lx %d %08lx %lld %08lx %llu\n", h1, (int)i, h2, l, h3, m); }
    void *o = made(L"DecimalFormatter", list({L"en-US"}), L"US"), *p = as(o, kRounderOption), *r = plain(L"IncrementNumberRounder"), *s = as(r, kStepRounder), *back = 0; SLOT(s, 9, double)(s, .25); printf("put %08lx", SLOT(p, 7, void *)(p, as(r, kRounder))); SLOT(p, 6, void **)(p, &back); printf(" same %d:", back == as(r, kRounder)); for (double v : {1.3, 1.1, 2.875, -1.1}) number(o, v); whole(o, 3); printf(" off %08lx:", SLOT(p, 7, void *)(p, none)); number(o, 1.3); printf("\n");
}
static void digits()
{
    static const wchar_t *names[] = {L"Arab", L"ArabExt", L"Bali", L"Beng", L"Cham", L"Deva", L"FullWide", L"Gujr", L"Guru", L"HaniDec", L"Java", L"Kali", L"Khmr", L"Knda", L"Lana", L"LanaTham", L"Laoo", L"Latn", L"Lepc", L"Limb", L"Mlym", L"Mong", L"Mtei", L"Mymr", L"MymrShan", L"Nkoo", L"Olck", L"Orya", L"Saur", L"Sund", L"Talu", L"TamlDec", L"Telu", L"Thai", L"Tibt", L"Vaii", L"ZmthBold", L"latn", L"LATN", L"arab", L"Hant", L"Brah", L"", L"nope"};
    for (auto n : names) { void *t = plain(L"NumeralSystemTranslator"), *p = as(t, kTranslator); HRESULT hr = SLOT(p, 9, HSTRING)(p, str(n)); HSTRING got = 0, h = 0; SLOT(p, 8, HSTRING *)(p, &got); HRESULT h2 = SLOT(p, 10, HSTRING, HSTRING *)(p, str(L"0123456789 1,234.5% x-7 \x2030 a.b 1. .5"), &h); void *o = made(L"DecimalFormatter", list({L"en-US"}), L"US"), *q = as(o, kOptions); HRESULT h3 = SLOT(q, 17, HSTRING)(q, str(n)); setInt(o, -9, -9, 1, -9); printf("\"%ls\": %08lx %s %08lx %s / %08lx", n, hr, say(got), h2, say(h), h3); number(o, -1234.5); printf("\n"); }
    void *f = factory(L"NumeralSystemTranslator", kTranslatorFactory); if (f) for (auto l : {L"en-US", L"ar-SA", L"hi-IN", L"fa-IR", L"th-TH", L"zh-CN", L"xx"}) { void *t = 0; HRESULT hr = SLOT(f, 6, void *, void **)(f, list({l}), &t); printf("%ls: %08lx", l, hr); if (t) { HSTRING a = 0, b = 0, h = 0; SLOT(t, 7, HSTRING *)(t, &a); SLOT(t, 8, HSTRING *)(t, &b); SLOT(t, 10, HSTRING, HSTRING *)(t, str(L"12.5%"), &h); printf(" %s %s %s", say(a), say(b), say(h)); } printf("\n"); }
}
static BOOL CALLBACK each(LPWSTR name, DWORD flags, LPARAM p) { void *o = *name ? made(L"DecimalFormatter", list({name}), L"US") : 0; if (!o) return 1; void *q = as(o, kOptions); HSTRING l = 0, n = 0; SLOT(q, 18, HSTRING *)(q, &l); SLOT(q, 16, HSTRING *)(q, &n); UINT32 c; const wchar_t *g = WindowsGetStringRawBuffer(l, &c), *m = WindowsGetStringRawBuffer(n, &c); if (wcscmp(g, name) || wcscmp(m, L"Latn")) printf("%ls>%ls %ls\n", name, g, m); return 1; }
static void every()
{
    EnumSystemLocalesEx(each, LOCALE_WINDOWS, 0, 0); void *o = made(L"DecimalFormatter", list({L"en-US"}), L"US"), *q = as(o, kOptions);
    for (auto n : {L"MathBold", L"MathDbl", L"MathMono", L"MathSanb", L"MathSans", L"ZmthBold", L"ZmthDbl", L"ZmthMono", L"ZmthSanb", L"ZmthSans", L"Cakm", L"Osma", L"Sora", L"Shrd", L"Takr", L"Mroo", L"Hmng", L"Wara", L"Sind", L"Roman", L"Taml", L"Hans", L"Jpan", L"Ahom", L"Tirh", L"Newa", L"Modi", L"Bhks", L"Gonm", L"Gong", L"Adlm", L"Rohg", L"Diak", L"Hmnp", L"Wcho", L"Segment"}) { HRESULT hr = SLOT(q, 17, HSTRING)(q, str(n)); HSTRING h = 0; SLOT(q, 16, HSTRING *)(q, &h); printf("%ls %08lx %s", n, hr, say(h)); if (!hr) number(o, 1234.5); printf("\n"); }
    static const wchar_t *codes[] = {L"USD", L"EUR", L"JPY", L"CNY", L"GBP", L"CAD", L"AUD", L"MXN", L"HKD", L"TWD", L"SGD", L"KRW", L"BRL", L"SEK", L"NOK", L"DKK", L"PLN", L"TRY", L"EGP", L"ILS"};
    for (auto l : {L"en-CA", L"en-AU", L"fr-CA", L"es-MX", L"zh-TW", L"zh-HK", L"en-SG", L"ko-KR", L"nb-NO", L"da-DK", L"pl-PL", L"tr-TR", L"ar-EG", L"he-IL", L"ja-JP", L"zh-CN"}) { printf("%ls:", l); for (auto c : codes) { void *m = money(c, list({l}), L"US"); if (m) number(m, 1.); } printf("\n"); }
    o = plain(L"NumeralSystemTranslator"); q = as(o, kTranslator); SLOT(q, 9, HSTRING)(q, str(L"Arab"));
    for (auto t : {L"%", L"a%", L"5%", L"5 %", L"%5", L",", L"1,", L",1", L"1,a", L"a,1", L".", L"1.", L".1", L"a.1", L"1.a", L"1,,2", L"1..2", L"-1", L"1 2", L"\x661.\x662", L"$1,2"}) { HSTRING h = 0; SLOT(q, 10, HSTRING, HSTRING *)(q, str(t), &h); printf("%s -> %s\n", say(str(t)), say(h)); }
}
static void more()
{
    for (auto l : {L"en-US", L"xx", L"xx-YY", L"fa-AF", L"zh-Hans-CN", L"zh-CN", L"en-XX", L"tzm-Arab", L"kok-IN", L"qps-ploc", L"zh-Hans", L"en"}) { DWORD n = 99; int c = GetLocaleInfoEx(l, 0x2000007d, (WCHAR *)&n, 2); printf("%ls made up %d %lu\n", l, c, c ? n : 0); }
    void *o = made(L"PercentFormatter", list({L"en-US"}), L"US"), *p = as(o, kRounderOption), *r = plain(L"IncrementNumberRounder"), *s = as(r, kStepRounder);
    for (double step : {1., .1, .01}) { SLOT(s, 9, double)(s, step); SLOT(p, 7, void *)(p, as(r, kRounder)); printf("percent step %g:", step); for (double v : {.12345, .5, 1.6, .005}) number(o, v); whole(o, 3); printf("\n"); }
    o = made(L"DecimalFormatter", list({L"en-US"}), L"US"); printf("decimal\n"); for (auto t : {L"1.00", L"1.0", L"100.000", L"1234,567", L"1,234567", L"1,234,567", L"0,123", L"1,.5", L"1,234,.5", L"1,234,", L"1,,", L".", L",", L"-", L"-.", L"-1.", L"--1", L"\x661\x66b\x665", L"\x661\x66c\x662\x663\x664", L"1.5,", L"1.234,5", L"nan", L"-NaN", L"\x4e00\x4e8c", L"\xd835\xdfcf", L"1\x0662", L"1.\x0662", L"0000000000000000000000000000001", L"0.00000000000000000000000000000001"}) read(o, t);
    o = made(L"PercentFormatter", list({L"en-US"}), L"US"); printf("percent\n"); for (auto t : {L"100%", L"250%", L"200.00%", L"-300%", L"100.5%", L"0%", L"NaN%", L"NaN", L"\x221e%", L"5\x066a", L"1,234%"}) read(o, t);
    o = made(L"PercentFormatter", list({L"de-DE"}), L"DE"); printf("percent de-DE\n"); for (auto t : {L"50\xa0%", L"50 %", L"50%", L"-50\xa0%"}) read(o, t);
    o = made(L"PercentFormatter", list({L"ar-SA"}), L"SA"); printf("percent ar-SA\n"); for (auto t : {L"50\xa0\x066a", L"50\xa0%", L"50%", L"50\x066a"}) read(o, t);
    static const wchar_t *codes[] = {L"USD", L"JPY", L"CNY", L"GBP", L"CAD", L"AUD", L"MXN", L"HKD", L"TWD", L"SGD", L"KRW", L"BRL", L"SEK", L"NOK", L"DKK", L"EGP", L"CHF", L"KWD", L"SAR", L"XAF", L"LBP", L"NZD", L"COP", L"PHP", L"CZK", L"HUF", L"ISK", L"RON", L"SYP", L"IDR", L"VND", L"THB", L"ZAR", L"INR", L"PKR"};
    static const struct { const wchar_t *l, *r; } where[] = {{L"en-US", L"DE"}, {L"en-US", L"CA"}, {L"en-US", L"GB"}, {L"en-US", L"EG"}, {L"en-US", L"SE"}, {L"en-US", L"XX"}, {L"de-DE", L"DE"}, {L"fr-FR", L"FR"}, {L"es-ES", L"ES"}, {L"it-IT", L"IT"}, {L"nl-NL", L"NL"}, {L"sv-SE", L"SE"}, {L"fi-FI", L"FI"}, {L"pt-BR", L"BR"}, {L"pt-PT", L"PT"}, {L"ru-RU", L"RU"}, {L"uk-UA", L"UA"}, {L"cs-CZ", L"CZ"}, {L"hu-HU", L"HU"}, {L"ro-RO", L"RO"}, {L"el-GR", L"GR"}, {L"th-TH", L"TH"}, {L"vi-VN", L"VN"}, {L"id-ID", L"ID"}, {L"hi-IN", L"IN"}, {L"en-GB", L"GB"}, {L"en-IN", L"IN"}, {L"en-NZ", L"NZ"}, {L"en-CA", L"CA"}, {L"fr-CA", L"CA"}, {L"fr-CH", L"CH"}, {L"de-AT", L"AT"}, {L"es-MX", L"MX"}, {L"zh-CN", L"CN"}, {L"zh-TW", L"TW"}, {L"zh-HK", L"HK"}, {L"ja-JP", L"JP"}, {L"ko-KR", L"KR"}, {L"ar-SA", L"SA"}, {L"ar-EG", L"EG"}, {L"fa-IR", L"IR"}, {L"he-IL", L"IL"}, {L"ur-PK", L"PK"}, {L"bg-BG", L"BG"}, {L"da-DK", L"DK"}, {L"nb-NO", L"NO"}, {L"is-IS", L"IS"}, {L"ms-MY", L"MY"}, {L"ca-ES", L"ES"}};
    for (auto &w : where) { printf("%ls %ls:", w.l, w.r); for (auto c : codes) { void *m = money(c, list({w.l}), w.r); if (m) number(m, 1.); } printf("\n"); }
}
int main(int argc, char **argv)
{
    const char *w = argc > 1 ? argv[1] : "who"; setvbuf(stdout, 0, _IONBF, 0); RoInitialize(RO_INIT_MULTITHREADED);
    if (!strcmp(w, "who")) who(); else if (!strcmp(w, "made")) made_with(); else if (!strcmp(w, "format")) format(); else if (!strcmp(w, "money")) moneys(); else if (!strcmp(w, "texts")) texts(); else if (!strcmp(w, "round")) rounding(); else if (!strcmp(w, "digits")) digits(); else if (!strcmp(w, "every")) every(); else if (!strcmp(w, "more")) more();
    printf("done\n"); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
