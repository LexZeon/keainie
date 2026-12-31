// SPDX-License-Identifier: MIT
// 写日期、写时间的系统类（Windows.Globalization.DateTimeFormatting.DateTimeFormatter）：模板怎么认、变成什么花样、写成什么字。
// 接口都是公开的，格子照系统自己的元数据。时刻写死，时区一律用世界时；字母有方向的地方，记号原样打成 \u200e、\u200f。
#include <windows.h>
#include <roapi.h>
#include <winstring.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <limits.h>
#include <string.h>
#include <initializer_list>
#define SLOT(u, k, ...) ((HRESULT(STDMETHODCALLTYPE *)(void *, ##__VA_ARGS__))(*(void ***)(u))[k])
static const GUID kActivation = {0x00000035, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, kInspectable = {0xaf86e2e0, 0xb12d, 0x4c6a, {0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90}};
static const GUID kFactory = {0x83f58412, 0xe56b, 0x4c75, {0xa6, 0x6e, 0x0f, 0x63, 0xd5, 0x77, 0x58, 0xa6}}, kFactory2 = {0xb44b378c, 0xca7e, 0x4590, {0x9e, 0x72, 0xea, 0x2b, 0xec, 0x1a, 0x51, 0x15}};
static const GUID kCalendar = {0xca30221d, 0x86d9, 0x40fb, {0xa2, 0x6b, 0xd4, 0x4e, 0xb7, 0xcf, 0x08, 0xea}}, kZone = {0xbb3c25e5, 0x46cf, 0x4317, {0xa3, 0xf5, 0x02, 0x62, 0x1a, 0xd5, 0x44, 0x78}};
static const GUID kIds = {0x80653f68, 0x2cb2, 0x4c1f, {0xb5, 0x90, 0xf0, 0xf5, 0x2b, 0xf4, 0xfd, 0x1a}}, kIds2 = {0x7df4d488, 0x5fd0, 0x42a7, {0x95, 0xb5, 0x7d, 0x98, 0xd8, 0x23, 0x07, 0x5f}};
static const GUID kIds3 = {0x2c225423, 0x1fad, 0x40c0, {0x93, 0x34, 0xa8, 0xeb, 0x90, 0xdb, 0x04, 0xf5}}, kClocks = {0x523805bb, 0x12ec, 0x4f83, {0xbc, 0x31, 0xb1, 0xb4, 0x37, 0x6b, 0x08, 0x08}};
static const GUID kIterable = {0xe2fcc7c1, 0x3bfc, 0x5a0b, {0xb2, 0xb0, 0x72, 0xe7, 0x69, 0xd1, 0xcb, 0x7e}}, kIterator = {0x8c304ebb, 0x6615, 0x50a4, {0x88, 0x29, 0x87, 0x9e, 0xcd, 0x44, 0x32, 0x36}};
static const GUID kAgile = {0x94ea2b94, 0xe9cc, 0x49e0, {0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}}, kMarshal = {3, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, kWeak = {0x38, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};

static HSTRING str(const wchar_t *s) { HSTRING h = 0; WindowsCreateString(s, (UINT32)wcslen(s), &h); return h; }
// 字：平常的字照打，别的写成 \u 号
static const char *say(HSTRING h) { static char b[16][700]; static int n; char *o = b[n = (n + 1) & 15], *p = o; UINT32 l = 0; const wchar_t *s = WindowsGetStringRawBuffer(h, &l); *p++ = '"'; for (UINT32 i = 0; i < l && p < o + 680; i++) p += s[i] >= 32 && s[i] < 127 ? sprintf(p, "%c", s[i]) : sprintf(p, "\\u%04x", s[i]); *p++ = '"'; *p = 0; return o; }

// 一串语言名
struct Langs {
    void **table; LONG refs; const wchar_t *names[8]; int count, at; bool walk;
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

static void *factory(const wchar_t *name, const GUID &iid) { void *f = 0; HRESULT hr = RoGetActivationFactory(str(name), iid, &f); if (hr) printf("no factory %08lx\n", hr); return hr ? 0 : f; }
static void *as(void *o, const GUID &iid) { void *r = 0; return o && !((IUnknown *)o)->QueryInterface(iid, &r) ? r : 0; }
static INT64 at(int y, int m, int d, int h = 0, int mi = 0, int s = 0) { SYSTEMTIME t = {(WORD)y, (WORD)m, 0, (WORD)d, (WORD)h, (WORD)mi, (WORD)s, 0}; FILETIME f = {}; SystemTimeToFileTime(&t, &f); return ((INT64)f.dwHighDateTime << 32) + f.dwLowDateTime; }
#undef CLASS
#define CLASS L"Windows.Globalization.DateTimeFormatting.DateTimeFormatter"
static const GUID kMaker = {0xec8d8a53, 0x1a2e, 0x412d, {0x88, 0x15, 0x3b, 0x74, 0x5f, 0xb1, 0xa2, 0xa0}}, kStatics = {0xbfcde7c0, 0xdf4c, 0x4a2e, {0x90, 0x12, 0xf4, 0x7d, 0xaf, 0x3f, 0x12, 0x12}};
static const GUID kForm = {0x95eeca10, 0x73e0, 0x4e4b, {0xa1, 0x83, 0x3d, 0x6a, 0xd0, 0xba, 0x35, 0xec}}, kForm2 = {0x27c91a86, 0xbdaa, 0x4fd0, {0x9e, 0x36, 0x67, 0x1d, 0x5a, 0xa5, 0xee, 0x03}};
typedef const wchar_t *W;
static int num(void *c, int k) { INT32 v = -99999; HRESULT hr = SLOT(c, k, INT32 *)(c, &v); if (hr) printf("<%08lx>", hr); return v; }
static const char *text(void *c, int k) { HSTRING h = 0; HRESULT hr = SLOT(c, k, HSTRING *)(c, &h); if (hr) printf("<%08lx>", hr); return say(h); }
static void *maker() { static void *f; if (!f) f = factory(CLASS, kMaker); return f; }
static const char *none(void *o) { return !o ? "none" : o == (void *)1 ? "alone" : ""; }
static void strings(void *c, int k) { void *v = 0; HRESULT hr = SLOT(c, k, void **)(c, &v); if (hr) printf("<%08lx>", hr); UINT32 n = 0; if (!hr) SLOT(v, 7, UINT32 *)(v, &n); for (UINT32 i = 0; i < n; i++) { HSTRING h = 0; SLOT(v, 6, UINT32, HSTRING *)(v, i, &h); printf("%s%s", i ? "," : "", say(h)); } }
/* In universal time: the machine's own zone is not for an answer sheet. */
static const char *form(void *c, INT64 t, W zone = L"UTC") { void *c2 = as(c, kForm2); HSTRING h = 0; if (!c2) return "no zone"; HRESULT hr = SLOT(c2, 6, INT64, HSTRING, HSTRING *)(c2, t, str(zone), &h); if (hr) printf("<%08lx>", hr); return say(h); }
static void include(void *c) { printf(" has"); for (int k = 15; k < 22; k++) printf(" %d", num(c, k)); }
static void *make(W tmpl, HRESULT *hr) { void *o = (void *)1; *hr = SLOT(maker(), 6, HSTRING, void **)(maker(), str(tmpl), &o); return o; }
static void *make(W tmpl, W lang, HRESULT *hr) { void *o = (void *)1; *hr = SLOT(maker(), 7, HSTRING, void *, void **)(maker(), str(tmpl), list({lang}), &o); return o; }
static void *make(W tmpl, W lang, W region, W system, W clock, HRESULT *hr) { void *o = (void *)1; *hr = SLOT(maker(), 8, HSTRING, void *, HSTRING, HSTRING, HSTRING, void **)(maker(), str(tmpl), list({lang}), str(region), str(system), str(clock), &o); return o; }
static void about(void *o)
{
    HSTRING h = 0; HRESULT hr = SLOT(o, 4, HSTRING *)(o, &h); printf("  %s %08lx", say(h), hr); int t = -1; hr = SLOT(o, 5, int *)(o, &t); printf(" trust %d", t);
    ULONG n = 0; GUID *g = 0; hr = SLOT(o, 3, ULONG *, GUID **)(o, &n, &g); printf(" %08lx %lu:", hr, n);
    static const struct { const char *name; const GUID *id; } all[] = {{"activation", &kActivation}, {"maker", &kMaker}, {"statics", &kStatics}, {"form", &kForm}, {"form2", &kForm2}, {"agile", &kAgile}, {"marshal", &kMarshal}, {"weak", &kWeak}};
    for (auto &a : all) if (as(o, *a.id)) printf(" %s", a.name); puts("");
}
static void tell(void *c) { printf("  languages "); strings(c, 6); printf(" region %s system %s clock %s numerals %s", text(c, 7), text(c, 8), text(c, 9), text(c, 10)); printf(" resolved %s %s", text(c, 22), text(c, 23)); puts(""); printf("  template %s patterns ", text(c, 13)); strings(c, 12); include(c); puts(""); }
static INT64 day() { return at(2024, 3, 9, 15, 4, 5); }
static INT64 night() { return at(2023, 11, 25, 0, 30, 9); }

static void who()
{
    void *f = maker(); about(f); void *o = (void *)1, *a = as(f, kActivation); if (a) { HRESULT hr = SLOT(a, 6, void **)(a, &o); printf("activate %08lx %s\n", hr, none(o)); }
    void *s = factory(CLASS, kStatics); if (!s) return; about(s);
    for (int k = 6; k < 10; k++) { void *c = 0, *d = 0; HRESULT hr = SLOT(s, k, void **)(s, &c); printf("static %d %08lx", k, hr); if (hr) { puts(""); continue; } SLOT(s, k, void **)(s, &d); puts(c == d ? " same" : " new"); about(c); tell(c); printf("  %s\n", form(c, day())); SLOT(c, 11, HSTRING)(c, str(L"Arab")); void *e = 0; SLOT(s, k, void **)(s, &e); printf("  after a change %s\n", text(e, 10)); }
}
static const W templates[] = {
    L"shortdate", L"longdate", L"shorttime", L"longtime", L"year", L"year.full", L"year.abbreviated", L"month", L"month.full", L"month.abbreviated", L"month.numeric", L"day", L"dayofweek", L"dayofweek.full", L"dayofweek.abbreviated",
    L"hour", L"minute", L"second", L"timezone", L"timezone.full", L"timezone.abbreviated", L"month year", L"month.full year", L"month.abbreviated year.full", L"month.numeric year", L"month.numeric year.abbreviated", L"month day", L"month.full day", L"month.abbreviated day", L"month.numeric day",
    L"day month year", L"day month.full year.full", L"day month.abbreviated year.full", L"day month.numeric year.full", L"day month.numeric year.abbreviated", L"day month year dayofweek", L"day month.full year.full dayofweek.full", L"day month.abbreviated year dayofweek.abbreviated", L"day month dayofweek", L"day month.abbreviated dayofweek.abbreviated", L"day month.numeric dayofweek.full", L"day month.numeric year dayofweek.abbreviated",
    L"hour minute", L"hour minute second", L"hour minute timezone", L"hour minute second timezone.full", L"hour timezone", L"minute second", L"shortdate shorttime", L"longdate longtime", L"shortdate longtime", L"longdate shorttime", L"dayofweek day month year hour minute", L"month day hour minute", L"year hour", L"shorttime timezone", L"longtime timezone.abbreviated", L"dayofweek hour minute", L"dayofweek shorttime", L"month day hour minute timezone", L"day month.numeric year hour timezone", L"dayofweek hour timezone.full", L"day dayofweek", L"day dayofweek.abbreviated", L"dayofweek longtime", L"day hour",
};
static const W wrong[] = {
    L"", L" ", L"shortdate ", L" shortdate", L"shortdate  shorttime", L"ShortDate", L"SHORTDATE", L"Year Month", L"shorttime shortdate", L"minute hour", L"second minute hour", L"year month day", L"month month", L"year year.full", L"day day", L"year day", L"dayofweek month", L"dayofweek year", L"dayofweek month year", L"year.numeric", L"day.full", L"hour.full", L"month.short", L"month.", L"month.integer", L"hour second", L"minute timezone", L"shortdate year", L"shortdate hour", L"shorttime hour", L"shortdate longdate", L"shorttime longtime", L"nothing", L"shortdate\tshorttime", L"shortdate,shorttime", L"timezone timezone", L"year second", L"timezone hour minute", L"shortdate timezone", L"longdate dayofweek", L"year.full month.numeric day dayofweek.full hour minute second timezone.full",
    L"{", L"}", L"{}", L"{year.full", L"year.full}", L"{ year.full}", L"{year.full }", L"{Year.Full}", L"{YEAR.FULL}", L"{year}", L"{month}", L"{day}", L"{year.integer}", L"{year.full(0)}", L"{year.full(10)}", L"{year.full()}", L"{year.full(-1)}", L"{year.full(1)}", L"{year.full(2)}", L"{year.full(3)}", L"{year.full(4)}", L"{year.full(5)}", L"{year.full(9)}", L"{year.abbreviated}", L"{year.abbreviated(1)}", L"{year.abbreviated(2)}", L"{year.abbreviated(3)}", L"{year.abbreviated(4)}", L"{year.abbreviated(5)}", L"{year.abbreviated(6)}",
    L"{month.full}", L"{month.full(3)}", L"{month.solo.full}", L"{month.solo.abbreviated}", L"{month.abbreviated}", L"{month.abbreviated(1)}", L"{month.abbreviated(2)}", L"{month.abbreviated(3)}", L"{month.abbreviated(4)}", L"{month.abbreviated(9)}", L"{month.solo.abbreviated(1)}", L"{month.integer}", L"{month.integer(1)}", L"{month.integer(2)}", L"{month.integer(5)}", L"{month.numeric}", L"{month.solo.integer}",
    L"{dayofweek.full}", L"{dayofweek.solo.full}", L"{dayofweek.abbreviated}", L"{dayofweek.abbreviated(1)}", L"{dayofweek.abbreviated(2)}", L"{dayofweek.abbreviated(3)}", L"{dayofweek.abbreviated(7)}", L"{dayofweek.solo.abbreviated}", L"{dayofweek.solo.abbreviated(2)}", L"{dayofweek.integer}", L"{day.integer}", L"{day.integer(1)}", L"{day.integer(2)}", L"{day.integer(3)}", L"{day.full}",
    L"{era.abbreviated}", L"{era.abbreviated(1)}", L"{era.abbreviated(4)}", L"{era.full}", L"{period.abbreviated}", L"{period.abbreviated(1)}", L"{period.abbreviated(2)}", L"{period.full}", L"{hour.integer}", L"{hour.integer(1)}", L"{hour.integer(2)}", L"{hour.integer(4)}", L"{minute.integer}", L"{minute.integer(2)}", L"{second.integer}", L"{second.integer(2)}", L"{timezone.full}", L"{timezone.abbreviated}", L"{timezone.abbreviated(1)}", L"{timezone.abbreviated(9)}", L"{nanosecond.integer}",
    L"{openbrace}", L"{closebrace}", L"{openbrace}x{closebrace}{day.integer}", L"{openbrace(1)}", L"{day.integer}{day.integer}", L"{day.integer} of {month.full}, {year.full} \x5e74 'x' \"y\" % \\", L"just words", L"day {day.integer}", L"{day.integer} month", L"{hour.integer(2)}:{minute.integer(2)}:{second.integer(2)}", L"{day.integer}\n{month.integer}", L"{shortdate}", L"{longtime}", L"shortdate {day.integer}", L"{{day.integer}}", L"{day.integer}{", L"{day..integer}", L"{day.integer(2)}/{month.integer(2)}/{year.abbreviated(2)}", L"\x200e{day.integer}", L"{period.abbreviated} {hour.integer}",
};
static void one(W tmpl, W lang, bool full) { HRESULT hr; void *c = make(tmpl, lang, &hr); printf("%s %08lx %s", say(str(tmpl)), hr, none(c)); if (hr) { puts(""); return; } if (full) printf(" template %s patterns ", text(c, 13)); strings(c, 12); if (full) include(c); printf(" = %s", form(c, day())); if (full) printf(" %s", form(c, night())); puts(""); }
static void shapes() { for (auto t : templates) one(t, L"en-US", true); }
static void rough() { for (auto t : wrong) one(t, L"en-US", true); }
static void langs(const char *name) { WCHAR w[64]; MultiByteToWideChar(CP_ACP, 0, name, -1, w, 64); printf("-- %s\n", name); for (auto t : templates) one(t, w, false); }
static void numbers()
{
    for (W n : {L"Latn", L"Arab", L"thai", L"HanS", L"Hebr", L"nothing", L"", L"Fullwide"}) { HRESULT hr; void *c = make(L"{day.integer(2)}.{month.integer}.{year.full} {hour.integer}:{minute.integer(2)} {timezone.abbreviated}", L"en-US", &hr); hr = SLOT(c, 11, HSTRING)(c, str(n)); printf("numerals %s %08lx %s %s patterns ", say(str(n)), hr, text(c, 10), form(c, day())); strings(c, 12); puts(""); }
    for (W l : {L"ar-SA", L"he-IL", L"fa-IR", L"hi-IN", L"th-TH", L"ja-JP-u-ca-japanese", L"en-US-u-nu-thai", L"en-US-u-ca-buddhist", L"en-US-u-hc-h23", L"zh-CN-u-nu-hanidec", L"de-DE-u-co-phonebk"}) { HRESULT hr; void *c = make(L"shortdate shorttime", l, &hr); printf("%s %08lx\n", say(str(l)), hr); if (!hr) { tell(c); printf("  %s\n", form(c, day())); } }
}
static void whole()
{
    static const struct { W lang, region, system, clock; } all[] = {{L"en-US", L"US", L"GregorianCalendar", L"24HourClock"}, {L"en-US", L"DE", L"GregorianCalendar", L"12HourClock"}, {L"en-US", L"GB", L"GregorianCalendar", L"24HourClock"}, {L"en-GB", L"US", L"GregorianCalendar", L"12HourClock"}, {L"en-US", L"ZZ", L"GregorianCalendar", L"12HourClock"}, {L"en-US", L"XX", L"GregorianCalendar", L"12HourClock"}, {L"en-US", L"usa", L"GregorianCalendar", L"12HourClock"}, {L"en-US", L"840", L"GregorianCalendar", L"12HourClock"}, {L"en-US", L"", L"GregorianCalendar", L"12HourClock"}, {L"en-US", L"nothing", L"GregorianCalendar", L"12HourClock"}, {L"en-US", L"US", L"nothing", L"12HourClock"}, {L"en-US", L"US", L"", L"12HourClock"}, {L"en-US", L"US", L"GregorianCalendar", L"nothing"}, {L"en-US", L"US", L"GregorianCalendar", L""},
        {L"de", L"US", L"GregorianCalendar", L"24HourClock"}, {L"fr", L"CA", L"GregorianCalendar", L"24HourClock"}, {L"fr-FR", L"CA", L"GregorianCalendar", L"24HourClock"}, {L"zh-CN", L"TW", L"GregorianCalendar", L"24HourClock"}, {L"es-ES", L"MX", L"GregorianCalendar", L"12HourClock"}, {L"pt-BR", L"PT", L"GregorianCalendar", L"24HourClock"},
        {L"en-US", L"US", L"HebrewCalendar", L"12HourClock"}, {L"he-IL", L"IL", L"HebrewCalendar", L"24HourClock"}, {L"en-US", L"US", L"HijriCalendar", L"12HourClock"}, {L"ar-SA", L"SA", L"HijriCalendar", L"12HourClock"}, {L"ar-SA", L"SA", L"UmAlQuraCalendar", L"12HourClock"}, {L"ja-JP", L"JP", L"JapaneseCalendar", L"24HourClock"}, {L"en-US", L"US", L"JapaneseCalendar", L"12HourClock"}, {L"ko-KR", L"KR", L"KoreanCalendar", L"12HourClock"}, {L"en-US", L"US", L"KoreanCalendar", L"12HourClock"}, {L"zh-TW", L"TW", L"TaiwanCalendar", L"12HourClock"}, {L"en-US", L"US", L"TaiwanCalendar", L"12HourClock"}, {L"th-TH", L"TH", L"ThaiCalendar", L"24HourClock"}, {L"en-US", L"US", L"ThaiCalendar", L"12HourClock"}, {L"fa-IR", L"IR", L"PersianCalendar", L"12HourClock"}, {L"en-US", L"US", L"PersianCalendar", L"12HourClock"}, {L"en-US", L"US", L"JulianCalendar", L"12HourClock"}, {L"zh-CN", L"CN", L"ChineseLunarCalendar", L"12HourClock"}, {L"en-US", L"US", L"ChineseLunarCalendar", L"12HourClock"}, {L"de-DE", L"DE", L"GregorianCalendar", L"12HourClock"}, {L"ja-JP", L"JP", L"GregorianCalendar", L"12HourClock"}, {L"zh-CN", L"CN", L"GregorianCalendar", L"12HourClock"}, {L"ko-KR", L"KR", L"GregorianCalendar", L"24HourClock"}, {L"zh-TW", L"TW", L"GregorianCalendar", L"24HourClock"}, {L"ru-RU", L"RU", L"GregorianCalendar", L"12HourClock"}};
    for (auto &a : all) { HRESULT hr; void *c = make(L"shortdate shorttime", a.lang, a.region, a.system, a.clock, &hr); printf("%ls %s %s %s %08lx %s\n", a.lang, say(str(a.region)), say(str(a.system)), say(str(a.clock)), hr, none(c)); if (hr) continue; tell(c); printf("  %s\n", form(c, day()));
        for (W t : {L"longdate longtime", L"month year", L"month day", L"year", L"day month.abbreviated year dayofweek.abbreviated", L"hour", L"day", L"{era.abbreviated} {year.full} {month.full} {dayofweek.abbreviated}"}) { c = make(t, a.lang, a.region, a.system, a.clock, &hr); printf("  %s %08lx", say(str(t)), hr); if (!hr) { putchar(' '); strings(c, 12); printf(" = %s", form(c, day())); } puts(""); } }
}
static void parts()
{
    void *f = maker(); auto end = [](HRESULT hr, void *c) { printf(" %08lx %s", hr, none(c)); if (hr) { puts(""); return; } printf(" template %s patterns ", text(c, 13)); strings(c, 12); include(c); puts(""); };
    for (int y = 0; y < 5; y++) for (int m = 0; m < 6; m++) for (int d = 0; d < 3; d++) for (int w = 0; w < 5; w++) { if ((y == 4) + (m == 5) + (d == 2) + (w == 4) > 1) continue; void *c = (void *)1; HRESULT hr = SLOT(f, 9, int, int, int, int, void **)(f, y, m, d, w, &c); printf("date %d %d %d %d", y, m, d, w); end(hr, c); }
    for (int h = 0; h < 3; h++) for (int m = 0; m < 3; m++) for (int s = 0; s < 3; s++) { void *c = (void *)1; HRESULT hr = SLOT(f, 10, int, int, int, void **)(f, h, m, s, &c); printf("time %d %d %d", h, m, s); end(hr, c); }
    static const int all[][7] = {{0, 0, 0, 0, 0, 0, 0}, {1, 1, 1, 1, 1, 1, 1}, {1, 1, 1, 0, 1, 1, 0}, {3, 3, 1, 3, 1, 1, 1}, {2, 4, 1, 0, 0, 0, 0}, {0, 2, 1, 2, 1, 1, 0}, {0, 0, 0, 1, 1, 0, 0}, {1, 0, 0, 0, 1, 1, 0}, {-1, 0, 0, 0, 0, 0, 0}, {0, 0, 0, 0, 0, 1, 1}};
    for (auto &a : all) for (W l : {L"en-US", L"zh-CN", L"de-DE"}) { void *c = (void *)1; HRESULT hr = SLOT(f, 11, int, int, int, int, int, int, int, void *, void **)(f, a[0], a[1], a[2], a[3], a[4], a[5], a[6], list({l}), &c); printf("%ls", l); for (int i : a) printf(" %d", i); end(hr, c);
        if (l[0] == 'z') continue; c = (void *)1; hr = SLOT(f, 12, int, int, int, int, int, int, int, void *, HSTRING, HSTRING, HSTRING, void **)(f, a[0], a[1], a[2], a[3], a[4], a[5], a[6], list({l}), str(L"US"), str(L"JapaneseCalendar"), str(L"24HourClock"), &c); printf("  whole"); end(hr, c); }
}
static void edges()
{
    void *f = maker(); void *c = (void *)1; HRESULT hr = SLOT(f, 7, HSTRING, void *, void **)(f, str(L"shortdate"), 0, &c); printf("no list %08lx %s\n", hr, none(c));
    c = (void *)1; hr = SLOT(f, 7, HSTRING, void *, void **)(f, str(L"shortdate"), list({}), &c); printf("empty list %08lx %s\n", hr, none(c));
    for (W l : {L"xx-YY", L"", L"not a tag", L"en", L"zh-Hant", L"iw-IL"}) { c = make(L"longdate", l, &hr); printf("%s %08lx %s\n", say(str(l)), hr, none(c)); if (!hr) { tell(c); printf("  %s\n", form(c, day())); } }
    c = (void *)1; hr = SLOT(f, 7, HSTRING, void *, void **)(f, str(L"longdate"), list({L"xx-YY", L"de-DE", L"fr-FR"}), &c); printf("three %08lx\n", hr); if (!hr) { tell(c); printf("  %s\n", form(c, day())); }
    c = make(L"{day.integer} {month.full} {year.full} {hour.integer}:{minute.integer(2)} {timezone.abbreviated}|{timezone.full}", L"en-US", &hr); if (hr) return;
    for (W z : {L"UTC", L"America/Los_Angeles", L"Asia/Tokyo", L"asia/tokyo", L"nothing", L"", L"Pacific Standard Time", L"Europe/London", L"Asia/Kolkata"}) { printf("zone %s", say(str(z))); printf(" %s\n", form(c, day(), z)); }
    for (INT64 t : {(INT64)0, (INT64)-1, (INT64)INT64_MIN, (INT64)INT64_MAX, (INT64)-504911232000000000, (INT64)-504911232000000001, (INT64)2650467743999999999, (INT64)2650467744000000000}) { printf("time %lld", t); printf(" %s", form(c, t)); printf(" tokyo %s\n", form(c, t, L"Asia/Tokyo")); }
    c = make(L"shortdate", L"en-US", L"US", L"JapaneseCalendar", L"12HourClock", &hr); printf("too early %s\n", form(c, at(1800, 1, 1)));
    HSTRING h = 0; c = make(L"shortdate", L"en-US", &hr); hr = SLOT(c, 14, INT64, HSTRING *)(c, day(), &h); printf("plain %08lx %s\n", hr, say(h));
}
static void combos()
{
    static const W words[] = {L"year", L"month", L"day", L"dayofweek", L"hour", L"minute", L"second", L"timezone"}, ready[] = {L"shortdate", L"longdate", L"shorttime", L"longtime"};
    auto tell = [](const WCHAR *t) { HRESULT hr; void *c = make(t, L"en-US", &hr); if (hr) return; printf("%s ", text(c, 13)); strings(c, 12); puts(""); };
    WCHAR t[128]; for (int set = 1; set < 256; set++) { t[0] = 0; for (int i = 0; i < 8; i++) if (set >> i & 1) { if (t[0]) wcscat(t, L" "); wcscat(t, words[i]); } tell(t); }
    for (int set = 1; set < 16; set++) for (int i = -1; i < 8; i++) { t[0] = 0; for (int k = 0; k < 4; k++) if (set >> k & 1) { if (t[0]) wcscat(t, L" "); wcscat(t, ready[k]); } if (i >= 0) { wcscat(t, L" "); wcscat(t, words[i]); } tell(t); }
}
static void mixed()
{
    static const struct { W lang, system, clock; } all[] = {{L"en-US", L"PersianCalendar", L"12HourClock"}, {L"en-US", L"HebrewCalendar", L"24HourClock"}, {L"de-DE", L"JapaneseCalendar", L"12HourClock"}, {L"en-US", L"HijriCalendar", L"24HourClock"}, {L"en-US", L"UmAlQuraCalendar", L"12HourClock"}, {L"zh-TW", L"TaiwanCalendar", L"24HourClock"}, {L"ja-JP", L"JapaneseCalendar", L"12HourClock"}, {L"fr-FR", L"ThaiCalendar", L"12HourClock"}, {L"ko-KR", L"KoreanCalendar", L"24HourClock"}, {L"th-TH", L"GregorianCalendar", L"12HourClock"}};
    for (auto &a : all) { printf("-- %ls %ls %ls\n", a.lang, a.system, a.clock); for (auto t : templates) { HRESULT hr; void *c = make(t, a.lang, L"US", a.system, a.clock, &hr); if (hr) continue; printf("%s %s %s ", say(str(t)), text(c, 10), text(c, 22)); strings(c, 12); printf(" = %s\n", form(c, day())); } }
    for (W s : {L"GregorianCalendar", L"JapaneseCalendar", L"TaiwanCalendar", L"HebrewCalendar", L"ThaiCalendar"}) for (int y : {2005, 1989, 1999, 1950, 1912, 900}) { HRESULT hr; void *c = make(L"{year.full}|{year.abbreviated}|{year.abbreviated(1)}|{year.abbreviated(2)}|{year.abbreviated(3)}|{year.full(2)}|{year.full(6)}|{era.abbreviated}", L"en-US", L"US", s, L"24HourClock", &hr); printf("%ls %d %s\n", s, y, form(c, at(y, 5, 9))); }
}
static BOOL CALLBACK locale(LPWSTR name, DWORD, LPARAM)
{
    if (!name[0] || wcschr(name, '_')) return TRUE;
    auto brief = [](const char *s) { char b[4096]; char *o = b; while (*s && o < b + 4000) { static const char *const names[][2] = {{".integer(2)", "2"}, {".integer", ""}, {".full", "F"}, {".abbreviated", "A"}, {"dayofweek", "W"}, {".solo", "s"}, {"month", "M"}, {"year", "Y"}, {"day", "D"}, {"hour", "h"}, {"minute", "m"}, {"second", "s"}, {"period", "t"}, {"timezone", "Z"}, {"\\u200e", ""}, {"\\u200f", "~"}}; bool hit = false; for (auto &n : names) if (!strncmp(s, n[0], strlen(n[0]))) { strcpy(o, n[1]); o += strlen(o); s += strlen(n[0]); hit = true; break; } if (!hit) *o++ = *s++; } *o = 0; printf("%s", b); };
    printf("%ls", name); static const struct { W tmpl, clock; } all[] = {{L"day dayofweek", 0}, {L"day", 0}, {L"year", 0}, {L"day month.numeric dayofweek.full", 0}, {L"month.numeric year", 0}, {L"month.abbreviated day", 0}, {L"month.numeric day", 0}, {L"hour minute", L"12HourClock"}, {L"hour", L"24HourClock"}};
    for (auto &a : all) { HRESULT hr; void *c = a.clock ? make(a.tmpl, name, L"US", L"GregorianCalendar", a.clock, &hr) : make(a.tmpl, name, &hr); if (hr) { printf("|%08lx", hr); continue; } void *v = 0; SLOT(c, 12, void **)(c, &v); UINT32 n = 0; SLOT(v, 7, UINT32 *)(v, &n); HSTRING h = 0; SLOT(v, 6, UINT32, HSTRING *)(v, 0, &h); printf("|"); brief(say(h)); if (n > 1) printf("+%u", n - 1); }
    puts(""); return TRUE;
}
static void every() { EnumSystemLocalesEx(locale, LOCALE_WINDOWS, 0, 0); }
int main(int argc, char **argv)
{
    const char *w = argc > 1 ? argv[1] : "who"; setvbuf(stdout, 0, _IOFBF, 1 << 16); RoInitialize(RO_INIT_MULTITHREADED);
    if (!strcmp(w, "who")) who(); else if (!strcmp(w, "shapes")) shapes(); else if (!strcmp(w, "rough")) rough(); else if (!strcmp(w, "numbers")) numbers(); else if (!strcmp(w, "whole")) whole(); else if (!strcmp(w, "parts")) parts(); else if (!strcmp(w, "edges")) edges(); else if (!strcmp(w, "combos")) combos(); else if (!strcmp(w, "mixed")) mixed(); else if (!strcmp(w, "every")) every();
    else if (!strcmp(w, "langs")) { for (int i = 2; i < argc; i++) langs(argv[i]); if (argc == 2) for (const char *l : {"de-DE", "ja-JP", "zh-CN", "ko-KR", "he-IL", "ru-RU", "ar-SA", "th-TH"}) langs(l); }
    printf("done\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
