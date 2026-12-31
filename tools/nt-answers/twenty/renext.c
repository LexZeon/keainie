/* SPDX-License-Identifier: LGPL-2.1-or-later */
/* 换后缀、加后缀、去后缀：名字里有两个点的、放不下的、新后缀不合规矩的。
 * 出处：微软文档 PathCchRenameExtension、PathCchAddExtension、PathCchRemoveExtension、PathRenameExtensionW。 */
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef HRESULT (WINAPI *change)(WCHAR *, size_t, const WCHAR *);
typedef HRESULT (WINAPI *drop)(WCHAR *, size_t);
typedef BOOL (WINAPI *old_change)(WCHAR *, const WCHAR *);

static const WCHAR *const names[] = {
    L"DevWinUI.Gallery.exe", L"a.b.c.d", L"plain", L"", L"C:\\dir.old\\plain", L"C:\\dir.old\\a.b.txt",
    L"trailing.", L"two..", L".hidden", L"a b.t x", L"C:\\a.b\\", L"C:\\", L"\\\\?\\C:\\x.y.z", L"dir/a.b.c", L"a.b c",
};
static const WCHAR *const extensions[] = { L"pri", L".pri", L"", L".", L"p.q", L"p q", L"p\\q", L" x", L".p/q" };

int main(void)
{
    HMODULE base = GetModuleHandleA("kernelbase.dll"), light = LoadLibraryA("shlwapi.dll");
    change rename = (change)(void *)GetProcAddress(base, "PathCchRenameExtension");
    change add = (change)(void *)GetProcAddress(base, "PathCchAddExtension");
    drop remove_it = (drop)(void *)GetProcAddress(base, "PathCchRemoveExtension");
    old_change old = (old_change)(void *)GetProcAddress(light, "PathRenameExtensionW");
    old_change old_add = (old_change)(void *)GetProcAddress(light, "PathAddExtensionW");
    WCHAR buffer[400];
    unsigned i, k;

    for (i = 0; i < ARRAYSIZE(names); i++)
    {
        HRESULT hr;
        wcscpy(buffer, names[i]);
        hr = remove_it(buffer, 260);
        printf("remove \"%ls\" %08lx \"%ls\"\n", names[i], (unsigned long)hr, buffer);
        for (k = 0; k < ARRAYSIZE(extensions); k++)
        {
            BOOL ok;
            wcscpy(buffer, names[i]);
            hr = rename(buffer, 260, extensions[k]);
            printf("rename \"%ls\" to \"%ls\" %08lx \"%ls\"\n", names[i], extensions[k], (unsigned long)hr, buffer);
            wcscpy(buffer, names[i]);
            hr = add(buffer, 260, extensions[k]);
            printf("  add %08lx \"%ls\"\n", (unsigned long)hr, buffer);
            wcscpy(buffer, names[i]);
            ok = old(buffer, extensions[k]);
            printf("  old rename %d \"%ls\"\n", ok, buffer);
            wcscpy(buffer, names[i]);
            ok = old_add(buffer, extensions[k]);
            printf("  old add %d \"%ls\"\n", ok, buffer);
        }
    }
    /* 放得下多少才肯换：a.b.c 换成 a.b.long 是 8 个字加结尾的 0 */
    for (i = 0; i < 12; i++)
    {
        HRESULT hr;
        wcscpy(buffer, L"a.b.c");
        hr = rename(buffer, i, L"long");
        printf("room %u rename %08lx \"%ls\"", i, (unsigned long)hr, buffer);
        wcscpy(buffer, L"abc");
        hr = add(buffer, i, L"long");
        printf(" add %08lx \"%ls\"", (unsigned long)hr, buffer);
        wcscpy(buffer, L"a.b.c");
        hr = remove_it(buffer, i);
        printf(" remove %08lx \"%ls\"\n", (unsigned long)hr, buffer);
    }
    printf("no path %08lx, no extension %08lx, huge %08lx\n", (unsigned long)rename(NULL, 260, L"x"),
           (unsigned long)(wcscpy(buffer, L"a.b"), rename(buffer, 260, NULL)), (unsigned long)rename(buffer, 0x8001, L"x"));
    return 0;
}
