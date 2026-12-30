// SPDX-License-Identifier: LGPL-2.1-or-later
// Server 2025 regshare.c 的 hears_unvalue、spell_again，ADR 0318 第 4 条。
// 只在一次性家运行，先核对对应版本的夹具。删两个值，让缺两项的下一版压短，再换回来。
#include <windows.h>
#include <stdio.h>
#include <string.h>

static BYTE data[65537];
static const WCHAR path[] = L"Software\\KeainieUnsetValueTest";

static int matches(HKEY key, const WCHAR *name, BYTE version)
{
    DWORD type, size = sizeof(data);
    return !RegQueryValueExW(key, name, NULL, &type, data, &size) &&
           type == REG_BINARY && size == 5 && !memcmp(data, "K065", 4) && data[4] == version;
}

static int run(HKEY key, const char *mode)
{
    if (!strcmp(mode, "--delete")) {
        if (!matches(key, L"other", 1) || !matches(key, L"choice", 1) || !matches(key, L"", 1)) return 4;
        if (RegDeleteValueW(key, L"CHOICE") || RegDeleteValueW(key, L"")) return 5;
        return 0;
    }
    BYTE version = !strcmp(mode, "--last") ? 3 : 2;
    if (!matches(key, L"other", version)) return 6;
    DWORD size = sizeof(data), type;
    LONG unnamed = RegQueryValueExW(key, L"", NULL, NULL, NULL, &size);
    LONG choice = RegQueryValueExW(key, L"choice", NULL, NULL, NULL, &size);
    printf("%s other=%u unnamed=%ld choice=%ld\n", mode, (unsigned)version, unnamed, choice);
    if (unnamed != ERROR_FILE_NOT_FOUND || choice != ERROR_FILE_NOT_FOUND) return 7;
    if (!strcmp(mode, "--write")) {
        for (DWORD i = 0; i < sizeof(data); ++i) data[i] = (BYTE)(i + 65);
        return RegSetValueExW(key, L"mine", 0, REG_BINARY, data, sizeof(data)) ? 8 : 0;
    }
    size = sizeof(data);
    if (RegQueryValueExW(key, L"mine", NULL, &type, data, &size) ||
        type != REG_BINARY || size != sizeof(data)) return 9;
    for (DWORD i = 0; i < size; ++i) if (data[i] != (BYTE)(i + 65)) return 10;
    printf("mine=%lu\n", size);
    return 0;
}

int main(int argc, char **argv)
{
    HKEY key;
    if (argc != 2) return 2;
    if (!strcmp(argv[1], "--init")) return 0;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_READ | KEY_SET_VALUE, &key)) return 3;
    int result = run(key, argv[1]);
    RegCloseKey(key);
    return result;
}
