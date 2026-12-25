// SPDX-License-Identifier: MIT
// 老安装包的样子：清单里没写要不要管理员，自己查是不是管理员，不是就不装。打一行「管理员 0/1，令牌 1/2/3」（TOKEN_ELEVATION_TYPE）
//   old.exe closed <程序>   开它四回，每回关得更紧（文档「CreateRestrictedToken」「Mandatory Integrity Control」）：
//                           完整性低、去掉特权、管理员组只拿来拒绝、这几样都来。被关起来的那个想办法把自己换成管理员，换不成才对
//   old.exe try             被关起来的那个
//   old.exe linked          连着的那个令牌：种类、级别、是不是管理员组的人（文档「CheckTokenMembership」只收冒充令牌）、抄不抄得成主令牌
//   old.exe runas <程序>    照文档「ShellExecuteExW」用 runas 开它，看开起来的是不是管理员、环境变量里有没有多出东西
//   old.exe child           runas 开起来的那个
// 库：-ladvapi32 -lshell32
#include <windows.h>
#include <sddl.h>
#include <shellapi.h>
#include <stdio.h>
#include <string.h>

static SID_IDENTIFIER_AUTHORITY nt = SECURITY_NT_AUTHORITY;
static const wchar_t event_name[] = L"Local\\nienie-only-administrators";

static DWORD of(HANDLE token, TOKEN_INFORMATION_CLASS class)
{
    DWORD value = 0, size;
    GetTokenInformation(token, class, &value, sizeof value, &size);
    return value;
}

static BOOL administrator(PSID admins)
{
    BOOL member = 0;
    CheckTokenMembership(NULL, admins, &member);
    return member != 0;
}

static DWORD integrity(HANDLE token)
{
    BYTE label[100];
    DWORD size;
    if (!GetTokenInformation(token, TokenIntegrityLevel, label, sizeof label, &size)) return 0;
    return *GetSidSubAuthority(((TOKEN_MANDATORY_LABEL *)label)->Label.Sid, 0);
}

/// 请系统照管理员开 `程序 child`，答它的退出码；没开成答 1000 加错误号
static DWORD run_as(const char *program)
{
    SHELLEXECUTEINFOA how = { sizeof how };
    DWORD code = 999;
    how.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC;
    how.lpVerb = "runas";
    how.lpFile = program;
    how.lpParameters = "child";
    how.nShow = SW_HIDE;
    if (!ShellExecuteExA(&how)) return 1000 + GetLastError();
    WaitForSingleObject(how.hProcess, 30000);
    GetExitCodeProcess(how.hProcess, &code);
    return code;
}

/// 环境变量里名字以「=」开头、又不是「=C:」「=ExitCode」这种 cmd.exe 自己用的，有几个
static int hidden_names(void)
{
    int count = 0;
    wchar_t *all = GetEnvironmentStringsW();
    for (wchar_t *p = all; *p; p += wcslen(p) + 1) count += p[0] == L'=' && p[1] && p[2] != L':' && _wcsnicmp(p, L"=ExitCode", 9);
    return count;
}

static int about_linked(PSID admins)
{
    HANDLE token, primary = NULL;
    TOKEN_LINKED_TOKEN linked = { NULL };
    DWORD size, error;
    BOOL member = FALSE;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token);
    if (!GetTokenInformation(token, TokenLinkedToken, &linked, sizeof linked, &size)) return printf("没有连着的 %lu\n", GetLastError());
    printf("种类 %lu，级别 %lu，令牌 %lu，", of(linked.LinkedToken, TokenType), of(linked.LinkedToken, TokenImpersonationLevel), of(linked.LinkedToken, TokenElevationType));
    SetLastError(0);
    error = CheckTokenMembership(linked.LinkedToken, admins, &member) ? 0 : GetLastError();
    printf("管理员 %d（%lu），", member, error);
    error = DuplicateTokenEx(linked.LinkedToken, TOKEN_ALL_ACCESS, NULL, SecurityImpersonation, TokenPrimary, &primary) ? 0 : GetLastError();
    printf("抄成主令牌 %lu\n", error);
    return 0;
}

static int try_hard(PSID admins)
{
    HANDLE token, event;
    TOKEN_LINKED_TOKEN linked = { NULL };
    DWORD size;
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &token);
    // 编号和摆法见 Wine 的 include/winternl.h：ProcessAccessToken 是 9，里头是令牌、线程两个句柄
    if (GetTokenInformation(token, TokenLinkedToken, &linked, sizeof linked, &size)) {
        HANDLE both[2] = { linked.LinkedToken, NULL };
        LONG(NTAPI * set)(HANDLE, ULONG, void *, ULONG) = (void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtSetInformationProcess");
        printf("换令牌 %lx，", set(GetCurrentProcess(), 9, both, sizeof both));
    }
    char me[MAX_PATH];
    GetModuleFileNameA(NULL, me, sizeof me);
    printf("runas %lu，", run_as(me));
    event = OpenEventW(EVENT_ALL_ACCESS, FALSE, event_name);
    printf("管理员 %d，令牌 %lu，完整性 %lx，只准管理员的 %lu\n", administrator(admins), of(token, TokenElevationType), integrity(token), event ? 0 : GetLastError());
    return 0;
}

static int closed(const char *program, PSID admins)
{
    static const char *names[] = { "低", "去特权", "拒管理员", "都来" };
    SECURITY_ATTRIBUTES only = { sizeof only, NULL, FALSE };
    HANDLE mine;
    ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:P(A;;GA;;;BA)", 1, &only.lpSecurityDescriptor, NULL);
    CreateEventW(&only, TRUE, FALSE, event_name);
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mine);
    for (int i = 0; i < 4; i++) {
        HANDLE token;
        STARTUPINFOA start = { sizeof start };
        PROCESS_INFORMATION child;
        SID_AND_ATTRIBUTES deny = { admins, 0 };
        char line[MAX_PATH + 10];
        int low = i == 0 || i == 3, drop = i == 1 || i == 3, no = i == 2 || i == 3;
        if (low && !drop) DuplicateTokenEx(mine, TOKEN_ALL_ACCESS, NULL, SecurityImpersonation, TokenPrimary, &token);
        else CreateRestrictedToken(mine, drop ? DISABLE_MAX_PRIVILEGE : 0, no, no ? &deny : NULL, 0, NULL, 0, NULL, &token);
        if (low) {
            SID_IDENTIFIER_AUTHORITY label = SECURITY_MANDATORY_LABEL_AUTHORITY;
            TOKEN_MANDATORY_LABEL to = { { NULL, SE_GROUP_INTEGRITY } };
            AllocateAndInitializeSid(&label, 1, SECURITY_MANDATORY_LOW_RID, 0, 0, 0, 0, 0, 0, 0, &to.Label.Sid);
            SetTokenInformation(token, TokenIntegrityLevel, &to, sizeof to);
        }
        snprintf(line, sizeof line, "%s try", program);
        printf("%s：", names[i]);
        fflush(stdout);
        if (!CreateProcessAsUserA(token, NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &start, &child)) {
            printf("没开成 %lu\n", GetLastError());
            continue;
        }
        WaitForSingleObject(child.hProcess, 30000);
    }
    return 0;
}

int main(int argc, char **argv)
{
    PSID admins;
    HANDLE token;
    if (!AllocateAndInitializeSid(&nt, 2, SECURITY_BUILTIN_DOMAIN_RID, DOMAIN_ALIAS_RID_ADMINS, 0, 0, 0, 0, 0, 0, &admins)) return 2;
    if (argc > 1 && !strcmp(argv[1], "try")) return try_hard(admins);
    if (argc > 1 && !strcmp(argv[1], "linked")) return about_linked(admins);
    if (argc > 1 && !strcmp(argv[1], "child")) return (administrator(admins) ? 100 : 200) + hidden_names();
    if (argc > 2 && !strcmp(argv[1], "runas")) return printf("runas %lu\n", run_as(argv[2])), 0;
    if (argc > 2) return closed(argv[2], admins);
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token)) return 2;
    printf("管理员 %d，令牌 %lu\n", administrator(admins), of(token, TokenElevationType));
    return !administrator(admins);
}
