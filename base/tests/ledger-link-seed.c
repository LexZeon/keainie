// SPDX-License-Identifier: LGPL-2.1-or-later
// Server 2025 reglink 的 through、make_through 和 ADR 0318 第 4 条。
// 只在临时家里运行。两次启动间把旧键名放进种子，指向另一把普通键。
#include <windows.h>
#include <stdio.h>
#include <string.h>

static const WCHAR app[] = L"Software\\KeainieOldPath";
static const WCHAR dest[] = L"Software\\KeainieLinkDest";

static LONG put(HKEY key, DWORD value)
{
    return RegSetValueExW(key, L"choice", 0, REG_DWORD, (const BYTE *)&value, sizeof(value));
}

static LONG get(HKEY key, DWORD *value)
{
    DWORD n = sizeof(*value), type;
    LONG rc = RegQueryValueExW(key, L"choice", NULL, &type, (BYTE *)value, &n);
    if (rc) return rc;
    return type == REG_DWORD && n == sizeof(*value) ? ERROR_SUCCESS : ERROR_INVALID_DATA;
}

static int write_old(void)
{
    HKEY key, child;
    DWORD how;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, app, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, &how)
        || how != REG_CREATED_NEW_KEY || put(key, 9)) return 1;
    if (RegCreateKeyExW(key, L"Child", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &child, &how)
        || how != REG_CREATED_NEW_KEY || put(child, 6)) return 2;
    RegCloseKey(child);
    RegCloseKey(key);
    return 0;
}

static int check(int compact)
{
    HKEY original, target, child;
    DWORD choice, other, inside;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, app, 0, KEY_ALL_ACCESS, &original)
        || RegOpenKeyExW(HKEY_CURRENT_USER, dest, 0, KEY_READ, &target)) return 3;
    if (get(original, &choice) || get(target, &other)) return 4;
    if (RegOpenKeyExW(original, L"Child", 0, KEY_READ, &child) || get(child, &inside)) return 5;
    RegCloseKey(child);
    LONG rc = RegOpenKeyExW(target, L"Child", 0, KEY_READ, &child);
    if (!rc) RegCloseKey(child);
    printf("choice=%lu child=%lu target=%lu target_child=%ld\n", choice, inside, other, rc);
    if (choice != 9 || inside != 6 || other != 3 || rc != ERROR_FILE_NOT_FOUND) return 6;
    if (compact) {
        // ADR 0318 第 5 条，下一次独占打开丢弃易失键，压短后再核对。
        if (RegCreateKeyExW(original, L"Temporary", 0, NULL, REG_OPTION_VOLATILE,
                           KEY_ALL_ACCESS, NULL, &child, NULL)) return 7;
        RegCloseKey(child);
    } else if (RegOpenKeyExW(original, L"Temporary", 0, KEY_READ, &child) != ERROR_FILE_NOT_FOUND) return 8;
    RegCloseKey(original);
    RegCloseKey(target);
    return 0;
}

int main(int argc, char **argv)
{
    if (argc != 2) return 9;
    if (!strcmp(argv[1], "--init")) return 0;
    if (!strcmp(argv[1], "--write")) return write_old();
    if (!strcmp(argv[1], "--compact")) return check(1);
    if (!strcmp(argv[1], "--check")) return check(0);
    return 10;
}
