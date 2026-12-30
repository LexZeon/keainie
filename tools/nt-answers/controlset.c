/* SPDX-License-Identifier: MIT
 * 续 wowmark.c 的 system_none_none。照 RegOpenKeyExW、RegEnumKeyExW、KEY_INFORMATION_CLASS，
 * 只读机器 SYSTEM 下两个名字。分别问末段跟链接、不跟链接时的短名、全名和链接值的类型。库：-ladvapi32 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <wchar.h>

typedef NTSTATUS (NTAPI *Query)(HANDLE, int, void *, ULONG, ULONG *);
static Query query;

static void inspect(HKEY system, const WCHAR *path, DWORD options)
{
    HKEY key = NULL;
    LONG err = RegOpenKeyExW(system, path, options, KEY_READ, &key);
    printf("open %ls %lu %ld", path, options, err);
    if (err) { puts(""); return; }

    struct { LARGE_INTEGER time; ULONG index, bytes; WCHAR name[256]; } basic = {0};
    struct { ULONG bytes; WCHAR name[256]; } full = {0};
    ULONG used = 0;
    NTSTATUS a = query(key, 0, &basic, sizeof basic, &used);
    if (a || basic.bytes >= sizeof basic.name || basic.bytes % 2) basic.bytes = 0;
    basic.name[basic.bytes / 2] = 0;
    NTSTATUS b = query(key, 3, &full, sizeof full, &used);
    if (b || full.bytes >= sizeof full.name || full.bytes % 2) full.bytes = 0;
    full.name[full.bytes / 2] = 0;
    DWORD type = 0, size = 0;
    err = RegQueryValueExW(key, L"SymbolicLinkValue", NULL, &type, NULL, &size);
    printf(" basic=%08lx/%ls name=%08lx/%ls link=%ld/%lu/%lu\n",
           (ULONG)a, basic.name, (ULONG)b, full.name, err, type, size);
    RegCloseKey(key);
}

int main(void)
{
    query = (Query)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryKey");
    if (!query) return 2;
    HKEY system = NULL;
    LONG err = RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SYSTEM", 0, KEY_READ, &system);
    if (err) { printf("system=%ld\n", err); return 3; }
    DWORD current = 0, numbered = 0;
    for (DWORD i = 0; ; ++i) {
        WCHAR name[256];
        DWORD length = 256;
        err = RegEnumKeyExW(system, i, name, &length, NULL, NULL, NULL, NULL);
        if (err) break;
        if (!_wcsicmp(name, L"CurrentControlSet")) ++current;
        if (!_wcsicmp(name, L"ControlSet001")) ++numbered;
    }
    printf("enum=%ld current=%lu numbered=%lu\n", err, current, numbered);
    const WCHAR *paths[] = {L"CurrentControlSet", L"ControlSet001",
                            L"CurrentControlSet\\Services", L"ControlSet001\\Services"};
    for (unsigned i = 0; i < 4; ++i) {
        inspect(system, paths[i], 0);
        inspect(system, paths[i], REG_OPTION_OPEN_LINK);
    }
    RegCloseKey(system);
    return err == ERROR_NO_MORE_ITEMS ? 0 : 4;
}
