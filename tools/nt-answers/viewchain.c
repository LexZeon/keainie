// SPDX-License-Identifier: MIT
// 微软 RegOpenKeyExW、Accessing an Alternate Registry View 和 wowmark.c。
// 从机器根经两边共用的 Classes 再开 CLSID，和从同一根一次开完比较。只读，不列出任何登记内容。
#include <windows.h>
#include <stdio.h>
#include <wchar.h>

typedef LONG (NTAPI *Query)(HANDLE, int, void *, ULONG, ULONG *);
static Query query;

static DWORD tags(HKEY key)
{
    DWORD bits = 0;
    ULONG size = 0;
    if (!key || query(key, 7, &bits, sizeof bits, &size) || size != sizeof bits) return 0xffffffff;
    return bits;
}

// 与 wowmark.c 一样按 NtQueryKey 第 3 类查路径，只输出已知分支。
static const char *side(HKEY key)
{
    struct { ULONG length; WCHAR name[256]; } info;
    ULONG size = 0;
    if (!key) return "-";
    if (query(key, 3, &info, sizeof info, &size) || info.length >= sizeof info.name ||
        info.length % 2 || size != sizeof(ULONG) + info.length) return "error";
    info.name[info.length / 2] = 0;
    if (!_wcsicmp(info.name, L"\\REGISTRY\\MACHINE\\SOFTWARE\\Classes\\CLSID")) return "high";
    if (!_wcsicmp(info.name, L"\\REGISTRY\\MACHINE\\SOFTWARE\\Classes\\WOW6432Node\\CLSID")) return "low";
    return "other";
}

int main(void)
{
    static const REGSAM views[] = {0, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    query = (Query)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryKey");
    if (!query) return 1;
    int failed = 0;
    for (int a = 0; a < 3; a++) {
        HKEY root = NULL;
        LONG r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"", 0, KEY_READ | views[a], &root);
        if (r) {
            printf("root %d %ld\n", a, r);
            return 2;
        }
        for (int b = 0; b < 3; b++) {
            HKEY middle = NULL;
            LONG m = RegOpenKeyExW(root, L"SOFTWARE\\Classes", 0, KEY_READ | views[b], &middle);
            for (int c = 0; c < 3; c++) {
                HKEY child = NULL, direct = NULL;
                LONG s = m ? m : RegOpenKeyExW(middle, L"CLSID", 0, KEY_READ | views[c], &child);
                LONG d = RegOpenKeyExW(root, L"SOFTWARE\\Classes\\CLSID", 0, KEY_READ | views[c], &direct);
                printf("chain %d%d%d middle=%ld/%lx child=%ld/%s/%lx direct=%ld/%s/%lx\n",
                       a, b, c, m, tags(middle), s, side(child), tags(child), d, side(direct), tags(direct));
                if (child && RegCloseKey(child)) failed = 1;
                if (direct && RegCloseKey(direct)) failed = 1;
            }
            if (middle && RegCloseKey(middle)) failed = 1;
        }
        if (root != HKEY_LOCAL_MACHINE && RegCloseKey(root)) failed = 1;
    }
    return failed ? 3 : 0;
}
