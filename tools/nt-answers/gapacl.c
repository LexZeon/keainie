/* SPDX-License-Identifier: MIT
 * chromium/secdup.c 的 query_process_4、query_process_7 只问条数，secdirs.c 没问目录属主和组是谁。
 * 照 GetSecurityDescriptorDacl、GetAce、IsWellKnownSid 只打印类别，不打印用户名或 SID。
 * 库 -lntdll -ladvapi32。只读自己的进程、线程和几个系统目录。 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

NTSTATUS NTAPI NtOpenDirectoryObject(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES);
NTSTATUS NTAPI NtQuerySecurityObject(HANDLE, SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, ULONG, PULONG);

static PSID user, group, logon;

static const char *whose(PSID sid)
{
    if (!sid || !IsValidSid(sid)) return "-";
    if (user && EqualSid(user, sid)) return "user";
    if (logon && EqualSid(logon, sid)) return "logon";
    if (IsWellKnownSid(sid, WinBuiltinAdministratorsSid)) return "admins";
    if (IsWellKnownSid(sid, WinWorldSid)) return "everyone";
    if (IsWellKnownSid(sid, WinLocalSystemSid)) return "system";
    if (IsWellKnownSid(sid, WinRestrictedCodeSid)) return "restricted";
    if (IsWellKnownSid(sid, WinBuiltinUsersSid)) return "users";
    if (IsWellKnownSid(sid, WinCreatorOwnerSid)) return "creator";
    if (IsWellKnownSid(sid, WinCreatorGroupSid)) return "creator-group";
    if (IsWellKnownSid(sid, WinAuthenticatedUserSid)) return "authenticated";
    if (IsWellKnownSid(sid, WinInteractiveSid)) return "interactive";
    if (group && EqualSid(group, sid)) return "primary";
    return "other";
}

static void show(const char *name, HANDLE h)
{
    static ULONGLONG data[8192];
    PSECURITY_DESCRIPTOR sd = data;
    ULONG n = 0;
    NTSTATUS s = NtQuerySecurityObject(h, OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION |
                                      DACL_SECURITY_INFORMATION, sd, sizeof data, &n);
    printf("%s\t%08lx", name, (ULONG)s);
    if (!s) {
        PSID owner = NULL, primary = NULL;
        BOOL present = FALSE, def;
        PACL acl = NULL;
        if (GetSecurityDescriptorOwner(sd, &owner, &def)) printf(" owner=%s", whose(owner));
        if (GetSecurityDescriptorGroup(sd, &primary, &def)) printf(" group=%s", whose(primary));
        if (GetSecurityDescriptorDacl(sd, &present, &acl, &def) && present && acl) {
            printf(" count=%u", acl->AceCount);
            for (DWORD i = 0; i < acl->AceCount; i++) {
                void *entry = NULL;
                if (!GetAce(acl, i, &entry)) break;
                ACCESS_ALLOWED_ACE *ace = entry;
                printf(" [%u %x", ace->Header.AceType, ace->Header.AceFlags);
                if (ace->Header.AceType == ACCESS_ALLOWED_ACE_TYPE || ace->Header.AceType == ACCESS_DENIED_ACE_TYPE)
                    printf(" %lx %s", ace->Mask, whose(&ace->SidStart));
                printf("]");
            }
        } else printf(" present=%d", present);
    }
    putchar('\n');
}

static void directory(const char *title, WCHAR *path)
{
    UNICODE_STRING text;
    OBJECT_ATTRIBUTES oa;
    HANDLE h = NULL;
    RtlInitUnicodeString(&text, path);
    InitializeObjectAttributes(&oa, &text, OBJ_CASE_INSENSITIVE, NULL, NULL);
    NTSTATUS s = NtOpenDirectoryObject(&h, READ_CONTROL, &oa);
    if (s) { printf("%s_open\t%08lx\n", title, (ULONG)s); return; }
    show(title, h);
    CloseHandle(h);
}

int main(void)
{
    HANDLE token;
    static union { TOKEN_USER value; BYTE room[2048]; } u;
    static union { TOKEN_PRIMARY_GROUP value; BYTE room[2048]; } g;
    static union { TOKEN_GROUPS value; BYTE room[65536]; } all;
    DWORD n = 0, session = 0;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token)) return 1;
    if (GetTokenInformation(token, TokenUser, &u, sizeof u, &n)) user = u.value.User.Sid;
    if (GetTokenInformation(token, TokenPrimaryGroup, &g, sizeof g, &n)) group = g.value.PrimaryGroup;
    if (GetTokenInformation(token, TokenGroups, &all, sizeof all, &n)) {
        TOKEN_GROUPS *groups = &all.value;
        for (DWORD i = 0; i < groups->GroupCount; ++i)
            if ((groups->Groups[i].Attributes & SE_GROUP_LOGON_ID) == SE_GROUP_LOGON_ID)
                logon = groups->Groups[i].Sid;
    }
    TOKEN_ELEVATION_TYPE level;
    if (GetTokenInformation(token, TokenElevationType, &level, sizeof level, &n))
        printf("elevation\t%d\n", (int)level);
    CloseHandle(token);
    show("process", GetCurrentProcess());
    show("thread", GetCurrentThread());
    directory("base", L"\\BaseNamedObjects");
    directory("known", L"\\KnownDlls");
    directory("sessions", L"\\Sessions");
    directory("global", L"\\GLOBAL??");
    if (ProcessIdToSessionId(GetCurrentProcessId(), &session)) {
        WCHAR path[96];
        swprintf(path, 96, L"\\Sessions\\%lu\\BaseNamedObjects", session);
        directory("session", path);
    }
    return 0;
}
