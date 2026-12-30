// SPDX-License-Identifier: MIT
// 微软 WTS_INFO_CLASS、WTSEnumerateSessionsEx、WTSFreeMemoryEx。只核对自己的会话，不输出名字。
// -lwtsapi32
#define _WIN32_WINNT 0x0602
#include <windows.h>
#include <wtsapi32.h>
#include <stdio.h>

int main(void)
{
    static const WTS_INFO_CLASS unsupported[] = {
        WTSIdleTime, WTSLogonTime, WTSIncomingBytes, WTSOutgoingBytes, WTSIncomingFrames, WTSOutgoingFrames
    };
    DWORD id, size, count, i, level = 1, rejected = 0;
    WTS_SESSION_INFO_1W *wide;
    WTS_SESSION_INFO_1A *ansi;
    WCHAR *w = NULL;
    char *a = NULL;
    BOOL ok;
    if (!ProcessIdToSessionId(GetCurrentProcessId(), &id)) return 1;
    ok = WTSQuerySessionInformationW(NULL, WTS_CURRENT_SESSION, WTSSessionId, &w, &size);
    printf("session/idW %d\n", ok && size == sizeof(id) && *(DWORD *)w == id);
    if (ok) WTSFreeMemory(w);
    ok = WTSQuerySessionInformationA(NULL, id, WTSSessionId, &a, &size);
    printf("session/idA %d\n", ok && size == sizeof(id) && *(DWORD *)a == id);
    if (ok) WTSFreeMemory(a);

    WTS_SESSION_INFOW *listW;
    WTS_SESSION_INFOA *listA;
    ok = WTSEnumerateSessionsW(NULL, 0, 1, &listW, &count);
    printf("session/legacyW %d\n", ok && count && listW[0].SessionId == id && listW[0].State == WTSActive);
    if (ok) WTSFreeMemory(listW);
    ok = WTSEnumerateSessionsA(NULL, 0, 1, &listA, &count);
    printf("session/legacyA %d\n", ok && count && listA[0].SessionId == id && listA[0].State == WTSActive);
    if (ok) WTSFreeMemory(listA);
    ok = WTSEnumerateSessionsW(NULL, 1, 1, &listW, &count);
    printf("session/reserved %d\n", !ok);
    if (ok) WTSFreeMemory(listW);
    ok = WTSEnumerateSessionsA(NULL, 0, 2, &listA, &count);
    printf("session/version %d\n", !ok);
    if (ok) WTSFreeMemory(listA);
    ok = WTSQuerySessionInformationW(NULL, id, WTSClientHardwareId, &w, &size);
    printf("session/hardwareW %d\n", ok && size == sizeof(ULONG) && !*(ULONG *)w);
    if (ok) WTSFreeMemory(w);
    ok = WTSQuerySessionInformationA(NULL, id, WTSClientHardwareId, &a, &size);
    printf("session/hardwareA %d\n", ok && size == sizeof(ULONG) && !*(ULONG *)a);
    if (ok) WTSFreeMemory(a);
    ok = WTSQuerySessionInformationW(NULL, id, WTSSessionAddressV4, &w, &size);
    printf("session/no-ip %d\n", !ok && GetLastError() == ERROR_NOT_SUPPORTED);
    if (ok) WTSFreeMemory(w);
    ok = WTSEnumerateSessionsExW(NULL, &level, 0, &wide, &count);
    printf("session/listW %d\n", ok && count && level == 1);
    if (ok)
    {
        for (i = 0; i < count && wide[i].SessionId != id; ++i) {}
        ok = WTSQuerySessionInformationW(NULL, id, WTSWinStationName, &w, &size);
        printf("session/nameW %d\n", i < count && ok && size == (wcslen(w)+1)*sizeof(*w)
               && wide[i].pSessionName && !wcscmp(wide[i].pSessionName, w));
        if (ok) WTSFreeMemory(w);
        printf("session/freeW %d\n", WTSFreeMemoryExW(WTSTypeSessionInfoLevel1, wide, count));
    }
    ok = WTSEnumerateSessionsExA(NULL, &level, 0, &ansi, &count);
    printf("session/listA %d\n", ok && count && level == 1);
    if (ok)
    {
        for (i = 0; i < count && ansi[i].SessionId != id; ++i) {}
        ok = WTSQuerySessionInformationA(NULL, id, WTSWinStationName, &a, &size);
        printf("session/nameA %d\n", i < count && ok && size == strlen(a)+1
               && ansi[i].pSessionName && !strcmp(ansi[i].pSessionName, a));
        if (ok) WTSFreeMemory(a);
        printf("session/freeA %d\n", WTSFreeMemoryExA(WTSTypeSessionInfoLevel1, ansi, count));
    }
    for (i = 0; i < sizeof(unsupported)/sizeof(*unsupported); ++i)
    {
        SetLastError(0);
        if (WTSQuerySessionInformationW(NULL, id, unsupported[i], &w, &size)) WTSFreeMemory(w);
        else if (GetLastError() == ERROR_NOT_SUPPORTED) ++rejected;
        SetLastError(0);
        if (WTSQuerySessionInformationA(NULL, id, unsupported[i], &a, &size)) WTSFreeMemory(a);
        else if (GetLastError() == ERROR_NOT_SUPPORTED) ++rejected;
    }
    printf("session/unsupported %lu\n", rejected);
    return 0;
}
