// SPDX-License-Identifier: MIT
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <string.h>
/* The languages given, or all: every calendar that they have: what GetCalendarInfoEx calls the era, the months and the days. */
static void say(const WCHAR *s) { putchar(' '); if (!*s) putchar('-'); for (; *s; ++s) if (*s > 32 && *s < 127) putchar(*s); else printf("\\u%04x", *s); }
static const WCHAR *here;
static void ask(CALID id, CALTYPE type)
{
    WCHAR text[128] = {0};
    SetLastError(0);
    if (!GetCalendarInfoEx(here, id, NULL, type, text, 128, NULL)) printf(" !%lu", GetLastError());
    else say(text);
}
static void own(LCTYPE type) { WCHAR text[128] = {0}; if (!GetLocaleInfoEx(here, type, text, 128)) printf(" !%lu", GetLastError()); else say(text); }
static BOOL CALLBACK calendar(WCHAR *text, CALID id, WCHAR *reserved, LPARAM param)
{
    int i;
    printf("%ls %lu era", here, id); ask(id, CAL_SERASTRING); ask(id, CAL_SABBREVERASTRING);
    printf("\n%ls %lu m", here, id); for (i = 0; i < 13; ++i) ask(id, CAL_SMONTHNAME1 + i);
    printf("\n%ls %lu a", here, id); for (i = 0; i < 4; ++i) ask(id, CAL_SABBREVMONTHNAME1 + i);
    printf("\n%ls %lu g", here, id); for (i = 0; i < 2; ++i) ask(id, (CAL_SMONTHNAME1 + i) | CAL_RETURN_GENITIVE_NAMES);
    printf("\n%ls %lu ag", here, id); for (i = 0; i < 2; ++i) ask(id, (CAL_SABBREVMONTHNAME1 + i) | CAL_RETURN_GENITIVE_NAMES);
    printf("\n%ls %lu d", here, id); ask(id, CAL_SDAYNAME1); ask(id, CAL_SABBREVDAYNAME1); ask(id, CAL_SSHORTESTDAYNAME1); ask(id, CAL_SDAYNAME7);
    printf("\n%ls %lu f", here, id); ask(id, CAL_SSHORTDATE); puts(""); ask(id, CAL_SLONGDATE); puts(""); ask(id, CAL_SYEARMONTH); puts(""); ask(id, CAL_SMONTHDAY); puts(""); ask(id, CAL_SRELATIVELONGDATE); puts("");
    return TRUE;
}
static BOOL CALLBACK locale(WCHAR *name, DWORD flags, LPARAM param)
{
    if (!*name) return TRUE;
    here = name;
    printf("%ls own m", name); own(LOCALE_SMONTHNAME1); own(LOCALE_SMONTHNAME1 | LOCALE_RETURN_GENITIVE_NAMES); own(LOCALE_SABBREVMONTHNAME1); own(LOCALE_SABBREVMONTHNAME1 | LOCALE_RETURN_GENITIVE_NAMES);
    printf(" clock"); own(LOCALE_ITIME); own(LOCALE_STIMEFORMAT); own(LOCALE_S1159); own(LOCALE_S2359); puts("");
    EnumCalendarInfoExEx(calendar, name, ENUM_ALL_CALENDARS, NULL, CAL_ICALINTVALUE, 0);
    return TRUE;
}
int main(int argc, char **argv)
{
    WCHAR name[LOCALE_NAME_MAX_LENGTH];
    char *one;
    int i;
    setvbuf(stdout, NULL, _IOFBF, 65536);
    if (!argv[1] || !*argv[1]) EnumSystemLocalesEx(locale, LOCALE_ALL, 0, NULL);
    for (i = 1; i < argc; ++i) for (one = strtok(argv[i], " "); one; one = strtok(NULL, " "))
        if (MultiByteToWideChar(CP_ACP, 0, one, -1, name, LOCALE_NAME_MAX_LENGTH) > 1) locale(name, 0, 0);
    fflush(stdout);
    return 0;
}
