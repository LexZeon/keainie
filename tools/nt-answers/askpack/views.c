// SPDX-License-Identifier: MIT
// 依据 RegOpenKeyExW、Accessing an Alternate Registry View、wowmark 第 3/7 类。
// wowbelow 和 viewchain 共用九组根、Classes。补中间键名字，三种末级选择并排。
// d 是从同一根直开，仅印已知分支代号。全程只读。
#define main all_chains
#include "../viewchain.c"
#undef main

static int shared(HKEY key)
{
    struct { ULONG length; WCHAR name[256]; } info;
    ULONG size;
    if (!key || query(key, 3, &info, sizeof info, &size) || info.length >= sizeof info.name ||
        info.length % 2 || size != sizeof(ULONG) + info.length) return -1;
    info.name[info.length / 2] = 0;
    return !_wcsicmp(info.name, L"\\REGISTRY\\MACHINE\\SOFTWARE\\Classes");
}

int main(void)
{
    static const REGSAM views[] = {0, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    query = (Query)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryKey");
    if (!query) return 1;
    for (int a = 0; a < 3; ++a) {
        HKEY root = NULL;
        LONG r = RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"", 0, KEY_READ | views[a], &root);
        if (r) { printf("Root/%d e=%ld\n", a, r); return 2; }
        for (int b = 0; b < 3; ++b) {
            HKEY middle = NULL;
            LONG m = RegOpenKeyExW(root, L"SOFTWARE\\Classes", 0, KEY_READ | views[b], &middle);
            printf("View/%d%d root=%lx mid=%ld,%d,%lx", a, b, tags(root), m, shared(middle), tags(middle));
            for (int c = 0; c < 3; ++c) {
                HKEY child = NULL, direct = NULL;
                LONG s = m ? m : RegOpenKeyExW(middle, L"CLSID", 0, KEY_READ | views[c], &child);
                LONG d = RegOpenKeyExW(root, L"SOFTWARE\\Classes\\CLSID", 0, KEY_READ | views[c], &direct);
                printf(" c%d=%ld,%s,%lx d%d=%ld,%s,%lx",
                       c, s, side(child), tags(child), c, d, side(direct), tags(direct));
                if (child) RegCloseKey(child);
                if (direct) RegCloseKey(direct);
            }
            puts("");
            if (middle) RegCloseKey(middle);
        }
        if (root != HKEY_LOCAL_MACHINE) RegCloseKey(root);
    }
    return 0;
}
