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
    BOOL plain; // 完成处理器只收 HRESULT 一个参数，32 位多压一个就退错栈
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
    int context, kinds;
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
    double raster, monitor;     // Controller3
    BOOL detect;
    struct Paper *paper;        // PrintSettings
    Packet *part;               // 网页那边一片一片来的整包
    Obj *face;                  // 画进合成画面的那一面，跟着控制器一起没
    IUnknown *target;
    Obj *peer, *home;           // 环境里各视图的链、配置文件所在的环境，都不计引用
};

static const void *const tables[Kinds];
static BOOL supports(enum Kind,REFIID);
static LRESULT CALLBACK pump(HWND,UINT,WPARAM,LPARAM);
static void receive(Obj*,Packet*);
HR Ctl_Close(Obj*);
HR Ctl_NotifyParentWindowPositionChanged(Obj*);
static ULONG WINAPI release(Obj*);
static HRESULT create_view(Obj*,HWND,LPCWSTR,BOOL,BOOL,Handler*);
static void track_scale(Obj*);
static Obj *find_profile(Obj*,LPCWSTR,BOOL);
static WCHAR *store_key(Obj*,Obj*);
static ULONG WINAPI retain(Obj *o) { if (o->kind==Face) o=o->ctl; return InterlockedIncrement(&o->refs); }
HR query(Obj *o,REFIID iid,void **p)
{
    if (!p) return E_POINTER;
    *p=NULL;
    if (o->kind==Face) o=o->ctl;
    if (o->face && supports(Face,iid)) { retain(o); RETURN_VALUE(p,o->face); }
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
static BOOL on_drive(LPCWSTR s) { return ((s[0]|0x20)>='a' && (s[0]|0x20)<='z') && s[1]==':' && s[2]=='\\'; }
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
    if (o->kind==Face) o=o->ctl;
    LONG n=InterlockedDecrement(&o->refs);
    if (n) return n;
    if (o->kind==Ctl && o->web && !o->closed && o->tid==GetCurrentThreadId()) {
        // 关闭时释放的处理器可能反过来查询控制器，等它们放完才回收。
        retain(o);
        Ctl_Close(o);
        return release(o);
    }
    clear(o);
    if (o->kind==Web && o->env)
        for (Obj **at=&o->env->peer;*at;at=&(*at)->peer) if (*at==o) { *at=o->peer; break; }
    if (o->kind==Env) for (unsigned i=0;i<o->count;i++) o->items[i]->home=NULL;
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
    free(o->face); free(o->paper); free(o->part); free(o->items); free(o);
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

static HRESULT later_status(Obj *o,Handler *h,HRESULT status)
{
    HRESULT hr=later(o,h,NULL,status,NULL,NULL);
    if (SUCCEEDED(hr)) o->last->plain=TRUE;
    return hr;
}

enum Event {
    NavigationStarting, ContentLoading, SourceChanged, HistoryChanged, NavigationCompleted,
    DocumentTitleChanged, WebMessageReceived, NewWindowRequested, WindowCloseRequested,
    WebResourceRequested, PermissionRequested, DownloadStarting, AcceleratorKeyPressed, ZoomFactorChanged,
    GotFocus, LostFocus, MoveFocusRequested, DOMContentLoaded, ContainsFullScreenElementChanged,
    ProcessFailed, ScriptDialogOpening, ServerCertificateErrorDetected, ScriptResult, CookieResult, PreviewResult,
    PdfResult, DownloadResult, ContextMenuRequested, WebResourceResponseReceived, StateChanged, BytesReceivedChanged,
    ScriptAnswer, ClearResult, RasterizationScaleChanged, FrameNavigationStarting,
    // 下面这些能登记、能撤，还没有触发的时候，见 docs/research/webmore.md
    FrameNavigationCompleted, FrameCreated, ClientCertificateRequested, BasicAuthenticationRequested, IsMutedChanged,
    IsDocumentPlayingAudioChanged, StatusBarTextChanged, IsDefaultDownloadDialogOpenChanged, FaviconChanged,
    LaunchingExternalUriScheme, NotificationReceived, SaveAsUIShowing, NewBrowserVersionAvailable,
    BrowserProcessExited, ProcessInfosChanged, Deleted, CursorChanged, NonClientRegionChanged, DragStarting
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
EVENT(Ctl,RasterizationScaleChanged)
EVENT(Web,FrameNavigationStarting)
EVENT(Web,FrameNavigationCompleted)
EVENT(Web,FrameCreated)
EVENT(Web,ClientCertificateRequested)
EVENT(Web,BasicAuthenticationRequested)
EVENT(Web,IsMutedChanged)
EVENT(Web,IsDocumentPlayingAudioChanged)
EVENT(Web,StatusBarTextChanged)
EVENT(Web,IsDefaultDownloadDialogOpenChanged)
EVENT(Web,FaviconChanged)
EVENT(Web,LaunchingExternalUriScheme)
EVENT(Web,NotificationReceived)
EVENT(Web,SaveAsUIShowing)
EVENT(Env,NewBrowserVersionAvailable)
EVENT(Env,BrowserProcessExited)
EVENT(Env,ProcessInfosChanged)
EVENT(Profile,Deleted)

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

// room 是字符串后面另外留给正文的地方。
static Packet *packet_with(unsigned op,unsigned tag,unsigned value,LPCWSTR a,LPCWSTR b,LPCWSTR c,LPCWSTR d,size_t room,int *size)
{
    LPCWSTR fields[]={a,b,c,d};
    size_t n=sizeof(Packet)+room+room%2;
    for (int i=0;i<4;i++) {
        n+=2*(1+(fields[i]?wcslen(fields[i]):0));
        if (n>WV_MOST) return NULL;
    }
    Packet *p=malloc(n);
    if (!p) return NULL;
    memset(p,0,sizeof(*p));
    if (room%2) ((BYTE*)p)[n-1]=0;
    p->left=(int)room;
    p->op=op; p->tag=tag; p->value=value;
    WCHAR *s=p->text;
    for (int i=0;i<4;i++) {
        wcscpy(s,fields[i]?fields[i]:L"");
        s+=wcslen(s)+1;
    }
    *size=(int)n;
    return p;
}
static Packet *packet(unsigned op,unsigned tag,unsigned value,LPCWSTR a,LPCWSTR b,LPCWSTR c,LPCWSTR d,int *size)
{
    return packet_with(op,tag,value,a,b,c,d,0,size);
}
static LPCWSTR next(LPCWSTR p) { return p+wcslen(p)+1; }
static int exchange_packet(Packet *p,int size,Packet *answer)
{
    HDC dc=GetDC(NULL);
    if (!dc) return 0;
    int n=0;
    if (size<=WV_LIMIT) n=ExtEscape(dc,WV_ESCAPE,size,(LPCSTR)p,answer?WV_REPLY:0,(LPSTR)answer);
    else {
        // 大包切开送，最后一片到了才办，答话也在最后一片上。
        enum { Step=1024*1024 };
        Packet *part=malloc(sizeof(Packet)+Step);
        for (int at=0;part && at<size;at+=Step) {
            int now=size-at<Step?size-at:Step;
            *part=(Packet){.op=Piece,.view=p->view,.tag=size,.value=at};
            memcpy(part->text,(BYTE*)p+at,now);
            n=ExtEscape(dc,WV_ESCAPE,sizeof(Packet)+now,(LPCSTR)part,answer?WV_REPLY:0,(LPSTR)answer);
            if (n<=0) break;
        }
        free(part);
    }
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
static HRESULT send_packet(Obj *w,Packet *p,int size)
{
    int result;
    p->view=w->view;
#ifdef WEBVIEW_FIXTURE
    if (w->fake) result=fixture(w,p);
    else
#endif
    result=exchange_packet(p,size,NULL);
    free(p);
    return result>0 ? S_OK : E_FAIL;
}
static HRESULT send_fields(Obj *w,unsigned op,unsigned tag,unsigned value,double expires,LPCWSTR a,LPCWSTR b,LPCWSTR c,LPCWSTR d)
{
    CHECK(w);
    int size;
    Packet *p=packet(op,tag,value,a,b,c,d,&size);
    if (!p) return E_OUTOFMEMORY;
    if (op==OpenView) {
        // 开的时候就要定下来的：消息窗口，网页有了事往那里投；放声音要不要先点一下。
        p->tag=(UINT_PTR)w->window;
        if (w->env->flags) p->flags=FlagAutoplay;
    } p->flags|=w->settings->flags;
    if (op==SetCookie || op==ClearData) p->expires=expires;
    if (op==Layout) {
        Obj *o=w->ctl;
        p->tag=(UINT_PTR)o->parent;
        if (o->face && !o->face->target) p->value=FALSE;
        // Controller3.BoundsMode：按缩放比算的那种，Bounds 乘上缩放比才是窗口像素。
        double k=o->status?o->raster:1;
        p->left=(int)lround(o->bounds.left*k); p->top=(int)lround(o->bounds.top*k);
        p->right=(int)lround(o->bounds.right*k); p->bottom=(int)lround(o->bounds.bottom*k);
        p->zoom=o->zoom*o->raster/o->monitor;
        memcpy(&p->alpha,&o->color,4);
    }
    HRESULT hr=send_packet(w,p,size);
    if (SUCCEEDED(hr) && (op==Url || op==Html || op==SendRequest)) w->navigated=TRUE;
    return hr;
}
static HRESULT send4(Obj *w,unsigned op,unsigned tag,unsigned value,LPCWSTR a,LPCWSTR b,LPCWSTR c,LPCWSTR d)
{
    return send_fields(w,op,tag,value,0,a,b,c,d);
}
static HRESULT command(Obj *w,unsigned op,unsigned tag,unsigned value,LPCWSTR s)
{
    return send4(w,op,tag,value,s,NULL,NULL,NULL);
}
// 取一件网页那边的事。整包超过一次能带的，一片一片收齐了再办。没有了答 FALSE。
static BOOL poll_event(Obj *o,Packet *p)
{
    Packet ask={.op=Poll,.view=o->view};
    int n=exchange_packet(&ask,sizeof(ask),p);
    if (n<(int)sizeof(*p) || n>WV_REPLY) return FALSE;
    if (p->op==Part) {
        n-=sizeof(*p);
        if (!p->value) {
            free(o->part);
            o->part=p->tag<=WV_MOST?malloc(p->tag):NULL;
        }
        if (!o->part || p->value>p->tag || (unsigned)n>p->tag-p->value) return TRUE;
        memcpy((BYTE*)o->part+p->value,p->text,n);
        if (p->value+n<p->tag) return TRUE;
        n=p->tag; p=o->part; o->part=NULL;
    }
    BOOL own=n>WV_REPLY;
    if (p->op==PreviewData || p->op==PdfData || p->op==DownloadData) {
        if (p->value==n-sizeof(*p)) receive(o,p);
    } else if (!(n%2)) {
        size_t at=0,all=(n-sizeof(*p))/2;
        unsigned ends=0;
        while (at<all && ends<4) ends+=!p->text[at++];
        // 正文的长度是包里自己写的，超出实收的不认。
        if (ends==4 && (p->op!=Asked || (p->left>=0 && (size_t)p->left<=2*(all-at)))) receive(o,p);
    }
    if (own) free(p);
    return TRUE;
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
        else if (j->plain) j->handler->v->preview(j->handler,j->status);
        else if (j->handler) j->handler->v->complete(j->handler,j->status,j->text?(const void*)j->text:
            j->result && j->result->kind==ReplyView?(const void*)j->result->content:j->result);
        drop_job(j);
        if (o->kind==Env) release(o);
    }
    BOOL more=o->first!=NULL;
    if (!more && o->kind==Web && !o->fake) {
        // 一次取空，网页一口气要几百样东西时不用一件等一轮。取够一批让程序的别的消息先走。
        Packet *p=malloc(WV_REPLY);
        int left=64;
        while (p && !o->closed && !o->first && left && poll_event(o,p)) left--;
        free(p);
        more=o->first || !left;
        if (msg==WM_TIMER && o->ctl && !o->closed) track_scale(o->ctl);
    }
    o->busy=FALSE;
    if (more) PostMessageW(hwnd,WM_APP,0,0);
    release(o);
    return 0;
}

// SDK「FaultingModuleVersion」的例子，同 system_keys.rs。没有固定版本目录。
static const WCHAR version[]=L"128.0.2739.42";
static const WCHAR agent[]=L"" WV_AGENT;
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
// SDK EnvironmentOptions.AdditionalBrowserArguments：是给 Chromium 的开关，认不得的照文档跳过。
// 只有代理不能装没看见：程序要流量走它那条路，照直连就是漏出去。
// 放声音不用先点一下的那条，WKWebViewConfiguration.mediaTypesRequiringUserActionForPlayback 做得到。
static BOOL refused_args(LPCWSTR s,BOOL *autoplay)
{
    static const WCHAR play[]=L"--autoplay-policy=no-user-gesture-required";
    for (;s && *s;) {
        s+=wcsspn(s,L" \t");
        size_t word=wcscspn(s,L" \t");
        if (word==wcslen(play) && !_wcsnicmp(s,play,word)) *autoplay=TRUE;
        if (!_wcsnicmp(s,L"--proxy-server",14) || !_wcsnicmp(s,L"--proxy-pac-url",15)) return TRUE;
        for (BOOL quoted=FALSE;*s && (quoted || !wcschr(L" \t",*s));s++) if (*s=='"') quoted=!quoted;
    }
    return FALSE;
}
// Language、单点登录、TargetCompatibleBrowserVersion 都收下。WebKit 没有逐视图的语言，也不碰系统账号。
// 微软《Versioning》：SDK 比运行时新是常事，程序靠 QueryInterface 分辨，所以要的版本更高不算错。
static HRESULT read_options(Obj *options,BOOL *autoplay)
{
    WCHAR args[32768];
    DWORD n=GetEnvironmentVariableW(L"WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",args,32768);
    if (n>=32768 || (n && refused_args(args,autoplay))) return E_NOTIMPL;
    if (!options) return S_OK;
    const OptionsArgTable *v=options->v;
    LPWSTR extra=NULL,target=NULL;
    HRESULT hr=v->get_AdditionalBrowserArguments(options,&extra);
    if (SUCCEEDED(hr)) hr=v->get_TargetCompatibleBrowserVersion(options,&target);
    int diff=0;
    if (SUCCEEDED(hr) && refused_args(extra,autoplay)) hr=E_NOTIMPL;
    if (SUCCEEDED(hr) && target && *target) hr=CompareBrowserVersions(target,version,&diff);
    CoTaskMemFree(extra); CoTaskMemFree(target);
    return hr;
}
API CreateCoreWebView2EnvironmentWithOptions(LPCWSTR dir,LPCWSTR folder,Obj *options,Handler *h)
{
    BOOL autoplay=FALSE;
    APTTYPE apt; APTTYPEQUALIFIER why;
    HRESULT hr=CoGetApartmentType(&apt,&why);
    if (FAILED(hr)) return hr;
    if (apt!=APTTYPE_STA && apt!=APTTYPE_MAINSTA) return RPC_E_CHANGED_MODE;
    if (!h) return E_POINTER;
    hr=runtime_folder(dir);
    if (FAILED(hr)) return hr;
    hr=read_options(options,&autoplay);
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
    o->text[0]=_wcsdup(path); o->flags=autoplay;
    hr=o->text[0] && window(o) ? later(o,h,o,S_OK,NULL,NULL) : E_FAIL;
    release(o);
    return hr;
}
API CreateCoreWebView2Environment(Handler *h)
{
    return CreateCoreWebView2EnvironmentWithOptions(NULL,NULL,NULL,h);
}
HR Env_get_BrowserVersionString(Obj *o,LPWSTR *p) { CHECK(o); return copy(version,p); }
static HRESULT create_view(Obj *env,HWND parent,LPCWSTR name,BOOL secret,BOOL composed,Handler *h)
{
    CHECK(env);
    if (!h || !IsWindow(parent)) return E_INVALIDARG;
    Obj *o=make(Ctl), *w=make(Web);
    if (o && composed && (o->face=make(Face))) o->face->ctl=o;
    if (!o || !w || (composed && !o->face)) { if (o) free(o->face); free(o); free(w); return E_OUTOFMEMORY; }
    o->web=w; o->zoom=o->default_zoom=1; o->visible=TRUE; o->parent=parent;
    o->color=(Color){255,255,255,255};
    // Controller3：缩放比默认跟着屏幕走。
    o->monitor=GetDpiForWindow(parent)/96.;
    if (o->monitor<=0) o->monitor=1;
    o->raster=o->monitor; o->detect=TRUE;
    w->ctl=o; w->env=env; retain(env);
    w->settings=make(Settings); w->cookies=make(Cookies);
    // SDK Profile：同一环境的默认配置由各控制器共用。
    w->profile=find_profile(env,name,secret);
    if (w->profile) retain(w->profile);
    w->text[0]=_wcsdup(L"about:blank");
    HRESULT hr=E_OUTOFMEMORY;
    if (w->settings && w->cookies && w->profile && w->text[0] && window(w)) {
        static LONG views;
        w->view=InterlockedIncrement(&views);
        w->settings->flags=DefaultFlags; w->settings->web=w; w->cookies->web=w;
#ifdef WEBVIEW_FIXTURE
        w->fake=use_fixture();
#endif
        WCHAR *key=store_key(env,w->profile);
        hr=key?command(w,OpenView,0,(UINT_PTR)parent,key):E_OUTOFMEMORY;
        free(key);
        if (SUCCEEDED(hr)) { w->peer=env->peer; env->peer=w; }
        if (SUCCEEDED(hr) && w->profile->status) command(w,SetScheme,0,w->profile->status,NULL);
        if (SUCCEEDED(hr) && !w->fake && !SetTimer(w->window,1,50,NULL)) hr=E_FAIL;
    }
    HRESULT queued=later(env,h,FAILED(hr)?NULL:composed?o->face:o,hr,NULL,NULL);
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
    if (o->face) {
        o->face->closed=TRUE; clear(o->face);
        if (o->face->target) o->face->target->lpVtbl->Release(o->face->target);
        o->face->target=NULL;
    }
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
// 文档只说参数。窗口没有在屏幕上时抢不到焦点，那是没有事情可做，不是失败：控件一初始化就会调它。
HR Ctl_MoveFocus(Obj *o,int reason)
{
    CHECK(o);
    if (reason<0 || reason>2) return E_INVALIDARG;
    command(o->web,Focus,0,reason,NULL);
    return S_OK;
}
#include "webview/actions.h"
#include "webview/face.h"
#define WEBVIEW_TABLES
#include "webview/abi.h"
