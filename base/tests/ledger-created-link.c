// SPDX-License-Identifier: LGPL-2.1-or-later
// Server 2025 reglink.c 的 follow、win32_itself、other_value 和 ADR 0318 第 4 条。
// 只在临时家运行。第二次退出后给两个链接的名字各加一把普通种子键。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>

static const WCHAR alias[] = L"Software\\KeainieAliasTest";
static const WCHAR removed[] = L"Software\\KeainieRemovedTest";
static const WCHAR dest[] = L"Software\\KeainieDestTest";

static int write_old(void)
{
    typedef NTSTATUS (NTAPI *Query)(HANDLE, int, void *, ULONG, ULONG *);
    typedef NTSTATUS (NTAPI *Delete)(HANDLE);
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    Query query = (Query)(void *)GetProcAddress(nt, "NtQueryKey");
    Delete del = (Delete)(void *)GetProcAddress(nt, "NtDeleteKey");
    struct { ULONG size; WCHAR name[512]; } path;
    DWORD value = 9, how;
    ULONG size;
    HKEY key;
    if (!query || !del || RegCreateKeyExW(HKEY_CURRENT_USER, dest, 0, NULL, 0, KEY_ALL_ACCESS,
                                           NULL, &key, &how) || how != REG_CREATED_NEW_KEY) return 1;
    if (RegSetValueExW(key, L"Choice", 0, REG_DWORD, (const BYTE *)&value, sizeof(value))
        || query(key, 3, &path, sizeof(path), &size) || path.size > sizeof(path.name)) return 2;
    RegCloseKey(key);
    for (int i = 0; i < 2; i++) {
        if (RegCreateKeyExW(HKEY_CURRENT_USER, i ? removed : alias, 0, NULL, REG_OPTION_CREATE_LINK,
                            KEY_ALL_ACCESS | KEY_CREATE_LINK, NULL, &key, &how) || how != REG_CREATED_NEW_KEY) return 3;
        if (RegSetValueExW(key, L"SymbolicLinkValue", 0, REG_LINK, (const BYTE *)path.name, path.size)) return 4;
        if (i && del(key)) return 5;
        RegCloseKey(key);
    }
    return 0;
}

static LONG read_value(LPCWSTR path, LPCWSTR name, DWORD *value)
{
    DWORD n = sizeof(*value);
    return RegGetValueW(HKEY_CURRENT_USER, path, name, RRF_RT_REG_DWORD, NULL, value, &n);
}

static int check(int compact)
{
    DWORD a = 0, b = 0, late = 7, seen = 0;
    HKEY key;
    LONG ra = read_value(alias, L"Choice", &a);
    LONG rb = read_value(removed, L"Choice", &b);
    if (RegOpenKeyExW(HKEY_CURRENT_USER, alias, REG_OPTION_OPEN_LINK, KEY_ALL_ACCESS, &key)) return 6;
    LONG itself = RegSetValueExW(key, L"Ordinary", 0, REG_DWORD, (const BYTE *)&late, sizeof(late));
    RegCloseKey(key);
    if (compact) {
        if (RegOpenKeyExW(HKEY_CURRENT_USER, alias, 0, KEY_ALL_ACCESS, &key)) return 7;
        if (RegSetValueExW(key, L"Late", 0, REG_DWORD, (const BYTE *)&late, sizeof(late))) return 8;
        RegCloseKey(key);
        if (RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\KeainieExpireTest", 0, NULL,
                            REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &key, NULL)) return 9;
        RegCloseKey(key);
    }
    LONG target = read_value(dest, L"Late", &seen);
    printf("alias=%ld/%lu removed=%ld/%lu itself=%ld target=%ld/%lu\n", ra, a, rb, b, itself, target, seen);
    return ra || rb || a != 9 || b != 3 || itself != ERROR_ACCESS_DENIED || target || seen != late;
}

int main(int argc, char **argv)
{
    if (argc != 2) return 10;
    if (!strcmp(argv[1], "--init")) return 0;
    if (!strcmp(argv[1], "--write")) return write_old();
    if (!strcmp(argv[1], "--compact")) return check(1);
    if (!strcmp(argv[1], "--check")) return check(0);
    return 11;
}
