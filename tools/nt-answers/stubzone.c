// SPDX-License-Identifier: MIT
// 微软 timezoneapi，重复的小时按夏令时，跳过的小时按标准时。全程不改系统时区。
#define _WIN32_WINNT 0x0602
#include <windows.h>
#include <stdio.h>

typedef BOOL (WINAPI *convert)(const DYNAMIC_TIME_ZONE_INFORMATION *, const SYSTEMTIME *, SYSTEMTIME *);

int main(void)
{
    HMODULE dll = GetModuleHandleW(L"kernel32.dll");
    convert to_local = (void *)GetProcAddress(dll, "SystemTimeToTzSpecificLocalTimeEx");
    convert to_utc = (void *)GetProcAddress(dll, "TzSpecificLocalTimeToSystemTimeEx");
    DYNAMIC_TIME_ZONE_INFORMATION zone = {0};
    SYSTEMTIME in = {2024, 1, 0, 1, 2, 30, 14, 123}, out, roundtrip;
    TIME_ZONE_INFORMATION annual;
    BOOL ok;

    printf("zone/exports %d\n", to_local && to_utc);
    if (!to_local || !to_utc) return 1;
    zone.DynamicDaylightTimeDisabled = TRUE;
    zone.Bias = 300;
    zone.DaylightBias = -60;
    zone.DaylightDate = (SYSTEMTIME){0, 3, 0, 2, 2};
    zone.StandardDate = (SYSTEMTIME){0, 11, 0, 1, 2};
    ok = to_local(&zone, &in, &out);
    printf("zone/year %d\n", ok && out.wYear == 2023 && out.wMonth == 12 && out.wDay == 31 && out.wHour == 21);
    in.wMonth = 7;
    in.wHour = 13;
    ok = to_local(&zone, &in, &out);
    printf("zone/summer %d\n", ok && out.wHour == 9 && to_utc(&zone, &out, &roundtrip)
           && roundtrip.wHour == 13 && roundtrip.wMinute == 30 && roundtrip.wMilliseconds == 123);
    in.wMonth = 3; in.wDay = 10; in.wHour = 2;
    printf("zone/gap %d\n", to_utc(&zone, &in, &out) && out.wHour == 7 && out.wMinute == 30);
    in.wMonth = 11; in.wDay = 3; in.wHour = 1;
    printf("zone/repeat %d\n", to_utc(&zone, &in, &out) && out.wHour == 5 && out.wMinute == 30);
    in.wMonth = 2; in.wDay = 30;
    printf("zone/invalid %d\n", !to_utc(&zone, &in, &out) && !to_local(&zone, &in, &out));
    in.wDay = 15; in.wHour = 12;
    ok = GetDynamicTimeZoneInformation(&zone) != TIME_ZONE_ID_INVALID &&
         GetTimeZoneInformationForYear(in.wYear, &zone, &annual);
    printf("zone/current %d\n", ok && SystemTimeToTzSpecificLocalTime(&annual, &in, &out)
           && to_local(&zone, &in, &roundtrip) && !memcmp(&roundtrip, &out, sizeof(out))
           && to_utc(NULL, &out, &roundtrip) && roundtrip.wHour == in.wHour && roundtrip.wDay == in.wDay);
    return 0;
}
