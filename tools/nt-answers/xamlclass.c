// SPDX-License-Identifier: MIT
// 文档「RoGetActivationFactory」「DurationHelper」：只取工厂，不建界面。用 ColorHelper 对照。
// x86_64-w64-mingw32-gcc -O1 -static xamlclass.c -o xamlclass.exe -lruntimeobject -luuid
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <roapi.h>
#include <winstring.h>
#include <stdio.h>

static void ask(const char *name, const WCHAR *class_name) {
    HSTRING s = NULL;
    IActivationFactory *factory = NULL;
    HRESULT hr = WindowsCreateString(class_name, (UINT32)wcslen(class_name), &s);
    if (SUCCEEDED(hr)) hr = RoGetActivationFactory(s, &IID_IActivationFactory, (void **)&factory);
    printf("答 WinRT/%s\t%08lx %d\n", name, hr, factory != NULL);
    if (factory) IActivationFactory_Release(factory);
    WindowsDeleteString(s);
}
int main(void) {
    HRESULT hr = RoInitialize(RO_INIT_SINGLETHREADED);
    printf("答 WinRT/初始化\t%08lx\n", hr);
    if (SUCCEEDED(hr)) {
        ask("ColorHelper", L"Windows.UI.ColorHelper");
        ask("DurationHelper", L"Windows.UI.Xaml.DurationHelper");
        RoUninitialize();
    }
    puts("END");
}
