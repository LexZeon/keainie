// SPDX-License-Identifier: MIT
// 微软 PowerDeterminePlatformRole[Ex]、GetCurrentHwProfileA/W。-lpowrprof -ladvapi32
// 只读电池有无，不打印标识符，不改电源设置。底座没有 FADT。
#define _WIN32_WINNT 0x0602
#include <windows.h>
#include <powrprof.h>
#include <stdio.h>

int main(void)
{
    SYSTEM_POWER_CAPABILITIES caps;
    HW_PROFILE_INFOA a;
    HW_PROFILE_INFOW w;
    char name[MAX_PROFILE_LEN], guid[HW_PROFILE_GUIDLEN];
    POWER_PLATFORM_ROLE role;
    POWER_PLATFORM_ROLE (WINAPI *ex)(ULONG) = (void *)GetProcAddress(
        GetModuleHandleW(L"powrprof.dll"), "PowerDeterminePlatformRoleEx");
    if (!GetPwrCapabilities(&caps)) return 1;
    role = caps.SystemBatteriesPresent ? PlatformRoleMobile : PlatformRoleDesktop;
    printf("power/base %d\n", PowerDeterminePlatformRole() == role);
    printf("power/v1 %d\n", ex && ex(1) == role);
    printf("power/v2 %d\n", ex && ex(2) == role);
    if (!GetCurrentHwProfileA(&a) || !GetCurrentHwProfileW(&w))
    {
        puts("profile/read 0");
        return 0;
    }
    printf("profile/read %d\n", w.dwDockInfo == a.dwDockInfo &&
           WideCharToMultiByte(CP_ACP, 0, w.szHwProfileGuid, -1, guid, sizeof(guid), NULL, NULL) &&
           !strcmp(guid, a.szHwProfileGuid) && lstrlenA(guid) == HW_PROFILE_GUIDLEN-1 &&
           WideCharToMultiByte(CP_ACP, 0, w.szHwProfileName, -1, name, sizeof(name), NULL, NULL) &&
           name[0] && !strcmp(name, a.szHwProfileName));
    return 0;
}
