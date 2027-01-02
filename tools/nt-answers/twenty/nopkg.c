// SPDX-License-Identifier: MIT
/* 库：-lole32 -lruntimeobject
 * 没打包的程序问「我是哪个应用包」：Package、AppInfo、ApplicationData、StartupTask 一类的静态面各答什么
 * （文档「Windows.ApplicationModel.Package.Current」「GetCurrentPackageFullName」的 APPMODEL_ERROR_NO_PACKAGE）。 */
#define COBJMACROS
#include <initguid.h>
#include <windows.h>
#include <stdio.h>
#include <roapi.h>
#include <winstring.h>
#include <inspectable.h>
typedef HRESULT (WINAPI *Get)(void *, void **);
static void ask(const WCHAR *name, const GUID *iid, int slot, const char *what)
{
    HSTRING s; void *f = NULL, *out = (void *)(ULONG_PTR)0x1234; HRESULT hr;
    WindowsCreateString(name, lstrlenW(name), &s);
    hr = RoGetActivationFactory(s, iid, &f); WindowsDeleteString(s);
    printf("%s 工厂 %08lx", what, hr);
    if (f) { hr = ((Get **)f)[0][slot](f, &out); printf(" 得 %08lx 给 %s", hr, out == (void *)(ULONG_PTR)0x1234 ? "没动" : out ? "有" : "空"); }
    printf("\n"); fflush(stdout);
}
int main(void)
{
    static const GUID package = {0x4e534bdf,0x2960,0x4878,{0x97,0xa4,0x96,0x24,0xde,0xb7,0x2f,0x2d}},
        info = {0xcf1f782a,0xe48b,0x4f0c,{0x9b,0x0b,0x79,0xc3,0xf8,0x95,0x7d,0xd7}},
        data = {0x5612147b,0xe843,0x45e3,{0x94,0xd8,0x06,0x16,0x9e,0x3c,0x8e,0x17}};
    WCHAR b[300]; UINT32 n; LONG e; HMODULE k = GetModuleHandleW(L"kernelbase.dll");
    static const char *names[] = { "GetCurrentPackageFullName", "GetCurrentPackageFamilyName", "GetCurrentPackagePath", "GetCurrentApplicationUserModelId" };
    static const char *ids[] = { "GetCurrentPackageId" };
    int i;
    RoInitialize(RO_INIT_MULTITHREADED);
    ask(L"Windows.ApplicationModel.Package", &package, 6, "Package.Current");
    ask(L"Windows.ApplicationModel.AppInfo", &info, 6, "AppInfo.Current");
    ask(L"Windows.Storage.ApplicationData", &data, 6, "ApplicationData.Current");
    for (i = 0; i < 4; i++) {
        LONG (WINAPI *p)(UINT32 *, WCHAR *) = (void *)GetProcAddress(k, names[i]);
        if (!p) { printf("%s 没有\n", names[i]); continue; }
        n = 300; b[0] = '#'; e = p(&n, b); printf("%s %ld 长 %u 首字 %x\n", names[i], e, n, b[0]);
        n = 0; e = p(&n, NULL); printf("%s 空 %ld 长 %u\n", names[i], e, n);
    }
    for (i = 0; i < 1; i++) {
        LONG (WINAPI *p)(UINT32 *, BYTE *) = (void *)GetProcAddress(k, ids[i]);
        if (!p) { printf("%s 没有\n", ids[i]); continue; }
        n = 300; e = p(&n, (BYTE *)b); printf("%s %ld 长 %u\n", ids[i], e, n);
    }
    { LONG (WINAPI *p)(UINT32, UINT32 *, BYTE *, UINT32 *) = (void *)GetProcAddress(k, "GetCurrentPackageInfo"); UINT32 c = 77;
      if (p) { n = 300; e = p(0x10, &n, (BYTE *)b, &c); printf("GetCurrentPackageInfo %ld 长 %u 个 %u\n", e, n, c); } }
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
