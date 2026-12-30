/* SPDX-License-Identifier: MIT
 * 用户的地区是名单上没有的那种（英文界面、地区中国的 en-CN）时，程序看见的是什么编号、什么名字、什么格式。
 * 题自己把用户的地区写进注册表、开一个子进程看，看完写回去。
 * 据微软「Locale Names」「LOCALE_CUSTOM_* Constants」：用户自己的那个补充地区编号是 LOCALE_CUSTOM_DEFAULT。
 * 用法：不带参数全问；`userlocale child` 只说眼下这个用户的（KEAINIE_BASE_LANG 替身用）。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static const char *plain(const WCHAR *s)
{
    static char out[8][400];
    static int turn;
    char *p = out[turn = (turn + 1) % 8], *start = p;
    for (; *s && p < start + 390; ++s)
        if (*s >= 0x20 && *s < 0x7f) *p++ = (char)*s;
        else p += sprintf(p, "\\%04x", *s);
    *p = 0;
    return start;
}

static void child(void)
{
    WCHAR b[128], c[128], d[128];
    SYSTEMTIME t = {2026, 3, 0, 7, 20, 9, 5, 0};
    printf(" ids\tuser %lx system %lx thread %lx langid %x ui %x\n", GetUserDefaultLCID(), GetSystemDefaultLCID(), GetThreadLocale(), GetUserDefaultLangID(), GetUserDefaultUILanguage());
    int r = GetUserDefaultLocaleName(b, 128);
    printf(" name\t%d %s", r, r ? plain(b) : "");
    r = GetSystemDefaultLocaleName(b, 128);
    printf(" system %d %s\n", r, r ? plain(b) : "");
    static const LCID id[] = {LOCALE_USER_DEFAULT, LOCALE_SYSTEM_DEFAULT, LOCALE_CUSTOM_DEFAULT, LOCALE_CUSTOM_UNSPECIFIED, LOCALE_CUSTOM_UI_DEFAULT, 0, 0x409};
    for (int i = 0; i < (int)ARRAYSIZE(id); ++i) {
        *b = *c = 0, SetLastError(0);
        r = LCIDToLocaleName(id[i], b, 128, 0);
        DWORD e = GetLastError();
        SetLastError(0);
        int s = GetLocaleInfoW(id[i], LOCALE_SNAME, c, 128);
        printf(" id_%lx\t%d %s %lu | %d %s %lu | valid %d %d convert %lx\n", id[i], r, plain(b), e, s, plain(c), GetLastError(), IsValidLocale(id[i], LCID_SUPPORTED), IsValidLocale(id[i], LCID_INSTALLED), ConvertDefaultLocale(id[i]));
    }
    static const WCHAR *const name[] = {NULL, L"", L"en-CN", L"EN_cn", L"xx-YY", L"zh-US", L"en-US", LOCALE_NAME_SYSTEM_DEFAULT};
    for (int i = 0; i < (int)ARRAYSIZE(name); ++i) {
        *b = *c = *d = 0;
        LCID l = LocaleNameToLCID(name[i], 0);
        GetLocaleInfoEx(name[i], LOCALE_SNAME, b, 128);
        GetLocaleInfoEx(name[i], LOCALE_ILANGUAGE, c, 128);
        GetLocaleInfoEx(name[i], LOCALE_SSHORTDATE, d, 128);
        printf(" name_%s\t%lx %s %s %s", name[i] ? plain(name[i]) : "null", l, plain(b), plain(c), plain(d));
        *b = *c = 0;
        GetDateFormatEx(name[i], DATE_LONGDATE, &t, NULL, b, 128, NULL);
        GetCurrencyFormatEx(name[i], 0, L"1234.5", NULL, c, 128);
        printf(" | %s | %s\n", plain(b), plain(c));
    }
    static const LCTYPE info[] = {LOCALE_SCURRENCY, LOCALE_SINTLSYMBOL, LOCALE_ICOUNTRY, LOCALE_IGEOID, LOCALE_SISO3166CTRYNAME, LOCALE_SISO639LANGNAME, LOCALE_IDEFAULTANSICODEPAGE, LOCALE_IDEFAULTLANGUAGE, LOCALE_IMEASURE, LOCALE_IFIRSTDAYOFWEEK,
        LOCALE_STIMEFORMAT, LOCALE_SDECIMAL, LOCALE_SENGLISHDISPLAYNAME, LOCALE_SPARENT};
    printf(" user");
    for (int i = 0; i < (int)ARRAYSIZE(info); ++i) {
        *b = *c = 0;
        GetLocaleInfoEx(NULL, info[i], b, 128);
        GetLocaleInfoW(LOCALE_USER_DEFAULT, info[i], c, 128);
        printf("%s%s", i ? " | " : "\t", plain(b));
        if (lstrcmpW(b, c)) printf(" (%s)", plain(c));
    }
    printf("\n compare\t%d %d %d\n", CompareStringEx(NULL, 0, L"a", -1, L"B", -1, NULL, NULL, 0), CompareStringW(LOCALE_USER_DEFAULT, 0, L"a", -1, L"B", -1), CompareStringW(GetUserDefaultLCID(), 0, L"a", -1, L"B", -1));
    ULONG n = 0, size = 128;
    r = GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &n, b, &size);
    printf(" ui\t%d %lu %s", r, n, r ? plain(b) : "");
    printf(" set %d", SetThreadLocale(LOCALE_CUSTOM_UNSPECIFIED));
    printf(" %lx\n", GetThreadLocale());
    /* 两套 C 库照用户的、照名字设地区，设出来的名字要能再设回去（C++ 的 std::locale("") 这样用） */
    static const char *const lib[] = {"msvcrt.dll", "ucrtbase.dll"}, *const loc[] = {"", "en-CN", "en_CN", "xx-YY", "en-US", "English_United States.1252", "nonsense!"};
    for (int i = 0; i < 2; ++i) {
        char *(__cdecl *set)(int, const char *) = (void *)GetProcAddress(LoadLibraryA(lib[i]), "setlocale");
        for (int j = 0; j < (int)ARRAYSIZE(loc); ++j) {
            char one[200] = "", *got;
            set(0, "C");
            if ((got = set(0, loc[j]))) lstrcpynA(one, got, 200);
            printf(" %s_%s\t%s", lib[i], loc[j], got ? one : "null");
            set(0, "C");
            printf(" again %d\n", got && set(0, one));
        }
        set(0, "C");
    }
}

int main(int argc, char **argv)
{
    if (argc > 1 && !strcmp(argv[1], "child")) return child(), 0;
    static const struct { const WCHAR *name, *id; } user[] = {
        {L"en-CN", L"00001000"}, {L"en-CN", L"00000409"}, {L"en-CN", L"00000C00"}, {L"xx-YY", L"00001000"}, {L"de-CH", L"00000807"}, {L"de-CH", L"00000409"}, {L"nonsense!", L"00000407"}, {L"zh-Hans-US", L"00001000"}, {L"en-001", L"00001000"},
    };
    HKEY key;
    WCHAR name[86] = L"", id[16] = L"", self[MAX_PATH], line[MAX_PATH + 16];
    DWORD name_size = sizeof name, id_size = sizeof id;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, L"Control Panel\\International", 0, KEY_ALL_ACCESS, &key)) return 1;
    LSTATUS had_name = RegQueryValueExW(key, L"LocaleName", NULL, NULL, (BYTE *)name, &name_size), had_id = RegQueryValueExW(key, L"Locale", NULL, NULL, (BYTE *)id, &id_size);
    GetModuleFileNameW(NULL, self, MAX_PATH);
    for (int i = 0; i < (int)ARRAYSIZE(user); ++i) {
        RegSetValueExW(key, L"LocaleName", 0, REG_SZ, (const BYTE *)user[i].name, (DWORD)(wcslen(user[i].name) + 1) * 2);
        RegSetValueExW(key, L"Locale", 0, REG_SZ, (const BYTE *)user[i].id, 18);
        printf("%ls_%ls\n", user[i].name, user[i].id);
        fflush(stdout);
        STARTUPINFOW si = {.cb = sizeof si};
        PROCESS_INFORMATION pi;
        swprintf(line, MAX_PATH + 16, L"\"%ls\" child", self);
        if (CreateProcessW(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) WaitForSingleObject(pi.hProcess, 20000), CloseHandle(pi.hProcess), CloseHandle(pi.hThread);
    }
    if (had_name) RegDeleteValueW(key, L"LocaleName");
    else RegSetValueExW(key, L"LocaleName", 0, REG_SZ, (BYTE *)name, name_size);
    if (had_id) RegDeleteValueW(key, L"Locale");
    else RegSetValueExW(key, L"Locale", 0, REG_SZ, (BYTE *)id, id_size);
    RegCloseKey(key);
    return 0;
}
