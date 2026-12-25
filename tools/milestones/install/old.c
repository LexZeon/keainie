// SPDX-License-Identifier: MIT
// 老安装包的样子：清单里没写要不要管理员，自己查是不是管理员，不是就不装。打一行「管理员 0/1，令牌 1/2/3」（TOKEN_ELEVATION_TYPE）
#include <windows.h>
#include <stdio.h>

int main(void)
{
    SID_IDENTIFIER_AUTHORITY nt = SECURITY_NT_AUTHORITY;
    PSID admins;
    BOOL member = 0;
    HANDLE token;
    DWORD kind = 0, size;
    if (!AllocateAndInitializeSid(&nt, 2, SECURITY_BUILTIN_DOMAIN_RID, DOMAIN_ALIAS_RID_ADMINS, 0, 0, 0, 0, 0, 0, &admins)) return 2;
    if (!CheckTokenMembership(NULL, admins, &member)) return 2;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token)) return 2;
    if (!GetTokenInformation(token, TokenElevationType, &kind, sizeof kind, &size)) return 2;
    printf("管理员 %d，令牌 %lu\n", member != 0, kind);
    return !member;
}
