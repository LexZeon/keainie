// SPDX-License-Identifier: MIT
// 微软 appmodel.h 各查询的返回值和 RegLoadMUIStringA。普通未打包的桌面进程，只问长度。
// -ladvapi32
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

int main(void)
{
    typedef LONG (WINAPI *current_fn)(UINT32 *, WCHAR *);
    typedef LONG (WINAPI *process_fn)(HANDLE, UINT32 *, WCHAR *);
    typedef LONG (WINAPI *id_fn)(UINT32 *, BYTE *);
    typedef LONG (WINAPI *info_fn)(UINT32, UINT32 *, BYTE *, UINT32 *);
    static const char *const names[] = {
        "GetCurrentApplicationUserModelId", "GetCurrentPackageFamilyName",
        "GetCurrentPackageFullName", "GetCurrentPackagePath"
    };
    static const char *const by_process[] = {"GetPackageFamilyName", "GetPackageFullName"};
    HMODULE module = GetModuleHandleW(L"kernel32.dll");
    id_fn id = (id_fn)(void *)GetProcAddress(module, "GetCurrentPackageId");
    info_fn info = (info_fn)(void *)GetProcAddress(module, "GetCurrentPackageInfo");
    UINT32 n = 0, count = 0;
    for (unsigned i = 0; i < sizeof(names) / sizeof(names[0]); ++i)
    {
        current_fn f = (current_fn)(void *)GetProcAddress(module, names[i]);
        n = 0;
        printf("package/%s %d\n", names[i], f && f(&n, NULL) ==
               (i ? APPMODEL_ERROR_NO_PACKAGE : APPMODEL_ERROR_NO_APPLICATION));
    }
    for (unsigned i = 0; i < sizeof(by_process) / sizeof(by_process[0]); ++i)
    {
        process_fn f = (process_fn)(void *)GetProcAddress(module, by_process[i]);
        n = 0;
        printf("package/%s %d\n", by_process[i], f && f(GetCurrentProcess(), &n, NULL) ==
               APPMODEL_ERROR_NO_PACKAGE);
    }
    n = 0;
    printf("package/id %d\n", id && id(&n, NULL) == APPMODEL_ERROR_NO_PACKAGE);
    n = 0;
    printf("package/info %d\n", info && info(0, &n, NULL, &count) == APPMODEL_ERROR_NO_PACKAGE);
    char value[80];
    printf("mui/ansi %d\n", RegLoadMUIStringA(HKEY_CURRENT_USER, "StubProbe", value, sizeof(value),
           NULL, 0, NULL) == ERROR_CALL_NOT_IMPLEMENTED);
    return 0;
}
