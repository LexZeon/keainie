// SPDX-License-Identifier: LGPL-2.1-or-later
// Server 2025 regshare.c 的 hears_unvalue、gone 和 ADR 0318 第 4 条。
// 只在一次性家运行。第一版删值和子键，第二版缺整个分支，在旁边写长值触发压短。
#include <windows.h>
#include <stdio.h>
#include <string.h>

static BYTE data[65537];
static const WCHAR path[] = L"Software\\KeainieAbsentTest";
static const WCHAR settings[] = L"Software\\KeainieAbsentTest\\Options";
static const WCHAR scratch[] = L"Software\\KeainieLedgerScratch";

static int matches(HKEY key, const WCHAR *name, BYTE version)
{
    DWORD type, size = sizeof(data);
    return !RegQueryValueExW(key, name, NULL, &type, data, &size) &&
           type == REG_BINARY && size == 5 && !memcmp(data, "K066", 4) && data[4] == version;
}

static LONG lookup(HKEY parent, const WCHAR *name)
{
    HKEY key;
    LONG error = RegOpenKeyExW(parent, name, 0, KEY_READ, &key);
    if (!error) RegCloseKey(key);
    return error;
}

static int check(HKEY key, int first)
{
    if (first) {
        if (!matches(key, L"other", 1) || !matches(key, L"choice", 1) || !matches(key, L"", 1)) return 4;
        if (RegDeleteValueW(key, L"CHOICE") || RegDeleteValueW(key, L"") || RegDeleteKeyW(key, L"Leaf")) return 5;
        return 0;
    }
    if (!matches(key, L"other", 3)) return 6;
    DWORD size = sizeof(data);
    LONG unnamed = RegQueryValueExW(key, L"", NULL, NULL, NULL, &size);
    LONG choice = RegQueryValueExW(key, L"choice", NULL, NULL, NULL, &size);
    LONG leaf = lookup(key, L"Leaf");
    printf("other=3 unnamed=%ld choice=%ld leaf=%ld\n", unnamed, choice, leaf);
    return unnamed != ERROR_FILE_NOT_FOUND || choice != ERROR_FILE_NOT_FOUND || leaf != ERROR_FILE_NOT_FOUND;
}

static int large(int write)
{
    HKEY key;
    if (write) {
        DWORD how;
        if (RegCreateKeyExW(HKEY_CURRENT_USER, scratch, 0, NULL, 0, KEY_WRITE, NULL, &key, &how)) return 7;
        if (how != REG_CREATED_NEW_KEY) {
            RegCloseKey(key);
            return 8;
        }
        for (DWORD i = 0; i < sizeof(data); ++i) data[i] = (BYTE)(i + 65);
        LONG result = RegSetValueExW(key, L"mine", 0, REG_BINARY, data, sizeof(data));
        RegCloseKey(key);
        return result ? 9 : 0;
    }
    if (RegOpenKeyExW(HKEY_CURRENT_USER, scratch, 0, KEY_READ, &key)) return 10;
    DWORD type, size = sizeof(data);
    LONG result = RegQueryValueExW(key, L"mine", NULL, &type, data, &size);
    RegCloseKey(key);
    if (result || type != REG_BINARY || size != sizeof(data)) return 11;
    for (DWORD i = 0; i < size; ++i) if (data[i] != (BYTE)(i + 65)) return 12;
    printf("mine=%lu\n", size);
    return 0;
}

int main(int argc, char **argv)
{
    if (argc != 2) return 2;
    if (!strcmp(argv[1], "--init")) return 0;
    int first = !strcmp(argv[1], "--delete");
    if (first || !strcmp(argv[1], "--last")) {
        HKEY key;
        if (RegOpenKeyExW(HKEY_CURRENT_USER, settings, 0, KEY_READ | KEY_WRITE, &key)) return 3;
        int result = check(key, first);
        RegCloseKey(key);
        if (first || result) return result;
        return large(0);
    }
    LONG error = lookup(HKEY_CURRENT_USER, path);
    printf("%s parent=%ld\n", argv[1], error);
    if (error != ERROR_FILE_NOT_FOUND) return 13;
    return large(!strcmp(argv[1], "--write"));
}
