// SPDX-License-Identifier: LGPL-2.1-or-later
// ADR 0403。把 WebView2 加载器静态链进自己的程序（Tauri、Wails、不少 C++ 软件）不装 WebView2Loader.dll，
// 它读 EdgeUpdate\ClientState 里运行时的文件夹，装那里的 EBWebView\<位数>\EmbeddedBrowserWebView.dll，调这一个入口。
// 名字和参数照开源的 go-webview2（MIT，webviewloader/env_create.go）。实现还是我们自己的 webview2loader.dll。
#define WIN32_LEAN_AND_MEAN // 不要 combaseapi.h 里没带导出的 DllCanUnloadNow
#include <windows.h>

typedef HRESULT (WINAPI *Create)(LPCWSTR,LPCWSTR,void*,void*);
__declspec(dllexport) HRESULT WINAPI CreateWebViewEnvironmentWithOptionsInternal(BOOL running,int kind,LPCWSTR data,
    void *options,void *handler)
{
    (void)running; (void)kind; // 要不要和已经开着的浏览器共用、装的还是随带的：我们只有一份，都一样
    HMODULE dll=LoadLibraryW(L"webview2loader.dll");
    Create create=dll?(Create)(void*)GetProcAddress(dll,"CreateCoreWebView2EnvironmentWithOptions"):NULL;
    return create?create(NULL,data,options,handler):HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND);
}
// 加载器建完环境会问能不能卸。对象都还活着，不能。
__declspec(dllexport) HRESULT WINAPI DllCanUnloadNow(void) { return S_FALSE; }
BOOL WINAPI DllMain(HINSTANCE self,DWORD why,void *reserved)
{
    (void)reserved;
    if (why==DLL_PROCESS_ATTACH) DisableThreadLibraryCalls(self);
    return TRUE;
}
