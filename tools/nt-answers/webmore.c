/* SPDX-License-Identifier: MIT
 * 微软 WebView2 Win32 SDK 的 Environment2、HttpRequestHeaders、WebResourceResponse。
 * 在真 Windows 的临时目录运行。只建环境和内存对象，不建控制器、不导航、不读用户配置。
 * 编译时由测试机提供 BSD 许可的 WebView2.h、同位数的 WebView2Loader.dll.lib 和 DLL。 */
#define COBJMACROS
#include <windows.h>
#include <stdio.h>
#include <WebView2.h>

typedef ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler Created;
static int finished;
static HRESULT WINAPI query(Created *self, REFIID iid, void **out)
{
    *out=NULL;
    if (!IsEqualIID(iid,&IID_IUnknown) &&
        !IsEqualIID(iid,&IID_ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler)) return E_NOINTERFACE;
    *out=self;
    self->lpVtbl->AddRef(self);
    return S_OK;
}
static ULONG WINAPI retain(Created *self) { (void)self; return 2; }
static ULONG WINAPI drop(Created *self) { (void)self; return 1; }
#define RESULT(label,call) printf(label " %08lx\n",(DWORD)(call))
static HRESULT WINAPI created(Created *self,HRESULT status,ICoreWebView2Environment *env)
{
    ICoreWebView2Environment2 *v2=NULL;
    ICoreWebView2WebResourceRequest *req=NULL;
    ICoreWebView2WebResourceResponse *reply=NULL;
    ICoreWebView2HttpRequestHeaders *headers=NULL;
    ICoreWebView2HttpResponseHeaders *fields=NULL;
    ICoreWebView2HttpHeadersCollectionIterator *it=NULL;
    LPWSTR value=NULL;
    BOOL current=FALSE;
    (void)self;
    RESULT("created",status);
    if (!env) goto done;
    RESULT("environment2",env->lpVtbl->QueryInterface(env,&IID_ICoreWebView2Environment2,(void**)&v2));
    if (!v2) goto done;
    RESULT("request",v2->lpVtbl->CreateWebResourceRequest(v2,L"https://example.invalid/",L"GET",NULL,
        L"X-Count: one\r\n",&req));
    if (req) RESULT("headers",req->lpVtbl->get_Headers(req,&headers));
    if (headers) {
        RESULT("absent",headers->lpVtbl->GetHeader(headers,L"X-Missing",&value));
        printf("absent null %d\n",value==NULL);
        CoTaskMemFree(value); value=NULL;
        RESULT("iterator",headers->lpVtbl->GetHeaders(headers,L"x-count",&it));
        RESULT("remove",headers->lpVtbl->RemoveHeader(headers,L"X-Count"));
        if (it) {
            RESULT("after remove",it->lpVtbl->get_HasCurrentHeader(it,&current));
            printf("current %d\n",current);
            it->lpVtbl->Release(it);
        }
        headers->lpVtbl->Release(headers);
    }
    RESULT("response",env->lpVtbl->CreateWebResourceResponse(env,NULL,200,L"OK",
        L"X-Count: one\r\nX-Count: two\r\n",&reply));
    if (reply) RESULT("fields",reply->lpVtbl->get_Headers(reply,&fields));
    if (fields) {
        RESULT("duplicate",fields->lpVtbl->GetHeader(fields,L"x-count",&value));
        printf("value [%ls]\n",value?value:L"(null)");
        CoTaskMemFree(value);
        fields->lpVtbl->Release(fields);
    }
    if (reply) reply->lpVtbl->Release(reply);
    if (req) req->lpVtbl->Release(req);
    v2->lpVtbl->Release(v2);
done:
    finished=1;
    return S_OK;
}
int main(void)
{
    static ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandlerVtbl table={query,retain,drop,created};
    static Created handler={&table};
    if (FAILED(CoInitializeEx(NULL,COINIT_APARTMENTTHREADED))) return 1;
    HRESULT hr=CreateCoreWebView2EnvironmentWithOptions(NULL,L".\\webmore-profile",NULL,&handler);
    RESULT("create",hr);
    ULONGLONG until=GetTickCount64()+30000;
    while (SUCCEEDED(hr) && !finished && GetTickCount64()<until) {
        MSG msg;
        if (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) { TranslateMessage(&msg); DispatchMessageW(&msg); }
        else Sleep(5);
    }
    CoUninitialize();
    return !finished;
}
