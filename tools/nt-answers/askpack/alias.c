// SPDX-License-Identifier: MIT
// 依据 RegOpenKeyExW、RegEnumKeyExW、KEY_INFORMATION_CLASS 和 wowmark 的
// system_none_none。只读 SYSTEM，匹配固定分支，既不输出路径也不读链接值正文。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <wchar.h>

static LONG (NTAPI *query)(HANDLE, int, void *, ULONG, ULONG *);

static const char *label(WCHAR *s, ULONG bytes, BOOL full)
{
    static const WCHAR prefix[] = L"\\REGISTRY\\MACHINE\\SYSTEM\\";
    if (bytes % 2 || bytes >= 256 * sizeof(WCHAR)) return "bad";
    s[bytes / 2] = 0;
    if (full) {
        if (_wcsnicmp(s, prefix, wcslen(prefix))) return "other";
        s += wcslen(prefix);
    }
    if (!_wcsicmp(s, L"CurrentControlSet")) return "alias";
    if (!_wcsicmp(s, L"ControlSet001")) return "one";
    if (!_wcsicmp(s, L"Services")) return "services";
    if (!_wcsicmp(s, L"CurrentControlSet\\Services")) return "alias.services";
    if (!_wcsicmp(s, L"ControlSet001\\Services")) return "one.services";
    return "other";
}

int main(void)
{
    query = (void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryKey");
    HKEY system;
    if (!query || RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SYSTEM", 0, KEY_READ, &system)) return 1;
    DWORD current = 0, numbered = 0;
    LONG err;
    for (DWORD i = 0; ; ++i) {
        WCHAR name[256];
        DWORD length = 256;
        err = RegEnumKeyExW(system, i, name, &length, NULL, NULL, NULL, NULL);
        if (err) break;
        if (!_wcsicmp(name, L"CurrentControlSet")) ++current;
        if (!_wcsicmp(name, L"ControlSet001")) ++numbered;
    }
    printf("Alias/enum e=%ld current=%lu numbered=%lu\n", err, current, numbered);
    const WCHAR *paths[] = {L"CurrentControlSet", L"ControlSet001",
                            L"CurrentControlSet\\Services", L"ControlSet001\\Services"};
    for (int i = 0; i < 8; ++i) {
        HKEY key;
        LONG open = RegOpenKeyExW(system, paths[i/2], i%2 ? REG_OPTION_OPEN_LINK : 0, KEY_READ, &key);
        printf("Alias/%d open=%ld", i, open);
        if (!open) {
            struct { LARGE_INTEGER stamp; ULONG index, bytes; WCHAR name[256]; } basic = {0};
            struct { ULONG bytes; WCHAR name[256]; } full = {0};
            ULONG used;
            LONG a = query(key, 0, &basic, sizeof basic, &used);
            LONG b = query(key, 3, &full, sizeof full, &used);
            DWORD type = 0, size = 0;
            LONG v = RegQueryValueExW(key, L"SymbolicLinkValue", NULL, &type, NULL, &size);
            printf(" basic=%08lx/%s full=%08lx/%s link=%ld/%lu/%lu",
                   (ULONG)a, a ? "-" : label(basic.name, basic.bytes, FALSE),
                   (ULONG)b, b ? "-" : label(full.name, full.bytes, TRUE), v, type, size);
            RegCloseKey(key);
        }
        puts("");
    }
    RegCloseKey(system);
    return err == ERROR_NO_MORE_ITEMS ? 0 : 2;
}
