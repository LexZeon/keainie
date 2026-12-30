// SPDX-License-Identifier: MIT
// 微软「Installer Object」「IPropertyStore」「System.AppUserModel.ID」「IAppxFactory」。
// 只问进程内的接口。快捷方式只在内存里，Appx 只问到工厂，不用真的安装包。
// gcc -O1 -static installcom.c -lole32 -loleaut32 -luuid
#define COBJMACROS
#define UNICODE
#include <windows.h>
#include <shobjidl.h>
#include <stdio.h>
#include <initguid.h>
#include <propkey.h>
#if __has_include(<appxpackaging.h>)
#include <appxpackaging.h>
#define ASK_APPX
#endif

static HRESULT installer(void)
{
    CLSID cls;
    IDispatch *obj;
    HRESULT hr = CLSIDFromProgID(L"WindowsInstaller.Installer", &cls);
    if (FAILED(hr)) return hr;
    hr = CoCreateInstance(&cls, NULL, CLSCTX_INPROC_SERVER, &IID_IDispatch, (void **)&obj);
    if (FAILED(hr)) return hr;
    OLECHAR *name = L"Version";
    DISPID id;
    hr = IDispatch_GetIDsOfNames(obj, &IID_NULL, &name, 1, LOCALE_USER_DEFAULT, &id);
    if (SUCCEEDED(hr)) {
        DISPPARAMS args = {0};
        VARIANT value;
        VariantInit(&value);
        hr = IDispatch_Invoke(obj, id, &IID_NULL, LOCALE_USER_DEFAULT, DISPATCH_PROPERTYGET,
                              &args, &value, NULL, NULL);
        if (SUCCEEDED(hr) && (V_VT(&value) != VT_BSTR || !SysStringLen(V_BSTR(&value)))) hr = E_UNEXPECTED;
        VariantClear(&value);
    }
    IDispatch_Release(obj);
    return hr;
}

static HRESULT shortcut(void)
{
    IShellLinkW *link;
    HRESULT hr = CoCreateInstance(&CLSID_ShellLink, NULL, CLSCTX_INPROC_SERVER, &IID_IShellLinkW, (void **)&link);
    if (FAILED(hr)) return hr;
    IPropertyStore *store;
    hr = IShellLinkW_QueryInterface(link, &IID_IPropertyStore, (void **)&store);
    IShellLinkW_Release(link);
    if (FAILED(hr)) return hr;
    PROPVARIANT value = {0}, got = {0};
    value.vt = VT_LPWSTR;
    value.pwszVal = L"NieNie.Demo.Installs";
    hr = IPropertyStore_SetValue(store, &PKEY_AppUserModel_ID, &value);
    printf("SetValue=%08lx", hr);
    if (SUCCEEDED(hr)) {
        hr = IPropertyStore_Commit(store);
        printf(" Commit=%08lx", hr);
    }
    if (SUCCEEDED(hr)) {
        hr = IPropertyStore_GetValue(store, &PKEY_AppUserModel_ID, &got);
        printf(" GetValue=%08lx same=%d", hr, SUCCEEDED(hr) && got.vt == VT_LPWSTR &&
               got.pwszVal && !wcscmp(value.pwszVal, got.pwszVal));
    }
    PropVariantClear(&got);
    IPropertyStore_Release(store);
    return hr;
}

int main(void)
{
    HRESULT hr = CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    if (FAILED(hr)) { printf("CoInitializeEx=%08lx\n", hr); return 1; }
    printf("Installer.Version=%08lx\n", installer());
    hr = shortcut();
    printf(" ShellLink=%08lx\n", hr);
#ifdef ASK_APPX
    IAppxFactory *factory;
    hr = CoCreateInstance(&CLSID_AppxFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IAppxFactory, (void **)&factory);
    printf("AppxFactory=%08lx\n", hr);
    if (SUCCEEDED(hr)) IAppxFactory_Release(factory);
#else
    puts("AppxFactory=skip (appxpackaging.h)");
#endif
    CoUninitialize();
    return 0;
}
