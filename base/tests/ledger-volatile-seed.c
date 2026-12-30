// SPDX-License-Identifier: LGPL-2.1-or-later
// Server 2025 regshare.c 的 passing、rename，ADR 0318 第 4、5 条。
// 只在一次性家运行。退出后给种子加两个同名的常驻键，再开两次核对。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static const WCHAR direct[] = L"Software\\KeainieVolatileTest";
static const WCHAR moved[] = L"Software\\KeainieMovedTest";

static int write_temp(int rename)
{
    DWORD how;
    HKEY key, child;
    const WCHAR *path = rename ? L"Software\\KeainieBeforeTest" : direct;
    LONG rc = RegCreateKeyExW(HKEY_CURRENT_USER, path, 0, NULL, REG_OPTION_VOLATILE,
                              KEY_ALL_ACCESS, NULL, &key, &how);
    if (rc || how != REG_CREATED_NEW_KEY) return 1;
    if (rename && RegRenameKey(key, NULL, L"KeainieMovedTest")) return 2;
    DWORD value = 9;
    if (RegSetValueExW(key, L"Choice", 0, REG_DWORD, (BYTE *)&value, sizeof(value)) ||
        RegSetValueExW(key, L"", 0, REG_DWORD, (BYTE *)&value, sizeof(value))) return 3;
    rc = RegCreateKeyExW(key, L"Child", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &child, &how);
    if (rc || how != REG_CREATED_NEW_KEY) return 4;
    RegCloseKey(child);
    RegCloseKey(key);
    printf("temporary rename=%d choice=%lu\n", rename, value);
    return 0;
}

static int check(int rename)
{
    HKEY key, child;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, rename ? moved : direct, 0, KEY_READ, &key)) return 5;
    DWORD value, type, n = sizeof(value);
    if (RegQueryValueExW(key, L"choice", NULL, &type, (BYTE *)&value, &n) ||
        type != REG_DWORD || n != sizeof(value)) return 6;
    LONG empty = RegQueryValueExW(key, L"", NULL, NULL, NULL, &n);
    LONG rc = RegOpenKeyExW(key, L"Child", 0, KEY_READ, &child);
    if (!rc) RegCloseKey(child);
    RegCloseKey(key);
    printf("default rename=%d choice=%lu unnamed=%ld child=%ld\n", rename, value, empty, rc);
    return value != 3 || empty != ERROR_FILE_NOT_FOUND || rc != ERROR_FILE_NOT_FOUND;
}

int main(int argc, char **argv)
{
    if (argc != 2) return 7;
    if (!strcmp(argv[1], "--init")) return 0;
    int write = !strcmp(argv[1], "--write");
    if (!write && strcmp(argv[1], "--check")) return 8;
    for (int i = 0; i < 2; ++i) {
        int result = write ? write_temp(i) : check(i);
        if (result) return result;
    }
    return 0;
}
