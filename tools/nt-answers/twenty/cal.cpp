// SPDX-License-Identifier: MIT
// 日历这一个系统类（Windows.Globalization.Calendar）：十五种历法、两种钟、时区，每一项的头、尾、个数，加加减减，写成字。
// 接口都是公开的，格子照系统自己的元数据。时刻都是写死的，不看这台现在几点；时区一律点名给。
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
#define CLASS L"Windows.Globalization.Calendar"
static void *made(std::initializer_list<const wchar_t *> langs, const wchar_t *system, const wchar_t *clock, const wchar_t *zone, HRESULT *why = 0)
{
    static void *f; if (!f) f = factory(CLASS, kFactory2); void *o = (void *)1;
    HRESULT hr = f ? SLOT(f, 6, void *, HSTRING, HSTRING, HSTRING, void **)(f, list(langs), system ? str(system) : 0, clock ? str(clock) : 0, zone ? str(zone) : 0, &o) : E_FAIL;
    if (why) *why = hr; if (hr && o) printf("[left %s] ", o == (void *)1 ? "alone" : "some"); return hr ? 0 : o;
}
// 一格一格地问：取数、取字、带一个数取字、给一个数
static int num(void *c, int k) { INT32 v = -99999; HRESULT hr = SLOT(c, k, INT32 *)(c, &v); if (hr) printf("<%08lx>", hr); return v; }
static const char *text(void *c, int k) { HSTRING h = 0; HRESULT hr = SLOT(c, k, HSTRING *)(c, &h); if (hr) printf("<%08lx>", hr); return say(h); }
static const char *text(void *c, int k, int n) { HSTRING h = 0; HRESULT hr = SLOT(c, k, INT32, HSTRING *)(c, n, &h); if (hr) printf("<%08lx>", hr); return say(h); }
/* The zone of the machine itself is not for an answer sheet. */
static const char *here(const char *zone)
{
    static char own[80];
    if (!own[0]) { DYNAMIC_TIME_ZONE_INFORMATION d = {}; GetDynamicTimeZoneInformation(&d); bool utc = !wcscmp(d.TimeZoneKeyName, L"UTC") || !wcscmp(d.TimeZoneKeyName, L"Coordinated Universal Time"); strcpy(own, utc ? "\"Etc/UTC\"" : "\"America/Los_Angeles\""); }
    return !strcmp(own, zone) || !strcmp(zone, "\"Etc/UTC\"") ? "(here or UTC)" : zone;
}
static HRESULT give(void *c, int k, int v) { return SLOT(c, k, INT32)(c, v); }
static INT64 at(int y, int m, int d, int h = 0, int mi = 0, int s = 0) { SYSTEMTIME t = {(WORD)y, (WORD)m, 0, (WORD)d, (WORD)h, (WORD)mi, (WORD)s, 0}; FILETIME f = {}; SystemTimeToFileTime(&t, &f); return ((INT64)f.dwHighDateTime << 32) + f.dwLowDateTime; }
static HRESULT set(void *c, INT64 t) { return SLOT(c, 17, INT64)(c, t); }
static INT64 get(void *c) { INT64 t = -1; HRESULT hr = SLOT(c, 16, INT64 *)(c, &t); if (hr) printf("<%08lx>", hr); return t; }
// 时刻写成公历的世界时；太早的写成数
static const char *when(INT64 t) { static char b[4][64]; static int n; char *o = b[n = (n + 1) & 3]; SYSTEMTIME s; FILETIME f = {(DWORD)t, (DWORD)(t >> 32)}; if (t >= 0 && FileTimeToSystemTime(&f, &s)) sprintf(o, "%d-%d-%d %02d:%02d:%02d+%lld", s.wYear, s.wMonth, s.wDay, s.wHour, s.wMinute, s.wSecond, (long long)(t % 10000000)); else sprintf(o, "%lld", (long long)t); return o; }
// 现在是哪天哪刻：纪元 年 月 日 星期 半天 时 分 秒 纳秒
static void now(void *c) { printf("e%d %d/%d/%d w%d p%d %d:%02d:%02d.%d", num(c, 22), num(c, 30), num(c, 39), num(c, 52), num(c, 57), num(c, 65), num(c, 73), num(c, 78), num(c, 83), num(c, 88)); }
static const wchar_t *systems[] = {L"GregorianCalendar", L"HebrewCalendar", L"HijriCalendar", L"JapaneseCalendar", L"JulianCalendar", L"KoreanCalendar", L"TaiwanCalendar", L"ThaiCalendar", L"UmAlQuraCalendar", L"PersianCalendar",
    L"ChineseLunarCalendar", L"JapaneseLunarCalendar", L"KoreanLunarCalendar", L"TaiwanLunarCalendar", L"VietnameseLunarCalendar"};

static void about(void *o)
{
    struct { const char *name; const GUID *iid; } all[] = {{"factory", &kFactory}, {"factory2", &kFactory2}, {"activation", &kActivation}, {"calendar", &kCalendar}, {"zone", &kZone}, {"ids", &kIds}, {"ids2", &kIds2}, {"ids3", &kIds3}, {"clocks", &kClocks}, {"agile", &kAgile}, {"marshal", &kMarshal}, {"weak", &kWeak}};
    HSTRING h = 0; int trust = -1; HRESULT hr = SLOT(o, 4, HSTRING *)(o, &h), t = SLOT(o, 5, int *)(o, &trust);
    printf("  %s %08lx trust %08lx %d:", say(h), hr, t, trust);
    for (auto &a : all) if (void *p = as(o, *a.iid)) { printf(" %s", a.name); ((IUnknown *)p)->Release(); }
    puts("");
}
static void tell(void *c)
{
    void *v = 0; HRESULT hr = SLOT(c, 9, void **)(c, &v); UINT32 n = 0; if (!hr) SLOT(v, 7, UINT32 *)(v, &n); printf("  languages %08lx", hr); for (UINT32 i = 0; i < n; i++) { HSTRING h = 0; SLOT(v, 6, UINT32, HSTRING *)(v, i, &h); printf(" %s", say(h)); }
    printf(" numerals %s", text(c, 10)); printf(" system %s", text(c, 12)); printf(" clock %s", text(c, 14)); printf(" resolved %s", text(c, 102)); void *z = as(c, kZone); if (z) printf(" zone %s", here(text(z, 6))); puts("");
}

static void who()
{
    void *f = factory(CLASS, kFactory); if (f) about(f);
    void *a = as(f, kActivation), *o = (void *)1; if (a) { HRESULT hr = SLOT(a, 6, void **)(a, &o); printf("activate %08lx %s\n", hr, !o ? "none" : o == (void *)1 ? "alone" : "some"); if (!hr) { void *c = as(o, kCalendar); about(c); tell(c); } }
    for (auto n : {L"Windows.Globalization.CalendarIdentifiers", L"Windows.Globalization.ClockIdentifiers"}) { void *g = factory(n, kActivation); if (!g) continue; about(g); void *x = 0; printf("activate %08lx\n", SLOT(g, 6, void **)(g, &x)); }
    void *i = factory(L"Windows.Globalization.CalendarIdentifiers", kIds); if (i) for (int k = 6; k < 15; k++) printf("%s\n", text(i, k));
    i = factory(L"Windows.Globalization.CalendarIdentifiers", kIds2); if (i) printf("%s\n", text(i, 6)); i = factory(L"Windows.Globalization.CalendarIdentifiers", kIds3); if (i) for (int k = 6; k < 11; k++) printf("%s\n", text(i, k));
    i = factory(L"Windows.Globalization.ClockIdentifiers", kClocks); if (i) for (int k = 6; k < 8; k++) printf("%s\n", text(i, k));
}
static void make()
{
    HRESULT hr; void *f = factory(CLASS, kFactory), *o; if (!f) return;
    for (auto l : {L"en-US", L"ja-JP", L"ar-SA", L"th-TH", L"fa-IR", L"he-IL", L"zh-TW", L"zh-CN", L"ko-KR", L"de-DE", L"hi-IN", L"ar-EG", L"ps-AF", L"en-US-u-ca-hebrew", L"en-US-u-ca-islamic", L"en-US-u-ca-islamic-umalqura", L"en-US-u-ca-japanese", L"en-US-u-ca-buddhist", L"en-US-u-ca-roc", L"en-US-u-ca-persian", L"en-US-u-ca-chinese", L"en-US-u-ca-xx", L"en-US-u-nu-thai", L"en-US-u-hc-h23", L"ar", L"en", L"xx-YY", L"bad_tag", L""})
    { o = (void *)1; hr = SLOT(f, 6, void *, void **)(f, list({l}), &o); printf("%s: %08lx %s\n", say(str(l)), hr, !o ? "none" : o == (void *)1 ? "alone" : ""); if (!hr) tell(o); }
    o = (void *)1; hr = SLOT(f, 6, void *, void **)(f, 0, &o); printf("no list %08lx %s\n", hr, !o ? "none" : o == (void *)1 ? "alone" : ""); o = (void *)1; hr = SLOT(f, 6, void *, void **)(f, list({}), &o); printf("empty list %08lx %s\n", hr, !o ? "none" : o == (void *)1 ? "alone" : "");
    o = made({L"xx-YY", L"fr-FR", L"en-US"}, L"GregorianCalendar", L"24HourClock", L"UTC", &hr); printf("three %08lx\n", hr); if (o) tell(o);
    for (auto s : systems) { o = made({L"en-US"}, s, L"12HourClock", L"UTC", &hr); printf("%ls %08lx\n", s, hr); if (o) tell(o); }
    for (auto s : {L"gregoriancalendar", L"GREGORIANCALENDAR", L"Gregorian", L" GregorianCalendar", L"", L"nothing"}) { o = made({L"en-US"}, s, L"12HourClock", L"UTC", &hr); printf("system %s %08lx\n", say(str(s)), hr); if (o) tell(o); }
    for (auto s : {L"12HourClock", L"24HourClock", L"12hourclock", L"24", L""}) { o = made({L"en-US"}, L"GregorianCalendar", s, L"UTC", &hr); printf("clock %s %08lx\n", say(str(s)), hr); if (o) tell(o); }
    for (auto s : {L"UTC", L"utc", L"Etc/UTC", L"Etc/GMT", L"GMT", L"America/Los_Angeles", L"america/los_angeles", L"Pacific Standard Time", L"Asia/Tokyo", L"Asia/Calcutta", L"Asia/Kolkata", L"Europe/Berlin", L"US/Pacific", L"PST8PDT", L"Etc/GMT+8", L"Etc/GMT-14", L"+08:00", L"UTC+8", L"Asia/Saigon", L"Asia/Ho_Chi_Minh", L"Europe/Kiev", L"Europe/Kyiv", L"Nowhere/Land", L""})
    { o = made({L"en-US"}, L"GregorianCalendar", L"24HourClock", s, &hr); printf("zone %s %08lx", say(str(s)), hr); if (o) { void *z = as(o, kZone); set(o, at(2026, 7, 4, 12)); printf(" %s %s dst %s", text(z, 6), text(z, 8), ""); boolean b = 9; SLOT(o, 103, boolean *)(o, &b); printf("%d ", b); now(o); set(o, at(2026, 1, 4, 12)); b = 9; SLOT(o, 103, boolean *)(o, &b); printf(" | %s dst %d ", text(z, 8), b); now(o); } puts(""); }
    o = made({L"en-US"}, L"GregorianCalendar", L"24HourClock", L"UTC"); if (!o) return;
    for (auto s : {L"HebrewCalendar", L"nothing", L"hijricalendar", L""}) { printf("change system %s %08lx", say(str(s)), SLOT(o, 13, HSTRING)(o, str(s))); printf(" %s\n", text(o, 12)); }
    for (auto s : {L"12HourClock", L"nothing", L"24hourclock", L""}) { printf("change clock %s %08lx", say(str(s)), SLOT(o, 15, HSTRING)(o, str(s))); printf(" %s\n", text(o, 14)); }
    for (auto s : {L"Arab", L"arab", L"nothing", L"Latn", L"Hans", L""}) { printf("numerals %s %08lx", say(str(s)), SLOT(o, 11, HSTRING)(o, str(s))); printf(" %s\n", text(o, 10)); }
    void *z = as(o, kZone); for (auto s : {L"Asia/Tokyo", L"nothing", L"asia/tokyo", L""}) { printf("change zone %s %08lx", say(str(s)), SLOT(z, 7, HSTRING)(z, str(s))); printf(" %s\n", text(z, 6)); }
}
static void spans(void *c)
{
    printf(" eras %d-%d #%d", num(c, 19), num(c, 20), num(c, 21)); printf(" years %d-%d #%d", num(c, 27), num(c, 28), num(c, 29)); printf(" months %d-%d #%d", num(c, 36), num(c, 37), num(c, 38)); printf(" days %d-%d #%d", num(c, 49), num(c, 50), num(c, 51));
    printf(" halves %d-%d #%d", num(c, 62), num(c, 63), num(c, 64)); printf(" hours %d-%d #%d", num(c, 70), num(c, 71), num(c, 72)); printf(" minutes %d-%d #%d", num(c, 96), num(c, 97), num(c, 98)); printf(" seconds %d-%d #%d", num(c, 99), num(c, 100), num(c, 101));
}
static void numbers()
{
    for (auto s : systems)
    {
        void *c = made({L"en-US"}, s, L"12HourClock", L"UTC"); if (!c) continue; printf("%ls\n", s);
        printf("  min %08lx ", SLOT(c, 7)(c)); now(c); printf(" = %s\n   ", when(get(c))); spans(c); puts("");
        printf("  max %08lx ", SLOT(c, 8)(c)); now(c); printf(" = %s\n   ", when(get(c))); spans(c); puts("");
        for (INT64 t : {at(1601, 1, 1), at(1868, 10, 22, 23), at(1868, 10, 23), at(1912, 7, 30), at(1926, 12, 25), at(1989, 1, 7, 23, 59, 59), at(1989, 1, 8), at(2000, 2, 29, 11, 59, 59), at(2019, 4, 30, 12), at(2019, 5, 1), at(2024, 2, 10, 13, 5, 9) + 1234567, at(2026, 12, 31, 23, 59, 59) + 9999999, at(2033, 12, 22), at(2077, 11, 16), at(2100, 3, 1)})
        { HRESULT hr = set(c, t); printf("  %s %08lx ", when(t), hr); now(c); spans(c); puts(""); }
        for (INT64 t : {(INT64)-1, (INT64)0, -504911232000000000ll, -504911232000000001ll, 2650467743999999999ll, 2650467744000000000ll, INT64_MIN, INT64_MAX}) { HRESULT hr = set(c, t); printf("  set %lld %08lx = %s\n", (long long)t, hr, when(get(c))); }
    }
}
// 一年一行：这一年有几个月、每个月几天、头一天是公历哪天。整张历法的表都在这里
static void years(const wchar_t *system, int from, int to)
{
    void *c = made({L"en-US"}, system, L"24HourClock", L"UTC"); if (!c) return; printf("%ls\n", system); set(c, at(2000, 6, 15)); give(c, 53, 1);
    for (int y = from; y <= to; y++)
    {
        HRESULT hr = give(c, 31, y); if (hr) { printf("%d %08lx\n", y, hr); continue; } give(c, 40, num(c, 36)); give(c, 53, num(c, 49)); printf("%d %s ", y, when(get(c)));
        int last = num(c, 37); for (int m = num(c, 36); m <= last; m++) { give(c, 40, m); int n = num(c, 51); if (n >= 29 && n <= 31) putchar("901"[n - 29]); else printf("(%d)", n); } puts("");
    }
}
static void names()
{
    static const struct { const wchar_t *lang, *system; } all[] = {{L"en-US", L"GregorianCalendar"}, {L"de-DE", L"GregorianCalendar"}, {L"ru-RU", L"GregorianCalendar"}, {L"pl-PL", L"GregorianCalendar"}, {L"cs-CZ", L"GregorianCalendar"}, {L"zh-CN", L"GregorianCalendar"}, {L"ja-JP", L"GregorianCalendar"}, {L"ko-KR", L"GregorianCalendar"}, {L"ar-SA", L"GregorianCalendar"}, {L"he-IL", L"GregorianCalendar"}, {L"th-TH", L"GregorianCalendar"},
        {L"ja-JP", L"JapaneseCalendar"}, {L"en-US", L"JapaneseCalendar"}, {L"zh-TW", L"TaiwanCalendar"}, {L"en-US", L"TaiwanCalendar"}, {L"ko-KR", L"KoreanCalendar"}, {L"th-TH", L"ThaiCalendar"}, {L"he-IL", L"HebrewCalendar"}, {L"en-US", L"HebrewCalendar"}, {L"ar-SA", L"HijriCalendar"}, {L"en-US", L"HijriCalendar"}, {L"ar-SA", L"UmAlQuraCalendar"}, {L"en-US", L"UmAlQuraCalendar"},
        {L"fa-IR", L"PersianCalendar"}, {L"en-US", L"PersianCalendar"}, {L"en-US", L"JulianCalendar"}, {L"zh-CN", L"ChineseLunarCalendar"}, {L"en-US", L"ChineseLunarCalendar"}, {L"ja-JP", L"JapaneseLunarCalendar"}, {L"ko-KR", L"KoreanLunarCalendar"}, {L"zh-TW", L"TaiwanLunarCalendar"}, {L"vi-VN", L"VietnameseLunarCalendar"}, {L"en-US", L"VietnameseLunarCalendar"}};
    for (auto &a : all)
    {
        void *c = made({a.lang}, a.system, L"12HourClock", L"UTC"); if (!c) continue; printf("%ls %ls\n", a.lang, a.system); set(c, at(2024, 3, 9, 15, 4, 5));
        printf("  era %s", text(c, 25)); for (int n : {1, 2, 3, 5, 10}) printf(" %d=%s", n, text(c, 26, n)); puts("");
        printf("  year %s", text(c, 33)); for (int n : {1, 2, 3, 4}) printf(" -%d=%s", n, text(c, 34, n)); for (int n : {1, 5, 6}) printf(" +%d=%s", n, text(c, 35, n)); puts("");
        printf("  day %s +2=%s hour %s +2=%s minute %s +2=%s second %s +3=%s nano %s +12=%s\n", text(c, 55), text(c, 56, 2), text(c, 76), text(c, 77, 2), text(c, 81), text(c, 82, 2), text(c, 86), text(c, 87, 3), text(c, 91), text(c, 92, 12));
        for (int h : {3, 15}) { set(c, at(2024, 3, 9, h)); printf("  half %d %s", num(c, 65), text(c, 68)); for (int n : {1, 2, 5}) printf(" %d=%s", n, text(c, 69, n)); puts(""); } set(c, at(2024, 3, 9, 15, 4, 5));
        int last = num(c, 37); for (int m = num(c, 36); m <= last; m++) { give(c, 53, 1); give(c, 40, m); printf("  month %d %s solo %s number %s +2=%s", m, text(c, 42), text(c, 44), text(c, 46), text(c, 47, 2)); for (int n : {1, 2, 3, 4}) printf(" %d=%s/%s", n, text(c, 43, n), text(c, 45, n)); puts(""); }
        for (int d = 0; d < 7; d++) { set(c, at(2024, 3, 10 + d)); printf("  %d %s solo %s", num(c, 57), text(c, 58), text(c, 60)); for (int n : {1, 2, 3, 4}) printf(" %d=%s/%s", n, text(c, 59, n), text(c, 61, n)); puts(""); }
    }
}
static void lengths()
{
    void *c = made({L"en-US"}, L"GregorianCalendar", L"12HourClock", L"UTC"); if (!c) return; set(c, at(2024, 3, 9, 15, 4, 5) + 1230000);
    for (int k : {26, 34, 35, 43, 45, 47, 56, 59, 61, 69, 77, 82, 87, 92}) { printf("%d:", k); for (int n : {-1, 0, 1, 2, 3, 4, 7, 9, 10, 19, 20, 21, 100}) { HSTRING h = (HSTRING)1; HRESULT hr = SLOT(c, k, INT32, HSTRING *)(c, n, &h); if (hr) printf(" %d=%08lx%s", n, hr, h == (HSTRING)1 ? "" : h ? "some" : "none"); else printf(" %d=%s", n, say(h)); } puts(""); }
    void *z = as(c, kZone); printf("zone:"); for (int n : {-1, 0, 1, 2, 3, 5, 10, 20, 40}) { HSTRING h = 0; HRESULT hr = SLOT(z, 9, INT32, HSTRING *)(z, n, &h); printf(" %d=%08lx%s", n, hr, say(h)); } puts("");
    for (auto l : {L"en-US", L"de-DE", L"ja-JP"}) for (auto n : {L"America/Los_Angeles", L"Asia/Tokyo", L"Europe/London", L"Asia/Shanghai", L"Etc/GMT+5"}) { c = made({l}, L"GregorianCalendar", L"24HourClock", n); if (!c) continue; z = as(c, kZone); set(c, at(2024, 7, 1)); printf("%ls %ls %s", l, n, text(z, 8)); for (int k : {1, 3, 10}) printf(" %d=%s", k, text(z, 9, k)); set(c, at(2024, 1, 1)); printf(" winter %s 3=%s\n", text(z, 8), text(z, 9, 3)); }
    for (auto s : {L"Arab", L"ArabExt", L"Thai", L"FullWide", L"HaniDec", L"Deva"}) { c = made({L"en-US"}, L"GregorianCalendar", L"12HourClock", L"UTC"); set(c, at(2024, 3, 9, 15, 4, 5)); SLOT(c, 11, HSTRING)(c, str(s)); printf("%ls %s %s %s %s %s\n", s, text(c, 33), text(c, 47, 2), text(c, 55), text(c, 76), text(c, 42)); }
}
static void steps()
{
    static const struct { const char *name; int slot; } adds[] = {{"eras", 24}, {"years", 32}, {"months", 41}, {"weeks", 48}, {"days", 54}, {"halves", 67}, {"hours", 75}, {"minutes", 80}, {"seconds", 85}, {"nanoseconds", 90}};
    for (auto s : {L"GregorianCalendar", L"JapaneseCalendar", L"HebrewCalendar", L"HijriCalendar", L"UmAlQuraCalendar", L"PersianCalendar", L"ChineseLunarCalendar", L"JulianCalendar"})
        for (INT64 t : {at(2024, 1, 31, 13), at(2024, 2, 29), at(2023, 4, 19, 23, 59, 59), at(2019, 5, 1), at(1989, 1, 7, 12)})
        {
            void *c = made({L"en-US"}, s, L"12HourClock", L"UTC"); if (!c) break; set(c, t); printf("%ls ", s); now(c); puts("");
            for (auto &a : adds) { printf("  %s", a.name); for (int n : {1, -1, 12, -13, 100, 100000, INT_MIN, INT_MAX}) { set(c, t); HRESULT hr = give(c, a.slot, n); if (hr) printf(" %d:%08lx%s", n, hr, get(c) == t ? "" : " moved"); else printf(" %d:%s", n, when(get(c))); } puts(""); }
        }
}
static void puts_()
{
    static const struct { const char *name; int slot, values[12]; } all[] = {{"era", 23, {0, 1, 2, 3, 4, 5, 6, -1}}, {"year", 31, {0, 1, 2, 31, 64, 65, 1912, 2023, 9999, 10000, -1}}, {"month", 40, {0, 1, 2, 3, 6, 7, 12, 13, 14, -1}}, {"day", 53, {0, 1, 28, 29, 30, 31, 32, -1}},
        {"half", 66, {0, 1, 2, 3, -1}}, {"hour", 74, {0, 1, 11, 12, 13, 23, 24, -1}}, {"minute", 79, {0, 59, 60, -1}}, {"second", 84, {0, 59, 60, -1}}, {"nanosecond", 89, {0, 1, 99, 100, 150, 999999999, 1000000000, -1}}};
    static const int counts[] = {8, 11, 10, 8, 5, 8, 4, 4, 8};
    for (auto s : {L"GregorianCalendar", L"JapaneseCalendar", L"HebrewCalendar", L"PersianCalendar", L"ChineseLunarCalendar"}) for (auto k : {L"12HourClock", L"24HourClock"}) for (INT64 t : {at(2024, 1, 31, 13, 14, 15), at(2024, 2, 29, 0, 30), at(1989, 1, 7, 12)})
    {
        void *c = made({L"en-US"}, s, k, L"UTC"); if (!c) break; set(c, t); printf("%ls %ls ", s, k); now(c); puts("");
        for (int i = 0; i < 9; i++) { printf("  %s", all[i].name); for (int n = 0; n < counts[i]; n++) { set(c, t); HRESULT hr = give(c, all[i].slot, all[i].values[n]); if (hr) printf(" %d:%08lx%s", all[i].values[n], hr, get(c) == t ? "" : " moved"); else printf(" %d:%s", all[i].values[n], when(get(c))); } puts(""); }
    }
}
static void zones()
{
    for (auto z : {L"America/Los_Angeles", L"Europe/London", L"Australia/Lord_Howe", L"Asia/Tokyo", L"America/Sao_Paulo"}) for (auto k : {L"12HourClock", L"24HourClock"})
    {
        void *c = made({L"en-US"}, L"GregorianCalendar", k, z); if (!c) continue; printf("%ls %ls\n", z, k);
        for (INT64 t : {at(2024, 3, 10, 9, 59, 59), at(2024, 3, 10, 10), at(2024, 11, 3, 8, 30), at(2024, 11, 3, 9, 30), at(2024, 11, 3, 10), at(2024, 3, 31, 0, 59, 59), at(2024, 3, 31, 1), at(2024, 10, 27, 0, 30), at(2024, 10, 27, 1, 30), at(2006, 4, 5, 12), at(1980, 7, 1), at(2018, 11, 4, 3)})
        { set(c, t); boolean b = 9; SLOT(c, 103, boolean *)(c, &b); printf("  %s ", when(t)); now(c); printf(" dst %d", b); spans(c); puts(""); }
        set(c, at(2024, 3, 9, 10, 30)); give(c, 54, 1); printf("  into the gap %s ", when(get(c))); now(c); give(c, 75, 1); printf(" +1h %s ", when(get(c))); now(c); puts("");
        set(c, at(2024, 11, 2, 8, 30)); give(c, 54, 1); printf("  into the fold %s ", when(get(c))); now(c); give(c, 75, 1); printf(" +1h %s ", when(get(c))); now(c); give(c, 80, 60); printf(" +60m %s ", when(get(c))); now(c); puts("");
        set(c, at(2024, 3, 10, 9)); HRESULT hr = give(c, 74, 2); printf("  hour 2 on the short day %08lx %s ", hr, when(get(c))); now(c); hr = give(c, 74, 3); printf(" hour 3 %08lx %s\n", hr, when(get(c)));
    }
}
static void two()
{
    void *a = made({L"en-US"}, L"GregorianCalendar", L"12HourClock", L"UTC"), *b = made({L"ja-JP"}, L"JapaneseCalendar", L"24HourClock", L"Asia/Tokyo"); if (!a || !b) return; INT32 r = 9; void *n = 0;
    set(a, at(2024, 1, 1)); set(b, at(2024, 1, 1)); HRESULT h = SLOT(a, 93, void *, INT32 *)(a, b, &r); printf("same %08lx %d\n", h, r); set(b, at(2024, 1, 2)); SLOT(a, 93, void *, INT32 *)(a, b, &r); printf("before %d\n", r); SLOT(b, 93, void *, INT32 *)(b, a, &r); printf("after %d\n", r);
    r = 9; h = SLOT(a, 93, void *, INT32 *)(a, 0, &r); printf("nobody %08lx %d\n", h, r); r = 9; h = SLOT(a, 94, INT64, INT32 *)(a, at(2025, 1, 1), &r); printf("time %08lx %d", h, r); SLOT(a, 94, INT64, INT32 *)(a, at(2024, 1, 1), &r); printf(" %d", r); SLOT(a, 94, INT64, INT32 *)(a, 0, &r); printf(" %d\n", r);
    printf("clone %08lx ", SLOT(b, 6, void **)(b, &n)); if (n) { tell(n); now(n); puts(""); give(n, 54, 1); printf("apart %s %s\n", when(get(n)), when(get(b))); }
    printf("copy %08lx ", SLOT(b, 95, void *)(b, a)); tell(a); now(a); puts(""); printf("copy to nobody %08lx\n", SLOT(b, 95, void *)(b, 0));
    a = made({L"en-US"}, L"GregorianCalendar", L"12HourClock", L"UTC"); set(a, at(2024, 3, 9, 15, 4, 5)); for (auto s : systems) { printf("%ls %08lx ", s, SLOT(a, 13, HSTRING)(a, str(s))); now(a); printf(" %s\n", when(get(a))); }
    SLOT(a, 13, HSTRING)(a, str(L"GregorianCalendar")); set(a, at(9000, 1, 1)); printf("too late for it %08lx ", SLOT(a, 13, HSTRING)(a, str(L"UmAlQuraCalendar"))); printf("%s ", text(a, 12)); now(a); printf(" %s\n", when(get(a)));
    set(a, at(2024, 3, 9, 15)); SLOT(a, 13, HSTRING)(a, str(L"GregorianCalendar")); set(a, at(2024, 3, 9, 15)); SLOT(a, 15, HSTRING)(a, str(L"24HourClock")); now(a); puts(""); void *z = as(a, kZone); SLOT(z, 7, HSTRING)(z, str(L"Asia/Tokyo")); now(a); printf(" %s\n", when(get(a)));
    INT64 was; FILETIME f; GetSystemTimeAsFileTime(&f); was = ((INT64)f.dwHighDateTime << 32) + f.dwLowDateTime; HRESULT hr = SLOT(a, 18)(a); INT64 d = get(a) - was; printf("now %08lx %s\n", hr, d >= 0 && d < 100000000 ? "yes" : "no");
    void *e = made({L"en-US"}, L"GregorianCalendar", L"12HourClock", L"UTC"); d = get(e) - was; printf("a new one is at %s\n", d >= 0 && d < 100000000 ? "now" : when(get(e)));
}
// 从最早走到最晚，一年一行：纪元 年 头一天 每个月几天（9＝29 天，0＝30 天，1＝31 天）
static void walk(const wchar_t *system, INT64 from, int count)
{
    void *c = made({L"en-US"}, system, L"24HourClock", L"UTC"); if (!c) return; printf("%ls\n", system); if (from == INT64_MIN) SLOT(c, 7)(c); else set(c, from);
    for (int i = 0; i < count; i++)
    {
        give(c, 53, num(c, 49)); give(c, 40, num(c, 36)); give(c, 53, num(c, 49)); int k = num(c, 38); printf("%d/%d %s %d-%d ", num(c, 22), num(c, 30), when(get(c)), num(c, 36), num(c, 37));
        for (int m = 0; m < k; m++) { int n = num(c, 51); if (n >= 29 && n <= 31) putchar("901"[n - 29]); else printf("(%d)", n); INT64 was = get(c); if (give(c, 54, n) || get(c) == was) { puts(" end"); return; } } puts("");
    }
}
// 农历一天一天地看，只用「给时刻、取数」两样：加减那几格在 1985 年头上真机自己会绊住
static void lunar()
{
    void *c = made({L"en-US"}, L"ChineseLunarCalendar", L"24HourClock", L"UTC"); if (!c) return; int year = 0, n = 0;
    for (INT64 t = at(1901, 2, 19), day = 864000000000ll; t <= at(2101, 1, 28); t += day)
    {
        if (set(c, t)) { printf("%s no\n", when(t)); continue; } n++; if (num(c, 52) != 1) continue; int y = num(c, 30); if (t != at(1901, 2, 19)) printf("%d ", n - 1); n = 1;
        if (y != year || num(c, 39) == 1) { printf("\n%d/%d %s #%d %d-%d: ", num(c, 22), y, when(t), num(c, 38), num(c, 36), num(c, 37)); year = y; } const char *s = text(c, 46); if (strchr(s, '*')) printf("leap%s ", s);
    }
    printf("%d\n", n);
}
static void leaps()
{
    const struct { const wchar_t *lang, *system; INT64 t; } all[] = {{L"zh-CN", L"ChineseLunarCalendar", at(2023, 6, 1)}, {L"en-US", L"ChineseLunarCalendar", at(2025, 9, 1)}, {L"he-IL", L"HebrewCalendar", at(2023, 6, 1)}, {L"he-IL", L"HebrewCalendar", at(2024, 6, 1)}, {L"ja-JP", L"JapaneseCalendar", at(2019, 6, 1)}, {L"th-TH", L"ThaiCalendar", at(1940, 6, 1)}, {L"th-TH", L"ThaiCalendar", at(1935, 6, 1)}};
    for (auto &a : all)
    {
        void *c = made({a.lang}, a.system, L"12HourClock", L"UTC"); if (!c) continue; set(c, a.t); printf("%ls %ls ", a.lang, a.system); now(c); spans(c); printf(" era %s year %s\n", text(c, 25), text(c, 33)); give(c, 53, 1);
        give(c, 40, num(c, 36)); for (int i = num(c, 38); i--; give(c, 41, 1)) printf("  %d %s number %s 1=%s 3=%s 4=%s %s\n", num(c, 39), text(c, 42), text(c, 46), text(c, 43, 1), text(c, 43, 3), text(c, 43, 4), when(get(c)));
    }
}
static void picks()
{
    static const struct { std::initializer_list<const wchar_t *> langs; const wchar_t *system; } all[] = {{{L"ar-EG"}, L"HijriCalendar"}, {{L"ar-EG"}, L"UmAlQuraCalendar"}, {{L"ar-MA"}, L"HijriCalendar"}, {{L"fr-FR"}, L"HijriCalendar"}, {{L"fr-FR", L"ar-KW"}, L"HijriCalendar"}, {{L"fa-IR"}, L"HijriCalendar"}, {{L"zh-CN"}, L"JapaneseCalendar"}, {{L"zh-TW"}, L"ChineseLunarCalendar"}, {{L"ja-JP"}, L"ChineseLunarCalendar"}, {{L"zh-HK"}, L"ChineseLunarCalendar"}, {{L"yi-001"}, L"HebrewCalendar"},
        {{L"ps-AF"}, L"PersianCalendar"}, {{L"de-DE"}, L"PersianCalendar"}, {{L"de-DE"}, L"KoreanCalendar"}, {{L"de-DE"}, L"TaiwanCalendar"}, {{L"zh-CN"}, L"TaiwanCalendar"}, {{L"de-DE"}, L"ThaiCalendar"}, {{L"de-DE"}, L"JulianCalendar"}, {{L"ar-SA"}, L"JulianCalendar"}, {{L"ar-SA"}, L"GregorianCalendar"}, {{L"he-IL"}, L"GregorianCalendar"}, {{L"xx-YY", L"de-DE"}, L"HebrewCalendar"}, {{L"en-US-u-nu-arab"}, L"HebrewCalendar"}, {{L"en-GB"}, L"GregorianCalendar"}, {{L"sr-Latn"}, L"GregorianCalendar"}};
    for (auto &a : all)
    {
        void *f = factory(CLASS, kFactory2), *c = 0; Langs *l = list(a.langs); SLOT(f, 6, void *, HSTRING, HSTRING, HSTRING, void **)(f, l, str(a.system), str(L"12HourClock"), str(L"UTC"), &c); if (!c) continue;
        tell(c); set(c, at(2024, 3, 9, 15, 4, 5)); printf("    era %s 2=%s year %s month %s 3=%s number %s day %s week %s 2=%s half %s 1=%s\n", text(c, 25), text(c, 26, 2), text(c, 33), text(c, 42), text(c, 43, 3), text(c, 46), text(c, 55), text(c, 58), text(c, 59, 2), text(c, 68), text(c, 69, 1));
    }
}
// 波斯历哪些闰年离上一个闰年五年：平常四年一闰，隔三十来年拖一年
static void persian()
{
    void *c = made({L"en-US"}, L"PersianCalendar", L"24HourClock", L"UTC"); if (!c) return; set(c, at(2000, 6, 15)); give(c, 53, 1); give(c, 40, 12); int last = 0, n = 0;
    for (int y = 1; y < 9378; y++) { if (give(c, 31, y)) { printf("%d no\n", y); continue; } if (num(c, 51) != 30) continue; if (y - last != 4) printf("%d%s", y, ++n % 20 ? " " : "\n"); last = y; } puts("");
}
static BOOL CALLBACK one(LPWSTR name, DWORD, LPARAM)
{
    if (!name[0]) return TRUE; void *f = factory(CLASS, kFactory), *c = 0; SLOT(f, 6, void *, void **)(f, list({name}), &c); if (!c) { printf("%ls none\n", name); return TRUE; }
    printf("%ls %s", name, text(c, 12)); printf(" %s", text(c, 14)); printf(" %s", text(c, 10)); const char *own = text(c, 102); printf(" %s ", own); char keep[100]; strcpy(keep, own); set(c, at(2024, 3, 9, 15));
    for (auto s : {L"HebrewCalendar", L"HijriCalendar", L"JapaneseCalendar", L"UmAlQuraCalendar", L"PersianCalendar", L"ChineseLunarCalendar", L"KoreanCalendar", L"TaiwanCalendar", L"ThaiCalendar", L"JulianCalendar"}) { void *d = made({name}, s, L"12HourClock", L"UTC"); putchar(d && !strcmp(text(d, 102), keep) ? s[0] == L'J' && s[1] == L'u' ? 'j' : s[0] == L'H' && s[1] == L'i' ? 'h' : s[0] == L'T' && s[1] == L'h' ? 't' : (char)s[0] : '-'); }
    puts(""); return TRUE;
}
static void odd()
{
    for (auto l : {L"ja-JP-u-ca-japanese", L"he-IL-u-ca-hebrew", L"fa-IR-u-ca-gregory", L"th-TH-u-ca-gregory", L"ar-SA-u-ca-gregory", L"ar-SA-u-ca-islamic", L"ar-SA-u-ca-islamic-civil", L"ar-EG-u-ca-islamic-umalqura", L"fa-IR-u-ca-persian", L"zh-CN-u-ca-chinese", L"ko-KR-u-ca-dangi", L"zh-TW-u-ca-roc", L"th-TH-u-ca-buddhist", L"en-US-u-ca-gregory", L"en-US-u-ca-gregorian", L"en-US-u-ca-roc-nu-thai", L"en-US-u-nu-thai-ca-roc", L"en-US-u-nu-xxxx-ca-roc"})
    { void *f = factory(CLASS, kFactory), *c = 0; SLOT(f, 6, void *, void **)(f, list({l}), &c); printf("%ls", l); if (c) tell(c); else puts(" none"); }
    void *c = made({L"en-US"}, L"GregorianCalendar", L"24HourClock", L"UTC");
    for (auto s : {L"HebrewCalendar", L"GregorianCalendar", L"HijriCalendar", L"ThaiCalendar"}) { SLOT(c, 13, HSTRING)(c, str(s)); tell(c); } HRESULT hr = SLOT(c, 11, HSTRING)(c, str(L"Hebr")); printf("Hebr %08lx %s\n", hr, text(c, 10));
    SLOT(c, 13, HSTRING)(c, str(L"HebrewCalendar")); hr = SLOT(c, 11, HSTRING)(c, str(L"Hebr")); printf("Hebr %08lx %s\n", hr, text(c, 10)); hr = SLOT(c, 11, HSTRING)(c, str(L"Arab")); printf("Arab %08lx %s\n", hr, text(c, 10)); SLOT(c, 13, HSTRING)(c, str(L"GregorianCalendar")); tell(c);
    c = made({L"en-US"}, L"HebrewCalendar", L"24HourClock", L"UTC"); for (int y : {5343, 5400, 5500, 5715, 5716, 5800, 5900, 5999}) { hr = give(c, 31, y); printf("%d %08lx %s -3=%s -2=%s\n", y, hr, text(c, 33), text(c, 34, 3), text(c, 34, 2)); }
    for (auto z : {L"America/Los_Angeles", L"Asia/Tokyo"}) for (auto s : {L"GregorianCalendar", L"UmAlQuraCalendar"})
    {
        c = made({L"en-US"}, s, L"24HourClock", z); SLOT(c, 7)(c); printf("%ls %ls min %s ", z, s, when(get(c))); now(c); SLOT(c, 8)(c); printf(" max %s ", when(get(c))); now(c); puts("");
        for (INT64 t : {-504911232000000000ll, -504911232000000000ll + 288000000000ll * 10 / 10, 2650467743999999999ll, at(1900, 4, 30), at(1900, 4, 30, 8), at(1900, 4, 29, 15), at(2077, 11, 16, 23), at(2077, 11, 17, 5)}) { hr = set(c, t); printf("  %s %08lx ", when(t), hr); now(c); printf(" %s\n", when(get(c))); }
    }
    for (INT64 t : {at(2024, 4, 6, 14, 45), at(2024, 4, 6, 15, 15), at(2024, 4, 6, 15, 45), at(2024, 10, 5, 15, 15), at(2024, 10, 5, 15, 45), at(2024, 10, 5, 16, 45)}) { c = made({L"en-US"}, L"GregorianCalendar", L"24HourClock", L"Australia/Lord_Howe"); set(c, t); now(c); spans(c); puts(""); }
    c = made({L"en-US"}, L"GregorianCalendar", L"24HourClock", L"America/Los_Angeles"); for (int h : {8, 9}) { set(c, at(2024, 11, 3, h, 30)); give(c, 79, 10); printf("minute in the fold %s", when(get(c))); set(c, at(2024, 11, 3, h, 30)); give(c, 74, 1); printf(" hour %s", when(get(c))); set(c, at(2024, 11, 3, h, 30)); give(c, 53, 3); printf(" day %s", when(get(c))); set(c, at(2024, 11, 3, h, 30)); give(c, 67, 1); printf(" half %s\n", when(get(c))); }
    c = made({L"en-US"}, L"GregorianCalendar", L"24HourClock", L"UTC"); set(c, at(2024, 3, 9, 15)); for (int n : {150, 250, 1}) { hr = give(c, 89, n); printf("nano %d %08lx %d %s", n, hr, num(c, 88), when(get(c))); give(c, 90, 60); printf(" +60 %d %s\n", num(c, 88), when(get(c))); }
    for (int n : {1, 3, -1, 100000, INT_MIN, INT_MAX}) { set(c, at(2024, 1, 31, 13)); hr = give(c, 67, n); printf("halves on the long clock %d %08lx %s\n", n, hr, when(get(c))); }
    for (auto l : {L"en-US", L"de-DE", L"ja-JP", L"ko-KR", L"zh-CN", L"ar-SA", L"fr-FR"}) { c = made({l}, L"GregorianCalendar", L"24HourClock", L"UTC"); set(c, at(2024, 9, 4, 15)); printf("%ls", l); for (int k : {26, 43, 59, 69}) for (int n : {0, 1, 2, 3, 4, 6, 8, 9}) printf(" %s", text(c, k, n)); printf(" half %s\n", text(c, 68)); }
}
int main(int argc, char **argv)
{
    const char *w = argc > 1 ? argv[1] : "who"; setvbuf(stdout, 0, _IOFBF, 1 << 16); RoInitialize(RO_INIT_MULTITHREADED);
    if (!strcmp(w, "who")) who(); else if (!strcmp(w, "make")) make(); else if (!strcmp(w, "numbers")) numbers(); else if (!strcmp(w, "names")) names(); else if (!strcmp(w, "lengths")) lengths(); else if (!strcmp(w, "steps")) steps(); else if (!strcmp(w, "puts")) puts_(); else if (!strcmp(w, "zones")) zones(); else if (!strcmp(w, "two")) two();
    else if (!strcmp(w, "umalqura")) years(L"UmAlQuraCalendar", 1317, 1501); else if (!strcmp(w, "chinese")) lunar(); else if (!strcmp(w, "thai")) walk(L"ThaiCalendar", at(1930, 6, 1), 20); else if (!strcmp(w, "japanese")) walk(L"JapaneseCalendar", INT64_MIN, 170); else if (!strcmp(w, "leaps")) leaps(); else if (!strcmp(w, "picks")) picks();
    else if (!strcmp(w, "early")) { walk(L"PersianCalendar", INT64_MIN, 400); walk(L"HijriCalendar", INT64_MIN, 40); walk(L"JulianCalendar", INT64_MIN, 8); walk(L"ThaiCalendar", INT64_MIN, 5); }
    else if (!strcmp(w, "hebrew")) years(L"HebrewCalendar", 5342, 5800); else if (!strcmp(w, "persian")) years(L"PersianCalendar", 1300, 1500); else if (!strcmp(w, "drift")) persian(); else if (!strcmp(w, "every")) EnumSystemLocalesEx(one, LOCALE_WINDOWS, 0, 0); else if (!strcmp(w, "odd")) odd(); else if (!strcmp(w, "hijri")) years(L"HijriCalendar", 1400, 1460);
    printf("done\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
