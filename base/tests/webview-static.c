// SPDX-License-Identifier: LGPL-2.1-or-later
// 加载器静态链在程序里的软件（Tauri、Wails）怎么找、怎么开网页控件（ADR 0403）。旁边没有 WebView2Loader.dll 可换。
// 步骤照开源的 go-webview2（MIT，webviewloader 的 find_dll_installed.go、find_dll.go、env_create.go）。
#include "webview-kit.h"

#define ID L"{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
typedef HRESULT (WINAPI *Internal)(BOOL,int,LPCWSTR,Obj*,Handler*);
typedef HRESULT (WINAPI *Unload)(void);
static BOOL find(HKEY root,LPCSTR name,LPWSTR folder)
{
    HKEY key;
    DWORD n=MAX_PATH*2,kind=0;
    LSTATUS r=RegOpenKeyExW(root,L"Software\\Microsoft\\EdgeUpdate\\ClientState\\" ID,0,KEY_READ|KEY_WOW64_32KEY,&key);
    if (!r) { r=RegQueryValueExW(key,L"EBWebView",NULL,&kind,(BYTE*)folder,&n); RegCloseKey(key); }
    SAY("%s %ld 种类 %lu %s\n",name,r,kind,r?"":u(folder));
    return !r;
}
int wmain(void)
{
    static const LPCWSTR arch=sizeof(void*)==8?L"x64":L"x86";
    WCHAR folder[MAX_PATH],path[MAX_PATH],real[MAX_PATH]={0};
    start_kit(); // 只为开窗口
    HMODULE beside=GetModuleHandleW(L"C:\\probe\\WebView2Loader.dll");
    if (beside) FreeLibrary(beside);
    SAY("加载器还在 %d\n",GetModuleHandleW(L"webview2loader.dll")!=NULL);
    if (!find(HKEY_LOCAL_MACHINE,"HKLM",folder) && !find(HKEY_CURRENT_USER,"HKCU",folder)) return 1;
    // 路径的最后一段就是版本号，低于 86.0.616.0 的不要。
    int v[4]={0};
    LPCWSTR tail=wcsrchr(folder,L'\\');
    int parts=tail?swscanf(tail+1,L"%d.%d.%d.%d",v,v+1,v+2,v+3):0;
    SAY("版本 %d 段，够新 %d\n",parts,v[0]>86);
    swprintf(path,MAX_PATH,L"%ls\\EBWebView\\%ls\\EmbeddedBrowserWebView.dll",folder,arch);
    SAY("有 dll %d\n",GetFileAttributesW(path)!=INVALID_FILE_ATTRIBUTES);
    DWORD zero,size=GetFileVersionInfoSizeW(path,&zero);
    BYTE *info=calloc(1,size+1);
    LPWSTR product=NULL;
    UINT n;
    BOOL has=size && GetFileVersionInfoW(path,0,size,info) && VerQueryValueW(info,L"\\StringFileInfo\\040904B0\\ProductVersion",(void**)&product,&n);
    SAY("版本资源 %d %d\n",has,has && !wcscmp(product,tail+1));
    WIN32_FIND_DATAW data;
    HANDLE list=FindFirstFileW(path,&data);
    SAY("列出来叫 %s\n",list==INVALID_HANDLE_VALUE?"(没有)":u(data.cFileName));
    HMODULE dll=LoadLibraryW(path);
    GetModuleFileNameW(dll,real,MAX_PATH);
    SAY("装上 %d %d\n",dll!=NULL,!_wcsicmp(real,path));
    Internal create=(Internal)(void*)GetProcAddress(dll,"CreateWebViewEnvironmentWithOptionsInternal");
    Unload unload=(Unload)(void*)GetProcAddress(dll,"DllCanUnloadNow");
    if (!create || !unload) { SAY("入口 %d %d\n",create!=NULL,unload!=NULL); return 1; }
    option_args=L"--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";
    SAY("没有处理器 %08lx\n",create(TRUE,0,L"C:\\probe\\data",&options,NULL));
    HRESULT hr=create(TRUE,0,L"C:\\probe\\data",&options,&object);
    SAY("建环境 %08lx 能卸 %08lx\n",hr,unload());
    if (FAILED(hr) || !wait_for(&ready,15000) || FAILED(last)) { SAY("环境 %08lx\n",last); return 1; }
    env=got;
    LPWSTR text=NULL;
    V(Env,env)->get_BrowserVersionString(env,&text);
    SAY("环境的版本 %d\n",text && !wcscmp(text,tail+1));
    Obj *web,*ctl=make_view(NULL,&web);
    if (!ctl) return 1;
    watch(web);
    BOOL end=show(web,L"<title>开了</title>");
    SAY("开页 %d %d %s\n",end,success,u(eval(web,L"document.title")));
    V(Ctl,ctl)->Close(ctl);
    SAY("END\n");
    ExitProcess(0);
}
