// SPDX-License-Identifier: LGPL-2.1-or-later
// Server 2025 regshare.c 的 made、gone、rename，ADR 0318 第 4 条。
// 只在一次性家里跑。两次启动之间在两个空出的名字上各补默认值。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static const WCHAR removed[] = L"Software\\KeainieRemovedTest";
static const WCHAR moved[] = L"Software\\KeainieSourceTest";
static const WCHAR final[] = L"Software\\KeainieFinalTest";

static int write_old(void)
{
    const WCHAR *names[] = { removed, moved };
    DWORD value = 9, how;
    HKEY key;
    for (int i = 0; i < 2; i++) {
        if (RegCreateKeyExW(HKEY_CURRENT_USER, names[i], 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, &how)
            || how != REG_CREATED_NEW_KEY) return 1;
        if (RegSetValueExW(key, L"Choice", 0, REG_DWORD, (const BYTE *)&value, sizeof(value))) return 2;
        if (i && RegRenameKey(key, NULL, L"KeainieFinalTest")) return 3;
        RegCloseKey(key);
        if (!i && RegDeleteKeyW(HKEY_CURRENT_USER, names[i])) return 4;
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
    DWORD a = 0, b = 0, c = 0, extra = 0;
    LONG ra = read_value(removed, L"Choice", &a);
    LONG rb = read_value(moved, L"Choice", &b);
    LONG rc = read_value(final, L"Choice", &c);
    LONG re = read_value(final, L"Extra", &extra);
    printf("removed=%ld/%lu moved=%ld/%lu final=%ld/%lu extra=%ld\n", ra, a, rb, b, rc, c, re);
    if (ra || rb || rc || a != 3 || b != 3 || c != 9 || re != ERROR_FILE_NOT_FOUND) return 5;
    if (compact) {
        HKEY key;
        if (RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\KeainieExpireTest", 0, NULL,
                            REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &key, NULL)) return 6;
        RegCloseKey(key);
    }
    return 0;
}

int main(int argc, char **argv)
{
    if (argc != 2) return 7;
    if (!strcmp(argv[1], "--init")) return 0;
    if (!strcmp(argv[1], "--write")) return write_old();
    if (!strcmp(argv[1], "--compact")) return check(1);
    if (!strcmp(argv[1], "--check")) return check(0);
    return 8;
}
