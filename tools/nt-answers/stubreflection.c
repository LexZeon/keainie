// SPDX-License-Identifier: MIT
// 微软 Registry Redirector、RegEnableReflectionKey、RegDisableReflectionKey。
// -ladvapi32。只在底座临时环境启停本次新建键的反射。默认仅查询共享键的状态。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>

int main(void)
{
    HKEY key;
#ifdef STUBREFLECT_FIXTURE
    WCHAR name[80];
    DWORD disposition, marker = 42, value = 0, size = sizeof(value);
    swprintf(name, 80, L"Software\\StubReflection-%lu-%lu", GetCurrentProcessId(), GetTickCount());
    if (RegCreateKeyExW(HKEY_CURRENT_USER, name, 0, NULL, REG_OPTION_VOLATILE, KEY_READ | KEY_WRITE,
                        NULL, &key, &disposition)) return 1;
    if (disposition != REG_CREATED_NEW_KEY) { RegCloseKey(key); return 2; }
    if (RegSetValueExW(key, L"test", 0, REG_DWORD, (BYTE *)&marker, sizeof(marker))) return 3;
    printf("reflection/disable %d\n", RegDisableReflectionKey(key) == ERROR_SUCCESS);
    printf("reflection/enable %d\n", RegEnableReflectionKey(key) == ERROR_SUCCESS);
    printf("reflection/repeat %d\n", RegEnableReflectionKey(key) == ERROR_SUCCESS);
    printf("reflection/data %d\n", !RegQueryValueExW(key, L"test", NULL, NULL, (BYTE *)&value, &size) &&
           size == sizeof(value) && value == marker);
    RegCloseKey(key);
    RegDeleteKeyW(HKEY_CURRENT_USER, name);
#else
    BOOL disabled = 42;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, L"Software", 0, KEY_READ, &key)) return 1;
    LONG status = RegQueryReflectionKey(key, &disabled);
    printf("reflection/query %ld %d\n", status, disabled);
    RegCloseKey(key);
#endif
    return 0;
}
