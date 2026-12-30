// SPDX-License-Identifier: LGPL-2.1-or-later
// WebView2.idl 的 ICoreWebView2、Settings、CookieManager 和相应的事件参数。
STR(Web,Source,text[0])
STR(Web,DocumentTitle,text[1])
GET(Web,CanGoBack,BOOL,!!(o->flags&1))
GET(Web,CanGoForward,BOOL,!!(o->flags&2))
#define ACTION(name,op) HR Web_##name(Obj *o) { return command(o,op,0,0,NULL); }
ACTION(Reload,Refresh)
ACTION(GoBack,Back)
ACTION(GoForward,Forward)
ACTION(Stop,Halt)
HR Web_Navigate(Obj *o,LPCWSTR uri)
{
    if (!uri || !wcschr(uri,L':')) return E_INVALIDARG;
    return command(o,Url,0,0,uri);
}
HR Web_NavigateToString(Obj *o,LPCWSTR html)
{
    if (!html || wcslen(html)>1024*1024) return E_INVALIDARG;
    return command(o,Html,0,0,html);
}
HR Web_PostWebMessageAsJson(Obj *o,LPCWSTR s) { return s?command(o,Json,0,0,s):E_POINTER; }
HR Web_PostWebMessageAsString(Obj *o,LPCWSTR s) { return s?command(o,Plain,0,0,s):E_POINTER; }
HR Web_AddScriptToExecuteOnDocumentCreated(Obj *o,LPCWSTR s,Handler *h)
{
    CHECK(o);
    if (!s) return E_POINTER;
    WCHAR id[16];
    swprintf(id,16,L"%u",++o->serial);
    HRESULT hr=command(o,Inject,o->serial,0,s);
    if (FAILED(hr) || !h) return hr;
    return later(o,h,NULL,hr,id,NULL);
}
HR Web_RemoveScriptToExecuteOnDocumentCreated(Obj *o,LPCWSTR id)
{
    return id?command(o,Uninject,0,0,id):E_POINTER;
}
static HRESULT pending(Obj *o,unsigned kind,Handler *h,unsigned op,LPCWSTR s)
{
    Token token={0};
    if (h) {
        HRESULT hr=subscribe(o,kind,h,&token);
        if (FAILED(hr)) return hr;
    }
    HRESULT hr=command(o,op,token.value,0,s);
    if (FAILED(hr) && h) {
        Link *l=take(o,kind,token.value);
        if (l) unlink_one(l);
    }
    return hr;
}
HR Web_ExecuteScript(Obj *o,LPCWSTR s,Handler *h)
{
    return s?pending(o,ScriptResult,h,Evaluate,s):E_POINTER;
}
GET(Failure,ProcessFailedKind,int,(int)o->flags)
GET(Dom,NavigationId,UINT64,o->tag)
GET(Move,Reason,int,o->status)
GET(Move,Handled,BOOL,o->handled)
PUT(Move,Handled,BOOL,handled)
GET(Web,ContainsFullScreenElement,BOOL,o->fullscreen)

// SDK CapturePreview、ISequentialStream::Write。图分块传回，只在 STA 写流，
// 回调只有 HRESULT 一个参数。32 位不能套用带结果参数的完成处理器。
HR Web_CapturePreview(Obj *o,int format,IStream *stream,Handler *h)
{
    CHECK(o);
    if (!stream || !h) return E_POINTER;
    if (format<0 || format>1) return E_INVALIDARG;
    if (!o->loaded) return E_FAIL;
    Token t;
    HRESULT hr=subscribe(o,PreviewResult,h,&t);
    if (FAILED(hr)) return hr;
    Link *l=take(o,PreviewResult,t.value);
    if (!l) return E_FAIL;
    IStream_AddRef(stream); l->stream=stream;
    hr=command(o,Preview,t.value,format,NULL);
    if (FAILED(hr)) unlink_one(l);
    else { l->next=o->links; o->links=l; }
    return hr;
}
static void preview(Obj *o,Packet *p)
{
    Link *l=take(o,PreviewResult,p->tag);
    if (!l) return;
    if (p->op==PreviewData) {
        if (SUCCEEDED(l->written)) {
            ULONG n=0;
            l->written=IStream_Write(l->stream,p->text,p->value,&n);
            if (SUCCEEDED(l->written) && n!=p->value) l->written=STG_E_WRITEFAULT;
        }
        if (!o->closed) { l->next=o->links; o->links=l; return; }
    } else l->handler->v->preview(l->handler,p->value?l->written:E_FAIL);
    unlink_one(l);
}

STR(Start,Uri,text[0])
GET(Start,IsUserInitiated,BOOL,o->initiated)
GET(Start,IsRedirected,BOOL,o->flags)
GET(Start,Cancel,BOOL,o->cancel)
PUT(Start,Cancel,BOOL,cancel)
GET(Start,NavigationId,UINT64,o->tag)
GET(Done,NavigationId,UINT64,o->tag)
// 答了 4xx、5xx 的也算没成功，错误是 UNKNOWN。
GET(Done,IsSuccess,BOOL,!o->status && (o->flags<400))
GET(Done,WebErrorStatus,int,o->status)
GET(Load,NavigationId,UINT64,o->tag)
GET(Load,IsErrorPage,BOOL,o->handled)
GET(Change,IsNewDocument,BOOL,TRUE)
STR(Message,Source,text[0])
STR(Message,WebMessageAsJson,text[1])
HR Message_TryGetWebMessageAsString(Obj *o,LPWSTR *p)
{
    CHECK(o);
    return o->flags?copy(o->text[2],p):E_INVALIDARG;
}
STR(Popup,Uri,text[0])
GET(Popup,IsUserInitiated,BOOL,o->initiated)
GET(Popup,Handled,BOOL,o->handled)
PUT(Popup,Handled,BOOL,handled)
STR(Permission,Uri,text[0])
GET(Permission,PermissionKind,int,(int)o->flags)
GET(Permission,IsUserInitiated,BOOL,o->initiated)
GET(Permission,State,int,o->status)
// PermissionRequested.State：目前只会拒绝，不能把 ALLOW 当作已经放行。
HR Permission_put_State(Obj *o,int state)
{
    CHECK(o);
    if (state==1) return E_NOTIMPL;
    if (state!=0 && state!=2) return E_INVALIDARG;
    o->status=state; return S_OK;
}
GET(Download,Cancel,BOOL,o->cancel)
PUT(Download,Cancel,BOOL,cancel)
GET(Download,Handled,BOOL,o->handled)
PUT(Download,Handled,BOOL,handled)
STR(Operation,Uri,text[0])
CHILD(Download,DownloadOperation,operation)
#include "resource.h"
#include "files.h"
#include "popup.h"
#include "settings.h"
#include "more.h"
// SDK ServerCertificateErrorDetected：只转告已经失败的导航。绝不接受 ALWAYS_ALLOW。
GET(CertificateError,ErrorStatus,int,(int)o->flags)
STR(CertificateError,RequestUri,text[0])
GET(CertificateError,Action,int,o->status)
HR CertificateError_put_Action(Obj *o,int action)
{
    CHECK(o);
    if (!action) return E_NOTIMPL;
    if (action!=1 && action!=2) return E_INVALIDARG;
    o->status=action; return S_OK;
}
STR(Dialog,Uri,text[0])
STR(Dialog,Message,text[1])
STR(Dialog,DefaultText,text[2])
GET(Dialog,Kind,int,(int)o->flags)
HR Dialog_Accept(Obj *o) { CHECK(o); o->handled=TRUE; return S_OK; }
HR Dialog_get_ResultText(Obj *o,LPWSTR *out)
{
    CHECK(o);
    return copy(o->text[3]?o->text[3]:o->text[2],out);
}
HR Dialog_put_ResultText(Obj *o,LPCWSTR text)
{
    CHECK(o);
    if (!text) return E_POINTER;
    WCHAR *dup=_wcsdup(text);
    if (!dup) return E_OUTOFMEMORY;
    free(o->text[3]); o->text[3]=dup; return S_OK;
}
// SDK Deferral.Complete、ScriptDialogOpening：派发过程本身也占一份，最后一份归还才回答。
// 每个延迟对象持有事件，事件持有控件。关闭后由 WebKit 侧统一取消。
static HRESULT finish_event(Obj *e)
{
    if (--e->waiting) return S_OK;
    Obj *w=e->owner;
    e->owner=NULL;
    HRESULT hr=S_OK;
    switch (e->kind) {
    case Dialog: hr=command(w,ReplyDialog,e->tag,e->handled,e->text[3]?e->text[3]:e->text[2]); break;
    case Menu: hr=command(w,Decide,e->tag,!e->handled,NULL); break;
    case Resource: hr=send_resource(w,e); break;
    case Download: hr=save_download(w,e); break;
    case Popup:
        if (!w->closed && e->operation) hr=Web_Navigate(e->operation,e->text[0]);
        break;
    default: hr=command(w,Decide,e->tag,0,NULL); break;
    }
    release(w);
    return hr;
}
static HRESULT defer_event(Obj *e,Obj **out)
{
    CHECK(e);
    if (!out) return E_POINTER;
    if (!e->waiting || e->waiting==UINT_MAX) return E_FAIL;
    Obj *d=make(Deferred);
    if (!d) return E_OUTOFMEMORY;
    d->owner=e; retain(e); e->waiting++;
    RETURN_VALUE(out,d);
}
HR Deferred_Complete(Obj *o)
{
    CHECK(o);
    if (!o->owner) return E_FAIL;
    Obj *e=o->owner; o->owner=NULL;
    HRESULT hr=finish_event(e);
    release(e); return hr;
}
HR Menu_GetDeferral(Obj *o,Obj **out) { return defer_event(o,out); }
HR Popup_GetDeferral(Obj *o,Obj **out) { return defer_event(o,out); }
HR Resource_GetDeferral(Obj *o,Obj **out) { return defer_event(o,out); }
HR Dialog_GetDeferral(Obj *o,Obj **out) { return defer_event(o,out); }
HR Permission_GetDeferral(Obj *o,Obj **out) { return defer_event(o,out); }
HR Download_GetDeferral(Obj *o,Obj **out) { return defer_event(o,out); }
GET(Key,KeyEventKind,int,o->status)
GET(Key,VirtualKey,UINT,o->flags)
GET(Key,Handled,BOOL,o->handled)
PUT(Key,Handled,BOOL,handled)
HR Web_SetVirtualHostNameToFolderMapping(Obj *o,LPCWSTR host,LPCWSTR path,int access)
{
    if (!host || !*host || !path || !*path) return E_INVALIDARG;
    if (access<0 || access>2) return E_INVALIDARG;
    WCHAR folder[32768];
    DWORD n=GetFullPathNameW(path,32768,folder,NULL);
    if (!n || n>=32768 || _wcsnicmp(folder,L"C:\\",3)) return E_INVALIDARG;
    return send4(o,MapHost,0,access,host,folder+3,NULL,NULL);
}
HR Web_ClearVirtualHostNameToFolderMapping(Obj *o,LPCWSTR host)
{
    return host?command(o,UnmapHost,0,0,host):E_INVALIDARG;
}

// WebView2.idl「AddHostObjectToScript」、Automation「IDispatch::Invoke」。只交给显式登记的对象，
// 方法名经 GetIDsOfNames 查。参数从右往左；只收字符串、数，最多两个。没有同步代理。
HR Web_AddHostObjectToScript(Obj *o,LPCWSTR name,VARIANT *v)
{
    CHECK(o);
    if (!name || !*name || !v || V_VT(v)!=VT_DISPATCH || !V_DISPATCH(v)) return E_INVALIDARG;
    for (Host *h=o->hosts;h;h=h->next) if (!wcscmp(h->name,name)) return E_NOTIMPL;
    Host *h=malloc(sizeof(*h)+2*(wcslen(name)+1));
    if (!h) return E_OUTOFMEMORY;
    HRESULT hr=command(o,AddHost,0,0,name);
    if (FAILED(hr)) { free(h); return hr; }
    wcscpy(h->name,name); h->dispatch=V_DISPATCH(v); IDispatch_AddRef(h->dispatch);
    h->next=o->hosts; o->hosts=h;
    return S_OK;
}
HR Web_RemoveHostObjectFromScript(Obj *o,LPCWSTR name)
{
    CHECK(o);
    if (!name) return E_INVALIDARG;
    for (Host **p=&o->hosts;*p;p=&(*p)->next) {
        Host *h=*p;
        if (wcscmp(h->name,name)) continue;
        *p=h->next;
        IDispatch_Release(h->dispatch); free(h);
        return command(o,DropHost,0,0,name);
    }
    return E_INVALIDARG;
}
static void host_call(Obj *o,Packet *p)
{
    Host *h=o->hosts;
    while (h && wcscmp(h->name,p->text)) h=h->next;
    WCHAR *name=(WCHAR*)next(p->text);
    LPCWSTR arg=next(name);
    VARIANT args[2],result;
    VariantInit(&result);
    DISPPARAMS dp={args,NULL,0,0};
    DISPID id;
    unsigned kind=0;
    WCHAR number[64];
    LPCWSTR text=NULL;
    if (!h || !(o->settings->flags&4) || p->value>2) goto done;
    for (unsigned i=0;i<p->value;i++,arg=next(arg)) {
        VARIANT *v=&args[p->value-i-1];
        VariantInit(v);
        dp.cArgs++;
        if (*arg==L's') {
            V_VT(v)=VT_BSTR; V_BSTR(v)=SysAllocString(arg+1);
            if (!V_BSTR(v)) goto done;
        } else if (*arg==L'n') {
            V_VT(v)=VT_R8; V_R8(v)=wcstod(arg+1,NULL);
        } else goto done;
    }
    IDispatch *d=h->dispatch;
    IDispatch_AddRef(d);
    HRESULT hr=IDispatch_GetIDsOfNames(d,&IID_NULL,&name,1,LOCALE_USER_DEFAULT,&id);
    if (SUCCEEDED(hr) && !o->closed)
        hr=IDispatch_Invoke(d,id,&IID_NULL,LOCALE_USER_DEFAULT,DISPATCH_METHOD,&dp,&result,NULL,NULL);
    IDispatch_Release(d);
    if (SUCCEEDED(hr)) {
        if (V_VT(&result)==VT_BSTR) { text=V_BSTR(&result); kind=1; }
        else if (V_VT(&result)==VT_I4 || V_VT(&result)==VT_R8) {
            swprintf(number,64,L"%.17g",V_VT(&result)==VT_I4?(double)V_I4(&result):V_R8(&result));
            text=number; kind=2;
        } else if (V_VT(&result)==VT_EMPTY) kind=3;
    }
done:
    command(o,ReplyHost,p->tag,kind,text);
    VariantClear(&result);
    for (unsigned i=0;i<dp.cArgs;i++) VariantClear(&args[p->value-i-1]);
}

STR(Cookie,Name,text[0])
STR(Cookie,Value,text[1])
STR(Cookie,Domain,text[2])
STR(Cookie,Path,text[3])
GET(Cookie,IsSecure,BOOL,o->visible)
PUT(Cookie,IsSecure,BOOL,visible)
GET(Cookie,IsHttpOnly,BOOL,o->handled)
PUT(Cookie,IsHttpOnly,BOOL,handled)
// SDK Cookie.Expires 是 Unix 秒，-1 才是会话 Cookie。SameSite 默认 Lax。
GET(Cookie,IsSession,BOOL,o->expires==-1)
GET(Cookie,Expires,double,o->expires)
HR Cookie_put_Expires(Obj *o,double v)
{
    CHECK(o);
    if (!isfinite(v) || (v<0 && v!=-1)) return E_INVALIDARG;
    o->expires=v; return S_OK;
}
HR Cookie_get_SameSite(Obj *o,int *p)
{
    CHECK(o);
    // Foundation 没给出策略时，不能把未知当成显式 None。
    if (o->status==3) return E_NOTIMPL;
    RETURN_VALUE(p,o->status);
}
HR Cookie_put_SameSite(Obj *o,int v)
{
    CHECK(o);
    if (v<0 || v>2) return E_INVALIDARG;
    o->status=v; return S_OK;
}
HR Cookie_put_Value(Obj *o,LPCWSTR s)
{
    CHECK(o);
    if (!s) return E_INVALIDARG;
    WCHAR *v=_wcsdup(s);
    if (!v) return E_OUTOFMEMORY;
    free(o->text[1]); o->text[1]=v;
    return S_OK;
}
HR Cookies_CreateCookie(Obj *o,LPCWSTR name,LPCWSTR value,LPCWSTR domain,LPCWSTR path,Obj **out)
{
    CHECK(o);
    if (!name || !*name || !value || !domain || !*domain || !path || !out) return E_INVALIDARG;
    Obj *c=make(Cookie);
    if (!c) return E_OUTOFMEMORY;
    c->expires=-1; c->status=1;
    LPCWSTR fields[]={name,value,domain,path};
    for (int i=0;i<4;i++) if (!(c->text[i]=_wcsdup(fields[i]))) { release(c); return E_OUTOFMEMORY; }
    RETURN_VALUE(out,c);
}
// CookieManager.CopyCookie：复制后的值和安全标记可独立修改。
HR Cookies_CopyCookie(Obj *o,Obj *c,Obj **out)
{
    CHECK(o);
    if (!c || !out) return E_POINTER;
    if (c->v!=tables[Cookie]) return E_NOTIMPL;
    HRESULT hr=Cookies_CreateCookie(o,c->text[0],c->text[1],c->text[2],c->text[3],out);
    if (SUCCEEDED(hr)) {
        (*out)->visible=c->visible; (*out)->handled=c->handled;
        (*out)->expires=c->expires; (*out)->status=c->status;
    }
    return hr;
}
static HRESULT write_cookie(Obj *o,Obj *c,unsigned op)
{
    CHECK(o);
    if (!c || c->v!=tables[Cookie]) return E_INVALIDARG;
    if (op==SetCookie && !c->status && !c->visible) return E_INVALIDARG;
    if (op==SetCookie && (c->handled || !c->status || c->status==3)) return E_NOTIMPL;
    return send_fields(o->web,op,0,!!c->visible+2*!!c->handled+4*c->status,c->expires,
                       c->text[0],c->text[1],c->text[2],c->text[3]);
}
HR Cookies_AddOrUpdateCookie(Obj *o,Obj *c) { return write_cookie(o,c,SetCookie); }
HR Cookies_DeleteCookie(Obj *o,Obj *c) { return write_cookie(o,c,DropCookie); }
HR Cookies_DeleteCookies(Obj *o,LPCWSTR name,LPCWSTR uri)
{
    CHECK(o);
    if (!name || !*name || !uri || !*uri) return E_INVALIDARG;
    return send4(o->web,DeleteUri,0,0,uri,name,NULL,NULL);
}
HR Cookies_DeleteCookiesWithDomainAndPath(Obj *o,LPCWSTR name,LPCWSTR domain,LPCWSTR path)
{
    CHECK(o);
    if (!name || !*name) return E_INVALIDARG;
    return send4(o->web,DeletePair,0,0,NULL,name,domain,path);
}
HR Cookies_DeleteAllCookies(Obj *o) { CHECK(o); return command(o->web,ClearCookies,0,0,NULL); }
HR Cookies_GetCookies(Obj *o,LPCWSTR uri,Handler *h)
{
    CHECK(o);
    return h?pending(o->web,CookieResult,h,GetJar,uri):E_POINTER;
}
GET(List,Count,UINT32,o->count)
HR List_GetValueAtIndex(Obj *o,UINT32 i,Obj **p)
{
    CHECK(o);
    return i<o->count?give(o->items[i],p):E_INVALIDARG;
}
static void answer(Obj *o,Packet *p)
{
    unsigned kind=p->op==Evaluated?ScriptResult:CookieResult;
    Link *l=take(o,kind,p->tag);
    if (!l && kind==ScriptResult && (l=take(o,ScriptAnswer,p->tag))) {
        // ExecuteScriptWithResult：value 的 1 是抛了异常，2 是结果本来就是字符串。
        Obj *a=make(Answer);
        if (a) {
            a->flags=p->value&1; a->handled=!!(p->value&2);
            a->text[0]=_wcsdup(p->text); a->text[1]=_wcsdup(next(p->text));
        }
        BOOL ok=a && a->text[0] && a->text[1];
        l->handler->v->complete(l->handler,ok?S_OK:E_OUTOFMEMORY,ok?a:NULL);
        if (a) release(a);
        unlink_one(l);
        return;
    }
    if (!l) return;
    if (kind==CookieResult && !l->data) l->data=make(List);
    // GetCookies 不能把半张表当作成功结果。
    if (p->op==JarEnd && p->value) l->written=E_FAIL;
    if (p->op==CookieItem && !l->data) {
        l->written=E_OUTOFMEMORY;
        l->next=o->links; o->links=l;
        return;
    }
    if (p->op==CookieItem && l->data) {
        Obj *c=NULL, *list=l->data;
        LPCWSTR a=p->text,b=next(a),d=next(b);
        if (SUCCEEDED(Cookies_CreateCookie(o->cookies,a,b,d,next(d),&c))) {
            c->expires=p->expires; c->status=(p->value>>2)&3;
            c->visible=p->value&1; c->handled=!!(p->value&2);
            Obj **more=realloc(list->items,(list->count+1)*sizeof(Obj*));
            if (more) { list->items=more; more[list->count++]=c; }
            else { release(c); l->written=E_OUTOFMEMORY; }
        } else l->written=E_FAIL;
        l->next=o->links; o->links=l;
        return;
    }
    const void *result=kind==ScriptResult?(const void*)p->text:l->data;
    HRESULT hr=FAILED(l->written)?l->written:result?S_OK:E_OUTOFMEMORY;
    l->handler->v->complete(l->handler,hr,SUCCEEDED(hr)?result:NULL);
    unlink_one(l);
}
// Controller.ZoomFactor：Ctrl+0 和换页都恢复程序指定的默认值。换页的事件紧接 ContentLoading。
static void reset_zoom(Obj *w)
{
    Obj *ctl=w->ctl;
    if (ctl && ctl->zoom!=ctl->default_zoom && SUCCEEDED(layout(ctl,ctl->bounds,ctl->default_zoom)))
        fire(ctl,ZoomFactorChanged,NULL);
}
// 微软《Navigation events》：Starting 可撤，提交后依次 SourceChanged、ContentLoading、HistoryChanged。
// WebKit 的 policy 回答、异步脚本返回和消息都在这个 STA 上分发。
static void receive(Obj *w,Packet *p)
{
    if (p->op==PdfData || p->op==PdfEnd || p->op==DownloadData || p->op==DownloadEnd) {
        file_event(w,p); return;
    }
    if (p->op==ResponseReceived) { receipt(w,p); return; }
    if (p->op==Asked) { asked(w,p); return; }
    if (p->op==Cleared) {
        Link *l=take(w,ClearResult,p->tag);
        if (l) { l->handler->v->preview(l->handler,S_OK); unlink_one(l); }
        return;
    }
    if (p->op==PreviewData || p->op==PreviewEnd) { preview(w,p); return; }
    // Controller.MoveFocusRequestedEventArgs.Handled：宿主没接手才找下一站，否则在页内循环。
    if (p->op==TabOut) {
        Obj *e=make(Move), *ctl=w->ctl;
        if (!e) return;
        retain(ctl);
        e->status=p->value;
        fire(ctl,MoveFocusRequested,e);
        if (!ctl->closed) {
            HWND root=GetAncestor(ctl->parent,GA_ROOT);
            HWND child=root==ctl->parent?NULL:ctl->parent;
            HWND to=e->handled?NULL:GetNextDlgTabItem(root,child,e->status==2);
            if (to && to!=ctl->parent) SetFocus(to);
            if (e->handled || (to && GetFocus()==to)) command(w,LeaveFocus,0,0,NULL);
            else Ctl_MoveFocus(ctl,e->status);
        }
        release(ctl); release(e); return;
    }
    if (p->op==FocusIn || p->op==FocusOut) {
        fire(w->ctl,p->op==FocusIn?GotFocus:LostFocus,NULL); return;
    }
    if (p->op==UserZoom) {
        if (p->value) { reset_zoom(w); return; }
        double z=p->zoom*w->ctl->monitor/w->ctl->raster;
        if (isfinite(z) && z>0 && w->ctl->zoom!=z) {
            w->ctl->zoom=z;
            fire(w->ctl,ZoomFactorChanged,NULL);
        }
        return;
    }
    if (p->op==Fullscreen) {
        if (w->fullscreen!=!!p->value) {
            w->fullscreen=!!p->value; fire(w,ContainsFullScreenElementChanged,NULL);
        }
        return;
    }
    LPCWSTR a=p->text,b=next(a),c=next(b);
    if (p->op==Evaluated || p->op==CookieItem || p->op==JarEnd) { answer(w,p); return; }
    if (p->op==HostCall) { host_call(w,p); return; }
    if (p->op==Closing) { fire(w,WindowCloseRequested,NULL); return; }
    if (p->op==Titled) {
        if (!wcscmp(a,w->text[1]?w->text[1]:L"")) return;
        WCHAR *title=_wcsdup(a);
        if (!title) return;
        free(w->text[1]); w->text[1]=title;
        fire(w,DocumentTitleChanged,NULL);
        return;
    }
    enum Kind k;
    switch (p->op) {
    case Ready: k=Dom; break;
    case Starting: case FrameStarting: k=Start; break;
    case Committed: k=Change; break;
    case Finished: k=Done; break;
    case Received: k=Message; break;
    case MenuOpening: k=Menu; break;
    case NewWindow: k=Popup; break;
    case AskPermission: k=Permission; break;
    case Downloading: k=Download; break;
    case ShowDialog: k=Dialog; break;
    case BadCertificate: k=CertificateError; break;
    case RendererGone: k=Failure; break;
    case Accelerator: k=Key; break;
    default: return;
    }
    Obj *e=make(k);
    if (!e) return;
    e->tag=p->tag; e->flags=p->value;
    e->text[0]=_wcsdup(a); e->text[1]=_wcsdup(b); e->text[2]=_wcsdup(c);
    if (!e->text[0] || !e->text[1] || !e->text[2]) { release(e); return; }
    switch (k) {
    case Dom: fire(w,DOMContentLoaded,e); break;
    case Start: {
        if (p->op==FrameStarting) {
            e->headers=make(Headers); e->initiated=!!(p->value&1); e->status=2;
            fire(w,FrameNavigationStarting,e);
            command(w,Decide,p->tag,!e->cancel,NULL);
            break;
        }
        // SDK NavigationStarting.RequestHeaders 和 WebResourceRequested.Request 共用一份。
        Obj *r=NULL;
        if (FAILED(Env_CreateWebResourceRequest(w->env,a,*b?b:L"GET",NULL,c,&r)) ||
            FAILED(read_body(next(c),&r->content))) {
            if (r) release(r);
            command(w,Decide,p->tag,0,NULL); break;
        }
        r->flags=p->value&4; e->status=(p->value>>3)&3;
        e->headers=r->headers; retain(e->headers);
        e->initiated=!!(p->value&1); e->flags=!!(p->value&2);
        fire(w,NavigationStarting,e);
        if (w->closed || e->cancel) {
            command(w,Decide,p->tag,0,NULL); release(r); break;
        }
        Obj *args=make(Resource);
        if (!args) { command(w,Decide,p->tag,0,NULL); release(r); break; }
        args->tag=p->tag; args->status=1; args->request=r;
        args->owner=w; retain(w); args->waiting=1;
        // 走代理的主机等请求真来了再问（asked），那时头和正文都齐。
        if (!(p->value&32)) for (Filter *f=w->filters;f;f=f->next) if (f->context<2 && matches(f->pattern,a)) {
            fire(w,WebResourceRequested,args); break;
        }
        finish_event(args); release(args);
        break;
    }
    case Change: {
        BOOL changed=wcscmp(w->text[0],a)!=0;
        WCHAR *uri=_wcsdup(a);
        if (uri) { free(w->text[0]); w->text[0]=uri; }
        w->flags=p->value&3;
        if (changed) fire(w,SourceChanged,e);
        w->loaded=TRUE;
        Obj *load=make(Load);
        if (load) { load->tag=p->tag; load->handled=!!(p->value&4); fire(w,ContentLoading,load); release(load); }
        reset_zoom(w);
        fire(w,HistoryChanged,NULL);
        break;
    }
    case Done: e->status=p->value; e->flags=p->left; fire(w,NavigationCompleted,e); break;
    case Message: if (w->settings->flags&2) fire(w,WebMessageReceived,e); break;
    case Popup:
        e->headers=make(Features);
        if (e->headers) {
            e->headers->bounds=(RECT){p->left,p->top,p->right,p->bottom};
            e->headers->flags=p->value; e->initiated=p->value&1;
            e->owner=w; retain(w); e->waiting=1;
            fire(w,NewWindowRequested,e); finish_event(e);
        }
        break;
    case Menu:
        if (!menu_args(e,p)) { command(w,Decide,e->tag,0,NULL); break; }
        e->owner=w; retain(w); e->waiting=1;
        fire(w,ContextMenuRequested,e); finish_event(e);
        break;
    case Failure: fire(w,ProcessFailed,e); break;
    case CertificateError:
        e->status=2;
        fire(w,ServerCertificateErrorDetected,e);
        break;
    case Permission: case Download: case Dialog:
        if (k==Download && !init_download(w,e,p)) { command(w,CancelDownload,e->tag,0,NULL); break; }
        e->owner=w; retain(w); e->waiting=1;
        fire(w,k==Dialog?ScriptDialogOpening:k==Permission?PermissionRequested:DownloadStarting,e);
        finish_event(e);
        break;
    case Key:
        e->flags=p->value&0xffff; e->status=p->value>>16; e->initiated=!!p->left;
        fire(w->ctl,AcceleratorKeyPressed,e);
        command(w,AnswerKey,p->tag,!e->handled+2*e->cancel,NULL);
        break;
    default: break;
    }
    release(e);
}
