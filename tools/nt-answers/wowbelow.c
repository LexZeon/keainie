/* SPDX-License-Identifier: MIT
 * 续 wowmark.c。只读：在机器根选视图，再隔一层共用的 Classes 打开 CLSID。
 * 按 RegOpenKeyExW、KEY_INFORMATION_CLASS 查实际名字和本次打开的记号。库：-ladvapi32 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

typedef NTSTATUS (NTAPI *Query)(HANDLE, int, void *, ULONG, ULONG *);
static Query query;

static HKEY child(HKEY from, const WCHAR *path, REGSAM view, const char *step)
{
    HKEY key = NULL;
    LONG err = RegOpenKeyExW(from, path, 0, KEY_READ | view, &key);
    if (err) {
        printf("%s error=%ld\n", step, err);
        return NULL;
    }
    struct { ULONG bytes; WCHAR text[256]; } name = {0};
    ULONG used = 0, tags = 0;
    NTSTATUS a = query(key, 3, &name, sizeof name, &used);
    NTSTATUS b = query(key, 7, &tags, sizeof tags, &used);
    if (a || name.bytes >= sizeof name.text || name.bytes % 2) name.bytes = 0;
    name.text[name.bytes / 2] = 0;
    printf("%s name=%08lx %ls tags=%08lx/%lx\n", step, (ULONG)a, name.text, (ULONG)b, tags);
    return key;
}

int main(void)
{
    const REGSAM views[] = {KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    query = (Query)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryKey");
    if (!query) return 2;
    for (int i = 0; i < 2; i++) {
        printf("root=%lx\n", views[i]);
        HKEY root = child(HKEY_LOCAL_MACHINE, L"", views[i], "root");
        if (!root) return 3;
        HKEY direct = child(root, L"SOFTWARE\\Classes\\CLSID", 0, "direct");
        if (direct) RegCloseKey(direct);
        for (int j = 0; j < 3; j++) {
            REGSAM view = j == 0 ? 0 : views[j - 1];
            printf("middle=%lx\n", view);
            HKEY shared = child(root, L"SOFTWARE\\Classes", view, "classes");
            if (!shared) continue;
            HKEY leaf = child(shared, L"CLSID", 0, "leaf");
            if (leaf) RegCloseKey(leaf);
            RegCloseKey(shared);
        }
        RegCloseKey(root);
    }
    return 0;
}
