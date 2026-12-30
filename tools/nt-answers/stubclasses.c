// SPDX-License-Identifier: MIT
// 微软 CM_Enumerate_Classes、CM_Enumerate_Classes_Ex、SetupDiOpenClassRegKeyExW。
// -lsetupapi -lcfgmgr32 -ladvapi32。默认只读，底座临时环境里另造两个类别。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <cfgmgr32.h>
#include <setupapi.h>
#include <stdio.h>

static int enumerate(ULONG kind)
{
    HKEY key;
    DWORD count;
    GUID guid, second;
    CONFIGRET cr;
    ULONG i;
#ifdef STUBCLASS_FIXTURE
    static const WCHAR name[] = L"{87462b5c-d107-42db-8307-2403435993b1}";
    BOOL seen = FALSE;
    HKEY child;
    if (RegCreateKeyExW(HKEY_LOCAL_MACHINE, kind ? L"SYSTEM\\CurrentControlSet\\Control\\DeviceClasses" :
            L"SYSTEM\\CurrentControlSet\\Control\\Class", 0, NULL, 0, KEY_CREATE_SUB_KEY, NULL, &key, NULL)) return 0;
    if (RegCreateKeyExW(key, name, 0, NULL, REG_OPTION_VOLATILE, KEY_READ, NULL, &child, NULL)) return 0;
    RegCloseKey(child);
    RegCloseKey(key);
#endif
    key = SetupDiOpenClassRegKeyExW(NULL, KEY_READ, kind ? DIOCR_INTERFACE : DIOCR_INSTALLER, NULL, NULL);
    if (key == INVALID_HANDLE_VALUE) return 0;
    if (RegQueryInfoKeyW(key, NULL, NULL, NULL, &count, NULL, NULL, NULL, NULL, NULL, NULL, NULL)) return 0;
    RegCloseKey(key);
    for (i = 0; i < count; ++i)
    {
        cr = CM_Enumerate_Classes(i, &guid, kind);
        if (cr == CR_INVALID_DATA) continue;
        if (cr || CM_Enumerate_Classes_Ex(i, &second, kind, NULL) || memcmp(&guid, &second, sizeof(guid))) return 0;
#ifdef STUBCLASS_FIXTURE
        if (guid.Data1 == 0x87462b5c) seen = TRUE;
#endif
    }
#ifdef STUBCLASS_FIXTURE
    if (!seen) return 0;
#endif
    return CM_Enumerate_Classes(i, &guid, kind) == CR_NO_SUCH_VALUE;
}

int main(void)
{
    printf("class/installer %d\n", enumerate(CM_ENUMERATE_CLASSES_INSTALLER));
    printf("class/interface %d\n", enumerate(CM_ENUMERATE_CLASSES_INTERFACE));
    return 0;
}
