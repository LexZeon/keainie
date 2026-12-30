// SPDX-License-Identifier: LGPL-2.1-or-later
// Server 2025 regshare.c 的 gone_read、back、back_new，ADR 0318 第 4 条。
// 只在一次性底座家跑。删键前核对夹具的值，压短、换默认项以后再逐字节读回。
#include <windows.h>
#include <stdio.h>
#include <string.h>

static const WCHAR path[] = L"Software\\KeainieReplacedKeyTest";
static BYTE data[65537];

static int replace(void)
{
    HKEY old, key;
    DWORD type, size = sizeof(data), made;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_READ, &old)) return 3;
    if (RegQueryValueExW(old, L"old", NULL, &type, data, &size) || type != REG_BINARY ||
        size != 4 || memcmp(data, "K064", 4)) return 4;
    if (RegDeleteKeyW(HKEY_CURRENT_USER, path)) return 5;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, path, 0, NULL, 0, KEY_READ | KEY_WRITE, NULL, &key, &made)) return 6;
    LONG gone = RegQueryValueExW(old, L"old", NULL, NULL, NULL, &size);
    RegCloseKey(old);
    printf("made=%lu old=%ld\n", made, gone);
    if (made != REG_CREATED_NEW_KEY || gone != ERROR_KEY_DELETED) return 7;
    for (DWORD i = 0; i < sizeof(data); ++i) data[i] = (BYTE)(i + 5);
    LONG result = RegSetValueExW(key, L"mine", 0, REG_BINARY, data, sizeof(data));
    RegCloseKey(key);
    return result ? 8 : 0;
}

static int check(void)
{
    HKEY key;
    DWORD type, size = sizeof(data);
    if (RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_READ, &key)) return 9;
    if (RegQueryValueExW(key, L"mine", NULL, &type, data, &size) ||
        type != REG_BINARY || size != sizeof(data)) return 10;
    for (DWORD i = 0; i < size; ++i) if (data[i] != (BYTE)(i + 5)) return 11;
    LONG old = RegQueryValueExW(key, L"old", NULL, NULL, NULL, &type);
    LONG extra = RegQueryValueExW(key, L"extra", NULL, NULL, NULL, &type);
    RegCloseKey(key);
    printf("mine=%lu old=%ld extra=%ld\n", size, old, extra);
    return old == ERROR_FILE_NOT_FOUND && extra == ERROR_FILE_NOT_FOUND ? 0 : 12;
}

int main(int argc, char **argv)
{
    if (argc != 2) return 2;
    if (!strcmp(argv[1], "--init")) return 0;
    if (!strcmp(argv[1], "--replace")) return replace();
    if (!strcmp(argv[1], "--check")) return check();
    return 2;
}
