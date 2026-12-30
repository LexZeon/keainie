/* SPDX-License-Identifier: MIT
 * 名单里没有、写法合规的地区名系统认不认，认了给什么。
 * 据微软「Locale Names」「Custom Locales」「IsValidLocaleName」「LocaleNameToLCID」「LCIDToLocaleName」「ResolveLocaleName」
 * 「GetLocaleInfoEx」「CompareStringEx」「LCMapStringEx」「SetThreadPreferredUILanguages」，没写的问真机。只读设置，不改。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static const WCHAR *const names[] = {
    L"sr-SP", L"en-CN", L"zh-US", L"xx-YY", L"xx", L"xxx", L"xxx-YY", L"xxxx-YY", L"x", L"a-US", L"", L"en-US", L"en", L"en_US", L"en-CN-", L"EN-cn",
    L"en-us", L"xx_yy", L"XX-yy", L"en_CN", L"abcdefgh", L"abcdefgh-US", L"abcdefghi-US", L"abcdefghi", L"sr-Latn-SP", L"sr-latn-sp", L"sr-Cyrl-SP",
    L"zh-Hant-US", L"zh-Hans-US", L"zh-Hant", L"zh-Hans-CN", L"zh-Hant-TW", L"zh-CN-Hans", L"en-Latn-US", L"en-Cyrl-US", L"uz-Arab-XX",
    L"de-DE-u-co-phonebk", L"de-DE_phoneb", L"de-CN_phoneb", L"de-DE-phoneb", L"de-DE_xxxxxx", L"xx-YY_phoneb", L"en-US-x-abc", L"en-US-abc", L"en-US-POSIX",
    L"en-USA", L"en-840", L"en-12", L"en-1", L"en-", L"-US", L"en--US", L"en-US-", L"a1-US", L"12-US", L"en-U1", L"en-UUUUU", L"en-UUUUUUUUU",
    L"tr-XX", L"az-XX", L"fr-XX", L"ar-XX", L"he-XX", L"pt-XX", L"nb-XX", L"ja-US", L"ko-US", L"th-US", L"hi-US", L"cs-CN", L"no-NO", L"iw-IL",
    L"i-klingon", L"x-abc", L"C", L"POSIX", L"en US", L"en.US", L"en-US.UTF-8", L"en-\x00c9S", L"!x-sys-default-locale", L"!x-foo", L"root", L"und", L"und-US",
    L"aaa-bbb-ccc-ddd-eee-fff-ggg-hhh", L"ab-cdefgh-ijklmnop-qrstuvwx-yzabcdef-ghijklmn-opqrstuv-wxyzabcd-efghijkl-mnopqrst",
};
/* 只问语法和认成谁 */
static const WCHAR *const shapes[] = {
    L"en-x-abc", L"en-Latn", L"en-Latn-abc", L"en-Latn-x-abc", L"en-Latn-abcde", L"en-Latn-USA", L"en-Latn-840", L"en-1abc", L"en-L4tn", L"en-Latn-Cyrl",
    L"en-US-1", L"en-US-12", L"en-US-123", L"en-US-1234", L"en-US-a", L"en-US-ab", L"en-US-abcdefgh", L"en-US-abcdefghi", L"en-US-a-b", L"en-US-x", L"en-US-x-", L"en-US-x-a",
    L"en-US-x-abcdefghi", L"en-US-abc-def-ghi-jkl", L"en-US-CN", L"en-US-Latn-abc", L"en-US-_abc", L"en-CN-abc", L"xx-abcdefgh", L"xx-12345", L"xx-1234",
    L"a", L"a-", L"a-b", L"a-1", L"a-12", L"a-abcdefgh", L"a-abcdefghi", L"x-a-b-c", L"x-abc-defg", L"i-a", L"1-US", L"a-b-c-d-e-f-g-h-i-j-k-l-m-n-o-p",
    L"en-u-co-phonebk", L"en-US-u-co-phonebk", L"en-US-u-nu-latn", L"en-US-u-ca-gregory", L"de-u-co-phonebk", L"DE-de-U-CO-PHONEBK", L"de-DE-u-co-phoneb",
    L"de-DE-u-co-phonebk-x-abc", L"de-DE-u-co-standard", L"es-ES-u-co-trad", L"es-ES-u-co-tradnl", L"es-ES_tradnl", L"es-ES-tradnl", L"zh-CN-u-co-stroke", L"zh-CN_stroke", L"zh-CN-u-co-pinyin",
    L"zh-TW-u-co-zhuyin", L"zh-TW_pronun", L"zh-TW-u-co-bopo", L"zh-CN-u-co-phonetic", L"zh-CN_phoneb", L"ja-JP-u-co-unihan", L"ja-JP_radstr", L"ja-JP-u-co-radical", L"hu-HU-u-co-techn", L"hu-HU_technl", L"hu-HU-u-co-technl",
    L"ka-GE_modern", L"ka-GE-u-co-modern", L"x-IV_mathan", L"x-IV-mathan", L"zh-HK_radstr", L"zh-MO_radstr", L"zh-MO_stroke", L"zh-SG_stroke", L"zh-HK_stroke", L"zh-TW_radstr",
    L"ab-CD-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaa", L"ab-CD-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaa",
    L"ab-CD-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaaa-aaaaaaa", L"zz-ZZ", L"en-ZZ", L"en-AA", L"en-001", L"en-150", L"en-999", L"ar-001", L"es-419", L"en-029", L"sr-YU", L"en-EU", L"en-UK",
    L"xx-CN", L"xx-US", L"xx-Hans-CN", L"xx-JP-abc", L"zh-DE", L"en-HK-x-1", L"zh-Hant-CN", L"zh-Hans-TW", L"zh-Hans-HK", L"en-Hans-CN",
};
#define N ((int)ARRAYSIZE(names))
#define T(x) {LOCALE_##x, #x}
static const struct { LCTYPE t; const char *s; } text[] = {
    T(SNAME), T(SPARENT), T(SENGLISHDISPLAYNAME), T(SNATIVEDISPLAYNAME), T(SLOCALIZEDDISPLAYNAME), T(SENGLISHLANGUAGENAME), T(SNATIVELANGUAGENAME),
    T(SLOCALIZEDLANGUAGENAME), T(SENGLISHCOUNTRYNAME), T(SNATIVECOUNTRYNAME), T(SLOCALIZEDCOUNTRYNAME), T(SABBREVLANGNAME), T(SABBREVCTRYNAME),
    T(SISO639LANGNAME), T(SISO639LANGNAME2), T(SISO3166CTRYNAME), T(SISO3166CTRYNAME2), T(SSCRIPTS), T(SCONSOLEFALLBACKNAME), T(SSORTLOCALE), T(SSORTNAME),
    T(SDECIMAL), T(STHOUSAND), T(SGROUPING), T(SLIST), T(SNEGATIVESIGN), T(SPOSITIVESIGN), T(SNATIVEDIGITS), T(SPERCENT), T(SNAN), T(SPOSINFINITY),
    T(SCURRENCY), T(SINTLSYMBOL), T(SENGCURRNAME), T(SNATIVECURRNAME), T(SMONDECIMALSEP), T(SMONTHOUSANDSEP), T(SMONGROUPING),
    T(SSHORTDATE), T(SLONGDATE), T(SYEARMONTH), T(SMONTHDAY), T(STIMEFORMAT), T(SSHORTTIME), T(SDURATION), T(SAM), T(SPM), T(SDATE), T(STIME),
    T(SDAYNAME1), T(SABBREVDAYNAME1), T(SSHORTESTDAYNAME1), T(SMONTHNAME1), T(SABBREVMONTHNAME1), T(SMONTHNAME13), T(SSHORTESTAM), T(SSHORTESTPM), T(SRELATIVELONGDATE), T(SOPENTYPELANGUAGETAG), T(SKEYBOARDSTOINSTALL),
}, number[] = {
    T(ILANGUAGE), T(IDEFAULTLANGUAGE), T(INEUTRAL), T(ICOUNTRY), T(IDEFAULTCOUNTRY), T(IGEOID), T(IDEFAULTCODEPAGE), T(IDEFAULTANSICODEPAGE), T(IDEFAULTMACCODEPAGE),
    T(IDEFAULTEBCDICCODEPAGE), T(IDIGITS), T(ILZERO), T(INEGNUMBER), T(ICURRDIGITS), T(IINTLCURRDIGITS), T(ICURRENCY), T(INEGCURR), T(IPOSITIVEPERCENT), T(INEGATIVEPERCENT),
    T(ICALENDARTYPE), T(IOPTIONALCALENDAR), T(IFIRSTDAYOFWEEK), T(IFIRSTWEEKOFYEAR), T(IMEASURE), T(IPAPERSIZE), T(IDIGITSUBSTITUTION), T(IREADINGLAYOUT),
    T(IDATE), T(ILDATE), T(ITIME), T(ITLZERO), T(ICENTURY), T(IDAYLZERO), T(IMONLZERO), T(IPOSSIGNPOSN), T(INEGSIGNPOSN),
};

static const char *plain(const WCHAR *s)
{
    static char ring[4][1200];
    static int turn;
    char *out = ring[turn = (turn + 1) % 4];
    int n = 0;
    for (; *s && n < 1180; ++s) n += *s > 0x20 && *s < 0x7f && *s != '\\' ? sprintf(out + n, "%c", *s) : *s == ' ' ? sprintf(out + n, " ") : sprintf(out + n, "\\%04x", *s);
    out[n] = 0;
    return out;
}

static BOOL CALLBACK date(LPWSTR s, CALID id, LPARAM p)
{
    (void)p;
    printf(" %u{%s}", (unsigned)id, plain(s));
    return TRUE;
}

static BOOL CALLBACK hour(LPWSTR s, LPARAM p)
{
    (void)p;
    printf(" {%s}", plain(s));
    return TRUE;
}

static void one(const WCHAR *n)
{
    char a[400];
    WCHAR b[256];
    int r;
    strcpy(a, plain(n));
    SetLastError(0);
    r = IsValidLocaleName(n);
    printf("%s/valid\t%d", a, r);
    printf(" %lu", GetLastError());
    for (int f = 0; f < 2; ++f) {
        SetLastError(0);
        LCID id = LocaleNameToLCID(n, f ? LOCALE_ALLOW_NEUTRAL_NAMES : 0);
        printf(" %lx %lu", id, GetLastError());
    }
    SetLastError(0), *b = 0;
    r = ResolveLocaleName(n, b, 256);
    printf(" resolve %d %s", r, plain(b));
    printf(" %lu\n", r ? 0 : GetLastError());
    if (!IsValidLocaleName(n)) {
        SetLastError(0), *b = 0;
        r = GetLocaleInfoEx(n, LOCALE_SNAME, b, 256);
        printf("%s/not\t%d %s", a, r, plain(b));
        printf(" %lu", GetLastError());
        SetLastError(0);
        r = CompareStringEx(n, 0, L"a", 1, L"B", 1, NULL, NULL, 0);
        printf(" compare %d", r);
        printf(" %lu\n", GetLastError());
        return;
    }
    for (int i = 0; i < (int)ARRAYSIZE(text); ++i) {
        SetLastError(0), *b = 0;
        r = GetLocaleInfoEx(n, text[i].t, b, 256);
        printf("%s/%s\t%d [%s]", a, text[i].s, r, plain(b));
        printf(" %lu\n", r ? 0 : GetLastError());
    }
    printf("%s/numbers\t", a);
    for (int i = 0; i < (int)ARRAYSIZE(number); ++i) {
        DWORD v = 0xffffffff;
        r = GetLocaleInfoEx(n, number[i].t | LOCALE_RETURN_NUMBER, (WCHAR *)&v, 2);
        printf(" %s=%d:%lx", number[i].s, r, v);
    }
    SYSTEMTIME day = {2026, 3, 4, 7, 8, 9, 5, 0}, later = {2026, 11, 0, 22, 20, 5, 6, 0};
    printf("\n%s/format\t", a);
    const SYSTEMTIME *when[] = {&day, &later};
    for (int i = 0; i < 2; ++i) {
        *b = 0, GetDateFormatEx(n, DATE_SHORTDATE, when[i], NULL, b, 256, NULL), printf("%s | ", plain(b));
        *b = 0, GetDateFormatEx(n, DATE_LONGDATE, when[i], NULL, b, 256, NULL), printf("%s | ", plain(b));
        *b = 0, GetTimeFormatEx(n, 0, when[i], NULL, b, 256), printf("%s | ", plain(b));
        *b = 0, GetTimeFormatEx(n, TIME_NOSECONDS, when[i], NULL, b, 256), printf("%s | ", plain(b));
    }
    *b = 0, GetNumberFormatEx(n, 0, L"-1234567.891", NULL, b, 256), printf("%s | ", plain(b));
    *b = 0, GetCurrencyFormatEx(n, 0, L"-1234567.891", NULL, b, 256), printf("%s\n", plain(b));
    printf("%s/case\t", a);
    static const DWORD how[] = {LCMAP_UPPERCASE, LCMAP_LOWERCASE, LCMAP_UPPERCASE | LCMAP_LINGUISTIC_CASING, LCMAP_LOWERCASE | LCMAP_LINGUISTIC_CASING, LCMAP_TITLECASE};
    for (int i = 0; i < (int)ARRAYSIZE(how); ++i) {
        *b = 0, SetLastError(0), r = LCMapStringEx(n, how[i], L"iI\x0131\x0130\x00df", -1, b, 256, NULL, NULL, 0);
        printf("%d %s ", r, plain(b));
    }
    static const WCHAR *const pair[][2] = {{L"i", L"\x0131"}, {L"z", L"\x00e4"}, {L"ch", L"d"}, {L"a", L"B"}, {L"a", L"A"}, {L"ll", L"m"}, {L"\x4e00", L"\x4e8c"}, {L"\x00e5", L"z"}};
    printf("| ");
    for (int i = 0; i < (int)ARRAYSIZE(pair); ++i) printf("%d", CompareStringEx(n, 0, pair[i][0], -1, pair[i][1], -1, NULL, NULL, 0));
    NLSVERSIONINFOEX v = {.dwNLSVersionInfoSize = sizeof v};
    SetLastError(0);
    r = GetNLSVersionEx(COMPARE_STRING, n, &v);
    printf(" | nls %d %lx %08lx", r, v.dwEffectiveId, v.guidCustomVersion.Data1);
    *b = 0, r = GetCalendarInfoEx(n, CAL_GREGORIAN, NULL, CAL_SSHORTDATE, b, 256, NULL);
    printf(" | cal %d %s\n%s/dates\t", r, plain(b), a);
    EnumDateFormatsExEx(date, n, DATE_SHORTDATE, 0);
    printf(" |");
    EnumDateFormatsExEx(date, n, DATE_LONGDATE, 0);
    printf(" |");
    EnumTimeFormatsEx(hour, n, 0, 0);
    printf("\n");
}

static BOOL CALLBACK listed(LPWSTR s, DWORD flags, LPARAM p)
{
    (void)flags;
    for (int i = 0; i < N; ++i)
        if (!lstrcmpiW(s, names[i])) ++*(int *)p;
    return TRUE;
}

int main(void)
{
    WCHAR b[256];
    int r, known = 0;
    for (int i = 0; i < N; ++i) one(names[i]);
    for (int i = 0; i < (int)ARRAYSIZE(shapes); ++i) {
        const WCHAR *n = shapes[i];
        static const LCTYPE ask[] = {LOCALE_SNAME, LOCALE_SPARENT, LOCALE_SENGLISHLANGUAGENAME, LOCALE_SENGLISHCOUNTRYNAME, LOCALE_SISO639LANGNAME, LOCALE_SISO3166CTRYNAME,
            LOCALE_SABBREVLANGNAME, LOCALE_SABBREVCTRYNAME, LOCALE_SCURRENCY, LOCALE_SINTLSYMBOL, LOCALE_SSHORTDATE, LOCALE_SSCRIPTS};
        static const LCTYPE num[] = {LOCALE_ICOUNTRY, LOCALE_IGEOID, LOCALE_INEUTRAL};
        printf("shape_%s\t%d %lx", plain(n), IsValidLocaleName(n), LocaleNameToLCID(n, 0));
        *b = 0, ResolveLocaleName(n, b, 256), printf(" %s", plain(b));
        for (int j = 0; j < (int)ARRAYSIZE(ask); ++j) *b = 0, GetLocaleInfoEx(n, ask[j], b, 256), printf(" [%s]", plain(b));
        for (int j = 0; j < (int)ARRAYSIZE(num); ++j) {
            DWORD v = 0xffff;
            GetLocaleInfoEx(n, num[j] | LOCALE_RETURN_NUMBER, (WCHAR *)&v, 2), printf(" %lx", v);
        }
        printf("\n");
    }
    static const LCID ids[] = {0x1000, 0x1400, 0x0c00, 0x1001, 0x3000, 0x2000, 0x4c00, 0x7f, 0x2409, 0x0009, 0x0409, 0x7c1a, 0x0c1a, 0x10407, 0x99};
    for (int i = 0; i < (int)ARRAYSIZE(ids); ++i) {
        printf("id_%lx\t%d", ids[i], IsValidLocale(ids[i], LCID_INSTALLED));
        for (int f = 0; f < 2; ++f) {
            *b = 0, SetLastError(0), r = LCIDToLocaleName(ids[i], b, 256, f ? LOCALE_ALLOW_NEUTRAL_NAMES : 0);
            printf(" %d %s", r, plain(b));
            printf(" %lu", r ? 0 : GetLastError());
        }
        *b = 0, SetLastError(0), r = GetLocaleInfoW(ids[i], LOCALE_SSHORTDATE, b, 256);
        printf(" %d %s", r, plain(b));
        printf(" %lu %lx\n", r ? 0 : GetLastError(), ConvertDefaultLocale(ids[i]));
    }
    EnumSystemLocalesEx(listed, LOCALE_ALL, (LPARAM)&known, NULL);
    printf("enumerated\t%d\n", known);
    /* 线程的界面语言给没见过的名字 */
    static const WCHAR *const ui[] = {L"sr-SP\0", L"en-CN\0zh-CN\0", L"xx-YY\0en-US\0", L"abcdefghi-US\0", L"zh-Hant-US\0"};
    for (int i = 0; i < (int)ARRAYSIZE(ui); ++i) {
        ULONG count = 99, got = 0, size = 256;
        SetLastError(0);
        r = SetThreadPreferredUILanguages(MUI_LANGUAGE_NAME, ui[i], &count);
        printf("ui_%d\t%d %lu %lu", i, r, count, GetLastError());
        r = GetThreadPreferredUILanguages(MUI_LANGUAGE_NAME, &got, b, &size);
        printf(" %d %lu %lu", r, got, size);
        for (const WCHAR *p = b; r && *p; p += lstrlenW(p) + 1) printf(" %s", plain(p));
        SetThreadPreferredUILanguages(MUI_LANGUAGE_NAME, NULL, NULL);
        printf("\n");
    }
    return 0;
}
