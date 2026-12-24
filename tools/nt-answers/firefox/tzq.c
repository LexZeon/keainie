/* 时区的名字：把真 Windows 的时区换成几个，看第 44、102 类原样答什么、GetTimeZoneInformationForYear 成不成。换回原来的再走 */
#include <windows.h>
#include <stdio.h>
typedef LONG (NTAPI *query_t)(ULONG, void *, ULONG, ULONG *);
static void say(const char *what, const WCHAR *w) { printf(" %s=[", what); for (; *w; w++) printf(*w < 127 ? "%c" : "\\u%04x", *w); printf("]"); }
int main(void)
{
    static const WCHAR *names[] = { L"UTC", L"Pacific Standard Time", L"China Standard Time", L"W. Europe Standard Time", L"India Standard Time", L"UTC-02", L"Lord Howe Standard Time" };
    query_t query = (query_t)(void *)GetProcAddress(GetModuleHandleA("ntdll"), "NtQuerySystemInformation");
    DYNAMIC_TIME_ZONE_INFORMATION old, now, raw; TIME_ZONE_INFORMATION t; HANDLE token; TOKEN_PRIVILEGES p = { 1 }; int i; ULONG n;
    GetDynamicTimeZoneInformation(&old);
    OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &token);
    LookupPrivilegeValueA(NULL, "SeTimeZonePrivilege", &p.Privileges[0].Luid); p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
    AdjustTokenPrivileges(token, FALSE, &p, 0, NULL, NULL);
    printf("答 原来"); say("键", old.TimeZoneKeyName); say("标准", old.StandardName); printf("\n");
    for (i = 0; i < 7; i++) {
        HKEY k; WCHAR path[256]; DWORD size; BOOL ok;
        memset(&now, 0, sizeof(now)); wcscpy(now.TimeZoneKeyName, names[i]);
        swprintf(path, 256, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones\\%ls", names[i]);
        if (!RegOpenKeyExW(HKEY_LOCAL_MACHINE, path, 0, KEY_READ, &k)) {
            struct { LONG b, s, d; SYSTEMTIME ds, dd; } z; size = sizeof(z);
            if (!RegQueryValueExW(k, L"TZI", NULL, NULL, (BYTE *)&z, &size)) { now.Bias = z.b; now.StandardBias = z.s; now.DaylightBias = z.d; now.StandardDate = z.ds; now.DaylightDate = z.dd; }
            size = sizeof(now.StandardName); RegQueryValueExW(k, L"Std", NULL, NULL, (BYTE *)now.StandardName, &size);
            size = sizeof(now.DaylightName); RegQueryValueExW(k, L"Dlt", NULL, NULL, (BYTE *)now.DaylightName, &size);
            RegCloseKey(k);
        }
        ok = SetDynamicTimeZoneInformation(&now);
        printf("答 %ls 换成=%d", names[i], ok); say("注册表标准", now.StandardName); say("注册表夏令", now.DaylightName);
        memset(&raw, 0x55, sizeof(raw)); LONG s = query(102, &raw, sizeof(raw), &n); printf(" 102=%lx,%lx 偏=%ld,%ld,%ld", s, n, raw.Bias, raw.StandardBias, raw.DaylightBias);
        say("键", raw.TimeZoneKeyName); say("标准", raw.StandardName); say("夏令", raw.DaylightName); printf(" 停用=%d", raw.DynamicDaylightTimeDisabled);
        memset(&raw, 0x55, sizeof(raw)); s = query(44, &raw, sizeof(TIME_ZONE_INFORMATION), &n); printf(" 44=%lx,%lx", s, n); say("标准", raw.StandardName); say("夏令", raw.DaylightName);
        memset(&t, 0, sizeof(t)); ok = GetTimeZoneInformationForYear(2026, NULL, &t); printf(" 某年=%d 偏=%ld,%ld", ok, t.Bias, t.DaylightBias); printf("\n");
    }
    SetDynamicTimeZoneInformation(&old);
    return 0;
}
