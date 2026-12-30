/* SPDX-License-Identifier: MIT
 * 自带 Khronos 装载器（旁边放一份 vulkan-1.dll）的程序怎么找到驱动：照装载器自己的步骤走一遍，不用带一份装载器进仓库。
 * 依据：Khronos Vulkan-Loader 的 docs/LoaderDriverInterface.md（Apache-2.0）「Driver Discovery on Windows」
 * 「Driver Manifest File Format」「Loader and Driver Interface Negotiation」：
 *   HKLM\SOFTWARE\Khronos\Vulkan\Drivers 下的 DWORD，名字是清单的完整路径，值 0 是启用；library_path 相对清单所在的夹。
 *   装进来先谈接口版本，再拿 vk_icdGetInstanceProcAddr 问扩展。窗口那两个扩展没有，程序就不肯开 Vulkan。
 * 真 Windows 的机器装了什么显卡驱动各不相同，这份答案是照文档写的，不是问来的：vkdriver.expected.txt */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { char name[256]; unsigned int version; } Extension;
typedef void *(WINAPI *Proc)(void *, const char *);
typedef int (WINAPI *Negotiate)(unsigned int *);
typedef int (WINAPI *List)(const char *, unsigned int *, Extension *);

static void driver(const char *manifest)
{
    static Extension e[256];
    char text[4096] = {0}, path[MAX_PATH], *at, *to;
    unsigned int version = 7, n = ARRAYSIZE(e), i, surface = 0, window = 0;
    DWORD size = 0;
    HANDLE f = CreateFileA(manifest, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    HMODULE m;
    Negotiate negotiate;
    Proc get;
    List list;
    int hr;
    printf("清单读得到 %d\n", f != INVALID_HANDLE_VALUE && ReadFile(f, text, sizeof(text) - 1, &size, NULL) && size);
    CloseHandle(f);
    if (!(at = strstr(text, "\"library_path\"")) || !(at = strchr(at + 14, '"'))) return;
    lstrcpynA(path, manifest, sizeof(path));
    to = strrchr(path, '\\') + 1;
    for (++at; *at && *at != '"' && to < path + sizeof(path) - 1; ++at)
    {
        if (*at == '\\' && at[1] == '\\') ++at;
        *to++ = *at;
    }
    *to = 0;
    m = LoadLibraryExA(path, NULL, LOAD_WITH_ALTERED_SEARCH_PATH);
    printf("驱动装得上 %d\n", m != NULL);
    if (!m) return;
    negotiate = (Negotiate)GetProcAddress(m, "vk_icdNegotiateLoaderICDInterfaceVersion");
    hr = negotiate ? negotiate(&version) : -99;
    printf("谈接口版本 %d 至少是 2 %d\n", hr, version >= 2);
    get = (Proc)GetProcAddress(m, "vk_icdGetInstanceProcAddr");
    list = get ? (List)get(NULL, "vkEnumerateInstanceExtensionProperties") : NULL;
    printf("问扩展 %d\n", list ? list(NULL, &n, e) : -99);
    for (i = 0; list && i < n; ++i)
    {
        surface |= !strcmp(e[i].name, "VK_KHR_surface");
        window |= !strcmp(e[i].name, "VK_KHR_win32_surface");
    }
    printf("VK_KHR_surface %u\nVK_KHR_win32_surface %u\n", surface, window);
}

int main(void)
{
    char name[MAX_PATH];
    DWORD i, size, type, value, bytes, found = 0;
    HKEY key;
    setvbuf(stdout, NULL, _IONBF, 0);
    printf("登记的键 %ld\n", RegOpenKeyExA(HKEY_LOCAL_MACHINE, "SOFTWARE\\Khronos\\Vulkan\\Drivers", 0, KEY_READ, &key));
    for (i = 0; ; ++i)
    {
        size = sizeof(name);
        bytes = sizeof(value);
        if (RegEnumValueA(key, i, name, &size, NULL, &type, (BYTE *)&value, &bytes)) break;
        if (type != REG_DWORD || value) continue;
        ++found;
        driver(name);
    }
    printf("启用的驱动 %lu\nEND\n", found);
    return 0;
}
