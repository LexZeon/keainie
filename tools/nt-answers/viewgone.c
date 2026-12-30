// SPDX-License-Identifier: MIT
// 据 regshare.c 的 gone_create、back 和 wowmark.c 的 native_end_root。删掉父键后重用名字，
// 用三种视图的旧句柄及新句柄开、建子键。只在测试用户的 Classes 下新建临时键，按句柄清理。
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <wchar.h>

typedef NTSTATUS (NTAPI *Open)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *);
typedef NTSTATUS (NTAPI *OpenEx)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, ULONG);
typedef NTSTATUS (NTAPI *Create)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, ULONG, UNICODE_STRING *, ULONG, ULONG *);
typedef NTSTATUS (NTAPI *Delete)(HANDLE);
static Open open_key;
static OpenEx open_ex;
static Create create_key;
static Delete delete_key;
static const REGSAM views[] = {0, KEY_WOW64_32KEY, KEY_WOW64_64KEY};

// 不是本次新建就停。只删自己建的空键，不按名字找，不递归。
static HKEY make(HKEY root, const WCHAR *name, REGSAM view)
{
    HKEY key = NULL;
    DWORD how = 0;
    LONG code = RegCreateKeyExW(root, name, 0, NULL, 0, KEY_ALL_ACCESS | view, NULL, &key, &how);
    if (!code && how == REG_CREATED_NEW_KEY) return key;
    printf("make %ld %lu\n", code, how);
    if (!code) RegCloseKey(key);
    return NULL;
}

static int drop(HKEY key)
{
    if (!key) return 0;
    NTSTATUS s = delete_key(key);
    return RegCloseKey(key) != 0 || s != 0;
}

static int ask(HKEY parent, int view, int slash, const char *which)
{
    WCHAR seen[] = L"Seen\\", test[] = L"Test\\";
    USHORT bytes = (USHORT)((4 + slash) * sizeof(WCHAR));
    UNICODE_STRING name = {bytes, bytes, seen};
    OBJECT_ATTRIBUTES attrs;
    InitializeObjectAttributes(&attrs, &name, OBJ_CASE_INSENSITIVE, parent, NULL);
    HANDLE a = NULL, b = NULL, c = NULL;
    ULONG how = 99;
    ACCESS_MASK rights = KEY_READ | views[view];
    NTSTATUS first = open_key(&a, rights, &attrs);
    NTSTATUS second = open_ex(&b, rights, &attrs, 0);
    name.Buffer = test;
    NTSTATUS made = create_key(&c, KEY_ALL_ACCESS | views[view], &attrs, 0, NULL, 0, &how);
    printf("%s %d %d open=%08lx ex=%08lx create=%08lx how=%lu\n", which, view, slash,
           (ULONG)first, (ULONG)second, (ULONG)made, how);
    int failed = 0;
    if (!first) failed |= RegCloseKey((HKEY)a) != 0;
    if (!second) failed |= RegCloseKey((HKEY)b) != 0;
    if (!made) {
        if (how == REG_CREATED_NEW_KEY) failed |= drop((HKEY)c);
        else { RegCloseKey((HKEY)c); failed = 1; }
    }
    return failed;
}

// wowmark.c 的 own_classes：两边不一定都有 CLSID。只开已有的，在两边各建一把同名空键。
// 只有 32 位那边有 Seen。从 64 位那边指定 32 位，删掉原键前后各试一次。
static int cross(const WCHAR *name)
{
    const WCHAR *path = L"Software\\Classes\\CLSID";
    REGSAM rights = KEY_READ | KEY_CREATE_SUB_KEY;
    HKEY high = NULL, low = NULL, a = NULL, b = NULL, seen = NULL;
    int result = 3, failed = 0;
    LONG h = RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, rights | KEY_WOW64_64KEY, &high);
    LONG l = RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, rights | KEY_WOW64_32KEY, &low);
    if (h || l) {
        printf("cross_skip %ld %ld\n", h, l);
        result = 0;
        goto done;
    }
    a = make(high, name, KEY_WOW64_64KEY);
    if (!a) goto done;
    b = make(low, name, KEY_WOW64_32KEY);
    if (!b) goto done;
    seen = make(b, L"Seen", KEY_WOW64_32KEY);
    if (!seen) goto done;
    if (ask(b, 1, 0, "low") || ask(a, 1, 0, "before") || delete_key(a)) {
        failed = 1;
        goto done;
    }
    failed = ask(a, 1, 0, "after");
    failed |= RegCloseKey(a) != 0;
    a = NULL;
    result = 0;
done:
    failed |= drop(seen);
    failed |= drop(b);
    failed |= drop(a);
    if (!h) failed |= RegCloseKey(high) != 0;
    if (!l) failed |= RegCloseKey(low) != 0;
    return failed ? 4 : result;
}

int main(void)
{
    HMODULE lib = GetModuleHandleW(L"ntdll.dll");
    open_key = (Open)(void *)GetProcAddress(lib, "NtOpenKey");
    open_ex = (OpenEx)(void *)GetProcAddress(lib, "NtOpenKeyEx");
    create_key = (Create)(void *)GetProcAddress(lib, "NtCreateKey");
    delete_key = (Delete)(void *)GetProcAddress(lib, "NtDeleteKey");
    if (!open_key || !open_ex || !create_key || !delete_key) return 1;
    HKEY classes = NULL, first = NULL, old[3] = {NULL}, fresh = NULL, seen = NULL;
    WCHAR name[80];
    swprintf(name, 80, L"KeainieViewGone-%lu-%lu", GetCurrentProcessId(), GetTickCount());
    if (RegOpenKeyExW(HKEY_CURRENT_USER, L"Software\\Classes", 0, KEY_READ | KEY_CREATE_SUB_KEY, &classes)) return 2;
    int result = 3, failed = 0;
    first = make(classes, name, 0);
    if (!first) goto done;
    for (int i = 0; i < 3; i++) {
        if (RegOpenKeyExW(classes, name, 0, KEY_ALL_ACCESS | views[i], &old[i])) goto done;
    }
    failed = drop(first);
    first = NULL;
    if (failed) goto done;
    fresh = make(classes, name, 0);
    if (!fresh) goto done;
    seen = make(fresh, L"Seen", 0);
    if (!seen) goto done;
    for (int i = 0; i < 3; i++) {
        printf("parent %d\n", i);
        for (int v = 0; v < 3; v++) {
            for (int slash = 0; slash < 2; slash++) {
                if (ask(old[i], v, slash, "old") || ask(fresh, v, slash, "fresh")) {
                    failed = 1;
                    goto done;
                }
            }
        }
    }
    result = 0;
done:
    for (int i = 0; i < 3; i++) if (old[i]) failed |= RegCloseKey(old[i]) != 0;
    failed |= drop(first);
    failed |= drop(seen);
    failed |= drop(fresh);
    failed |= RegCloseKey(classes) != 0;
    if (!failed && !result) result = cross(name);
    if (failed || result) printf("check %ls\n", name);
    return failed ? 4 : result;
}
