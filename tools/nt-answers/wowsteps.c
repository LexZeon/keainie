/* SPDX-License-Identifier: MIT
 * wowmark.c 的 tags_made_machine_node_classes 多了一位 0x200。照文档 RegCreateKeyExW、
 * DuplicateHandle 和 KEY_INFORMATION_CLASS，分开问中间键是否已有、末段是否叫 Classes、从哪里开。
 * 库 -ladvapi32 -lntdll。只清理这次在 Classes 下新建的临时树。普通权限，机器分支不能写就记状态。 */
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

NTSTATUS NTAPI NtQueryKey(HANDLE, int, void *, ULONG, ULONG *);

static void report(const char *root, const char *item, const char *how, HKEY key)
{
    HANDLE copy = NULL, self = GetCurrentProcess();
    ULONG original = 0xcccccccc, other = 0xcccccccc, n = 0, m = 0;
    NTSTATUS s = NtQueryKey(key, 7, &original, sizeof original, &n);
    if (!DuplicateHandle(self, key, self, &copy, 0, FALSE, DUPLICATE_SAME_ACCESS)) {
        printf("%s_%s_%s\tdup=%lu\n", root, item, how, GetLastError());
        return;
    }
    NTSTATUS t = NtQueryKey(copy, 7, &other, sizeof other, &m);
    printf("%s_%s_%s\t%08lx %lx %lu copy=%08lx %lx %lu\n",
           root, item, how, (ULONG)s, original, n, (ULONG)t, other, m);
    CloseHandle(copy);
}

static void branch(const char *tag, HKEY hive)
{
    const REGSAM access = KEY_READ | KEY_WRITE | DELETE;
    WCHAR prefix[120], full[180];
    HKEY parent = NULL;
    DWORD how = 0;
    swprintf(prefix, 120, L"SOFTWARE\\Classes\\KeainieWowSteps%08lx", GetCurrentProcessId());
    LONG e = RegCreateKeyExW(hive, prefix, 0, NULL, 0, access, NULL, &parent, &how);
    printf("%s_parent\t%ld %lu\n", tag, e, how);
    if (e) return;
    if (how != REG_CREATED_NEW_KEY) { RegCloseKey(parent); return; }
    report(tag, "parent", "create", parent);
    for (int i = 0; i < 8; ++i) {
        WCHAR mid[16], tail[48];
        char name[32];
        HKEY part = NULL, key = NULL;
        const WCHAR *leaf = i & 1 ? L"Classes" : L"Item";
        swprintf(mid, 16, L"step%d", i);
        snprintf(name, sizeof name, "%s_%s_%s", i & 4 ? "relative" : "whole",
                 i & 2 ? "existing" : "missing", i & 1 ? "classes" : "item");
        if (i & 2) {
            e = RegCreateKeyExW(parent, mid, 0, NULL, 0, access, NULL, &part, NULL);
            if (e) { printf("%s_%s_mid\t%ld\n", tag, name, e); continue; }
            RegCloseKey(part);
        }
        swprintf(tail, 48, L"%ls\\%ls", mid, leaf);
        swprintf(full, 180, L"%ls\\%ls", prefix, tail);
        HKEY start = i & 4 ? parent : hive;
        const WCHAR *path = i & 4 ? tail : full;
        e = RegCreateKeyExW(start, path, 0, NULL, 0, access, NULL, &key, NULL);
        if (e) { printf("%s_%s_error\t%ld\n", tag, name, e); continue; }
        report(tag, name, "create", key);
        RegCloseKey(key);
        e = RegOpenKeyExW(start, path, 0, KEY_READ, &key);
        if (!e) { report(tag, name, "open", key); RegCloseKey(key); }
        else printf("%s_%s_open\t%ld\n", tag, name, e);
    }
    e = RegDeleteTreeW(parent, NULL);
    RegCloseKey(parent);
    if (!e) e = RegDeleteKeyW(hive, prefix);
    printf("%s_clean\t%ld\n", tag, e);
}

int main(void)
{
    branch("user", HKEY_CURRENT_USER);
    branch("machine", HKEY_LOCAL_MACHINE);
    return 0;
}
