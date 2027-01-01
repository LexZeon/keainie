/* SPDX-License-Identifier: MIT
 * 哪些日子、时刻算对（文档「SystemTimeToFileTime」「SYSTEMTIME」「RtlTimeFieldsToTime」「TzSpecificLocalTimeToSystemTime」「SetFileTime」）：平年的二月二十九、三十一号、24 点、60 秒、年头年尾。
 * 编译：x86_64-w64-mingw32-gcc -O1 -static caldays.c */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static void one(int y, int m, int d, int h, int n, int s, int ms, int w)
{
    SYSTEMTIME t = {y, m, w, d, h, n, s, ms}, back; FILETIME f = {1, 2}; WORD date, clock; char text[80]; BOOL ok;
    SetLastError(0); ok = SystemTimeToFileTime(&t, &f);
    printf("%d-%d-%d %d:%d:%d.%d w%d\t%d %lu %08lx%08lx", y, m, d, h, n, s, ms, w, ok, ok ? 0 : GetLastError(), f.dwHighDateTime, f.dwLowDateTime);
    if (ok) { FileTimeToSystemTime(&f, &back); printf(" back %d-%d-%d w%d", back.wYear, back.wMonth, back.wDay, back.wDayOfWeek); ok = FileTimeToDosDateTime(&f, &date, &clock); printf(" dos %d %04x %04x", ok, ok ? date : 0, ok ? clock : 0); }
    SetLastError(0); ok = GetDateFormatA(LOCALE_INVARIANT, 0, &t, "yyyy-MM-dd ddd", text, 80); printf(" date %s", ok ? text : "no"); if (!ok) printf(" %lu", GetLastError());
    SetLastError(0); ok = GetTimeFormatA(LOCALE_INVARIANT, 0, &t, "HH:mm:ss", text, 80); printf(" time %s", ok ? text : "no"); if (!ok) printf(" %lu", GetLastError());
    printf("\n");
}
static void days(void)
{
    static const int years[] = {1600, 1601, 1700, 1900, 1981, 2000, 2024, 2026, 2100, 2400, 9999, 30827, 30828};
    static const int day[][2] = {{2, 28}, {2, 29}, {2, 30}, {4, 30}, {4, 31}, {12, 31}, {12, 32}};
    for (int i = 0; i < 13; i++) for (int k = 0; k < 7; k++) one(years[i], day[k][0], day[k][1], 0, 0, 0, 0, 0);
}
static void parts(void)
{
    one(2026, 0, 1, 0, 0, 0, 0, 0); one(2026, 13, 1, 0, 0, 0, 0, 0); one(2026, 1, 0, 0, 0, 0, 0, 0); one(0, 1, 1, 0, 0, 0, 0, 0); one(2026, 1, 1, 23, 59, 59, 999, 0);
    one(2026, 1, 1, 24, 0, 0, 0, 0); one(2026, 1, 1, 0, 60, 0, 0, 0); one(2026, 1, 1, 0, 0, 60, 0, 0); one(2026, 1, 1, 0, 0, 0, 1000, 0); one(2026, 1, 1, 0, 0, 0, 0, 9); one(2026, 1, 1, 0, 0, 0, 0, 4); one(1980, 1, 1, 0, 0, 0, 0, 0); one(1979, 12, 31, 0, 0, 0, 0, 0); one(2107, 12, 31, 23, 59, 58, 0, 0); one(2108, 1, 1, 0, 0, 0, 0, 0);
}
static void dos(void)
{
    static const WORD dates[] = {0, 0x21, 0x5c5d, 0x5a5d, 0x5a5c, 0x5a5e, 0x5a9f, 0x5a80, 0x5a01, 0x5ba1, 0x5bc1, 0xff9f, 0xffff}, clocks[] = {0, 0xbf7d, 0xbf7e, 0xc000, 0x0780};
    for (int i = 0; i < 13; i++) for (int k = 0; k < 5; k++) { FILETIME f = {1, 2}; BOOL ok; SetLastError(0); ok = DosDateTimeToFileTime(dates[i], clocks[k], &f); printf("dos %04x %04x\t%d %lu %08lx%08lx\n", dates[i], clocks[k], ok, ok ? 0 : GetLastError(), f.dwHighDateTime, f.dwLowDateTime); }
}
static void zones(void)
{
    TIME_ZONE_INFORMATION z = {.Bias = 480}; SYSTEMTIME t, o;
    static const int day[][3] = {{2026, 2, 28}, {2026, 2, 29}, {2024, 2, 29}, {2026, 4, 31}, {2026, 12, 31}};
    for (int i = 0; i < 5; i++) {
        BOOL ok; memset(&t, 0, sizeof t); t.wYear = day[i][0]; t.wMonth = day[i][1]; t.wDay = day[i][2]; t.wHour = 20;
        memset(&o, 0, sizeof o); SetLastError(0); ok = TzSpecificLocalTimeToSystemTime(&z, &t, &o); printf("to-utc %d\t%d %lu %d-%d-%d %d\n", i, ok, ok ? 0 : GetLastError(), o.wYear, o.wMonth, o.wDay, o.wHour);
        memset(&o, 0, sizeof o); SetLastError(0); ok = SystemTimeToTzSpecificLocalTime(&z, &t, &o); printf("to-local %d\t%d %lu %d-%d-%d %d\n", i, ok, ok ? 0 : GetLastError(), o.wYear, o.wMonth, o.wDay, o.wHour);
    }
}
/* 往老式日期换算时怎么取整；秒写成 60 起怎么显示 */
static void round_up(void)
{
    static const int parts[] = {0, 1, 4999999, 5000000, 9999999, 10000000, 10000001, 19999999, 20000000, 20000001};
    SYSTEMTIME t = {2026, 1, 0, 1}, last = {2107, 12, 0, 31, 23, 59, 58}; WORD day, clock; WCHAR text[60];
    for (int k = 0; k < 2; k++) for (int i = 0; i < 10; i++) {
        ULARGE_INTEGER u; FILETIME f; BOOL ok; SystemTimeToFileTime(k ? &last : &t, &f); u.LowPart = f.dwLowDateTime; u.HighPart = f.dwHighDateTime; u.QuadPart += parts[i]; f.dwLowDateTime = u.LowPart; f.dwHighDateTime = u.HighPart;
        day = clock = 0; SetLastError(0); ok = FileTimeToDosDateTime(&f, &day, &clock); printf("up %d %d\t%d %lu %04x %04x\n", k, parts[i], ok, ok ? 0 : GetLastError(), day, clock);
    }
    for (int i = 58; i < 64; i++) { t.wSecond = i; text[0] = 0; SetLastError(0); int n = GetTimeFormatW(0x409, 0, &t, L"HH:mm:ss", text, 60); printf("second %d\t%d %lu %ls\n", i, n, n ? 0 : GetLastError(), text); }
    t.wSecond = 60; for (int h = 23; h < 25; h++) for (int m = 59; m < 61; m++) { t.wHour = h; t.wMinute = m; text[0] = 0; SetLastError(0); int n = GetTimeFormatEx(L"en-US", 0, &t, NULL, text, 60); printf("clock %d:%d:60\t%d %lu %ls\n", h, m, n, n ? 0 : GetLastError(), text); }
    t.wHour = 1; t.wMinute = 2; t.wMilliseconds = 1000; { int n = GetTimeFormatW(0x409, 0, &t, NULL, text, 60); printf("thousand\t%d\n", n); }
}
int main(int argc, char **argv)
{
    const char *p = argc > 1 ? argv[1] : "days"; setvbuf(stdout, NULL, _IONBF, 0);
    if (!strcmp(p, "days")) days(); else if (!strcmp(p, "parts")) parts(); else if (!strcmp(p, "dos")) dos(); else if (!strcmp(p, "round")) round_up(); else zones();
    return 0;
}
