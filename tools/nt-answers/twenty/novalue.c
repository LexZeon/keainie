/* SPDX-License-Identifier: MIT */
/* 登记表里没有的值：答错以外，类型、长度、缓冲动没动。参数 a：自己建的键；b：预定义的键、删了的键 */
#include <windows.h>
#include <stdio.h>

static void ask(const char *what, HKEY key, const WCHAR *name)
{
    char narrow[64];
    WideCharToMultiByte(CP_ACP, 0, name, -1, narrow, sizeof narrow, 0, 0);
    for (int i = 0; i < 4; i++) {
        BYTE data[8]; DWORD type = 99, size = 4; LSTATUS e;
        memset(data, 0x55, sizeof data);
        e = RegQueryValueExW(key, name, 0, i & 1 ? NULL : &type, i & 2 ? NULL : data, &size);
        printf("%s W %d: %ld type %lu size %lu data %02x\n", what, i, e, type, size, data[0]);
        type = 99; size = 4; memset(data, 0x55, sizeof data);
        e = RegQueryValueExA(key, narrow, 0, i & 1 ? NULL : &type, i & 2 ? NULL : data, &size);
        printf("%s A %d: %ld type %lu size %lu data %02x\n", what, i, e, type, size, data[0]);
    }
    BYTE data[8]; DWORD type = 99, size = 4; LSTATUS e;
    memset(data, 0x55, sizeof data);
    e = RegGetValueW(key, NULL, name, RRF_RT_ANY, &type, data, &size);
    printf("%s get: %ld type %lu size %lu data %02x\n", what, e, type, size, data[0]);
    type = 99; size = 4;
    e = RegGetValueW(key, NULL, name, RRF_RT_REG_SZ, &type, data, &size);
    printf("%s get text: %ld type %lu size %lu data %02x\n", what, e, type, size, data[0]);
    type = 99; size = 4;
    e = RegGetValueW(key, NULL, name, RRF_RT_ANY | RRF_ZEROONFAILURE, &type, data, &size);
    printf("%s get zero: %ld type %lu size %lu data %02x\n", what, e, type, size, data[0]);
}

int main(int argc, char **argv)
{
    HKEY key; DWORD number = 7; char part = argc > 1 ? argv[1][0] : 'a';
    RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\KeainieNoValue", 0, 0, 0, KEY_ALL_ACCESS, 0, &key, 0);
    if (part == 'a') {
        RegSetValueExW(key, L"long", 0, REG_BINARY, (const BYTE *)"123456789", 9);
        RegSetValueExW(key, L"number", 0, REG_DWORD, (const BYTE *)&number, 4);
        ask("none", key, L"none"); ask("default", key, L""); ask("long", key, L"long"); ask("number", key, L"number");
        RegDeleteValueW(key, L"long"); RegDeleteValueW(key, L"number");
    } else {
        ask("machine", HKEY_LOCAL_MACHINE, L"none"); ask("classes", HKEY_CLASSES_ROOT, L"none");
        RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\KeainieNoValue");
        ask("deleted", key, L"none");
        RegCloseKey(key);
        ask("closed", key, L"none"); ask("zero", 0, L"none");
        return 0;
    }
    RegCloseKey(key); RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\KeainieNoValue");
    return 0;
}
