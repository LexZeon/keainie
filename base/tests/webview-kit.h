// SPDX-License-Identifier: LGPL-2.1-or-later
// webview-set.c、webview-site.c、webview-static.c 共用：一步一步等着做，答话一行一行打出来。
#include "common.h"
#include <shlwapi.h>
struct Obj { const void *v; };
#define V(t,o) ((const t##Table*)(o)->v)
#define SAY(...) do { printf(__VA_ARGS__); fflush(stdout); } while (0)
static HWND win;
static Obj *env;
static HRESULT WINAPI qi(Handler *h,REFIID i,void **o) { (void)i; *o=h; return S_OK; }
static ULONG WINAPI one(Handler *h) { (void)h; return 1; }
#define HANDLER(name,slot,fn) static const HandlerTable vt_##name={qi,one,one,{.slot=fn}}; static Handler name={&vt_##name}

// 宽字打成 UTF-8，一行里最多用三个。
static LPCSTR u(LPCWSTR s)
{
    static char pool[3][8192];
    static int at;
    char *p=pool[at++%3];
    if (!WideCharToMultiByte(CP_UTF8,0,s?s:L"(空)",-1,p,8192,NULL,NULL)) strcpy(p,"(太长)");
    return p;
}
static BOOL ready;
static HRESULT last;
static Obj *got;
static WCHAR text[70000];
static HRESULT WINAPI take_object(Handler *h,HRESULT hr,const void *o)
{
    (void)h; last=hr; got=(Obj*)o; ready=TRUE;
    if (got) V(Env,got)->AddRef(got);
    return S_OK;
}
static HRESULT WINAPI take_text(Handler *h,HRESULT hr,const void *s)
{
    (void)h; last=hr; ready=TRUE;
    lstrcpynW(text,s?s:L"(空)",70000);
    return S_OK;
}
static HRESULT WINAPI take_status(Handler *h,HRESULT hr) { (void)h; last=hr; ready=TRUE; return S_OK; }
HANDLER(object,complete,take_object);
HANDLER(string,complete,take_text);
HANDLER(status,preview,take_status);
static BOOL wait_for(BOOL *flag,DWORD ms)
{
    DWORD start=GetTickCount();
    MSG msg;
    while (!*flag && GetTickCount()-start<ms) {
        while (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) { TranslateMessage(&msg); DispatchMessageW(&msg); }
        if (!*flag) MsgWaitForMultipleObjects(0,NULL,FALSE,5,QS_ALLINPUT);
    }
    BOOL ok=*flag;
    *flag=FALSE;
    return ok;
}
// 环境选项。只有前四项，别的版本问不到，和用旧 SDK 编的程序一样。
static LPCWSTR option_args=L"",option_lang=L"",option_target=L"";
static HRESULT give_text(LPCWSTR s,LPWSTR *p)
{
    size_t n=(wcslen(s)+1)*2;
    if (!(*p=CoTaskMemAlloc(n))) return E_OUTOFMEMORY;
    memcpy(*p,s,n); return S_OK;
}
static HRESULT WINAPI opt_qi(Obj *o,REFIID i,void **p)
{
    if (IsEqualIID(i,&IID_IUnknown) || IsEqualIID(i,&id_OptionsArg_EnvironmentOptions)) { *p=o; return S_OK; }
    *p=NULL; return E_NOINTERFACE;
}
static ULONG WINAPI opt_one(Obj *o) { (void)o; return 1; }
static HRESULT WINAPI opt_args(Obj *o,LPWSTR *p) { (void)o; return give_text(option_args,p); }
static HRESULT WINAPI opt_lang(Obj *o,LPWSTR *p) { (void)o; return give_text(option_lang,p); }
static HRESULT WINAPI opt_target(Obj *o,LPWSTR *p) { (void)o; return give_text(option_target,p); }
static HRESULT WINAPI opt_sso(Obj *o,BOOL *p) { (void)o; *p=TRUE; return S_OK; }
static const OptionsArgTable vt_options={.QueryInterface=opt_qi,.AddRef=opt_one,.Release=opt_one,
    .get_AdditionalBrowserArguments=opt_args,.get_Language=opt_lang,.get_TargetCompatibleBrowserVersion=opt_target,
    .get_AllowSingleSignOnUsingOSPrimaryAccount=opt_sso};
static Obj options={&vt_options};
typedef HRESULT (WINAPI *Create)(LPCWSTR,LPCWSTR,Obj*,Handler*);
static Create start_kit(void)
{
    SetConsoleOutputCP(CP_UTF8);
    CoInitializeEx(NULL,COINIT_APARTMENTTHREADED);
    win=CreateWindowW(L"STATIC",L"",WS_OVERLAPPEDWINDOW|WS_VISIBLE,0,0,600,400,NULL,NULL,NULL,NULL);
    HMODULE dll=LoadLibraryW(L"C:\\probe\\WebView2Loader.dll");
    return (Create)(void*)GetProcAddress(dll,"CreateCoreWebView2EnvironmentWithOptions");
}
static Obj *make_env(Create create,Obj *opt)
{
    HRESULT hr=create(NULL,L"C:\\probe\\data",opt,&object);
    if (FAILED(hr)) { last=hr; return NULL; }
    return wait_for(&ready,15000) && SUCCEEDED(last)?got:NULL;
}
static Obj *make_view(Obj *opt,Obj **web)
{
    HRESULT hr=opt?V(Env,env)->CreateCoreWebView2ControllerWithOptions(env,win,opt,&object)
        :V(Env,env)->CreateCoreWebView2Controller(env,win,&object);
    if (FAILED(hr) || !wait_for(&ready,15000) || FAILED(last)) { SAY("控制器 %08lx %08lx\n",hr,last); return NULL; }
    Obj *ctl=got;
    V(Ctl,ctl)->get_CoreWebView2(ctl,web);
    V(Ctl,ctl)->put_Bounds(ctl,(RECT){0,0,500,300});
    return ctl;
}
// 等一次导航走完，记下错误页标记、是否成功、错误码和状态码。
static BOOL loaded,error_page,success;
static int web_error,http_status;
static HRESULT WINAPI on_load(Handler *h,Obj *w,Obj *e) { (void)h; (void)w; V(Load,e)->get_IsErrorPage(e,&error_page); return S_OK; }
static HRESULT WINAPI on_done(Handler *h,Obj *w,Obj *e)
{
    (void)h; (void)w;
    V(Done,e)->get_IsSuccess(e,&success); V(Done,e)->get_WebErrorStatus(e,&web_error);
    http_status=-1;
    V(Done,e)->get_HttpStatusCode(e,&http_status);
    loaded=TRUE; return S_OK;
}
HANDLER(loading,event,on_load);
HANDLER(done,event,on_done);
static void watch(Obj *web)
{
    Token t;
    V(Web,web)->add_ContentLoading(web,&loading,&t);
    V(Web,web)->add_NavigationCompleted(web,&done,&t);
}
static BOOL go(Obj *web,LPCWSTR uri)
{
    loaded=error_page=FALSE;
    return SUCCEEDED(V(Web,web)->Navigate(web,uri)) && wait_for(&loaded,20000);
}
static BOOL show(Obj *web,LPCWSTR html)
{
    loaded=error_page=FALSE;
    return SUCCEEDED(V(Web,web)->NavigateToString(web,html)) && wait_for(&loaded,20000);
}
static LPCWSTR eval(Obj *web,LPCWSTR script)
{
    HRESULT hr=V(Web,web)->ExecuteScript(web,script,&string);
    return SUCCEEDED(hr) && wait_for(&ready,20000)?text:L"(没有回答)";
}
