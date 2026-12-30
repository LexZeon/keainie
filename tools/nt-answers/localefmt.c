/* SPDX-License-Identifier: MIT
 * 常用的五十九个地区，各样格式是什么。问法同 localename.c。
 * 据微软「Locale Names」「Custom Locales」「IsValidLocaleName」「LocaleNameToLCID」「LCIDToLocaleName」「ResolveLocaleName」
 * 「GetLocaleInfoEx」「CompareStringEx」「LCMapStringEx」「SetThreadPreferredUILanguages」，没写的问真机。只读设置，不改。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static const WCHAR *const names[] = {
    L"ar-EG", L"ar-SA", L"bg-BG", L"ca-ES", L"cs-CZ", L"da-DK", L"de-AT", L"de-CH", L"de-DE", L"el-GR", L"en-AU", L"en-CA", L"en-GB", L"en-IN", L"en-NZ",
    L"en-US", L"en-ZA", L"es-AR", L"es-ES", L"es-MX", L"et-EE", L"fa-IR", L"fi-FI", L"fr-BE", L"fr-CA", L"fr-CH", L"fr-FR", L"he-IL", L"hi-IN", L"hr-HR",
    L"hu-HU", L"id-ID", L"it-IT", L"ja-JP", L"kk-KZ", L"ko-KR", L"lt-LT", L"lv-LV", L"ms-MY", L"nb-NO", L"nl-BE", L"nl-NL", L"pl-PL", L"pt-BR", L"pt-PT",
    L"ro-RO", L"ru-RU", L"sk-SK", L"sl-SI", L"sr-Cyrl-RS", L"sr-Latn-RS", L"sv-SE", L"th-TH", L"tr-TR", L"uk-UA", L"vi-VN", L"zh-CN", L"zh-HK", L"zh-TW",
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
    printf("\n%s/more\t", a);
    EnumDateFormatsExEx(date, n, DATE_YEARMONTH, 0);
    printf(" |");
    EnumDateFormatsExEx(date, n, DATE_MONTHDAY, 0);
    printf(" |");
    EnumTimeFormatsEx(hour, n, TIME_NOSECONDS, 0);
    printf("\n");
    static const struct { LCTYPE t; int n; const char *s; } run[] = {{LOCALE_SDAYNAME1, 7, "days"}, {LOCALE_SABBREVDAYNAME1, 7, "days3"}, {LOCALE_SSHORTESTDAYNAME1, 7, "days2"},
        {LOCALE_SMONTHNAME1, 12, "months"}, {LOCALE_SABBREVMONTHNAME1, 12, "months3"}, {LOCALE_SMONTHNAME1 | LOCALE_RETURN_GENITIVE_NAMES, 12, "monthsof"},
        {LOCALE_SABBREVMONTHNAME1 | LOCALE_RETURN_GENITIVE_NAMES, 12, "monthsof3"}};
    for (int i = 0; i < (int)ARRAYSIZE(run); ++i) {
        printf("%s/%s\t", a, run[i].s);
        for (int j = 0; j < run[i].n; ++j) {
            *b = 0, GetLocaleInfoEx(n, run[i].t + j, b, 256), printf("[%s]", plain(b));
        }
        printf("\n");
    }
}

int main(void)
{
    for (int i = 0; i < N; ++i) one(names[i]);
    return 0;
}
