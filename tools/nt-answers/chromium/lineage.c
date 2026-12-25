// SPDX-License-Identifier: MIT
// 拿别人的令牌开子进程（CreateProcessAsUserW）：没有 SeAssignPrimaryTokenPrivilege 时哪些准。真 Windows 是 CI 上的 Windows Server 2025。
// 每种令牌开一个坐着不动的程序，再各开一个去试别人的：一行是一个试的人，一格是一个被拿的，0 是开得成，别的是错误号。
// 只问成不成，完整性、种类不打（CI 是提了权的管理员，底座的程序不是）
//   gcc -O1 -static -o lineage.exe lineage.c -ladvapi32
#define UNICODE
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { OWN, COPY, LOWERED, LOWERED2, LOWERED_COPY, NARROW, NARROW2, LUA, COUNT };
static const char *const names[] = { "自己这个", "抄的", "抄了调低", "另抄了调低", "调低的再抄", "收窄的", "另收窄的", "收成普通用户" };
static wchar_t me[MAX_PATH];

static void lower(HANDLE token, DWORD level)
{
    SID_IDENTIFIER_AUTHORITY authority = SECURITY_MANDATORY_LABEL_AUTHORITY;
    TOKEN_MANDATORY_LABEL label = { { 0, SE_GROUP_INTEGRITY } };
    AllocateAndInitializeSid(&authority, 1, level, 0, 0, 0, 0, 0, 0, 0, &label.Label.Sid);
    if (!SetTokenInformation(token, TokenIntegrityLevel, &label, sizeof label)) printf("调不低 %lu\n", GetLastError());
    FreeSid(label.Label.Sid);
}

/// 开得成答 0，`process` 不是 NULL 就把它交出去，不然等它完
static DWORD start(HANDLE token, const char *argument, HANDLE *process, DWORD *id)
{
    wchar_t command[1000];
    STARTUPINFOW startup = { sizeof startup };
    PROCESS_INFORMATION made;
    swprintf(command, 1000, L"\"%ls\" %hs", me, argument);
    if (!CreateProcessAsUserW(token, NULL, command, NULL, NULL, TRUE, 0, NULL, NULL, &startup, &made)) return GetLastError();
    CloseHandle(made.hThread);
    if (id) *id = made.dwProcessId;
    if (process) *process = made.hProcess;
    else {
        WaitForSingleObject(made.hProcess, 30000);
        CloseHandle(made.hProcess);
    }
    return 0;
}

static HANDLE own(void)
{
    HANDLE token = NULL;
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &token);
    return token;
}
static HANDLE copied(HANDLE from)
{
    HANDLE token = NULL;
    if (!DuplicateTokenEx(from, TOKEN_ALL_ACCESS, NULL, SecurityImpersonation, TokenPrimary, &token)) printf("抄不了 %lu\n", GetLastError());
    return token;
}
static HANDLE narrowed(HANDLE from, DWORD flags)
{
    HANDLE token = NULL;
    if (!CreateRestrictedToken(from, flags, 0, NULL, 0, NULL, 0, NULL, &token)) printf("收不窄 %lu\n", GetLastError());
    return token;
}

/// 匿名的：抄成主令牌
static HANDLE anonymous(void)
{
    HANDLE worn = NULL, token;
    if (!ImpersonateAnonymousToken(GetCurrentThread()) || !OpenThreadToken(GetCurrentThread(), TOKEN_ALL_ACCESS, TRUE, &worn)) printf("匿名不了 %lu\n", GetLastError());
    RevertToSelf();
    token = copied(worn);
    CloseHandle(worn);
    return token;
}

/// 拿 `id` 这个进程的令牌开一个，直接拿和抄一份再拿各一回
static void try(DWORD id)
{
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, id), token;
    if (!process) {
        printf(" 开不了进程%lu", GetLastError());
        return;
    }
    if (!OpenProcessToken(process, TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY, &token)) printf(" 拿不到%lu", GetLastError());
    else {
        printf(" %lu", start(token, "nothing", NULL, NULL));
        CloseHandle(token);
    }
    if (!OpenProcessToken(process, TOKEN_QUERY | TOKEN_DUPLICATE, &token)) printf("/拿不到%lu", GetLastError());
    else {
        HANDLE copy = copied(token);
        printf("/%lu", start(copy, "nothing", NULL, NULL));
        CloseHandle(copy);
        CloseHandle(token);
    }
    CloseHandle(process);
}

int main(int argc, char **argv)
{
    HANDLE tokens[COUNT], sitting[COUNT], stop, early, late;
    char list[400] = "use";
    SECURITY_ATTRIBUTES inherit = { sizeof inherit, NULL, TRUE };

    setvbuf(stdout, NULL, _IONBF, 0);
    GetModuleFileNameW(NULL, me, MAX_PATH);
    if (argc > 1 && !strcmp(argv[1], "nothing")) return 0;
    if (argc > 2 && !strcmp(argv[1], "sit")) {
        WaitForSingleObject((HANDLE)(ULONG_PTR)strtoull(argv[2], NULL, 10), 50000);
        return 0;
    }
    if (argc > 1 && !strcmp(argv[1], "use")) {
        for (int i = 2; i < argc; i++) try(strtoul(argv[i], NULL, 10));
        // 自己的：现在这个、抄的、收窄的、收窄了再收窄的，匿名的
        early = copied(own());
        printf("；自己的 %lu %lu %lu %lu，匿名的 %lu", start(own(), "nothing", NULL, NULL), start(early, "nothing", NULL, NULL),
               start(narrowed(own(), DISABLE_MAX_PRIVILEGE), "nothing", NULL, NULL),
               start(narrowed(narrowed(own(), 0), DISABLE_MAX_PRIVILEGE), "nothing", NULL, NULL),
               start(anonymous(), "nothing", NULL, NULL));
        // 先抄好，再把自己调低，拿先抄的开
        late = own();
        lower(late, SECURITY_MANDATORY_UNTRUSTED_RID);
        printf("；自己调低以后拿先抄的 %lu\n", start(early, "nothing", NULL, NULL));
        return 0;
    }
    stop = CreateEventW(&inherit, TRUE, FALSE, NULL);
    tokens[OWN] = own();
    tokens[COPY] = copied(tokens[OWN]);
    tokens[LOWERED] = copied(tokens[OWN]);
    lower(tokens[LOWERED], SECURITY_MANDATORY_LOW_RID);
    tokens[LOWERED2] = copied(tokens[OWN]);
    lower(tokens[LOWERED2], SECURITY_MANDATORY_LOW_RID);
    tokens[LOWERED_COPY] = copied(tokens[LOWERED]);
    tokens[NARROW] = narrowed(tokens[OWN], DISABLE_MAX_PRIVILEGE);
    tokens[NARROW2] = narrowed(tokens[OWN], DISABLE_MAX_PRIVILEGE);
    tokens[LUA] = narrowed(tokens[OWN], LUA_TOKEN);
    for (int i = 0; i < COUNT; i++) {
        char argument[60];
        DWORD id = 0, error;
        sprintf(argument, "sit %llu", (unsigned long long)(ULONG_PTR)stop);
        if ((error = start(tokens[i], argument, &sitting[i], &id))) printf("%s：开不了 %lu\n", names[i], error);
        sprintf(list + strlen(list), " %lu", id);
    }
    printf("一格两个数：直接拿的、抄一份再拿的。被拿的依次是");
    for (int i = 0; i < COUNT; i++) printf(" %s", names[i]);
    printf("\n");
    for (int i = 0; i < COUNT; i++) {
        printf("%s：", names[i]);
        start(tokens[i], list, NULL, NULL);
    }
    SetEvent(stop);
    return 0;
}
