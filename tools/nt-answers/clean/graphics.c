// SPDX-License-Identifier: MIT
// 据微软 LoadLibraryExW、GetProcAddress。只问系统目录，不创建设备，不执行查到的入口。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

static void probe(unsigned i, const WCHAR *dll, const char *name, const char *changed)
{
    HMODULE h = LoadLibraryExW(dll, NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    DWORD e = h ? 0 : GetLastError();
    printf("module %u %d %lu\n", i, !!h, e);
    if (!h) return;
    const char *names[] = {name, changed, "B126MissingExport"};
    for (unsigned j = 0; j < 3; ++j) {
        SetLastError(777);
        FARPROC p = GetProcAddress(h, names[j]);
        e = p ? 0 : GetLastError();
        printf("export %u %s %d %lu\n", i, names[j], !!p, e);
    }
    FreeLibrary(h);
}

int main(void)
{
    probe(0, L"opengl32.dll", "glGetString", "glgetstring");
    probe(1, L"vulkan-1.dll", "vkGetInstanceProcAddr", "vkgetinstanceprocaddr");
    probe(2, L"mscoree.dll", "CorBindToRuntimeEx", "corbindtoruntimeex");
    probe(3, L"mshtml.dll", "DllGetClassObject", "dllgetclassobject");
    probe(4, L"ntdll.dll", "NtClose", "ntclose");
    return 0;
}
