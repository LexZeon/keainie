// SPDX-License-Identifier: LGPL-2.1-or-later
// B175、ADR 0351。微软《Threading model for WebView2》《Win32 API conventions》、
// WebView2.idl 对应的同名方法。异步工作由创建 STA 的消息窗口接手，Mac 端从不保存 COM 指针。
#include "webview/common.h"
#define API __declspec(dllexport) HRESULT WINAPI
#define HR static HRESULT WINAPI
#define CHECK(o) do { if ((o)->tid != GetCurrentThreadId()) return RPC_E_WRONG_THREAD; \
    if ((o)->closed) return HRESULT_FROM_WIN32(ERROR_INVALID_STATE); } while (0)
#define RETURN_VALUE(p,x) do { if (!(p)) return E_POINTER; *(p) = (x); return S_OK; } while (0)
#define GET(type,name,t,expr) HR type##_get_##name(Obj *o,t *p) { CHECK(o); RETURN_VALUE(p,expr); }
#define PUT(type,name,t,field) HR type##_put_##name(Obj *o,t v) { CHECK(o); o->field=v; return S_OK; }
#define STR(type,name,field) HR type##_get_##name(Obj *o,LPWSTR *p) { CHECK(o); return copy(o->field,p); }

typedef struct Link {
    struct Link *next;
    unsigned kind, id;
    Handler *handler;
    Obj *data;
    IStream *stream;
    HRESULT written;
    HANDLE file;
    BOOL replace;
} Link;
typedef struct Job {
    struct Job *next;
    Handler *handler;
    Obj *result;
    HRESULT status;
    Packet *notice;
    WCHAR *text;
} Job;
typedef struct Host {
    struct Host *next;
    IDispatch *dispatch;
    WCHAR name[];
} Host;
typedef struct Filter {
    struct Filter *next;
    int context;
    WCHAR pattern[];
} Filter;
struct Obj {
    const void *v;
    LONG refs;
    enum Kind kind;
    DWORD tid;
    BOOL closed, busy, fake;
    HWND window, parent;
    Obj *env, *web, *ctl, *settings, *cookies, *profile;
    Link *links;
    Job *first, *last;
    unsigned serial, view, tag, flags, count;
    BOOL loaded, fullscreen, cancel, handled, visible, initiated;
    int status;
    RECT bounds;
    double zoom, default_zoom;
    Color color;
    WCHAR *text[4];
    Filter *filters;
    Obj *headers, *request, *response;
    IStream *content;
    INT64 total, received;
    BOOL dirty, printing, navigated;
    POINT point;
    Host *hosts;
    Obj **items;
    Obj *owner, *operation;
    unsigned waiting;
    double expires;
};

static const void *const tables[Kinds];
static BOOL supports(enum Kind,REFIID);
static LRESULT CALLBACK pump(HWND,UINT,WPARAM,LPARAM);
static void receive(Obj*,Packet*);
HR Ctl_Close(Obj*);
static ULONG WINAPI release(Obj*);
static ULONG WINAPI retain(Obj *o) { return InterlockedIncrement(&o->refs); }
HR query(Obj *o,REFIID iid,void **p)
{
    if (!p) return E_POINTER;
    *p=NULL;
    if (!IsEqualIID(iid,&IID_IUnknown) && !supports(o->kind,iid)) return E_NOINTERFACE;
    retain(o);
    RETURN_VALUE(p,o);
}
static Obj *make(enum Kind k)
{
    Obj *o=calloc(1,sizeof(*o));
    if (o) {
        o->v=tables[k]; o->kind=k; o->tid=GetCurrentThreadId(); o->refs=1;
    }
    return o;
}
static HRESULT give(Obj *o,Obj **p)
{
    if (!p) return E_POINTER;
    if (!o) return E_FAIL;
    retain(o);
    RETURN_VALUE(p,o);
}
static HRESULT copy(LPCWSTR s,LPWSTR *p)
{
    if (!p) return E_POINTER;
    if (!s) s=L"";
    size_t bytes=(wcslen(s)+1)*sizeof(WCHAR);
    *p=CoTaskMemAlloc(bytes);
    if (!*p) return E_OUTOFMEMORY;
    memcpy(*p,s,bytes);
    return S_OK;
}
// 微软 FILE_DISPOSITION_INFO、two-files/save.c。取消、关控件和写失败都只丢弃自己开的稿子。
// 设不了关时删就留下，不能再按名字删，Mac 上可能已把另一份文件放到了那里。
static void close_draft(Link *l,BOOL discard)
{
    if (discard) {
        FILE_DISPOSITION_INFO info={TRUE};
        SetFileInformationByHandle(l->file,FileDispositionInfo,&info,sizeof(info));
    }
    if (!CloseHandle(l->file) && SUCCEEDED(l->written)) l->written=STG_E_WRITEFAULT;
    l->file=NULL;
}
static void unlink_one(Link *l)
{
    if (l->file) close_draft(l,TRUE);
    if (l->data && l->data->kind==Operation) l->data->web=NULL;
    if (l->stream) IStream_Release(l->stream);
    if (l->data) release(l->data);
    if (l->handler) l->handler->v->Release(l->handler);
    free(l);
}
static void drop_job(Job *j)
{
    if (j->handler) j->handler->v->Release(j->handler);
    if (j->result) release(j->result);
    free(j->notice); free(j->text); free(j);
}
static void clear(Obj *o)
{
    if (o->window) {
        SetWindowLongPtrW(o->window,GWLP_USERDATA,0);
        DestroyWindow(o->window);
        o->window=NULL;
    }
    while (o->links) { Link *l=o->links; o->links=l->next; unlink_one(l); }
    while (o->first) { Job *j=o->first; o->first=j->next; drop_job(j); }
    while (o->hosts) {
        Host *h=o->hosts; o->hosts=h->next;
        IDispatch_Release(h->dispatch); free(h);
    }
}
static ULONG WINAPI release(Obj *o)
{
    LONG n=InterlockedDecrement(&o->refs);
    if (n) return n;
    if (o->kind==Ctl && o->web && !o->closed && o->tid==GetCurrentThreadId()) {
        // 关闭时释放的处理器可能反过来查询控制器，等它们放完才回收。
        retain(o);
        Ctl_Close(o);
        return release(o);
    }
    clear(o);
    if (o->env) release(o->env);
    if (o->kind==Ctl && o->web) release(o->web);
    if (o->settings) release(o->settings);
    if (o->cookies) release(o->cookies);
    if (o->profile) release(o->profile);
    if (o->owner) release(o->owner);
    if (o->operation) release(o->operation);
    for (unsigned i=0;i<4;i++) free(o->text[i]);
    for (unsigned i=0;i<o->count;i++) release(o->items[i]);
    if (o->headers) release(o->headers);
    if (o->request) release(o->request);
    if (o->response) release(o->response);
    if (o->content) IStream_Release(o->content);
    while (o->filters) { Filter *f=o->filters; o->filters=f->next; free(f); }
    free(o->items); free(o);
    return 0;
}

// 文档「Message-Only Windows」「PostMessage」。消息只用来叫醒，不信任来信里的地址。
static BOOL window(Obj *o)
{
    WNDCLASSW wc={0};
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS|GET_MODULE_HANDLE_EX_FLAG_PIN,
                            (LPCWSTR)pump,&wc.hInstance)) return FALSE;
    wc.lpfnWndProc=pump; wc.lpszClassName=L"Keainie.WebView.STA";
    if (!RegisterClassW(&wc) && GetLastError()!=ERROR_CLASS_ALREADY_EXISTS) return FALSE;
    o->window=CreateWindowExW(0,wc.lpszClassName,NULL,0,0,0,0,0,HWND_MESSAGE,NULL,wc.hInstance,NULL);
    if (!o->window) return FALSE;
    SetWindowLongPtrW(o->window,GWLP_USERDATA,(LONG_PTR)o);
    return TRUE;
}
static HRESULT later(Obj *o,Handler *h,Obj *result,HRESULT status,LPCWSTR text,Packet *notice)
{
    Job *j=calloc(1,sizeof(*j));
    if (!j) { free(notice); return E_OUTOFMEMORY; }
    j->handler=h; j->result=result; j->status=status; j->notice=notice;
    if (h) h->v->AddRef(h);
    if (result) retain(result);
    if ((text && !(j->text=_wcsdup(text))) || !PostMessageW(o->window,WM_APP,0,0)) {
        drop_job(j); return E_FAIL;
    }
    if (o->last) o->last->next=j; else o->first=j;
    o->last=j;
    // 创建环境或控制器期间，客户还没有接到对象。
    if (o->kind==Env) retain(o);
    return S_OK;
}

enum Event {
    NavigationStarting, ContentLoading, SourceChanged, HistoryChanged, NavigationCompleted,
    DocumentTitleChanged, WebMessageReceived, NewWindowRequested, WindowCloseRequested,
    WebResourceRequested, PermissionRequested, DownloadStarting, AcceleratorKeyPressed, ZoomFactorChanged,
    GotFocus, LostFocus, MoveFocusRequested, DOMContentLoaded, ContainsFullScreenElementChanged,
    ProcessFailed, ScriptDialogOpening, ServerCertificateErrorDetected, ScriptResult, CookieResult, PreviewResult,
    PdfResult, DownloadResult, ContextMenuRequested, WebResourceResponseReceived, StateChanged, BytesReceivedChanged
};
static HRESULT subscribe(Obj *o,unsigned kind,Handler *h,Token *token)
{
    CHECK(o);
    if (!h || !token) return E_POINTER;
    Link *l=calloc(1,sizeof(*l));
    if (!l) return E_OUTOFMEMORY;
    h->v->AddRef(h);
    l->handler=h; l->id=++o->serial; l->kind=kind;
    Link **tail=&o->links;
    while (*tail) tail=&(*tail)->next;
    *tail=l; token->value=l->id;
    return S_OK;
}
static Link *take(Obj *o,unsigned kind,INT64 id)
{
    for (Link **p=&o->links;*p;p=&(*p)->next) {
        Link *l=*p;
        if (l->id==id && l->kind==kind) { *p=l->next; return l; }
    }
    return NULL;
}
#define EVENT(type,name) \
    HR type##_add_##name(Obj *o,Handler *h,Token *t) { return subscribe(o,name,h,t); } \
    HR type##_remove_##name(Obj *o,Token t) { CHECK(o); Link *l=take(o,name,t.value); \
        if (l) { unlink_one(l); } return S_OK; }
EVENT(Web,NavigationStarting)
EVENT(Web,ContentLoading)
EVENT(Web,SourceChanged)
EVENT(Web,HistoryChanged)
EVENT(Web,NavigationCompleted)
EVENT(Web,DocumentTitleChanged)
EVENT(Web,WebMessageReceived)
EVENT(Web,NewWindowRequested)
EVENT(Web,WindowCloseRequested)
EVENT(Web,WebResourceRequested)
EVENT(Web,WebResourceResponseReceived)
EVENT(Operation,StateChanged)
EVENT(Operation,BytesReceivedChanged)
EVENT(Web,PermissionRequested)
EVENT(Web,DownloadStarting)
EVENT(Web,ProcessFailed)
EVENT(Web,ScriptDialogOpening)
EVENT(Web,ServerCertificateErrorDetected)
EVENT(Ctl,AcceleratorKeyPressed)
EVENT(Ctl,ZoomFactorChanged)
EVENT(Ctl,GotFocus)
EVENT(Ctl,LostFocus)
EVENT(Ctl,MoveFocusRequested)
EVENT(Web,DOMContentLoaded)
EVENT(Web,ContainsFullScreenElementChanged)

// Invoke 里能撤掉自己、别的处理器或关闭整个控件。每次重找下一位。
static void fire(Obj *o,unsigned what,Obj *args)
{
    unsigned end=o->serial, after=0;
    retain(o);
    while (!o->closed) {
        Link *l=o->links;
        while (l && (l->kind!=what || l->id<=after)) l=l->next;
        if (!l || l->id>end) break;
        after=l->id;
        Handler *h=l->handler;
        h->v->AddRef(h); h->v->event(h,o,args); h->v->Release(h);
    }
    release(o);
}

static Packet *packet(unsigned op,unsigned tag,unsigned value,LPCWSTR a,LPCWSTR b,LPCWSTR c,LPCWSTR d,int *size)
{
    LPCWSTR fields[]={a,b,c,d};
    size_t n=sizeof(Packet);
    for (int i=0;i<4;i++) {
        n+=2*(1+(fields[i]?wcslen(fields[i]):0));
        if (n>WV_LIMIT) return NULL;
    }
    Packet *p=calloc(1,n);
    if (!p) return NULL;
    p->op=op; p->tag=tag; p->value=value;
    WCHAR *s=p->text;
    for (int i=0;i<4;i++) {
        if (fields[i]) wcscpy(s,fields[i]);
        s+=wcslen(s)+1;
    }
    *size=(int)n;
    return p;
}
static LPCWSTR next(LPCWSTR p) { return p+wcslen(p)+1; }
static int exchange_packet(Packet *p,int size,Packet *answer)
{
    HDC dc=GetDC(NULL);
    if (!dc) return 0;
    int n=ExtEscape(dc,WV_ESCAPE,size,(LPCSTR)p,answer?WV_REPLY:0,(LPSTR)answer);
    ReleaseDC(NULL,dc);
    return n;
}
#ifdef WEBVIEW_FIXTURE
#include "webview/fixture.h"
static BOOL use_fixture(void)
{
    WCHAR test[2];
    return GetEnvironmentVariableW(L"KEAINIE_WEBVIEW_FAKE",test,2)==1 && test[0]==L'1';
}
#endif
static HRESULT send_fields(Obj *w,unsigned op,unsigned tag,unsigned value,double expires,LPCWSTR a,LPCWSTR b,LPCWSTR c,LPCWSTR d)
{
    CHECK(w);
    int size;
    Packet *p=packet(op,tag,value,a,b,c,d,&size);
    if (!p) return E_OUTOFMEMORY;
    p->view=w->view; p->flags=w->settings->flags;
    if (op==SetCookie) p->expires=expires;
    if (op==Layout) {
        Obj *o=w->ctl;
        p->tag=(UINT_PTR)o->parent;
        p->left=o->bounds.left; p->top=o->bounds.top; p->right=o->bounds.right; p->bottom=o->bounds.bottom;
        p->zoom=o->zoom;
        memcpy(&p->alpha,&o->color,4);
    }
    int result;
#ifdef WEBVIEW_FIXTURE
    if (w->fake) result=fixture(w,p);
    else
#endif
    result=exchange_packet(p,size,NULL);
    free(p);
    if (result>0 && (op==Url || op==Html || op==SendRequest)) w->navigated=TRUE;
    return result>0 ? S_OK : E_FAIL;
}
static HRESULT send4(Obj *w,unsigned op,unsigned tag,unsigned value,LPCWSTR a,LPCWSTR b,LPCWSTR c,LPCWSTR d)
{
    return send_fields(w,op,tag,value,0,a,b,c,d);
}
static HRESULT command(Obj *w,unsigned op,unsigned tag,unsigned value,LPCWSTR s)
{
    return send4(w,op,tag,value,s,NULL,NULL,NULL);
}
static LRESULT CALLBACK pump(HWND hwnd,UINT msg,WPARAM wp,LPARAM lp)
{
    Obj *o=(Obj*)GetWindowLongPtrW(hwnd,GWLP_USERDATA);
    if (!o || (msg!=WM_APP && msg!=WM_TIMER)) return DefWindowProcW(hwnd,msg,wp,lp);
    if (o->busy) return 0;
    retain(o); o->busy=TRUE;
    if (o->first) {
        Job *j=o->first;
        if (!(o->first=j->next)) o->last=NULL;
        if (j->notice) receive(o,j->notice);
        else if (j->handler) j->handler->v->complete(j->handler,j->status,j->text?(const void*)j->text:
            j->result && j->result->kind==ReplyView?(const void*)j->result->content:j->result);
        drop_job(j);
        if (o->kind==Env) release(o);
    } else if (o->kind==Web && !o->fake) {
        Packet poll={.op=Poll,.view=o->view};
        Packet *p=malloc(WV_REPLY);
        if (p) {
            int n=exchange_packet(&poll,sizeof(poll),p);
            if (n>=(int)sizeof(*p) && n<=WV_REPLY) {
                if (p->op==PreviewData || p->op==PdfData || p->op==DownloadData) {
                    if (p->value==n-sizeof(*p)) receive(o,p);
                } else if (!(n%2)) {
                    unsigned ends=0;
                    for (size_t i=0;i<(n-sizeof(*p))/2 && ends<4;i++) ends+=!p->text[i];
                    if (ends==4) receive(o,p);
                }
            }
            free(p);
        }
    }
    o->busy=FALSE;
    if (o->first) PostMessageW(hwnd,WM_APP,0,0);
    release(o);
    return 0;
}

// SDK「FaultingModuleVersion」的例子，同 system_keys.rs。没有固定版本目录。
static const WCHAR version[]=L"128.0.2739.42";
// SDK CreateCoreWebView2EnvironmentWithOptions：环境变量覆盖参数。固定版目录不能在
// \Edge\Application\ 下面。其他非空目录也不能假冒成已经找到了运行时。
static HRESULT runtime_folder(LPCWSTR dir)
{
    WCHAR override[32768];
    DWORD n=GetEnvironmentVariableW(L"WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",override,32768);
    if (n>=32768) return E_INVALIDARG;
    if (n) dir=override;
    if (!dir || !*dir) return S_OK;
    LPCWSTR edge=L"\\Edge\\Application\\";
    for (;*dir;dir++) if (!_wcsnicmp(dir,edge,wcslen(edge))) return HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED);
    return HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND);
}
// SDK GetAvailableCoreWebView2BrowserVersionString、CreateCoreWebView2EnvironmentWithOptions：
// 运行时不存在答 ERROR_FILE_NOT_FOUND。版本查询只看库在不在，创建环境才试装库。
// 已经建好环境而父窗口不可用，仍是控制器创建失败。
static HRESULT check_runtime(BOOL load)
{
#ifdef WEBVIEW_FIXTURE
    if (use_fixture()) return S_OK;
#endif
    Packet p={.op=RuntimeAvailable,.value=load};
    return exchange_packet(&p,sizeof(p),NULL)==1?S_OK:HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND);
}
API GetAvailableCoreWebView2BrowserVersionString(LPCWSTR dir,LPWSTR *p)
{
    if (!p) return E_POINTER;
    *p=NULL;
    HRESULT hr=runtime_folder(dir);
    if (FAILED(hr)) return hr;
    hr=check_runtime(FALSE);
    return FAILED(hr)?hr:copy(version,p);
}
static BOOL parts(LPCWSTR s,DWORD v[4])
{
    for (int i=0;i<4;i++) {
        if (i && *s++!=L'.') return FALSE;
        if (*s<L'0' || *s>L'9') return FALSE;
        uint64_t n=0;
        do {
            n=n*10+*s++-L'0';
            if (n>UINT32_MAX) return FALSE;
        } while (*s>=L'0' && *s<=L'9');
        v[i]=(DWORD)n;
    }
    return !*s || !_wcsicmp(s,L" Beta") || !_wcsicmp(s,L" Dev") || !_wcsicmp(s,L" Canary");
}
API CompareBrowserVersions(LPCWSTR a,LPCWSTR b,int *out)
{
    DWORD x[4],y[4];
    if (!a || !b || !out || !parts(a,x) || !parts(b,y)) return E_INVALIDARG;
    for (int i=0;i<4;i++) if (x[i]!=y[i]) RETURN_VALUE(out,x[i]>y[i]?1:-1);
    RETURN_VALUE(out,0);
}
// SDK EnvironmentOptions：Language 同时影响浏览器界面和请求头。WebKit 没有等价的逐视图
// 选项。AdditionalBrowserArguments 只认文档明确忽略的 --user-data-dir，不转交命令行。
static BOOL ignored_args(LPCWSTR s)
{
    if (!s || !*s) return TRUE;
    const WCHAR prefix[]=L"--user-data-dir=";
    size_t n=wcslen(prefix);
    return !wcsncmp(s,prefix,n) && s[n] && !wcspbrk(s+n,L" \t\r\n\"");
}
static HRESULT read_options(Obj *options)
{
    WCHAR args[32768];
    DWORD n=GetEnvironmentVariableW(L"WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",args,32768);
    if (n>=32768 || (n && !ignored_args(args))) return E_NOTIMPL;
    if (!options) return S_OK;
    const OptionsArgTable *v=options->v;
    LPWSTR lang=NULL,extra=NULL,target=NULL;
    BOOL sso=FALSE;
    HRESULT hr=v->get_Language(options,&lang);
    if (SUCCEEDED(hr)) hr=v->get_AdditionalBrowserArguments(options,&extra);
    if (SUCCEEDED(hr)) hr=v->get_TargetCompatibleBrowserVersion(options,&target);
    if (SUCCEEDED(hr)) hr=v->get_AllowSingleSignOnUsingOSPrimaryAccount(options,&sso);
    int diff=0;
    if (SUCCEEDED(hr) && ((lang && *lang) || !ignored_args(extra) || sso ||
        (target && *target && (FAILED(CompareBrowserVersions(target,version,&diff)) || diff>0)))) hr=E_NOTIMPL;
    CoTaskMemFree(lang); CoTaskMemFree(extra); CoTaskMemFree(target);
    return hr;
}
API CreateCoreWebView2EnvironmentWithOptions(LPCWSTR dir,LPCWSTR folder,Obj *options,Handler *h)
{
    APTTYPE apt; APTTYPEQUALIFIER why;
    HRESULT hr=CoGetApartmentType(&apt,&why);
    if (FAILED(hr)) return hr;
    if (apt!=APTTYPE_STA && apt!=APTTYPE_MAINSTA) return RPC_E_CHANGED_MODE;
    if (!h) return E_POINTER;
    hr=runtime_folder(dir);
    if (FAILED(hr)) return hr;
    hr=read_options(options);
    if (SUCCEEDED(hr)) hr=check_runtime(TRUE);
    if (FAILED(hr)) return hr;
    WCHAR path[32768];
    if (folder && *folder) {
        DWORD n=GetFullPathNameW(folder,32768,path,NULL);
        if (!n || n>=32768) return E_INVALIDARG;
    } else {
        DWORD n=GetModuleFileNameW(NULL,path,32768);
        if (!n || n>32740) return E_FAIL;
        wcscat(path,L".WebView2");
    }
    Obj *o=make(Env);
    if (!o) return E_OUTOFMEMORY;
    o->text[0]=_wcsdup(path);
    hr=o->text[0] && window(o) ? later(o,h,o,S_OK,NULL,NULL) : E_FAIL;
    release(o);
    return hr;
}
API CreateCoreWebView2Environment(Handler *h)
{
    return CreateCoreWebView2EnvironmentWithOptions(NULL,NULL,NULL,h);
}
HR Env_get_BrowserVersionString(Obj *o,LPWSTR *p) { CHECK(o); return copy(version,p); }
HR Env_CreateCoreWebView2Controller(Obj *env,HWND parent,Handler *h)
{
    CHECK(env);
    if (!h || !IsWindow(parent)) return E_INVALIDARG;
    Obj *o=make(Ctl), *w=make(Web);
    if (!o || !w) { free(o); free(w); return E_OUTOFMEMORY; }
    o->web=w; o->zoom=o->default_zoom=1; o->visible=TRUE; o->parent=parent;
    o->color=(Color){255,255,255,255};
    w->ctl=o; w->env=env; retain(env);
    w->settings=make(Settings); w->cookies=make(Cookies);
    // SDK Profile：同一环境的默认配置由各控制器共用。
    if (!env->profile) env->profile=make(Profile);
    if (env->profile) { w->profile=env->profile; retain(w->profile); }
    w->text[0]=_wcsdup(L"about:blank");
    HRESULT hr=E_OUTOFMEMORY;
    if (w->settings && w->cookies && w->profile && w->text[0] && window(w)) {
        static LONG views;
        w->view=InterlockedIncrement(&views);
        w->settings->flags=127; w->settings->web=w; w->cookies->web=w;
#ifdef WEBVIEW_FIXTURE
        w->fake=use_fixture();
#endif
        hr=command(w,OpenView,0,(UINT_PTR)parent,env->text[0]);
        if (SUCCEEDED(hr) && !w->fake && !SetTimer(w->window,1,16,NULL)) hr=E_FAIL;
    }
    HRESULT queued=later(env,h,SUCCEEDED(hr)?o:NULL,hr,NULL,NULL);
    release(o);
    return queued;
}
HR Ctl_Close(Obj *o)
{
    if (o->tid!=GetCurrentThreadId()) return RPC_E_WRONG_THREAD;
    if (o->closed) return S_OK;
    Obj *w=o->web;
    retain(o);
    o->closed=TRUE;
    if (w->view) command(w,CloseView,0,0,NULL);
    w->closed=TRUE; w->ctl=NULL;
    if (w->settings) w->settings->closed=TRUE;
    if (w->cookies) w->cookies->closed=TRUE;
    clear(w); clear(o);
    release(o);
    return S_OK;
}
#define CHILD(type,name,member) HR type##_get_##name(Obj *o,Obj **p) { CHECK(o); return give(o->member,p); }
CHILD(Ctl,CoreWebView2,web)
CHILD(Web,Environment,env)
CHILD(Web,Settings,settings)
CHILD(Web,CookieManager,cookies)
CHILD(Web,Profile,profile)
GET(Ctl,ParentWindow,HWND,o->parent)
GET(Ctl,Bounds,RECT,o->bounds)
GET(Ctl,IsVisible,BOOL,o->visible)
GET(Ctl,ZoomFactor,double,o->zoom)
GET(Ctl,DefaultBackgroundColor,Color,o->color)
HR Ctl_NotifyParentWindowPositionChanged(Obj *o) { CHECK(o); return command(o->web,Layout,0,o->visible,NULL); }
// Controller.ParentWindow、SetBoundsAndZoomFactor：主线程摆好才一起生效。
HR Ctl_put_ParentWindow(Obj *o,HWND parent)
{
    CHECK(o);
    if (!IsWindow(parent)) return E_INVALIDARG;
    HWND old=o->parent; o->parent=parent;
    HRESULT hr=Ctl_NotifyParentWindowPositionChanged(o);
    if (FAILED(hr)) o->parent=old;
    return hr;
}
HR Ctl_put_IsVisible(Obj *o,BOOL v)
{
    CHECK(o);
    BOOL old=o->visible; o->visible=!!v;
    HRESULT hr=Ctl_NotifyParentWindowPositionChanged(o);
    if (FAILED(hr)) o->visible=old;
    return hr;
}
HR Ctl_put_DefaultBackgroundColor(Obj *o,Color c)
{
    CHECK(o);
    if (c.a && c.a!=255) return E_INVALIDARG;
    Color old=o->color; o->color=c;
    HRESULT hr=Ctl_NotifyParentWindowPositionChanged(o);
    if (FAILED(hr)) o->color=old;
    return hr;
}
static HRESULT layout(Obj *o,RECT r,double z)
{
    CHECK(o);
    if (!isfinite(z) || z<=0 || r.right<r.left || r.bottom<r.top) return E_INVALIDARG;
    RECT old=o->bounds; double zoom=o->zoom;
    o->bounds=r; o->zoom=z;
    HRESULT hr=Ctl_NotifyParentWindowPositionChanged(o);
    if (FAILED(hr)) { o->bounds=old; o->zoom=zoom; }
    return hr;
}
HR Ctl_SetBoundsAndZoomFactor(Obj *o,RECT r,double z)
{
    HRESULT hr=layout(o,r,z);
    if (SUCCEEDED(hr)) o->default_zoom=z;
    return hr;
}
HR Ctl_put_Bounds(Obj *o,RECT r) { return layout(o,r,o->zoom); }
HR Ctl_put_ZoomFactor(Obj *o,double z) { return Ctl_SetBoundsAndZoomFactor(o,o->bounds,z); }
HR Ctl_MoveFocus(Obj *o,int reason) { CHECK(o); return reason>=0 && reason<=2?command(o->web,Focus,0,reason,NULL):E_INVALIDARG; }
#include "webview/actions.h"
#define WEBVIEW_TABLES
#include "webview/abi.h"
