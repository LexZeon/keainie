// SPDX-License-Identifier: LGPL-2.1-or-later
// Server 2025 regshare.c 的 rename、rename_old、rename_new，ADR 0318 第 4 条。
// 只在一次性家里跑。在两次启动之间给种子加同名键和默认值。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static const WCHAR before[] = L"Software\\KeainieBeforeTest";
static const WCHAR after[] = L"Software\\KeainieMovedTest";

static LONG put(HKEY key, LPCWSTR name, DWORD value)
{
    return RegSetValueExW(key, name, 0, REG_DWORD, (const BYTE *)&value, sizeof(value));
}

static LONG get(HKEY key, LPCWSTR name, DWORD *value)
{
    DWORD n = sizeof(*value), type;
    LONG rc = RegQueryValueExW(key, name, NULL, &type, (BYTE *)value, &n);
    if (rc) return rc;
    return type == REG_DWORD && n == sizeof(*value) ? ERROR_SUCCESS : ERROR_INVALID_DATA;
}

static int write_old(void)
{
    HKEY key, child;
    DWORD how;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, before, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, &how)
        || how != REG_CREATED_NEW_KEY || put(key, L"Choice", 9)) return 1;
    if (RegCreateKeyExW(key, L"Child", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &child, &how)
        || how != REG_CREATED_NEW_KEY || put(child, L"", 6)) return 2;
    if (RegRenameKey(key, NULL, L"KeainieMovedTest") || put(key, L"Late", 4)) return 3;
    RegCloseKey(child);
    RegCloseKey(key);
    puts("rename=0");
    return 0;
}

static int check(int compact)
{
    HKEY old, key, child;
    DWORD choice, late, extra, value;
    LONG rc = RegOpenKeyExW(HKEY_CURRENT_USER, before, 0, KEY_READ, &old);
    if (!rc) RegCloseKey(old);
    if (RegOpenKeyExW(HKEY_CURRENT_USER, after, 0, KEY_ALL_ACCESS, &key)) return 4;
    if (get(key, L"choice", &choice) || get(key, L"Late", &late) || get(key, L"Extra", &extra)) return 5;
    printf("old=%ld choice=%lu late=%lu extra=%lu\n", rc, choice, late, extra);
    if (rc != ERROR_FILE_NOT_FOUND || choice != 9 || late != 4 || extra != 7) return 6;
    if (RegOpenKeyExW(key, L"Child", 0, KEY_READ, &child) || get(child, L"", &value) || value != 6) return 7;
    RegCloseKey(child);
    printf("child=%lu\n", value);
    if (compact) {
        // ADR 0318 第 5 条，留一把易失键让下一次独占开账时压短。
        if (RegCreateKeyExW(key, L"Temporary", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &child, NULL)) return 8;
        RegCloseKey(child);
    } else if (RegOpenKeyExW(key, L"Temporary", 0, KEY_READ, &child) != ERROR_FILE_NOT_FOUND) return 9;
    RegCloseKey(key);
    return 0;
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
