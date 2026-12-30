/* SPDX-License-Identifier: MIT
 * 谁能建符号链接（B264）：文档「CreateSymbolicLinkW」说要 SeCreateSymbolicLinkPrivilege，或者开了开发者模式再给
 * SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE。没有的答 1314，那时留不留下空文件；目录联接要不要这个权限；直接 FSCTL 呢。
 * 把线程换成拿掉这个权限的令牌来问，开发者模式的登记项开、关各一遍（问完放回原样）。
 * 每行：Linkpriv/<问什么>\t<答案>。库：-lntdll -ladvapi32 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

static const WCHAR key_name[] = L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AppModelUnlock", value_name[] = L"AllowDevelopmentWithoutDevLicense";
static WCHAR here[300];

/* 权限在令牌里是什么样：没有、关着、开着 */
static const char *held(void)
{
    static BYTE buffer[4000]; TOKEN_PRIVILEGES *p = (TOKEN_PRIVILEGES *)buffer; HANDLE t; DWORD n, i; LUID want;
    if (!OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &t)) OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t);
    GetTokenInformation(t, TokenPrivileges, buffer, sizeof(buffer), &n); CloseHandle(t);
    LookupPrivilegeValueW(NULL, L"SeCreateSymbolicLinkPrivilege", &want);
    for (i = 0; i < p->PrivilegeCount; i++)
        if (p->Privileges[i].Luid.LowPart == want.LowPart) return p->Privileges[i].Attributes & SE_PRIVILEGE_ENABLED ? "on" : "off";
    return "absent";
}

static void one(const char *who, const char *what, const WCHAR *target, DWORD flags)
{
    BOOL ok; DWORD e;
    SetLastError(0xdead);
    ok = CreateSymbolicLinkW(L"made", target, flags); e = GetLastError();
    printf("Linkpriv/%s_%s\t%d %lu left=%d after=%s\n", who, what, ok, ok ? 0 : e, GetFileAttributesW(L"made") != INVALID_FILE_ATTRIBUTES, held());
    DeleteFileW(L"made"); RemoveDirectoryW(L"made");
}

static void by_hand(const char *who, const char *what, ULONG tag)
{
    static BYTE raw[1200]; WCHAR sub[400]; ULONG n; HANDLE h; IO_STATUS_BLOCK io; NTSTATUS s; ULONG head = tag == 0xA000000Cu ? 20 : 16;
    if (head == 20) lstrcpyW(sub, L"D"); else wsprintfW(sub, L"\\??\\%s\\D", here);
    n = lstrlenW(sub) * 2; memset(raw, 0, sizeof(raw));
    *(ULONG *)raw = tag; *(USHORT *)(raw + 4) = (USHORT)(head - 8 + 2 * n + 4); *(USHORT *)(raw + 10) = (USHORT)n; *(USHORT *)(raw + 12) = (USHORT)(n + 2); *(USHORT *)(raw + 14) = (USHORT)n;
    if (head == 20) raw[16] = 1;
    memcpy(raw + head, sub, n); memcpy(raw + head + n + 2, sub, n);
    CreateDirectoryW(L"made", NULL);
    h = CreateFileW(L"made", GENERIC_WRITE, 0, NULL, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS, NULL);
    s = NtFsControlFile(h, NULL, NULL, NULL, &io, 0x900A4, raw, head + 2 * n + 4, NULL, 0);
    CloseHandle(h);
    printf("Linkpriv/%s_%s\t%08lx %lx\n", who, what, s, GetFileAttributesW(L"made"));
    RemoveDirectoryW(L"made");
}

static void all(const char *who)
{
    printf("Linkpriv/%s_token\t%s\n", who, held());
    one(who, "plain", L"F", 0); one(who, "allow", L"F", 2);
    one(who, "folder", L"D", 1); one(who, "folder_allow", L"D", 3);
    by_hand(who, "raw_symlink", 0xA000000Cu); by_hand(who, "raw_junction", 0xA0000003u);
}

int main(int argc, char **argv)
{
    HKEY key = NULL; DWORD had = 0, n = sizeof(had), type; LONG e; HANDLE own, less, thread; TOKEN_PRIVILEGES drop; LUID want; int mode;
    char who[40];
    setvbuf(stdout, NULL, _IONBF, 0);
    GetCurrentDirectoryW(200, here); lstrcatW(here, L"\\linkpriv_work");
    if (!CreateDirectoryW(here, NULL) || !SetCurrentDirectoryW(here)) return 1;
    CreateDirectoryW(L"D", NULL); CloseHandle(CreateFileW(L"F", GENERIC_WRITE, 0, NULL, CREATE_NEW, 0, NULL));
    e = RegGetValueW(HKEY_LOCAL_MACHINE, key_name, value_name, RRF_RT_REG_DWORD, &type, &had, &n);
    printf("Linkpriv/mode_at_first\t%ld %lu\n", e, e ? 0 : had);
    all("own");
    OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &own);
    LookupPrivilegeValueW(NULL, L"SeCreateSymbolicLinkPrivilege", &want);
    drop.PrivilegeCount = 1; drop.Privileges[0].Luid = want; drop.Privileges[0].Attributes = 0;
    CreateRestrictedToken(own, 0, 0, NULL, 1, (LUID_AND_ATTRIBUTES *)&drop.Privileges[0], 0, NULL, &less);
    DuplicateTokenEx(less, TOKEN_ALL_ACCESS, NULL, SecurityImpersonation, TokenImpersonation, &thread);
    if (argc > 1) { /* 只在 CI 的机器上：改开发者模式 */
        LONG made = RegCreateKeyExW(HKEY_LOCAL_MACHINE, key_name, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
        for (mode = 0; mode < 2 && !made; mode++) {
            DWORD v = mode; RegSetValueExW(key, value_name, 0, REG_DWORD, (BYTE *)&v, sizeof(v));
            SetThreadToken(NULL, thread); sprintf(who, "without_mode_%d", mode); all(who); RevertToSelf();
            sprintf(who, "own_mode_%d", mode); all(who);
        }
        if (e) RegDeleteValueW(key, value_name); else RegSetValueExW(key, value_name, 0, REG_DWORD, (BYTE *)&had, sizeof(had));
        RegCloseKey(key);
    } else {
        SetThreadToken(NULL, thread); all("without"); RevertToSelf();
    }
    DeleteFileW(L"F"); RemoveDirectoryW(L"D"); SetCurrentDirectoryW(L".."); RemoveDirectoryW(L"linkpriv_work");
    return 0;
}
