// SPDX-License-Identifier: MIT
// 微软 NetGetJoinInformation、NetWkstaGetInfo、NetSessionEnum/GetInfo、NetFileEnum/GetInfo。
// -lnetapi32。只比较本机工作组，不输出名字。空共享服务的预期仅限隔离底座。
#include <windows.h>
#include <lm.h>
#include <stdio.h>

int main(void)
{
    WCHAR *group = NULL;
    NETSETUP_JOIN_STATUS kind;
    DWORD level;
    BYTE *data = NULL;
    if (NetGetJoinInformation(NULL, &group, &kind) || !group) return 1;
    printf("local/group %d\n", *group && (kind == NetSetupWorkgroupName || kind == NetSetupDomainName));
    for (level = 100; level <= 102; ++level)
    {
        if (NetWkstaGetInfo(NULL, level, &data)) return 2;
        WKSTA_INFO_100 *info = (WKSTA_INFO_100 *)data;
        printf("local/%lu %d\n", level, info && info->wki100_langroup &&
               !lstrcmpiW(group, info->wki100_langroup) && info->wki100_computername &&
               *info->wki100_computername && info->wki100_platform_id == PLATFORM_ID_NT);
        NetApiBufferFree(data);
        data = NULL;
    }
    NetApiBufferFree(group);
#ifdef STUBLOCAL_FIXTURE
    DWORD read = 9, total = 9, resume = 0;
    DWORD_PTR token = 0;
    WCHAR client[] = L"\\\\TEST", user[] = L"test";
    printf("local/sessions %d\n", !NetSessionEnum(NULL, NULL, NULL, 10, &data,
           MAX_PREFERRED_LENGTH, &read, &total, &resume) && !read && !total && !data);
    read = total = 9;
    printf("local/files %d\n", !NetFileEnum(NULL, NULL, NULL, 3, &data,
           MAX_PREFERRED_LENGTH, &read, &total, &token) && !read && !total && !data);
    printf("local/bad %d\n", NetSessionEnum(NULL, NULL, NULL, 3, &data, 0, &read, &total, NULL)
           == ERROR_INVALID_LEVEL && NetFileEnum(NULL, NULL, NULL, 1, &data, 0, &read, &total, NULL)
           == ERROR_INVALID_LEVEL);
    printf("local/session %d\n", NetSessionGetInfo(NULL, client, user, 1, &data) == NERR_ClientNameNotFound);
    printf("local/args %d\n", NetSessionGetInfo(NULL, client, NULL, 1, &data) == ERROR_INVALID_PARAMETER);
    printf("local/file %d\n", NetFileGetInfo(NULL, 1, 2, &data) == ERROR_FILE_NOT_FOUND);
    printf("local/levels %d\n", NetFileGetInfo(NULL, 1, 0, &data) == ERROR_INVALID_LEVEL &&
           NetSessionGetInfo(NULL, client, user, 4, &data) == ERROR_INVALID_LEVEL);
#endif
    return 0;
}
