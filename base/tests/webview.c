// SPDX-License-Identifier: LGPL-2.1-or-later
// ADR 0351。只调用公开导出和 SDK 的 COM 槽。所有窗口都不显示，所有地址只在本机。
#include "../dlls/webview/common.h"
struct Obj { const void *v; };
#define V(t,o) ((const t##Table *)(o)->v)
#define CALL(t,o,m,...) V(t,o)->m(o,##__VA_ARGS__)
// 每个表达式只算一次。把失败时的值和导航位置一起留下。
static void failed(int line,const char *what);
#define FAIL(...) do { fprintf(stderr,__VA_ARGS__); failed(__LINE__,__func__); } while (0)
#define REQUIRE(x) do { if (!(x)) FAIL("%s = 0, lastError=%lu",#x,GetLastError()); } while (0)
#define EQ(x,y) do { long long a_=(x),b_=(y); if (a_!=b_) FAIL("%s = %lld, expected %lld",#x,a_,b_); } while (0)
#define PTR_EQ(x,y) do { const void *a_=(x),*b_=(y); if (a_!=b_) FAIL("%s = %p, expected %p",#x,a_,b_); } while (0)
#define TEXT_EQ(x,y) do { LPCWSTR a_=(x),b_=(y); if (!a_ || wcscmp(a_,b_)) \
    FAIL("%s = [%ls], expected [%ls]",#x,a_?a_:L"(null)",b_); } while (0)
#define HR_EQ(x,y) do { HRESULT a_=(x),b_=(y); if (a_!=b_) FAIL("%s = %08lx, expected %08lx",#x,a_,b_); } while (0)
#define OK(x) HR_EQ(x,S_OK)
#define BAD(x) do { HRESULT a_=(x); if (SUCCEEDED(a_)) FAIL("%s = %08lx, expected failure",#x,a_); } while (0)
typedef HRESULT (WINAPI *Create)(Handler*);
typedef HRESULT (WINAPI *Options)(LPCWSTR,LPCWSTR,Obj*,Handler*);
typedef HRESULT (WINAPI *Version)(LPCWSTR,LPWSTR*);
typedef HRESULT (WINAPI *Compare)(LPCWSTR,LPCWSTR,int*);

static DWORD thread;
static Obj *env,*ctl,*web;
static int refs,phase,cancel,completed,echoed,loaded,history,sources,requests,zoomed;
static UINT64 navigation;
static WCHAR script[64];
static int hosts,hostrefs,reply,extras,doms,focus,full,previews,titles;
static Handler title,dom,got,lost,move,fullscreen,captured;
static int fake,updated;
static LPWSTR lastTitle;
static UINT64 loading,ready,sourceId,historyId;
static void failed(int line,const char *what)
{
    fprintf(stderr," at %s:%d phase=%d nav=%llu loading=%llu ready=%llu completed=%d history=%d "
            "dom=%d titles=%d last=[%ls] sources=%d requests=%d refs=%d\n",
            what,line,phase,navigation,loading,ready,completed,history,doms,titles,
            lastTitle?lastTitle:L"(none)",sources,requests,refs);
    exit(2);
}
// SDK EnvironmentOptions 的四个读槽。字符串按约定交给加载器释放。
static LPCWSTR language,arguments;
static HRESULT option_string(LPCWSTR value,LPWSTR *out)
{
    *out=CoTaskMemAlloc((wcslen(value)+1)*sizeof(WCHAR));
    if (!*out) return E_OUTOFMEMORY;
    wcscpy(*out,value); return S_OK;
}
static HRESULT WINAPI lang(Obj *o,LPWSTR *p) { (void)o; return option_string(language,p); }
static HRESULT WINAPI args(Obj *o,LPWSTR *p) { (void)o; return option_string(arguments,p); }
static HRESULT WINAPI target(Obj *o,LPWSTR *p) { (void)o; return option_string(L"128.0.2739.42",p); }
static HRESULT WINAPI sso(Obj *o,BOOL *p) { (void)o; *p=FALSE; return S_OK; }
static const OptionsArgTable opts={.get_Language=lang,.get_AdditionalBrowserArguments=args,
    .get_TargetCompatibleBrowserVersion=target,.get_AllowSingleSignOnUsingOSPrimaryAccount=sso};
static Handler dialog,cert,processFailed;
static Obj *popupArgs,*permissionWait,*downloadWait,*dialogWait;
static int dialogs,invalid,errors;
static Handler key,permission,download,popup,closing;
static Handler made,started,done,load,historyChanged,changed,message,resource,zoom;
static ULONG WINAPI add(Handler *h) { (void)h; return ++refs; }
static ULONG WINAPI drop(Handler *h) { (void)h; return --refs; }
static HRESULT WINAPI qi(Handler *h,REFIID id,void **out)
{
    (void)id; *out=h; add(h); return S_OK;
}
// Automation「IDispatch::Invoke」。网页给字符串、数；宿主核对倒序收到的 VARIANT。
static ULONG WINAPI host_add(IDispatch *d) { (void)d; return ++hostrefs; }
static ULONG WINAPI host_drop(IDispatch *d) { (void)d; return --hostrefs; }
static HRESULT WINAPI host_qi(IDispatch *d,REFIID iid,void **p)
{
    if (!IsEqualIID(iid,&IID_IDispatch) && !IsEqualIID(iid,&IID_IUnknown)) return E_NOINTERFACE;
    *p=d; host_add(d); return S_OK;
}
static HRESULT WINAPI names(IDispatch *d,REFIID iid,LPOLESTR *name,UINT count,LCID lc,DISPID *id)
{
    (void)d; (void)iid; (void)lc;
    EQ(count,1); TEXT_EQ(*name,L"run"); *id=7; return S_OK;
}
static HRESULT WINAPI invoke(IDispatch *d,DISPID id,REFIID iid,LCID lc,WORD how,DISPPARAMS *dp,
                             VARIANT *out,EXCEPINFO *error,UINT *bad)
{
    (void)d; (void)iid; (void)lc; (void)error; (void)bad;
    EQ(GetCurrentThreadId(),thread); EQ(id,7); EQ(how,DISPATCH_METHOD); EQ(dp->cArgs,2);
    VARIANT *args=dp->rgvarg;
    EQ(V_VT(args),VT_R8); if (V_R8(args)!=7) FAIL("arg=%g",V_R8(args));
    EQ(V_VT(args+1),VT_BSTR); TEXT_EQ(V_BSTR(args+1),L"hi");
    V_VT(out)=VT_BSTR; V_BSTR(out)=SysAllocString(L"host-ok");
    hosts++; return S_OK;
}
static IDispatchVtbl dispatch={.QueryInterface=host_qi,.AddRef=host_add,.Release=host_drop,
                               .GetIDsOfNames=names,.Invoke=invoke};
static IDispatch host={&dispatch};
static HRESULT WINAPI complete(Handler *h,HRESULT hr,const void *result)
{
    PTR_EQ(h,&made); EQ(GetCurrentThreadId(),thread);
    OK(hr);
    REQUIRE(result);
    if (phase==0) { env=(Obj*)result; CALL(Env,env,AddRef); }
    else if (phase==1) { ctl=(Obj*)result; CALL(Ctl,ctl,AddRef); }
    else if (phase==2) { if (wcslen(result)>=64) FAIL("script length=%zu",wcslen(result)); wcscpy(script,result); }
    else if (phase==3) { TEXT_EQ(result,L"42"); }
    else if (phase==4 || phase==5) {
        Obj *list=(Obj*)result,*item=NULL;
        UINT32 count=0; LPWSTR value=NULL;
        OK(CALL(List,list,get_Count,&count)); EQ(count,1);
        OK(CALL(List,list,GetValueAtIndex,0,&item));
        OK(CALL(Cookie,item,get_Value,&value)); TEXT_EQ(value,L"value");
        CoTaskMemFree(value);
        BOOL session=FALSE;
        OK(CALL(Cookie,item,get_IsSession,&session)); EQ(session,TRUE);
        CALL(Cookie,item,Release);
    } else if (phase==6 || phase==7) {
        UINT32 count;
        OK(CALL(List,((Obj*)result),get_Count,&count)); EQ(count,0);
    } else FAIL("unexpected callback %p",h);
    phase++;
    return S_OK;
}
// SDK WebResourceRequested、WebResourceResponseReceived，替身只核传输，不装网页。
static Handler menu,receipt,readbackBody,stateChanged,pdf,progress,draftProgress,finished;
static Obj *menuWait,*popupWait,*resourceWait,*saved;
static int menus,receipts,contents,saves,prints;
static IStream *binary(void)
{
    IStream *s=NULL;
    OK(CreateStreamOnHGlobal(NULL,TRUE,&s));
    ULONG wrote;
    OK(IStream_Write(s,"a\0b",3,&wrote)); EQ(wrote,3);
    LARGE_INTEGER zero={0};
    OK(IStream_Seek(s,zero,STREAM_SEEK_SET,NULL));
    return s;
}
static void read_binary(IStream *s)
{
    char bytes[3]; ULONG n=0;
    OK(IStream_Read(s,bytes,3,&n)); EQ(n,3); EQ(memcmp(bytes,"a\0b",3),0);
}
static HRESULT WINAPI body_done(Handler *h,HRESULT hr,const void *value)
{
    PTR_EQ(h,&readbackBody); OK(hr); EQ(thread,GetCurrentThreadId());
    read_binary((IStream*)value); contents++; return S_OK;
}
static HRESULT WINAPI printed(Handler *h,HRESULT hr,BOOL success)
{
    PTR_EQ(h,&pdf); EQ(thread,GetCurrentThreadId());
    if (prints==5) printf("fake pdf swapped success=%d failed=%d\n",success,FAILED(hr));
    if (prints<2) { OK(hr); REQUIRE(success); }
    else { BAD(hr); REQUIRE(!success); }
    prints++; return S_OK;
}
static const HandlerTable bodyTable={qi,add,drop,{.complete=body_done}};
static const HandlerTable pdfTable={qi,add,drop,{.printed=printed}};
static void intercept(Obj *e,Obj *req)
{
    Obj *headers=NULL,*r=NULL,*again=NULL;
    IStream *stream=NULL;
    OK(CALL(Request,req,get_Content,&stream)); REQUIRE(stream); read_binary(stream); IStream_Release(stream);
    OK(CALL(Request,req,get_Headers,&headers));
    LPWSTR text=NULL;
    OK(CALL(Headers,headers,GetHeader,L"x-probe",&text)); TEXT_EQ(text,L"one"); CoTaskMemFree(text);
    OK(CALL(Headers,headers,GetHeader,L"x-start",&text)); TEXT_EQ(text,L"two"); CoTaskMemFree(text);
    CALL(Headers,headers,Release);
    OK(CALL(Resource,e,get_Response,&r)); PTR_EQ(r,NULL);
    stream=binary();
    OK(CALL(Env,env,CreateWebResourceResponse,stream,201,L"Created",L"Content-Type: text/plain\r\n",&r));
    IStream_Release(stream);
    OK(CALL(Reply,r,get_Headers,&headers));
    OK(CALL(ReplyHeaders,headers,AppendHeader,L"X-Result",L"yes")); CALL(ReplyHeaders,headers,Release);
    OK(CALL(Resource,e,put_Response,r)); OK(CALL(Resource,e,get_Response,&again)); PTR_EQ(r,again);
    CALL(Reply,r,Release); CALL(Reply,again,Release);
    OK(CALL(Resource,e,GetDeferral,&resourceWait));
}
static Token saveToken,progressToken;
static const WCHAR *const downloads[]={L"C:\\site\\new\\deep\\saved",L"C:\\site\\existing",L"C:\\site\\cancel",L"C:\\site\\swap.bin"};

// 替身的文件还开着。Mac 原子换走临时名才会取走 .new，等不到就报错。
static void wait_swap(LPCWSTR path)
{
    WCHAR marker[MAX_PATH];
    swprintf(marker,MAX_PATH,L"%ls.new",path);
    ULONGLONG until=GetTickCount64()+10000;
    while (GetFileAttributesW(marker)!=INVALID_FILE_ATTRIBUTES) {
        REQUIRE(GetTickCount64()<until);
        Sleep(10);
    }
    EQ(GetLastError(),ERROR_FILE_NOT_FOUND);
}

// ADR 0366。进度回调里等 Mac 换掉两个临时文件，一个正常收尾，一个取消。
enum { Switched, CancelSwitched, CancelOwn, Occupied, EmptyDownload };
static const WCHAR *const cases[]={
    [Switched]=L"switched",[CancelSwitched]=L"cancelled",[CancelOwn]=L"stop",
    [Occupied]=L"occupied",[EmptyDownload]=L"empty"
};
static int outcomes[ARRAYSIZE(cases)],changes[ARRAYSIZE(cases)],ends;
static void wait_draft(LPCWSTR name)
{
    WCHAR path[MAX_PATH];
    swprintf(path,MAX_PATH,L"C:\\site\\%ls",name);
    wait_swap(path);
}
static int destination(LPCWSTR path)
{
    for (unsigned i=0;i<ARRAYSIZE(cases);i++)
        if (!wcsncmp(path,L"C:\\site\\",8) && !wcscmp(path+8,cases[i])) return (int)i;
    return -1;
}
static HRESULT WINAPI event(Handler *h,Obj *sender,Obj *e)
{
    EQ(GetCurrentThreadId(),thread);
    if (h==&draftProgress || h==&finished) {
        LPWSTR path=NULL;
        INT64 n;
        OK(CALL(Operation,sender,get_ResultFilePath,&path));
        int i=destination(path);
        CoTaskMemFree(path); REQUIRE(i>=0);
        OK(CALL(Operation,sender,get_BytesReceived,&n)); EQ(n,i==EmptyDownload?0:4);
        EQ(outcomes[i],0);
        if (h==&finished) {
            OK(CALL(Operation,sender,get_State,&outcomes[i]));
            EQ(changes[i],i==EmptyDownload?0:1);
            ends++;
        } else {
            changes[i]++;
            if (i==Switched || i==CancelSwitched) wait_draft(cases[i]);
            if (i==CancelSwitched || i==CancelOwn) OK(CALL(Operation,sender,Cancel));
        }
        return S_OK;
    }
    if (h==&got || h==&move || h==&lost) {
        PTR_EQ(sender,ctl);
        if (h==&move) {
            int reason;
            EQ(focus,1);
            OK(CALL(Move,e,get_Reason,&reason)); EQ(reason,1);
            OK(CALL(Move,e,put_Handled,TRUE));
        } else EQ(focus,(h==&got?0:2));
        focus++; return S_OK;
    }
    if (h==&zoom) {
        double z=0;
        OK(CALL(Ctl,ctl,get_ZoomFactor,&z));
        if (z!=(zoomed?1.25:1.75)) FAIL("zoom=%g",z);
        zoomed++; return S_OK;
    }
    if (h==&key) {
        UINT vk;
        INT bits=7; KeyStatus keys={{1,2,3,4,5,6}};
        HR_EQ(CALL(Key,e,get_KeyEventLParam,&bits),E_NOTIMPL); EQ(bits,0);
        HR_EQ(CALL(Key,e,get_PhysicalKeyStatus,&keys),E_NOTIMPL);
        for (int i=0;i<6;i++) EQ(keys.fields[i],0);
        PTR_EQ(sender,ctl); EQ(extras,0); OK(CALL(Key,e,get_VirtualKey,&vk)); EQ(vk,65);
        OK(CALL(Key,e,put_Handled,TRUE)); extras++; return S_OK;
    }
    if (h==&progress) {
        PTR_EQ(sender,saved);
        if (saves==2) OK(CALL(Operation,saved,Cancel));
        if (saves==3) wait_swap(downloads[saves]);
        return S_OK;
    }
    if (h==&stateChanged) {
        int state; INT64 n;
        PTR_EQ(sender,saved);
        OK(CALL(Operation,saved,get_State,&state)); EQ(state,saves<2?2:1);
        OK(CALL(Operation,saved,get_BytesReceived,&n)); EQ(n,4);
        saves++; return S_OK;
    }
    PTR_EQ(sender,web);
    if (h==&menu) {
        Obj *target=NULL; LPWSTR value=NULL; int kind;
        OK(CALL(Menu,e,get_ContextMenuTarget,&target)); OK(CALL(MenuTarget,target,get_Kind,&kind)); EQ(kind,1);
        OK(CALL(MenuTarget,target,get_LinkText,&value)); TEXT_EQ(value,L"link"); CoTaskMemFree(value);
        CALL(MenuTarget,target,Release);
        OK(CALL(Menu,e,put_Handled,TRUE)); OK(CALL(Menu,e,GetDeferral,&menuWait));
        menus++; return S_OK;
    }
    if (h==&receipt) {
        Obj *v=NULL; int code;
        OK(CALL(Receipt,e,get_Response,&v)); OK(CALL(ReplyView,v,get_StatusCode,&code)); EQ(code,201);
        LPWSTR reason=NULL;
        OK(CALL(ReplyView,v,get_ReasonPhrase,&reason)); TEXT_EQ(reason,L"Created"); CoTaskMemFree(reason);
        OK(CALL(ReplyView,v,GetContent,&readbackBody)); CALL(ReplyView,v,Release);
        receipts++; return S_OK;
    }
    if (h==&fullscreen) {
        BOOL contains;
        OK(CALL(Web,web,get_ContainsFullScreenElement,&contains)); EQ(contains,!full);
        full++; return S_OK;
    }
    if (h==&dom) {
        UINT64 id;
        OK(CALL(Dom,e,get_NavigationId,&id));
        EQ(id,navigation); EQ(loading,id); EQ(historyId,id); REQUIRE(ready!=id); EQ(cancel,0); ready=id;
        doms++; return S_OK;
    }
    if (h==&title) {
        LPWSTR name=NULL;
        OK(CALL(Web,web,get_DocumentTitle,&name));
        if (!wcscmp(name,L"updated")) updated++;
        // SDK DocumentTitleChanged 可早于或晚于完成。允许中间变空，只查相邻通知。
        if (lastTitle && !wcscmp(lastTitle,name)) FAIL("duplicate title [%ls]",name);
        CoTaskMemFree(lastTitle); lastTitle=name; titles++; return S_OK;
    }
    if (h==&popup) {
        Obj *child=NULL;
        OK(CALL(Popup,e,get_NewWindow,&child)); PTR_EQ(child,NULL);
        HR_EQ(CALL(Popup,e,put_NewWindow,web),E_INVALIDARG);
        OK(CALL(Popup,e,get_WindowFeatures,&child)); CALL(Features,child,Release);
        OK(CALL(Popup,e,GetDeferral,&popupWait));
        popupArgs=e; CALL(Popup,e,AddRef);
        EQ(extras,1); OK(CALL(Popup,e,put_Handled,TRUE)); extras++; return S_OK;
    }
    if (h==&processFailed) {
        int kind;
        OK(CALL(Failure,e,get_ProcessFailedKind,&kind)); EQ(kind,1);
        EQ(extras,4); extras++; return S_OK;
    }
    if (h==&cert) {
        int code,action; LPWSTR uri=NULL;
        EQ(completed,8);
        OK(CALL(CertificateError,e,get_ErrorStatus,&code)); EQ(code,5);
        OK(CALL(CertificateError,e,get_RequestUri,&uri));
        TEXT_EQ(uri,L"https://127.0.0.1/bad"); CoTaskMemFree(uri);
        OK(CALL(CertificateError,e,get_Action,&action)); EQ(action,2);
        HR_EQ(CALL(CertificateError,e,put_Action,0),E_NOTIMPL);
        OK(CALL(CertificateError,e,put_Action,1));
        OK(CALL(CertificateError,e,get_Action,&action)); EQ(action,1);
        errors++; return S_OK;
    }
    if (h==&dialog) {
        int kind; LPWSTR text=NULL;
        OK(CALL(Dialog,e,get_Kind,&kind)); EQ(kind,2);
        OK(CALL(Dialog,e,get_Message,&text)); TEXT_EQ(text,L"question"); CoTaskMemFree(text);
        OK(CALL(Dialog,e,get_DefaultText,&text)); TEXT_EQ(text,L"default"); CoTaskMemFree(text);
        OK(CALL(Dialog,e,put_ResultText,L"accepted"));
        OK(CALL(Dialog,e,get_ResultText,&text)); TEXT_EQ(text,L"accepted"); CoTaskMemFree(text);
        OK(CALL(Dialog,e,Accept)); OK(CALL(Dialog,e,GetDeferral,&dialogWait));
        dialogs++; return S_OK;
    }
    if (h==&permission) {
        OK(CALL(Permission,e,GetDeferral,&permissionWait));
        int kind,state;
        OK(CALL(Permission,e,get_PermissionKind,&kind)); OK(CALL(Permission,e,get_State,&state));
        HR_EQ(CALL(Permission,e,put_State,1),E_NOTIMPL);
        OK(CALL(Permission,e,put_State,2));
        EQ(extras,2); EQ(kind,2); EQ(state,0); extras++; return S_OK;
    }
    if (h==&download) {
        Obj *op=NULL; LPWSTR uri=NULL; BOOL stopped=FALSE;
        if (extras==6) {
            OK(CALL(Download,e,get_ResultFilePath,&uri));
            int i=destination(uri);
            CoTaskMemFree(uri);
            if (i>=0) {
                Token t;
                OK(CALL(Download,e,get_DownloadOperation,&op));
                OK(CALL(Operation,op,add_BytesReceivedChanged,&draftProgress,&t));
                OK(CALL(Operation,op,add_StateChanged,&finished,&t));
                CALL(Operation,op,Release);
                return S_OK;
            }
            REQUIRE(saves<4 && !saved);
            OK(CALL(Download,e,get_DownloadOperation,&saved));
            OK(CALL(Download,e,put_ResultFilePath,downloads[saves]));
            OK(CALL(Download,e,put_Handled,TRUE));
            OK(CALL(Operation,saved,add_BytesReceivedChanged,&progress,&progressToken));
            OK(CALL(Operation,saved,add_StateChanged,&stateChanged,&saveToken));
            return S_OK;
        }
        EQ(extras,3); OK(CALL(Download,e,get_DownloadOperation,&op));
        OK(CALL(Operation,op,get_Uri,&uri)); TEXT_EQ(uri,L"https://127.0.0.1/save");
        CoTaskMemFree(uri); CALL(Operation,op,Release);
        OK(CALL(Download,e,get_ResultFilePath,&uri)); TEXT_EQ(uri,L"C:\\site\\save"); CoTaskMemFree(uri);
        HR_EQ(CALL(Download,e,put_ResultFilePath,L"..\\x"),E_INVALIDARG);
        OK(CALL(Download,e,put_ResultFilePath,L"C:\\site\\chosen"));
        OK(CALL(Download,e,get_ResultFilePath,&uri)); TEXT_EQ(uri,L"C:\\site\\chosen"); CoTaskMemFree(uri);
        OK(CALL(Download,e,GetDeferral,&downloadWait));
        OK(CALL(Download,e,put_Cancel,TRUE)); OK(CALL(Download,e,get_Cancel,&stopped));
        EQ(stopped,TRUE); extras++; return S_OK;
    }
    if (h==&closing) { EQ(extras,5); extras++; return S_OK; }
    if (h==&started) {
        BOOL user=FALSE;
        OK(CALL(Start,e,get_IsUserInitiated,&user)); REQUIRE(user);
        OK(CALL(Start,e,get_NavigationId,&navigation));
        REQUIRE(navigation);
        if (completed==8) {
            Obj *headers=NULL;
            OK(CALL(Start,e,get_RequestHeaders,&headers)); OK(CALL(Headers,headers,SetHeader,L"X-Start",L"two"));
            CALL(Headers,headers,Release);
        }
        if (cancel) OK(CALL(Start,e,put_Cancel,TRUE));
    } else if (h==&load) {
        UINT64 id;
        OK(CALL(Load,e,get_NavigationId,&id));
        EQ(cancel,0); EQ(id,navigation); REQUIRE(loading!=id); loading=id;
        loaded++;
    } else if (h==&historyChanged) {
        EQ(loading,navigation); historyId=navigation; history++;
    } else if (h==&changed) {
        BOOL fresh=FALSE;
        OK(CALL(Change,e,get_IsNewDocument,&fresh)); REQUIRE(fresh); REQUIRE(loading!=navigation); sourceId=navigation; sources++;
    } else if (h==&done) {
        UINT64 id; BOOL success; int code;
        OK(CALL(Done,e,get_NavigationId,&id)); EQ(id,navigation);
        OK(CALL(Done,e,get_IsSuccess,&success));
        OK(CALL(Done,e,get_WebErrorStatus,&code));
        EQ(success,!cancel && !invalid); EQ(code,cancel?14:invalid?5:0);
        if (cancel || invalid) REQUIRE(loading!=id);
        else { EQ(loading,id); EQ(ready,id); }
        completed++;
    } else if (h==&resource) {
        Obj *req=NULL; LPWSTR uri=NULL;
        OK(CALL(Resource,e,get_Request,&req));
        OK(CALL(Request,req,get_Uri,&uri));
        if (!requests) TEXT_EQ(uri,L"https://127.0.0.1/page.html");
        else { TEXT_EQ(uri,L"https://127.0.0.1/submit"); intercept(e,req); }
        CoTaskMemFree(uri); CALL(Request,req,Release); requests++;
    } else if (h==&message) {
        LPWSTR data=NULL;
        OK(CALL(Message,e,get_WebMessageAsJson,&data));
        if (!wcscmp(data,L"\"host-ok\"")) { reply++; CoTaskMemFree(data); return S_OK; }
        TEXT_EQ(data,echoed?L"{\"ok\":1}":L"\"ping\""); CoTaskMemFree(data);
        if (!echoed) {
            OK(CALL(Message,e,TryGetWebMessageAsString,&data)); TEXT_EQ(data,L"ping");
            CoTaskMemFree(data);
        } else HR_EQ(CALL(Message,e,TryGetWebMessageAsString,&data),E_INVALIDARG);
        echoed++;
    } else FAIL("unexpected callback %p",h);
    return S_OK;
}
static HRESULT WINAPI preview(Handler *h,HRESULT hr)
{
    PTR_EQ(h,&captured); EQ(GetCurrentThreadId(),thread);
    OK(hr); previews++; return S_OK;
}
static const HandlerTable capture={qi,add,drop,{.preview=preview}};
static const HandlerTable completion={qi,add,drop,{.complete=complete}};
static const HandlerTable events={qi,add,drop,{.event=event}};
#define wait_for(field,count) wait_value(field,count,#field,__LINE__)
static void wait_value(int *field,int count,const char *name,int line)
{
    MSG msg;
    ULONGLONG until=GetTickCount64()+15000;
    while (*field<count && GetTickCount64()<until) {
        if (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) DispatchMessageW(&msg);
        else Sleep(1);
    }
    if (*field!=count) FAIL("line %d %s = %d, expected %d",line,name,*field,count);
}
// SDK DocumentTitleChanged 也可在 NavigationCompleted 之后。先查完成时的属性，
// 再单独等这页的变化通知，不规定中间有几个标题。
static void check_title(LPCWSTR expected)
{
    LPWSTR value=NULL;
    OK(CALL(Web,web,get_DocumentTitle,&value)); TEXT_EQ(value,expected);
    CoTaskMemFree(value);
    ULONGLONG end=GetTickCount64()+15000;
    while ((!lastTitle || wcscmp(lastTitle,expected)) && GetTickCount64()<end) {
        MSG msg;
        if (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) DispatchMessageW(&msg);
        else Sleep(1);
    }
    TEXT_EQ(lastTitle,expected);
}
static void registry(HKEY hive,LPCWSTR path,LPCWSTR expected)
{
    WCHAR value[64]; DWORD size=sizeof(value);
    EQ(RegGetValueW(hive,path,L"pv",RRF_RT_REG_SZ,NULL,value,&size),0);
    TEXT_EQ(value,expected);
}
static DWORD WINAPI other(void *unused)
{
    (void)unused;
    LPWSTR text=NULL;
    return CALL(Web,web,get_Source,&text)==RPC_E_WRONG_THREAD &&
           CALL(Ctl,ctl,Close)==RPC_E_WRONG_THREAD &&
           CALL(Web,web,NavigateToString,L"test")==RPC_E_WRONG_THREAD?0:1;
}
// SDK Controller.Close、Threading model。第一次回调里关闭，不能再叫第二个处理器。
// 另测先销毁父窗口、加载中释放控制器，均应放掉处理器，保留的 Web 不再可用。
static int starts;
static HRESULT WINAPI close_in_start(Handler *h,Obj *sender,Obj *args)
{
    (void)h; (void)args;
    PTR_EQ(sender,web); EQ(GetCurrentThreadId(),thread);
    OK(CALL(Ctl,ctl,Close)); starts++;
    return S_OK;
}
static void lifetime(void)
{
    const HandlerTable v={qi,add,drop,{.event=close_in_start}};
    Handler h={&v};
    for (int i=0;i<3;i++) {
        HWND parent=CreateWindowExW(0,L"STATIC",L"",WS_POPUP,0,0,10,10,NULL,NULL,NULL,NULL);
        REQUIRE(parent);
        phase=1;
        OK(CALL(Env,env,CreateCoreWebView2Controller,parent,&made));
        wait_for(&phase,2);
        OK(CALL(Ctl,ctl,get_CoreWebView2,&web));
        Token t;
        OK(CALL(Web,web,add_NavigationStarting,&h,&t));
        OK(CALL(Web,web,add_NavigationStarting,&h,&t));
        OK(CALL(Web,web,NavigateToString,L"<title>pending</title>"));
        if (!i) wait_for(&starts,1);
        if (i==1) { REQUIRE(DestroyWindow(parent)); OK(CALL(Ctl,ctl,Close)); }
        EQ(CALL(Ctl,ctl,Release),0);
        BAD(CALL(Web,web,Reload));
        CALL(Web,web,Release);
        if (i!=1) REQUIRE(DestroyWindow(parent));
        EQ(refs,0); EQ(starts,1);
    }
}
static void check_file(LPCWSTR path,const char *expected)
{
    HANDLE f=CreateFileW(path,GENERIC_READ,FILE_SHARE_READ,NULL,OPEN_EXISTING,0,NULL);
    REQUIRE(f!=INVALID_HANDLE_VALUE);
    char buf[8]; DWORD n;
    REQUIRE(ReadFile(f,buf,sizeof(buf),&n,NULL)); CloseHandle(f);
    EQ(n,4); EQ(memcmp(buf,expected,4),0);
}
// ADR 0366。写完第一块先不取完成消息，等 Mac 用另一份文件换走临时名。
// 分两次，第一次继续交付，第二次直接关闭控件。两次都不能动换来的文件。
static void swap_pdf(LPCWSTR path)
{
    WCHAR pattern[MAX_PATH];
    swprintf(pattern,MAX_PATH,L"%ls.*.tmp",path);
    OK(CALL(Web,web,PrintToPdf,path,NULL,&pdf));
    ULONGLONG until=GetTickCount64()+10000;
    for (;;) {
        WIN32_FIND_DATAW data;
        HANDLE search=FindFirstFileW(pattern,&data);
        if (search!=INVALID_HANDLE_VALUE) { FindClose(search); break; }
        REQUIRE(GetTickCount64()<until);
        MSG msg;
        if (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) DispatchMessageW(&msg);
        else Sleep(1);
    }
    wait_swap(path);
}
static void more(void)
{
    BOOL flag=TRUE;
    Token t={99};
    // COM 输出参数约定。第二档的 31 槽逐个调用，两个键盘槽在按键事件中查。
    int before=refs;
    Obj *settings=NULL,*profile=NULL;
    OK(CALL(Web,web,get_Settings,&settings)); OK(CALL(Web,web,get_Profile,&profile));
#define UNAVAILABLE(type,obj,method,...) HR_EQ(CALL(type,obj,method,##__VA_ARGS__),E_NOTIMPL)
#define UNSUPPORTED_BOOL(type,obj,name) do { flag=TRUE; \
    UNAVAILABLE(type,obj,get_##name,&flag); EQ(flag,FALSE); } while (0)
#define UNSUPPORTED_EVENT(name) do { t.value=99; \
    UNAVAILABLE(Web,web,add_##name,&made,&t); EQ(t.value,0); \
    UNAVAILABLE(Web,web,remove_##name,t); } while (0)
    UNSUPPORTED_BOOL(Settings,settings,IsBuiltInErrorPageEnabled);
    UNAVAILABLE(Settings,settings,put_IsBuiltInErrorPageEnabled,FALSE);
    UNSUPPORTED_BOOL(Settings,settings,IsStatusBarEnabled);
    UNAVAILABLE(Settings,settings,put_IsStatusBarEnabled,FALSE);
    UNSUPPORTED_EVENT(StatusBarTextChanged);
    WCHAR *text=(WCHAR*)1;
    UNAVAILABLE(Web,web,get_StatusBarText,&text); PTR_EQ(text,NULL);
    UNSUPPORTED_EVENT(BasicAuthenticationRequested);
    UNSUPPORTED_EVENT(FrameNavigationStarting);
    UNSUPPORTED_EVENT(FrameNavigationCompleted);
    UNSUPPORTED_EVENT(FrameCreated);
    int scheme=99;
    UNAVAILABLE(Profile,profile,get_PreferredColorScheme,&scheme); EQ(scheme,0);
    UNAVAILABLE(Profile,profile,put_PreferredColorScheme,1);
    UNSUPPORTED_BOOL(Web,web,IsMuted);
    HR_EQ(CALL(Web,web,get_IsMuted,NULL),E_POINTER);
    UNAVAILABLE(Web,web,put_IsMuted,TRUE);
    UNSUPPORTED_EVENT(IsMutedChanged);
    UNSUPPORTED_BOOL(Web,web,IsDocumentPlayingAudio);
    UNSUPPORTED_EVENT(IsDocumentPlayingAudioChanged);
    UINT32 pid=99;
    UNAVAILABLE(Web,web,get_BrowserProcessId,&pid); EQ(pid,0);
    UNAVAILABLE(Web,web,TrySuspend,&made);
    UNAVAILABLE(Web,web,Resume);
    UNSUPPORTED_BOOL(Web,web,IsSuspended);
    text=(WCHAR*)1;
    UNAVAILABLE(Profile,profile,get_ProfilePath,&text); PTR_EQ(text,NULL);
    CALL(Settings,settings,Release); CALL(Profile,profile,Release);
    EQ(before,refs);
#undef UNSUPPORTED_EVENT
#undef UNSUPPORTED_BOOL
#undef UNAVAILABLE
    puts("fake tier 2 HRESULT 31");
    menu.v=receipt.v=stateChanged.v=progress.v=draftProgress.v=finished.v=&events;
    readbackBody.v=&bodyTable; pdf.v=&pdfTable;
    OK(CALL(Web,web,add_ContextMenuRequested,&menu,&t));
    wait_for(&menus,1); OK(CALL(Deferred,menuWait,Complete)); CALL(Deferred,menuWait,Release);
    OK(CALL(Web,web,remove_ContextMenuRequested,t));
    OK(CALL(Web,web,add_WebResourceResponseReceived,&receipt,&t));
    void *v=NULL;
    OK(CALL(Env,env,QueryInterface,&id_Env_Environment2,&v)); PTR_EQ(v,env); CALL(Env,env,Release);
    Obj *r=NULL,*h=NULL,*it=NULL;
    IStream *s=binary();
    OK(CALL(Env,env,CreateWebResourceRequest,L"https://127.0.0.1/submit",L"POST",s,L"X-Probe: one\r\n",&r));
    IStream_Release(s);
    OK(CALL(Request,r,get_Headers,&h));
    HR_EQ(CALL(Headers,h,SetHeader,L"Bad",L"one\r\nX: two"),E_INVALIDARG);
    OK(CALL(Headers,h,SetHeader,L"Test",L"x")); OK(CALL(Headers,h,SetHeader,L"test",L"y"));
    OK(CALL(Headers,h,GetHeaders,L"TEST",&it));
    LPWSTR key=NULL,value=NULL;
    OK(CALL(Iterator,it,GetCurrentHeader,&key,&value)); TEXT_EQ(key,L"test"); TEXT_EQ(value,L"y");
    CoTaskMemFree(key); CoTaskMemFree(value);
    OK(CALL(Iterator,it,MoveNext,&flag)); REQUIRE(!flag);
    OK(CALL(Headers,h,RemoveHeader,L"test"));
    HR_EQ(CALL(Iterator,it,get_HasCurrentHeader,&flag),E_NOTIMPL);
    CALL(Iterator,it,Release); CALL(Headers,h,Release);
    OK(CALL(Web,web,AddWebResourceRequestedFilter,L"*",0));
    OK(CALL(Web,web,AddWebResourceRequestedFilter,L"*submi?",1));
    OK(CALL(Web,web,NavigateWithWebResourceRequest,r)); CALL(Request,r,Release);
    wait_for(&requests,2); EQ(completed,8); EQ(receipts,0);
    OK(CALL(Deferred,resourceWait,Complete)); CALL(Deferred,resourceWait,Release);
    wait_for(&completed,9); wait_for(&contents,1); EQ(receipts,1);
    OK(CALL(Web,web,remove_WebResourceResponseReceived,t));
    OK(CALL(Web,web,RemoveWebResourceRequestedFilter,L"*",0));
    OK(CALL(Web,web,RemoveWebResourceRequestedFilter,L"*submi?",1));
    puts("fake post headers response binary deferral menu");
    for (int i=0;i<4;i++) {
        wait_for(&saves,i+1);
        OK(CALL(Operation,saved,remove_BytesReceivedChanged,progressToken));
        OK(CALL(Operation,saved,remove_StateChanged,saveToken));
        CALL(Operation,saved,Release); saved=NULL;
    }
    check_file(downloads[0],"test");
    check_file(downloads[1],"test");
    EQ(GetFileAttributesW(downloads[2]),INVALID_FILE_ATTRIBUTES);
    EQ(GetLastError(),ERROR_FILE_NOT_FOUND);
    EQ(GetFileAttributesW(downloads[3]),INVALID_FILE_ATTRIBUTES);
    EQ(GetLastError(),ERROR_FILE_NOT_FOUND);
    puts("fake download new folder overwrite cancel swap");
    wait_for(&ends,ARRAYSIZE(cases));
    for (unsigned i=0;i<ARRAYSIZE(cases);i++) EQ(outcomes[i],i==EmptyDownload?2:1);
    check_file(L"C:\\site\\occupied","mine");
    puts("fake download replaced cancel occupied empty");
    LPCWSTR path=L"C:\\site\\page.pdf";
    HR_EQ(CALL(Web,web,PrintToPdf,L"page.pdf",NULL,&pdf),E_INVALIDARG);
    HR_EQ(CALL(Web,web,PrintToPdf,L"C:\\site\\LPT1.pdf",NULL,&pdf),E_INVALIDARG);
    OK(CALL(Web,web,PrintToPdf,path,NULL,&pdf));
    HR_EQ(CALL(Web,web,PrintToPdf,path,NULL,&pdf),E_ABORT); EQ(prints,0);
    wait_for(&prints,1); check_file(path,"%PDF");
    path=L"C:\\site\\overwrite.pdf";
    check_file(path,"orig");
    OK(CALL(Web,web,PrintToPdf,path,NULL,&pdf)); wait_for(&prints,2); check_file(path,"%PDF");
    OK(CALL(Web,web,PrintToPdf,L"C:\\absent\\missing.pdf",NULL,&pdf)); wait_for(&prints,3);
    OK(CALL(Web,web,PrintToPdf,L"C:\\site\\folder",NULL,&pdf)); wait_for(&prints,4);
    swap_pdf(L"C:\\site\\old.pdf"); wait_for(&prints,5);
    check_file(L"C:\\site\\old.pdf","orig");
    puts("fake download bytes pdf overwrite failure");
    swap_pdf(L"C:\\site\\swap.pdf"); wait_for(&prints,6);
    swap_pdf(L"C:\\site\\close.pdf");
}
int main(int argc,char **argv)
{
    setbuf(stdout,NULL);
    fake=argc==2 && !strcmp(argv[1],"fake");
    if (fake) REQUIRE(SetEnvironmentVariableW(L"KEAINIE_WEBVIEW_FAKE",L"1"));
    HMODULE dll=LoadLibraryW(L"C:\\probe\\WebView2Loader.dll");
    REQUIRE(dll);
#define FIND(t,n) (t)(void*)GetProcAddress(dll,#n)
    Version version=FIND(Version,GetAvailableCoreWebView2BrowserVersionString);
    Compare compare=FIND(Compare,CompareBrowserVersions);
    Create create=FIND(Create,CreateCoreWebView2Environment);
    Options options=FIND(Options,CreateCoreWebView2EnvironmentWithOptions);
    REQUIRE(create); REQUIRE(options); REQUIRE(version); REQUIRE(compare);
    LPWSTR value=NULL; int diff=0;
    OK(version(NULL,&value)); TEXT_EQ(value,L"128.0.2739.42");
#define CLIENT L"Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
    registry(HKEY_CURRENT_USER,L"Software\\" CLIENT,value);
    registry(HKEY_LOCAL_MACHINE,sizeof(void*)==8?L"SOFTWARE\\WOW6432Node\\" CLIENT:L"SOFTWARE\\" CLIENT,value);
    CoTaskMemFree(value);
    OK(compare(L"1.10.0.0 Beta",L"1.9.9.9",&diff)); EQ(diff,1);
    OK(compare(L"1.0.0.0",L"1.0.0.0 Dev",&diff)); EQ(diff,0);
    HR_EQ(compare(L"?",L"1.0.0.0",&diff),E_INVALIDARG);
    REQUIRE(SetEnvironmentVariableW(L"WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",L"C:\\fixed"));
    HR_EQ(version(NULL,&value),HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)); PTR_EQ(value,NULL);
    REQUIRE(SetEnvironmentVariableW(L"WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",NULL));
    puts("loader registry version compare");
    // ADR 0351：连替身也走一次 ExtEscape 到 Rust，不能只测 DLL 内部的排队。
    Packet probe={.op=Probe,.view=17,.tag=314};
    HDC dc=GetDC(NULL);
    REQUIRE(dc); EQ(ExtEscape(dc,WV_ESCAPE,sizeof(probe),(LPCSTR)&probe,0,NULL),1);
    Packet answer={0};
    EQ(ExtEscape(dc,WV_ESCAPE,sizeof(probe),(LPCSTR)&probe,sizeof(answer),(LPSTR)&answer),sizeof(answer));
    EQ(memcmp(&answer,&probe,sizeof(probe)),0);
    ReleaseDC(NULL,dc);
    puts("ExtEscape probe");
    thread=GetCurrentThreadId(); made.v=&completion;
    HR_EQ(create(&made),CO_E_NOTINITIALIZED);
    OK(CoInitializeEx(NULL,COINIT_APARTMENTTHREADED));
    if (fake) {
        // ADR 0351：无头且没开替身时没有可用引擎。版本查询和创建都要让程序能走缺运行时分支。
        REQUIRE(SetEnvironmentVariableW(L"KEAINIE_WEBVIEW_FAKE",NULL));
        HR_EQ(version(NULL,&value),HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)); PTR_EQ(value,NULL);
        HR_EQ(create(&made),HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)); EQ(refs,0);
        REQUIRE(SetEnvironmentVariableW(L"KEAINIE_WEBVIEW_FAKE",L"1"));
    }
    SetProcessDPIAware();
    HWND parent=CreateWindowExW(0,L"STATIC",L"",WS_POPUP|WS_CLIPCHILDREN,100,100,440,300,NULL,NULL,NULL,NULL);
    REQUIRE(parent);
    HR_EQ(options(L"C:\\Edge\\Application\\123",NULL,NULL,&made),HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED));
    Obj supplied={&opts};
    language=L"zh-CN"; arguments=L"";
    HR_EQ(options(NULL,NULL,&supplied,&made),E_NOTIMPL);
    language=L""; arguments=L"--ignore-certificate-errors";
    HR_EQ(options(NULL,NULL,&supplied,&made),E_NOTIMPL);
    arguments=L"--user-data-dir=ignored";
    OK(options(NULL,L"C:\\profile",&supplied,&made)); EQ(phase,0); wait_for(&phase,1);
    OK(CALL(Env,env,get_BrowserVersionString,&value)); TEXT_EQ(value,L"128.0.2739.42");
    CoTaskMemFree(value);
    OK(CALL(Env,env,CreateCoreWebView2Controller,parent,&made)); EQ(phase,1); wait_for(&phase,2);
    OK(CALL(Ctl,ctl,get_CoreWebView2,&web));
    void *base=NULL;
    OK(CALL(Ctl,ctl,QueryInterface,&id_Ctl_Controller2,&base)); PTR_EQ(base,ctl); CALL(Ctl,ctl,Release);
    OK(CALL(Web,web,QueryInterface,&id_Web__3,&base)); PTR_EQ(base,web); CALL(Web,web,Release);
    HR_EQ(CALL(Web,web,QueryInterface,&IID_IDispatch,&base),E_NOINTERFACE); PTR_EQ(base,NULL);
    HANDLE worker=CreateThread(NULL,0,other,NULL,0,NULL); DWORD result;
    REQUIRE(worker); EQ(WaitForSingleObject(worker,4000),WAIT_OBJECT_0); REQUIRE(GetExitCodeThread(worker,&result)); EQ(result,0);
    CloseHandle(worker);
    HR_EQ(CALL(Web,web,OpenDevToolsWindow),E_NOTIMPL);
    HWND child=CreateWindowExW(0,L"STATIC",L"",WS_CHILD,40,30,375,250,parent,NULL,NULL,NULL),owner=NULL;
    REQUIRE(child);
    if (!fake) {
        // 只在 KEAINIE_BASE_HEADLESS 的台子里给截图用，Mac 端没有可见窗口。
        ShowWindow(child,SW_SHOWNOACTIVATE); ShowWindow(parent,SW_SHOWNOACTIVATE);
    }
    OK(CALL(Ctl,ctl,put_ParentWindow,child)); OK(CALL(Ctl,ctl,get_ParentWindow,&owner)); PTR_EQ(owner,child);
    Token t,remove;
    zoom.v=&events;
    OK(CALL(Ctl,ctl,add_ZoomFactorChanged,&zoom,&t));
    RECT r={5,6,305,206},readback;
    OK(CALL(Ctl,ctl,put_Bounds,r)); OK(CALL(Ctl,ctl,get_Bounds,&readback)); if (!EqualRect(&r,&readback))
        FAIL("bounds=%ld,%ld,%ld,%ld",readback.left,readback.top,readback.right,readback.bottom);
    OK(CALL(Ctl,ctl,put_ZoomFactor,1.25)); double z;
    OK(CALL(Ctl,ctl,get_ZoomFactor,&z)); if (z!=1.25) FAIL("zoom=%g",z); EQ(zoomed,0);
    Color color={123,0,0,0};
    HR_EQ(CALL(Ctl,ctl,put_DefaultBackgroundColor,color),E_INVALIDARG);
    color.a=255; OK(CALL(Ctl,ctl,put_DefaultBackgroundColor,color));
    OK(CALL(Ctl,ctl,put_IsVisible,FALSE)); OK(CALL(Ctl,ctl,put_IsVisible,TRUE));
    OK(CALL(Ctl,ctl,NotifyParentWindowPositionChanged));
    puts("STA async controller parent bounds zoom color settings");
    Obj *settings=NULL; BOOL flag=TRUE;
    OK(CALL(Web,web,get_Settings,&settings));
#define TOGGLE(n) do { OK(CALL(Settings,settings,get_##n,&flag)); REQUIRE(flag); \
    OK(CALL(Settings,settings,put_##n,FALSE)); OK(CALL(Settings,settings,get_##n,&flag)); EQ(flag,0); \
    OK(CALL(Settings,settings,put_##n,TRUE)); } while(0)
    TOGGLE(AreDefaultScriptDialogsEnabled);
    OK(CALL(Settings,settings,put_AreDefaultScriptDialogsEnabled,FALSE));
    TOGGLE(AreDevToolsEnabled); TOGGLE(AreDefaultContextMenusEnabled); TOGGLE(IsZoomControlEnabled);
    // SDK IsZoomControlEnabled 只管用户输入，程序仍能设倍率。
    OK(CALL(Settings,settings,put_IsZoomControlEnabled,FALSE));
    OK(CALL(Ctl,ctl,SetBoundsAndZoomFactor,r,1.5)); OK(CALL(Ctl,ctl,get_ZoomFactor,&z));
    if (z!=1.5) FAIL("zoom=%g",z);
    EQ(zoomed,0);
    OK(CALL(Ctl,ctl,put_ZoomFactor,1.25)); OK(CALL(Settings,settings,put_IsZoomControlEnabled,TRUE));
    OK(CALL(Settings,settings,put_IsWebMessageEnabled,FALSE));
    OK(CALL(Settings,settings,get_IsWebMessageEnabled,&flag)); EQ(flag,0);
    OK(CALL(Settings,settings,put_IsWebMessageEnabled,TRUE)); CALL(Settings,settings,Release);
#define WATCH(name,h,tok) do { h.v=&events; OK(CALL(Web,web,add_##name,&h,&tok)); } while(0)
    WATCH(NavigationStarting,started,t); WATCH(ContentLoading,load,t); WATCH(SourceChanged,changed,t);
    WATCH(HistoryChanged,historyChanged,t); WATCH(NavigationCompleted,done,t);
    WATCH(WebMessageReceived,message,remove); WATCH(WebResourceRequested,resource,t);
    Token dialogToken,certToken,failureToken;
    WATCH(ProcessFailed,processFailed,failureToken);
    WATCH(ScriptDialogOpening,dialog,dialogToken); WATCH(ServerCertificateErrorDetected,cert,certToken);
    Token domToken,fullToken,gotToken,lostToken,moveToken;
    WATCH(DocumentTitleChanged,title,t); WATCH(DOMContentLoaded,dom,domToken);
    WATCH(ContainsFullScreenElementChanged,fullscreen,fullToken);
    got.v=lost.v=move.v=&events;
    OK(CALL(Ctl,ctl,add_GotFocus,&got,&gotToken));
    OK(CALL(Ctl,ctl,add_LostFocus,&lost,&lostToken));
    OK(CALL(Ctl,ctl,add_MoveFocusRequested,&move,&moveToken));
    key.v=&events;
    OK(CALL(Ctl,ctl,add_AcceleratorKeyPressed,&key,&t));
    WATCH(NewWindowRequested,popup,t); WATCH(PermissionRequested,permission,t);
    WATCH(DownloadStarting,download,t); WATCH(WindowCloseRequested,closing,t);
    if (fake) {
        Obj *profile=NULL;
        OK(CALL(Web,web,get_Profile,&profile));
        OK(CALL(Profile,profile,put_DefaultDownloadFolderPath,L"C:\\site"));
        CALL(Profile,profile,Release);
        OK(CALL(Ctl,ctl,MoveFocus,0));
        wait_for(&focus,3); EQ(full,2);
        wait_for(&extras,6);
        EQ(zoomed,2);
        // SDK NewWindow：延迟期间新建控制器，Complete 之后才有导航。
        Obj *first=ctl,*target=NULL,*other=NULL;
        phase=1;
        OK(CALL(Env,env,CreateCoreWebView2Controller,parent,&made)); wait_for(&phase,2);
        OK(CALL(Ctl,ctl,get_CoreWebView2,&target)); OK(CALL(Popup,popupArgs,put_NewWindow,target));
        OK(CALL(Popup,popupArgs,get_NewWindow,&other)); PTR_EQ(other,target); CALL(Web,other,Release);
        OK(CALL(Web,target,get_Source,&value)); TEXT_EQ(value,L"about:blank"); CoTaskMemFree(value);
        OK(CALL(Deferred,popupWait,Complete)); CALL(Deferred,popupWait,Release); CALL(Popup,popupArgs,Release);
        ULONGLONG until=GetTickCount64()+4000;
        do {
            MSG msg;
            if (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) DispatchMessageW(&msg);
            OK(CALL(Web,target,get_Source,&value));
            BOOL navigated=!wcscmp(value,L"https://127.0.0.1/popup");
            CoTaskMemFree(value);
            if (navigated) break;
            REQUIRE(GetTickCount64()<until); Sleep(1);
        } while (1);
        OK(CALL(Ctl,ctl,Close)); CALL(Web,target,Release); CALL(Ctl,ctl,Release); ctl=first;
        OK(CALL(Deferred,permissionWait,Complete)); BAD(CALL(Deferred,permissionWait,Complete));
        CALL(Deferred,permissionWait,Release);
        OK(CALL(Deferred,downloadWait,Complete)); CALL(Deferred,downloadWait,Release);
        puts("fake key popup permission download close-request");
    }
    else BAD(CALL(Ctl,ctl,MoveFocus,0)); // 离屏没有能接焦点的 NSWindow。
    OK(CALL(Ctl,ctl,remove_GotFocus,gotToken)); OK(CALL(Ctl,ctl,remove_LostFocus,lostToken));
    OK(CALL(Ctl,ctl,remove_MoveFocusRequested,moveToken));
    OK(CALL(Web,web,remove_ContainsFullScreenElementChanged,fullToken));
    IStream *stream=NULL;
    OK(CreateStreamOnHGlobal(NULL,TRUE,&stream)); captured.v=&capture;
    BAD(CALL(Web,web,CapturePreview,0,stream,&captured));
    cancel=1;
    OK(CALL(Web,web,Navigate,L"http://127.0.0.1:1/cancel"));
    EQ(navigation,0); wait_for(&completed,1); cancel=0;
    puts("cancel completed 14");
    OK(CALL(Web,web,AddScriptToExecuteOnDocumentCreated,L"window.before=41",&made));
    wait_for(&phase,3);
    VARIANT object;
    VariantInit(&object); V_VT(&object)=VT_DISPATCH; V_DISPATCH(&object)=&host;
    OK(CALL(Web,web,AddHostObjectToScript,L"calc",&object));
    OK(CALL(Web,web,NavigateToString,L"<title>local</title><script>window.answer=before+1;"
        L"chrome.webview.hostObjects.calc.run('hi',7).then(r=>chrome.webview.postMessage(r));"
        L"chrome.webview.addEventListener('message',e=>chrome.webview.postMessage(e.data))</script>"));
    wait_for(&completed,2);
    check_title(L"local");
    wait_for(&reply,1); EQ(hosts,1);
    OK(CALL(Web,web,RemoveHostObjectFromScript,L"calc")); EQ(hostrefs,0);
    LPCWSTR expression=fake?L"prompt('question','default');document.title='updated';window.answer":
        L"document.title='updated'; window.answer";
    OK(CALL(Web,web,ExecuteScript,expression,&made));
    if (fake) {
        wait_for(&dialogs,1); EQ(phase,3);
        OK(CALL(Deferred,dialogWait,Complete)); CALL(Deferred,dialogWait,Release);
    }
    wait_for(&phase,4); wait_for(&updated,1);
    OK(CALL(Web,web,PostWebMessageAsString,L"ping")); wait_for(&echoed,1);
    OK(CALL(Web,web,PostWebMessageAsJson,L"{\"ok\":1}")); wait_for(&echoed,2);
    OK(CALL(Web,web,remove_WebMessageReceived,remove));
    OK(CALL(Web,web,RemoveScriptToExecuteOnDocumentCreated,script));
    puts("html local script 42 host-ok message ping json");
    OK(CALL(Web,web,Navigate,L"file:///C:/site/disk.html")); wait_for(&completed,3);
    OK(CALL(Web,web,get_Source,&value)); TEXT_EQ(value,L"file:///C:/site/disk.html"); CoTaskMemFree(value);
    check_title(L"disk"); EQ(sourceId,navigation);
    OK(CALL(Web,web,CapturePreview,0,stream,&captured)); EQ(previews,0); wait_for(&previews,1);
    LARGE_INTEGER zero={0}; BYTE head[4]; ULONG bytes=0;
    OK(IStream_Seek(stream,zero,STREAM_SEEK_SET,NULL));
    OK(IStream_Read(stream,head,4,&bytes)); EQ(bytes,4);
    if (memcmp(head,fake?"test":"\x89PNG",4)) FAIL("head=%02x%02x%02x%02x",head[0],head[1],head[2],head[3]);
    IStream_Release(stream);
    if (!fake) {
        REQUIRE(MoveFileW(L"C:\\probe\\stage\\request",L"C:\\probe\\stage\\in"));
        ULONGLONG end=GetTickCount64()+15000;
        while (GetFileAttributesW(L"C:\\probe\\stage\\out")==INVALID_FILE_ATTRIBUTES) {
            if (GetTickCount64()>=end) FAIL("stage timeout now=%llu end=%llu error=%lu",GetTickCount64(),end,GetLastError());
            MSG msg;
            if (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) DispatchMessageW(&msg);
            else Sleep(1);
        }
    }
    puts("file disk title DOM preview stream");
    OK(CALL(Web,web,SetVirtualHostNameToFolderMapping,L"127.0.0.1",L"C:\\site",0));
    OK(CALL(Web,web,AddWebResourceRequestedFilter,L"https://127.0.0.1/*",1));
    OK(CALL(Web,web,Navigate,L"https://127.0.0.1/page.html")); wait_for(&completed,4);
    EQ(sourceId,navigation); EQ(requests,1);
    check_title(L"local");
    OK(CALL(Web,web,get_Source,&value)); TEXT_EQ(value,L"https://127.0.0.1/page.html"); CoTaskMemFree(value);
    OK(CALL(Web,web,RemoveWebResourceRequestedFilter,L"https://127.0.0.1/*",1));
    OK(CALL(Web,web,ClearVirtualHostNameToFolderMapping,L"127.0.0.1"));
    puts("mapped source loading history resource completed");
    Obj *jar=NULL,*cookie=NULL,*profile=NULL;
    OK(CALL(Web,web,get_Profile,&profile)); OK(CALL(Profile,profile,get_IsInPrivateModeEnabled,&flag)); REQUIRE(flag);
    CALL(Profile,profile,Release);
    OK(CALL(Web,web,get_CookieManager,&jar));
    OK(CALL(Cookies,jar,CreateCookie,L"key",L"value",L"127.0.0.1",L"/",&cookie));
    double expiry; int site;
    OK(CALL(Cookie,cookie,get_Expires,&expiry)); if (expiry!=-1) FAIL("expires=%g",expiry);
    HR_EQ(CALL(Cookie,cookie,put_Expires,-2),E_INVALIDARG);
    HR_EQ(CALL(Cookie,cookie,put_Expires,NAN),E_INVALIDARG);
    OK(CALL(Cookie,cookie,get_SameSite,&site)); EQ(site,1);
    OK(CALL(Cookie,cookie,put_SameSite,2)); OK(CALL(Cookie,cookie,put_Expires,2000000000.5));
    Obj *clone=NULL;
    OK(CALL(Cookies,jar,CopyCookie,cookie,&clone)); if (clone==cookie) FAIL("clone aliases %p",cookie);
    OK(CALL(Cookie,cookie,put_Expires,-1)); OK(CALL(Cookie,cookie,put_SameSite,1));
    OK(CALL(Cookie,clone,get_SameSite,&site)); EQ(site,2);
    OK(CALL(Cookie,clone,get_Expires,&expiry)); if (expiry!=2000000000.5) FAIL("expires=%.17g",expiry);
    OK(CALL(Cookie,clone,get_IsSession,&flag)); EQ(flag,FALSE);
    OK(CALL(Cookie,clone,put_Value,L"changed")); CALL(Cookie,clone,Release);
    OK(CALL(Cookie,cookie,get_Value,&value)); TEXT_EQ(value,L"value"); CoTaskMemFree(value);
    OK(CALL(Cookies,jar,AddOrUpdateCookie,cookie));
    OK(CALL(Cookies,jar,GetCookies,L"https://127.0.0.1/",&made)); wait_for(&phase,5);
    OK(CALL(Cookies,jar,DeleteCookiesWithDomainAndPath,L"key",NULL,L"/other"));
    OK(CALL(Cookies,jar,GetCookies,NULL,&made)); wait_for(&phase,6);
    OK(CALL(Cookies,jar,DeleteCookies,L"key",L"https://127.0.0.1/"));
    OK(CALL(Cookies,jar,GetCookies,NULL,&made)); wait_for(&phase,7);
    OK(CALL(Cookies,jar,AddOrUpdateCookie,cookie));
    OK(CALL(Cookies,jar,DeleteCookiesWithDomainAndPath,L"key",NULL,L"/"));
    OK(CALL(Cookies,jar,GetCookies,NULL,&made)); wait_for(&phase,8);
    OK(CALL(Cookies,jar,DeleteCookie,cookie)); OK(CALL(Cookies,jar,DeleteAllCookies));
    CALL(Cookie,cookie,Release); CALL(Cookies,jar,Release);
    puts("settings profile cookie value");
    if (fake) {
        OK(CALL(Web,web,Reload)); wait_for(&completed,5);
        OK(CALL(Web,web,GoBack)); wait_for(&completed,6);
        OK(CALL(Web,web,GoForward)); wait_for(&completed,7);
        OK(CALL(Web,web,Stop)); puts("fake reload back forward stop");
        invalid=1;
        OK(CALL(Web,web,Navigate,L"https://127.0.0.1/bad")); wait_for(&errors,1);
        puts("fake dialog deferral certificate denied");
        invalid=0; more();
    }
    OK(CALL(Web,web,remove_ProcessFailed,failureToken));
    OK(CALL(Web,web,remove_ScriptDialogOpening,dialogToken));
    OK(CALL(Web,web,remove_ServerCertificateErrorDetected,certToken));
    OK(CALL(Web,web,remove_DOMContentLoaded,domToken));
    OK(CALL(Ctl,ctl,Close)); OK(CALL(Ctl,ctl,Close));
    if (fake) EQ(prints,6);
    BAD(CALL(Web,web,Reload));
    CALL(Web,web,Release); CALL(Ctl,ctl,Release);
    if (fake) lifetime();
    CALL(Env,env,Release);
    EQ(refs,0); CoTaskMemFree(lastTitle);
    DestroyWindow(parent); CoUninitialize();
    puts("close refs 0");
    return 0;
}
