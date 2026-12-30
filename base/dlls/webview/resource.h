// SPDX-License-Identifier: LGPL-2.1-or-later
// SDK Environment2、WebResourceRequest/Response、HttpRequestHeaders、HttpResponseHeaders、
// HttpHeadersCollectionIterator。名称按 RFC 9110 不分大小写，保留重复字段和原来的顺序。
static HRESULT replace(WCHAR **field,LPCWSTR value)
{
    if (!value) return E_POINTER;
    WCHAR *s=_wcsdup(value);
    if (!s) return E_OUTOFMEMORY;
    free(*field); *field=s;
    return S_OK;
}
static BOOL token_name(LPCWSTR name)
{
    if (!name || !*name) return FALSE;
    for (;*name;name++) if (*name<=32 || *name>=127 || wcschr(L"()<>@,;:\\\"/[]?={}",*name)) return FALSE;
    return TRUE;
}
static HRESULT append_item(Obj *o,Obj *item,unsigned i)
{
    if (i>o->count) return E_INVALIDARG;
    if (o->count>=1024) return E_OUTOFMEMORY;
    Obj **items=realloc(o->items,(o->count+1)*sizeof(*items));
    if (!items) return E_OUTOFMEMORY;
    o->items=items;
    memmove(items+i+1,items+i,(o->count-i)*sizeof(*items));
    items[i]=item; retain(item); o->count++;
    return S_OK;
}
static void remove_item(Obj *o,unsigned i)
{
    Obj *old=o->items[i];
    memmove(o->items+i,o->items+i+1,(--o->count-i)*sizeof(*o->items));
    release(old);
}
static HRESULT header(Obj *o,LPCWSTR name,LPCWSTR value,BOOL set)
{
    CHECK(o);
    if (!token_name(name) || !value || wcspbrk(value,L"\r\n")) return E_INVALIDARG;
    Obj *item=make(Headers);
    if (!item) return E_OUTOFMEMORY;
    item->text[0]=_wcsdup(name); item->text[1]=_wcsdup(value);
    HRESULT hr=item->text[0] && item->text[1]?append_item(o,item,o->count):E_OUTOFMEMORY;
    release(item);
    if (FAILED(hr)) return hr;
    if (set) for (unsigned i=o->count-1;i;i--)
        if (!_wcsicmp(o->items[i-1]->text[0],name)) remove_item(o,i-1);
    o->dirty=TRUE; o->serial++;
    return S_OK;
}
HR Headers_SetHeader(Obj *o,LPCWSTR name,LPCWSTR v) { return header(o,name,v,TRUE); }
HR ReplyHeaders_AppendHeader(Obj *o,LPCWSTR name,LPCWSTR v) { return header(o,name,v,FALSE); }
HR Headers_RemoveHeader(Obj *o,LPCWSTR name)
{
    CHECK(o);
    if (!token_name(name)) return E_INVALIDARG;
    for (unsigned i=o->count;i;i--) if (!_wcsicmp(o->items[i-1]->text[0],name)) {
        remove_item(o,i-1); o->dirty=TRUE; o->serial++;
    }
    return S_OK;
}
static HRESULT parse_headers(Obj *o,LPCWSTR raw)
{
    if (!raw || !*raw) return S_OK;
    WCHAR *buf=_wcsdup(raw);
    if (!buf) return E_OUTOFMEMORY;
    HRESULT hr=S_OK;
    for (WCHAR *p=buf;*p;) {
        // 文档说各行用 CRLF 隔开。wry、go-webview2 只给 LF，在真的上面也照用。
        WCHAR *end=wcschr(p,L'\n');
        if (end) { *end=0; if (end>p && end[-1]=='\r') end[-1]=0; }
        if (*p) {
            WCHAR *v=wcschr(p,L':');
            if (!v) { hr=E_INVALIDARG; break; }
            *v++=0;
            while (*v==' ' || *v=='\t') v++;
            hr=header(o,p,v,FALSE);
            if (FAILED(hr)) break;
        }
        if (!end) break;
        p=end+1;
    }
    free(buf); o->dirty=FALSE;
    return hr;
}
static WCHAR *serialize(Obj *o)
{
    size_t n=1;
    for (unsigned i=0;i<o->count;i++) {
        Obj *h=o->items[i];
        n+=wcslen(h->text[0])+wcslen(h->text[1])+4;
        if (n>60000) return NULL;
    }
    WCHAR *s=calloc(n,sizeof(WCHAR));
    if (!s) return NULL;
    WCHAR *at=s;
    for (unsigned i=0;i<o->count;i++) {
        Obj *h=o->items[i];
        wcscpy(at,h->text[0]); at+=wcslen(at);
        wcscpy(at,L": "); at+=2;
        wcscpy(at,h->text[1]); at+=wcslen(at);
        wcscpy(at,L"\r\n"); at+=2;
    }
    return s;
}
static HRESULT iterator(Obj *o,LPCWSTR name,Obj **out)
{
    CHECK(o);
    if (!out) return E_POINTER;
    *out=NULL;
    Obj *it=make(Iterator);
    if (!it) return E_OUTOFMEMORY;
    for (unsigned i=0;i<o->count;i++) {
        Obj *h=o->items[i];
        if (name && _wcsicmp(name,h->text[0])) continue;
        HRESULT hr=append_item(it,h,it->count);
        if (FAILED(hr)) { release(it); return hr; }
    }
    it->owner=o; retain(o); it->serial=o->serial;
    RETURN_VALUE(out,it);
}
HR Headers_GetIterator(Obj *o,Obj **out) { return iterator(o,NULL,out); }
HR Headers_GetHeaders(Obj *o,LPCWSTR key,Obj **out) { return key?iterator(o,key,out):E_POINTER; }
HR Headers_Contains(Obj *o,LPCWSTR key,BOOL *out)
{
    CHECK(o);
    if (!key || !out) return E_POINTER;
    for (unsigned i=0;i<o->count;i++) if (!_wcsicmp(key,o->items[i]->text[0])) RETURN_VALUE(out,TRUE);
    RETURN_VALUE(out,FALSE);
}
HR Headers_GetHeader(Obj *o,LPCWSTR key,LPWSTR *out)
{
    CHECK(o);
    if (!out || !key) return E_POINTER;
    *out=NULL;
    // 缺失、重名和创建迭代器后改表的行为留待 tools/nt-answers/webmore.c。
    LPCWSTR value=NULL;
    for (unsigned i=0;i<o->count;i++) {
        if (_wcsicmp(key,o->items[i]->text[0])) continue;
        if (value) return E_NOTIMPL;
        value=o->items[i]->text[1];
    }
    return value?copy(value,out):E_NOTIMPL;
}
#define ReplyHeaders_GetHeader Headers_GetHeader
#define ReplyHeaders_GetHeaders Headers_GetHeaders
#define ReplyHeaders_Contains Headers_Contains
#define ReplyHeaders_GetIterator Headers_GetIterator
HR Iterator_get_HasCurrentHeader(Obj *o,BOOL *out)
{
    CHECK(o);
    if (!out) return E_POINTER;
    *out=FALSE;
    if (o->owner->serial!=o->serial) return E_NOTIMPL;
    RETURN_VALUE(out,o->tag<o->count);
}
HR Iterator_MoveNext(Obj *o,BOOL *out)
{
    CHECK(o);
    if (!out) return E_POINTER;
    *out=FALSE;
    if (o->owner->serial!=o->serial) return E_NOTIMPL;
    if (o->tag<o->count) o->tag++;
    RETURN_VALUE(out,o->tag<o->count);
}
HR Iterator_GetCurrentHeader(Obj *o,LPWSTR *name,LPWSTR *value)
{
    CHECK(o);
    if (!name || !value) return E_POINTER;
    *name=*value=NULL;
    if (o->owner->serial!=o->serial) return E_NOTIMPL;
    if (o->tag>=o->count) return E_FAIL;
    Obj *h=o->items[o->tag];
    HRESULT hr=copy(h->text[0],name);
    if (SUCCEEDED(hr)) hr=copy(h->text[1],value);
    if (FAILED(hr)) { CoTaskMemFree(*name); *name=NULL; }
    return hr;
}

CHILD(Request,Headers,headers)
CHILD(Reply,Headers,headers)
CHILD(ReplyView,Headers,headers)
CHILD(Start,RequestHeaders,headers)
CHILD(Resource,Request,request)
CHILD(Receipt,Request,request)
CHILD(Receipt,Response,response)
STR(Request,Uri,text[0])
STR(Request,Method,text[1])
STR(Reply,ReasonPhrase,text[0])
STR(ReplyView,ReasonPhrase,text[0])
GET(Reply,StatusCode,int,o->status)
GET(ReplyView,StatusCode,int,o->status)
GET(Resource,ResourceContext,int,o->status)
HR Request_put_Uri(Obj *o,LPCWSTR s)
{
    CHECK(o);
    if (!s || !wcschr(s,L':') || wcspbrk(s,L"\r\n")) return E_INVALIDARG;
    o->dirty=TRUE; return replace(&o->text[0],s);
}
HR Request_put_Method(Obj *o,LPCWSTR s)
{
    CHECK(o);
    if (!token_name(s)) return E_INVALIDARG;
    o->dirty=TRUE; return replace(&o->text[1],s);
}
HR Request_get_Content(Obj *o,IStream **out)
{
    CHECK(o);
    if (!out) return E_POINTER;
    *out=NULL;
    if (o->flags&4) return E_NOTIMPL;
    *out=o->content;
    if (*out) IStream_AddRef(*out);
    return S_OK;
}
HR Request_put_Content(Obj *o,IStream *stream)
{
    CHECK(o);
    if (stream) IStream_AddRef(stream);
    IStream *old=o->content;
    o->content=stream; o->dirty=TRUE; o->flags&=~4;
    if (old) IStream_Release(old);
    return S_OK;
}
#define Reply_get_Content Request_get_Content
#define Reply_put_Content Request_put_Content
HR Reply_put_StatusCode(Obj *o,int code)
{
    CHECK(o);
    if (code<100 || code>599) return E_INVALIDARG;
    o->status=code; return S_OK;
}
HR Reply_put_ReasonPhrase(Obj *o,LPCWSTR s)
{
    CHECK(o);
    return !s || wcspbrk(s,L"\r\n")?E_INVALIDARG:replace(&o->text[0],s);
}
HR Env_CreateWebResourceRequest(Obj *o,LPCWSTR uri,LPCWSTR method,IStream *body,LPCWSTR raw,Obj **out)
{
    CHECK(o);
    if (!out) return E_POINTER;
    *out=NULL;
    Obj *r=make(Request);
    if (!r) return E_OUTOFMEMORY;
    r->headers=make(Headers);
    HRESULT hr=r->headers?parse_headers(r->headers,raw):E_OUTOFMEMORY;
    if (SUCCEEDED(hr)) hr=Request_put_Uri(r,uri);
    if (SUCCEEDED(hr)) hr=Request_put_Method(r,method);
    if (SUCCEEDED(hr)) hr=Request_put_Content(r,body);
    if (FAILED(hr)) { release(r); return hr; }
    r->dirty=FALSE;
    RETURN_VALUE(out,r);
}
HR Env_CreateWebResourceResponse(Obj *o,IStream *body,int code,LPCWSTR reason,LPCWSTR raw,Obj **out)
{
    CHECK(o);
    if (!out) return E_POINTER;
    *out=NULL;
    Obj *r=make(Reply);
    if (!r) return E_OUTOFMEMORY;
    r->headers=make(ReplyHeaders);
    HRESULT hr=r->headers?parse_headers(r->headers,raw):E_OUTOFMEMORY;
    if (SUCCEEDED(hr)) hr=Reply_put_StatusCode(r,code);
    if (SUCCEEDED(hr)) hr=Reply_put_ReasonPhrase(r,reason);
    if (SUCCEEDED(hr)) hr=Reply_put_Content(r,body);
    if (FAILED(hr)) { release(r); return hr; }
    RETURN_VALUE(out,r);
}
HR Resource_get_Response(Obj *o,Obj **out)
{
    CHECK(o);
    if (!o->response) RETURN_VALUE(out,NULL);
    return give(o->response,out);
}
HR Resource_put_Response(Obj *o,Obj *r)
{
    CHECK(o);
    if (r && r->v!=tables[Reply]) return E_INVALIDARG;
    if (r) { CHECK(r); retain(r); }
    Obj *old=o->response; o->response=r;
    if (old) release(old);
    return S_OK;
}
// SDK WebResourceResponseView.GetContent：非本地响应拿不到 WebKit 的正文，不重复发起请求。
HR ReplyView_GetContent(Obj *o,Handler *h)
{
    CHECK(o);
    if (!h) return E_POINTER;
    if (!o->content) return E_NOTIMPL;
    CHECK(o->owner);
    return later(o->owner,h,o,S_OK,NULL,NULL);
}
// ISequentialStream::Read。用十六进制穿过四个 UTF-16 字段，不能丢掉正文中的零字节。
static HRESULT encode_body(IStream *stream,WCHAR **out)
{
    *out=NULL;
    if (!stream) return S_OK;
    IStream_AddRef(stream);
    static const WCHAR hex[]=L"0123456789abcdef";
    size_t used=0;
    HRESULT hr=S_OK;
    for (;;) {
        BYTE data[4096]; ULONG n=0;
        hr=IStream_Read(stream,data,sizeof(data),&n);
        if (FAILED(hr) || n>sizeof(data)) { hr=E_FAIL; break; }
        if (!n) break;
        if (used+2*n>WV_MOST/4) { hr=E_OUTOFMEMORY; break; }
        WCHAR *buf=realloc(*out,(used+2*n+1)*sizeof(WCHAR));
        if (!buf) { hr=E_OUTOFMEMORY; break; }
        *out=buf;
        for (ULONG i=0;i<n;i++) { buf[used++]=hex[data[i]>>4]; buf[used++]=hex[data[i]&15]; }
        buf[used]=0;
        if (hr==S_FALSE) break;
    }
    IStream_Release(stream);
    return FAILED(hr)?hr:S_OK;
}
// WebResourceResponse.Content：读到头，原样交过去。先按流自己报的长度留地方，不报的边读边长。
static HRESULT supply(Obj *w,Obj *r,unsigned tag)
{
    WCHAR *raw=serialize(r->headers);
    if (!raw) return E_OUTOFMEMORY;
    IStream *s=r->content;
    STATSTG st;
    size_t used=0,room=0;
    BYTE *body=NULL;
    HRESULT hr=S_OK;
    if (s) {
        IStream_AddRef(s);
        room=SUCCEEDED(IStream_Stat(s,&st,STATFLAG_NONAME)) && st.cbSize.QuadPart<WV_MOST?(size_t)st.cbSize.QuadPart+1:65536;
        body=malloc(room);
        while (body) {
            ULONG n=0,want=room-used>1<<20?1<<20:(ULONG)(room-used);
            hr=IStream_Read(s,body+used,want,&n);
            if (FAILED(hr) || n>want) { hr=E_FAIL; break; }
            used+=n;
            if (!n || hr==S_FALSE) break;
            if (used<room) continue;
            if (room>=WV_MOST) { hr=E_OUTOFMEMORY; break; }
            BYTE *more=realloc(body,room*=2);
            if (!more) { hr=E_OUTOFMEMORY; break; }
            body=more;
        }
        if (!body) hr=E_OUTOFMEMORY;
        IStream_Release(s);
    }
    int size;
    Packet *p=FAILED(hr)?NULL:packet_with(SupplyResponse,tag,r->status,r->text[0],NULL,raw,NULL,used,&size);
    if (p) {
        BYTE *at=(BYTE*)next(next(next(next(p->text))));
        if (used) memcpy(at,body,used);
        hr=send_packet(w,p,size);
    } else if (SUCCEEDED(hr)) hr=E_OUTOFMEMORY;
    free(body); free(raw);
    return hr;
}
static HRESULT transmit(Obj *w,Obj *r,unsigned op,unsigned tag)
{
    WCHAR *body=NULL,*raw=serialize(r->headers);
    if (!raw) return E_OUTOFMEMORY;
    HRESULT hr=encode_body(r->content,&body);
    if (SUCCEEDED(hr)) hr=send4(w,op,tag,r->status,r->text[0],r->text[1],raw,body);
    free(body); free(raw); return hr;
}
HR Web_NavigateWithWebResourceRequest(Obj *o,Obj *r)
{
    CHECK(o);
    if (!r || r->v!=tables[Request]) return E_INVALIDARG;
    CHECK(r);
    if (_wcsicmp(r->text[1],L"GET") && _wcsicmp(r->text[1],L"POST")) return E_INVALIDARG;
    if (!_wcsicmp(r->text[1],L"POST") && _wcsnicmp(r->text[0],L"https://",8) &&
        _wcsnicmp(r->text[0],L"http://",7)) return E_INVALIDARG;
    return transmit(o,r,SendRequest,0);
}
// 认领哪些主机由 Mac 那边算（ADR 0403），整张表一次给过去。
static HRESULT send_filters(Obj *w)
{
    size_t n=1;
    for (Filter *f=w->filters;f;f=f->next) n+=wcslen(f->pattern)+1;
    WCHAR *s=malloc(n*sizeof(WCHAR)),*at=s;
    if (!s) return E_OUTOFMEMORY;
    *at=0;
    for (Filter *f=w->filters;f;f=f->next) at+=wsprintfW(at,L"%s",f->pattern),*at++=f->next?'\n':0;
    command(w,SetFilters,0,0,s);
    free(s);
    return S_OK;
}
// SDK AddWebResourceRequestedFilter，_22 的 …WithRequestSourceKinds。空指针等于空串，什么也对不上。
// 同一个请求命中多个只交一次。
HR Web_AddWebResourceRequestedFilterWithRequestSourceKinds(Obj *o,LPCWSTR pattern,int context,int kinds)
{
    CHECK(o);
    if (context<0 || context>16 || !kinds) return E_INVALIDARG;
    if (!pattern) pattern=L"";
    if (wcspbrk(pattern,L"\r\n")) return E_INVALIDARG;
    Filter *f=malloc(sizeof(Filter)+(wcslen(pattern)+1)*sizeof(WCHAR));
    if (!f) return E_OUTOFMEMORY;
    f->context=context; f->kinds=kinds; wcscpy(f->pattern,pattern);
    f->next=o->filters; o->filters=f;
    return send_filters(o);
}
HR Web_RemoveWebResourceRequestedFilterWithRequestSourceKinds(Obj *o,LPCWSTR pattern,int context,int kinds)
{
    CHECK(o);
    if (!pattern) pattern=L"";
    for (Filter **at=&o->filters;*at;at=&(*at)->next) {
        Filter *f=*at;
        if (context!=f->context || !(f->kinds&kinds) || wcscmp(pattern,f->pattern)) continue;
        if (!(f->kinds&=~kinds)) { *at=f->next; free(f); }
        return send_filters(o);
    }
    return E_INVALIDARG;
}
HR Web_AddWebResourceRequestedFilter(Obj *o,LPCWSTR pattern,int context)
{
    return Web_AddWebResourceRequestedFilterWithRequestSourceKinds(o,pattern,context,-1);
}
HR Web_RemoveWebResourceRequestedFilter(Obj *o,LPCWSTR pattern,int context)
{
    return Web_RemoveWebResourceRequestedFilterWithRequestSourceKinds(o,pattern,context,-1);
}
static BOOL matches(LPCWSTR f,LPCWSTR s)
{
    LPCWSTR retry=NULL,at=NULL;
    while (*s && *s!='#') {
        if (*f=='*') { retry=++f; at=s; }
        else if (*f=='?' || (*f=='\\' && f[1]==*s) || (*f!='\\' && *f==*s)) {
            if (*f=='\\') f++;
            s++; f++;
        } else if (retry) { f=retry; s=++at; }
        else return FALSE;
    }
    while (*f=='*') f++;
    return !*f;
}
// 从 WKNavigationAction.request 取可以公开读到的正文。只传副本，不保存 Mac 指针。
static HRESULT read_body(LPCWSTR text,IStream **out)
{
    if (!*text) return S_OK;
    size_t n=wcslen(text);
    if (n%2) return E_INVALIDARG;
    BYTE *buf=calloc(n/2,1);
    if (!buf) return E_OUTOFMEMORY;
    for (size_t i=0;i<n;i++) {
        WCHAR c=text[i];
        if (!((c>='0' && c<='9') || (c>='a' && c<='f'))) { free(buf); return E_INVALIDARG; }
        buf[i/2]=buf[i/2]*16+(c<='9'?c-'0':c-'a'+10);
    }
    HRESULT hr=CreateStreamOnHGlobal(NULL,TRUE,out);
    ULONG wrote=0;
    if (SUCCEEDED(hr)) hr=IStream_Write(*out,buf,n/2,&wrote);
    if (SUCCEEDED(hr) && wrote!=n/2) hr=STG_E_WRITEFAULT;
    LARGE_INTEGER zero={0};
    if (SUCCEEDED(hr)) hr=IStream_Seek(*out,zero,STREAM_SEEK_SET,NULL);
    free(buf); return hr;
}
static void receipt(Obj *w,Packet *p)
{
    LPCWSTR uri=p->text,raw=next(next(uri)),body=next(raw);
    WCHAR *method=p->text+wcslen(uri)+1,*reason=wcschr(method,L'\n');
    if (reason) *reason++=0;
    Obj *e=make(Receipt),*v=make(ReplyView);
    if (e && v) {
        e->response=v; retain(v); v->owner=w; retain(w);
        v->status=p->value; v->headers=make(ReplyHeaders);
        if (reason) v->text[0]=_wcsdup(reason);
        if (v->headers && SUCCEEDED(parse_headers(v->headers,raw)) &&
            SUCCEEDED(Env_CreateWebResourceRequest(w->env,uri,method,NULL,NULL,&e->request)) &&
            SUCCEEDED(read_body(body,&v->content))) fire(w,WebResourceResponseReceived,e);
    }
    if (e) release(e);
    if (v) release(v);
}
static HRESULT finish_event(Obj*);
// 走代理的请求：样式、脚本、图、字体、fetch，也有认领了的主机的主文档。
static void asked(Obj *w,Packet *p)
{
    LPCWSTR uri=p->text,method=next(uri),raw=next(method);
    const BYTE *body=(const BYTE*)next(next(raw));
    Obj *r=NULL,*e=NULL;
    Filter *f=w->filters;
    // WebKit 分不出 fetch 和 XMLHttpRequest，只登记了后一种的也交，照它登记的那种报。
    for (;f;f=f->next) if ((!f->context || f->context==(int)p->value || (f->context==7 && p->value==8)) &&
        (f->kinds&1) && matches(f->pattern,uri)) break;
    if (f && SUCCEEDED(Env_CreateWebResourceRequest(w->env,uri,method,NULL,raw,&r)) && (e=make(Resource))) {
        if (p->left) {
            HGLOBAL mem=GlobalAlloc(GMEM_MOVEABLE,p->left);
            void *at=mem?GlobalLock(mem):NULL;
            if (at) { memcpy(at,body,p->left); GlobalUnlock(mem); }
            if (!at || FAILED(CreateStreamOnHGlobal(mem,TRUE,&r->content))) { GlobalFree(mem); r->content=NULL; r->flags|=4; }
            else {
                ULARGE_INTEGER size={.QuadPart=p->left};
                IStream_SetSize(r->content,size);
            }
        }
        e->tag=p->tag; e->status=f->context?f->context:(int)p->value;
        e->request=r; r=NULL;
        e->owner=w; retain(w); e->waiting=1;
        fire(w,WebResourceRequested,e);
        finish_event(e); release(e);
        return;
    }
    if (r) release(r);
    command(w,Decide,p->tag,1,NULL);
}
static HRESULT send_resource(Obj *w,Obj *e)
{
    Obj *r=e->request;
    if (!e->response && !r->dirty && !r->headers->dirty) return command(w,Decide,e->tag,1,NULL);
    if (!e->response && (r->flags&4)) { command(w,Decide,e->tag,0,NULL); return E_NOTIMPL; }
    HRESULT hr=e->response?supply(w,e->response,e->tag):transmit(w,r,RewriteRequest,e->tag);
    if (FAILED(hr)) command(w,Decide,e->tag,0,NULL);
    return hr;
}
