// SPDX-License-Identifier: LGPL-2.1-or-later
// SDK WebResourceRequested：命中过滤器的每一样都来问，程序给的原样到网页，来源还是原来的网址（ADR 0403）。
// 照三种软件的用法：Blazor 的 https://0.0.0.1/、Tauri 的 http://tauri.localhost/ 加 ipc.localhost、Wails 的「*」。
// webview-more.py 给两个端口：一个普通的 http 服务，一个证书没人认的 https 服务。加 time 只量快慢。
#include "webview-kit.h"

typedef struct { char line[400]; } Row;
static Row rows[600];
static int asked;
static BOOL finished,silent;
static WCHAR report[70000];
static BYTE *big;
enum { Big=40<<20 };
static int by_text(const void *a,const void *b) { return strcmp(a,b); }

static const char page[]=
    "<!doctype html><meta charset=utf-8><title>站</title><link rel=stylesheet href=a.css>"
    "<script src=/a.js></script><img id=i src=ABS/a.svg>"
    "<script type=module>"
    "const out=[],say=(k,v)=>out.push(k+' '+v),t=async(k,f)=>{try{say(k,await f())}catch(e){say(k,'抛 '+e.name)}};"
    "const post=(u,o)=>fetch(u,{method:'POST',...o});"
    "say('来源',location.origin===new URL('ABS').origin);say('地址',document.URL==='ABS/'&&document.baseURI==='ABS/');"
    "say('安全',isSecureContext+' '+!!crypto.subtle);say('脚本',window.fromFile);"
    "await t('样式',()=>getComputedStyle(document.body).color);"
    "await t('图',async()=>{const i=document.getElementById('i');await i.decode();return i.naturalWidth});"
    "await t('字体',async()=>{const f=new FontFace('x','url(/a.woff2)');try{await f.load()}catch(e){return e.name}return '装上'});"
    "await t('模块',async()=>{const m=await import('./mod.js');return m.v+' '+(m.u==='ABS/mod.js')});"
    "await t('WASM',async()=>(await WebAssembly.instantiateStreaming(fetch('/a.wasm'))).instance.exports.f());"
    "await t('Worker',()=>new Promise((ok,no)=>{const w=new Worker('/work.js');w.onmessage=e=>ok(e.data);w.onerror=no}));"
    "await t('存',()=>{localStorage.setItem('k','v');return localStorage.getItem('k')});"
    "await t('fetch',async()=>{const r=await fetch('/data.json');return r.status+' '+r.statusText+' '+r.headers.get('x-one')+' '+(await r.json()).ok});"
    "await t('XHR',()=>new Promise(ok=>{const x=new XMLHttpRequest;x.open('GET','data.json');x.onload=()=>ok(x.status+' '+x.responseText);x.send()}));"
    "await t('404',async()=>{const r=await fetch('/none');return r.status+' '+await r.text()});"
    "await t('HEAD',async()=>{const o={method:'HEAD'},a=await fetch('/a.mp4',o),b=await fetch('/data.json',o);"
    "return a.status+' '+a.headers.get('content-length')+' '+b.headers.get('content-length')});"
    "await t('没答的',async()=>(await fetch('/unanswered')).status);"
    "const raw=new Uint8Array(256).map((_,i)=>i);"
    "await t('POST',async()=>{const r=await post('/echo?x=1',{body:raw,headers:{'X-Kind':'one'}});"
    "const b=new Uint8Array(await r.arrayBuffer());return r.status+' '+r.headers.get('x-kind')+' '+(b.length===256&&b.every((v,i)=>v===i))});"
    "await t('跨源 POST',async()=>{const r=await post('IPC/cmd',{body:'{\"a\":1}',headers:{'Content-Type':'application/json','X-Kind':'two'}});"
    "return r.status+' '+await r.text()});"
    "await t('跨源不许',async()=>(await fetch('IPC/closed')).status);"
    "await t('子框架',()=>new Promise(ok=>{const f=document.createElement('iframe');addEventListener('message',e=>ok(e.data),{once:true});"
    "f.src='/frame.html';document.body.append(f)}));"
    "await t('blob 框架',()=>new Promise(ok=>{const f=document.createElement('iframe');addEventListener('message',e=>ok(e.data),{once:true});"
    "f.src=URL.createObjectURL(new Blob(['<script>parent.postMessage(\"blob 跑了\",\"*\")</scr'+'ipt>'],{type:'text/html'}));document.body.append(f)}));"
    "window.chrome.webview.postMessage(out.join('\\n'));"
    "</script>";
static const BYTE wasm[]={0,0x61,0x73,0x6d,1,0,0,0,1,5,1,0x60,0,1,0x7f,3,2,1,0,7,5,1,1,'f',0,0,10,6,1,4,0,0x41,42,0x0b};

static LPCWSTR base,ipc;
static Obj *many[3];
static BOOL ends(LPCWSTR s,LPCWSTR e) { size_t n=wcslen(s),m=wcslen(e); return n>=m && !wcscmp(s+n-m,e); }
static void put(Obj *e,int code,LPCWSTR reason,LPCWSTR headers,IStream *s)
{
    Obj *r=NULL;
    HRESULT hr=V(Env,env)->CreateWebResourceResponse(env,s,code,reason,headers,&r);
    if (SUCCEEDED(hr)) hr=V(Resource,e)->put_Response(e,r);
    if (FAILED(hr)) SAY("回答失败 %08lx\n",hr);
    if (r) V(Env,r)->Release(r);
    if (s) IStream_Release(s);
}
static void swap(char *s,size_t n,LPCSTR from,LPCWSTR to)
{
    char value[200];
    WideCharToMultiByte(CP_UTF8,0,to,-1,value,200,NULL,NULL);
    for (char *p;(p=strstr(s,from));) {
        memmove(p+strlen(value),p+strlen(from),strlen(p+strlen(from))+1);
        memcpy(p,value,strlen(value));
    }
    (void)n;
}
static HRESULT WINAPI on_request(Handler *h,Obj *w,Obj *e)
{
    (void)h;
    LPWSTR uri=NULL,method=NULL,kind=NULL;
    Obj *r=NULL,*headers=NULL;
    IStream *body=NULL;
    int context=-1;
    V(Resource,e)->get_ResourceContext(e,&context); V(Resource,e)->get_Request(e,&r);
    V(Request,r)->get_Uri(r,&uri); V(Request,r)->get_Method(r,&method);
    V(Request,r)->get_Content(r,&body); V(Request,r)->get_Headers(r,&headers);
    V(Headers,headers)->GetHeader(headers,L"X-Kind",&kind);
    if (!silent && asked<600) sprintf(rows[asked++].line,"%s %d %s",u(method),context,u(uri));
#define TEXT_REPLY(code,reason,headers,s) put(e,code,reason,headers,SHCreateMemStream((const BYTE*)(s),(UINT)strlen(s)))
    LPCWSTR cors=L"Content-Type: text/plain\nAccess-Control-Allow-Origin: *\nAccess-Control-Allow-Headers: *";
    if (!wcscmp(method,L"OPTIONS")) put(e,200,L"OK",cors,NULL);
    else if (ends(uri,L"/cmd")) {
        char got[64]={0};
        ULONG n=0;
        if (body) IStream_Read(body,got,63,&n);
        strcat(got," "); strcat(got,u(kind));
        TEXT_REPLY(200,L"OK",cors,got);
    } else if (ends(uri,L"/closed")) TEXT_REPLY(200,L"OK",L"Content-Type: text/plain","x");
    else if (wcsstr(uri,L"/echo")) {
        WCHAR line[200];
        swprintf(line,200,L"Content-Type: application/octet-stream\r\nX-Kind: %ls",kind?kind:L"");
        if (body) IStream_AddRef(body);
        put(e,201,L"Created",line,body);
    } else if (!wcscmp(uri,base)) {
        static char html[9000];
        strcpy(html,page);
        WCHAR origin[100];
        lstrcpynW(origin,base,(int)wcslen(base));
        swap(html,sizeof(html),"ABS",origin); swap(html,sizeof(html),"IPC",ipc);
        TEXT_REPLY(200,L"OK",L"Content-Type: text/html",html);
    } else if (ends(uri,L".css")) TEXT_REPLY(200,L"OK",L"Content-Type: text/css","body{color:rgb(1,2,3)}");
    else if (ends(uri,L"mod.js")) TEXT_REPLY(200,L"OK",L"Content-Type: text/javascript","export const v='跑了',u=import.meta.url");
    else if (ends(uri,L"work.js")) TEXT_REPLY(200,L"OK",L"Content-Type: text/javascript","fetch('/data.json').then(r=>r.json()).then(x=>postMessage('取到 '+x.ok))");
    else if (ends(uri,L".mp4")) put(e,200,L"OK",L"Content-Type: video/mp4\nContent-Length: 123456",NULL); // 只问多大，不给正文
    else if (ends(uri,L".js")) TEXT_REPLY(200,L"OK",L"Content-Type: text/javascript","window.fromFile='跑了'");
    else if (ends(uri,L".svg")) TEXT_REPLY(200,L"OK",L"Content-Type: image/svg+xml","<svg xmlns='http://www.w3.org/2000/svg' width='7' height='5'/>");
    else if (ends(uri,L".json")) TEXT_REPLY(200,L"Fine",L"Content-Type: application/json\r\nX-One: 1\r\n","{\"ok\":1}");
    else if (ends(uri,L"/none")) TEXT_REPLY(404,L"Not Found",L"Content-Type: text/plain","没有");
    else if (ends(uri,L"frame.html")) TEXT_REPLY(200,L"OK",L"Content-Type: text/html; charset=utf-8","<script>parent.postMessage('框架 '+(location.origin===parent.location.origin),'*')</script>");
    else if (ends(uri,L".wasm")) put(e,200,L"OK",L"Content-Type: application/wasm",SHCreateMemStream(wasm,sizeof(wasm)));
    else if (ends(uri,L"/who")) {
        // 这一问是替哪扇网页来的，连它的用户代理一起答。
        LPWSTR agent=NULL;
        char line[600];
        V(Headers,headers)->GetHeader(headers,L"User-Agent",&agent);
        sprintf(line,"window.who=%d;window.agent='%s'",w==many[0]?1:w==many[1]?2:w==many[2]?3:0,u(agent));
        CoTaskMemFree(agent);
        TEXT_REPLY(200,L"OK",L"Content-Type: text/javascript\nAccess-Control-Allow-Origin: *",line);
    }
    else if (ends(uri,L"/big")) put(e,200,L"OK",L"Content-Type: application/octet-stream",SHCreateMemStream(big,Big));
    else if (wcsstr(uri,L"/small")) TEXT_REPLY(200,L"OK",L"Content-Type: text/plain","ok");
    else if (ends(uri,L"/policy")) {
        // Tauri 把全部页面的脚本摘要都写进一条策略，几万字是常事。WebKit 一个头只收 16384 个字，截掉的摘要对应的脚本就不跑。
        static WCHAR policy[32000]=L"Content-Type: text/html; charset=utf-8\nContent-Security-Policy: frame-ancestors 'self'; img-src data:; script-src";
        LPWSTR at=policy+wcslen(policy);
        for (int i=0;i<500;i++) at+=swprintf(at,60,L" 'sha256-%043d='",i);
        wcscpy(at,L" 'sha256-j9Bbm0hiS88D6RFMjVttqtzD3Ogju07UpKc2WKlMdc4='");
        TEXT_REPLY(200,L"OK",policy,"<!doctype html><html><head lang=zh><title>策略</title><script>window.yes='跑了'</script><script>window.no='跑了'</script></head><body>\"&");
    } else if (wcsstr(uri,L"/headers")) V(Headers,headers)->SetHeader(headers,L"X-Added",L"by-host");
    if (body) IStream_Release(body);
    V(Env,headers)->Release(headers); V(Env,r)->Release(r);
    CoTaskMemFree(uri); CoTaskMemFree(method); CoTaskMemFree(kind);
    return S_OK;
}
static WCHAR source[300];
static HRESULT WINAPI on_message(Handler *h,Obj *w,Obj *e)
{
    (void)h; (void)w;
    LPWSTR s=NULL,from=NULL;
    V(Message,e)->TryGetWebMessageAsString(e,&s); V(Message,e)->get_Source(e,&from);
    lstrcpynW(report,s?s:L"(不是字符串)",70000); lstrcpynW(source,from,300);
    CoTaskMemFree(s); CoTaskMemFree(from);
    finished=TRUE; return S_OK;
}
HANDLER(request,event,on_request);
HANDLER(message,event,on_message);
static int certs;
static HRESULT WINAPI on_cert(Handler *h,Obj *w,Obj *e) { (void)h; (void)w; (void)e; certs++; return S_OK; }
HANDLER(cert,event,on_cert);

static Obj *open_site(Obj **ctl,LPCWSTR const *filters)
{
    Obj *web=NULL;
    Token t;
    if (!(*ctl=make_view(NULL,&web))) return NULL;
    watch(web);
    V(Web,web)->add_WebResourceRequested(web,&request,&t);
    V(Web,web)->add_WebMessageReceived(web,&message,&t);
    V(Web,web)->add_ServerCertificateErrorDetected(web,&cert,&t);
    for (;*filters;filters++) V(Web,web)->AddWebResourceRequestedFilter(web,*filters,0);
    return web;
}
static void site(LPCWSTR name,LPCWSTR start,LPCWSTR other,LPCWSTR const *filters)
{
    Obj *ctl;
    asked=0; base=start; ipc=other; finished=FALSE;
    Obj *web=open_site(&ctl,filters);
    if (!web) return;
    BOOL end=go(web,start),said=wait_for(&finished,25000);
    LPWSTR uri=NULL;
    V(Web,web)->get_Source(web,&uri);
    SAY("== %s\n导航 %d 成功 %d 状态 %d 网址 %d 消息来自 %d\n%s\n",u(name),end,success,http_status,!wcscmp(uri,start),!wcscmp(source,start),
        u(said?report:L"(网页没说完)"));
    CoTaskMemFree(uri);
    SAY("脚本读到 %s\n",u(eval(web,L"location.href.length>0&&document.title")));
    qsort(rows,asked,sizeof(Row),by_text);
    for (int i=0;i<asked;i++) SAY("问 %s\n",rows[i].line);
    V(Ctl,ctl)->Close(ctl);
}
// 开一页空的，在里面跑一段异步脚本，等它发消息。
static LPCSTR ask(Obj *web,LPCWSTR script)
{
    static WCHAR code[3000];
    finished=FALSE;
    swprintf(code,3000,L"(async()=>{let r;try{r=await(%ls)()}catch(e){r='抛 '+e.name}window.chrome.webview.postMessage(String(r))})()",script);
    V(Web,web)->ExecuteScript(web,code,NULL);
    return u(wait_for(&finished,60000)?report:L"(没有回答)");
}
static void folders(void)
{
    // SDK COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND：0 不给别的来源，1 给，2 给但脚本读不到。
    static const LPCWSTR none[]={NULL};
    CreateDirectoryW(L"C:\\probe\\site",NULL);
    static const struct { LPCWSTR path; LPCSTR data; } files[]={
        {L"C:\\probe\\site\\index.html","<!doctype html><title>夹</title><script type=module src=m.js></script>"},
        {L"C:\\probe\\site\\m.js","document.title='模块 '+location.origin"},{L"C:\\probe\\site\\d.json","{\"d\":2}"}};
    for (int i=0;i<3;i++) {
        DWORD n;
        HANDLE f=CreateFileW(files[i].path,GENERIC_WRITE,0,NULL,CREATE_ALWAYS,0,NULL);
        WriteFile(f,files[i].data,(DWORD)strlen(files[i].data),&n,NULL); CloseHandle(f);
    }
    Obj *ctl,*web=open_site(&ctl,none);
    if (!web) return;
    static const LPCWSTR hosts[]={L"deny.example",L"allow.example",L"nocors.example"};
    for (int i=0;i<3;i++) V(Web,web)->SetVirtualHostNameToFolderMapping(web,hosts[i],L"C:\\probe\\site",i);
    BOOL end=go(web,L"https://deny.example/index.html");
    SAY("== 映射的夹\n导航 %d 成功 %d 状态 %d ",end,success,http_status);
    SAY("标题 %s\n",ask(web,L"async()=>{while(!document.title.startsWith('模块'))await new Promise(r=>setTimeout(r,5));return document.title+' '+isSecureContext}"));
    SAY("同源 %s\n",ask(web,L"async()=>{const r=await fetch('d.json');return r.status+' '+r.headers.get('content-type')+' '+(await r.json()).d}"));
    SAY("没有的 %s\n",ask(web,L"async()=>(await fetch('no.js')).status"));
    SAY("范围 %s\n",ask(web,L"async()=>{const r=await fetch('d.json',{headers:{Range:'bytes=1-3'}});return r.status+' '+r.headers.get('content-range')+' '+await r.text()}"));
    SAY("许跨源 %s\n",ask(web,L"async()=>{const r=await fetch('https://allow.example/d.json');return r.status+' '+(await r.json()).d}"));
    SAY("跨源读不到 %s\n",ask(web,L"async()=>(await fetch('https://nocors.example/d.json')).status"));
    end=go(web,L"https://allow.example/index.html");
    SAY("别的来源不给 %d %s\n",end,ask(web,L"async()=>(await fetch('https://deny.example/d.json',{mode:'no-cors'})).type"));
    end=go(web,L"https://deny.example/none.html");
    SAY("没有的页 %d 成功 %d 状态 %d\n",end,success,http_status);
    V(Ctl,ctl)->Close(ctl);
}
// 过滤器命中、程序只改了头没给回答的，照改过的去取。没命中的不经手。证书没人认的照拦。
static void outside(int plain,int bad)
{
    WCHAR one[100],two[100],three[100],code[300];
    swprintf(one,100,L"http://site.localhost:%d/*",plain); swprintf(two,100,L"https://bad.localhost:%d/*",bad);
    LPCWSTR filters[]={one,two,NULL};
    Obj *ctl,*web=open_site(&ctl,filters);
    if (!web) return;
    swprintf(three,100,L"http://site.localhost:%d/headers",plain);
    BOOL end=go(web,three);
    SAY("== 真的服务\n改头 %d 成功 %d %s\n",end,success,u(eval(web,L"document.body.innerText")));
    swprintf(code,300,L"async()=>{const r=await fetch('/cookie');return r.status+' '+document.cookie}");
    SAY("Cookie %s\n",ask(web,code));
    swprintf(three,100,L"http://sub.site.localhost:%d/headers",plain);
    asked=0; end=go(web,three);
    SAY("只是结尾一样 %d 成功 %d %s 问了 %d\n",end,success,u(eval(web,L"document.body.innerText")),asked);
    swprintf(three,100,L"http://127.0.0.1:%d/headers",plain);
    end=go(web,three);
    SAY("没有过滤器 %d 成功 %d %s 问了 %d\n",end,success,u(eval(web,L"document.body.innerText")),asked);
    certs=0;
    swprintf(three,100,L"https://127.0.0.1:%d/",bad);
    end=go(web,three);
    SAY("坏证书 %d 成功 %d 错误 %d 通知 %d\n",end,success,web_error,certs);
    swprintf(three,100,L"https://bad.localhost:%d/",bad);
    end=go(web,three);
    SAY("坏证书，经过宿主 %d 成功 %d 错误 %d 通知 %d\n",end,success,web_error,certs);
    V(Ctl,ctl)->Close(ctl);
}
// 文档「AdditionalBrowserArguments」：给了 --autoplay-policy 才不用先点一下。放的是 160 个静音的点，什么也听不到。
// 得由页面自己的脚本来放，ExecuteScript 的在 WebKit 里算用户点过。
static void sound(Create create)
{
    static const LPCWSTR args[]={L"",L"--autoplay-policy=no-user-gesture-required"},dirs[]={L"C:\\probe\\quiet",L"C:\\probe\\play"},none[]={NULL};
    SAY("== 自己放声音\n");
    for (int i=0;i<2;i++) {
        option_args=args[i];
        if (FAILED(create(NULL,dirs[i],&options,&object)) || !wait_for(&ready,15000) || FAILED(last)) { SAY("环境 %08lx\n",last); return; }
        env=got;
        Obj *ctl,*web=open_site(&ctl,none);
        if (!web) return;
        finished=FALSE;
        show(web,L"<script>const a=new Audio('data:audio/wav;base64,UklGRsQAAABXQVZFZm10IBAAAAABAAEAQB8AAEAfAAABAAgAZGF0YaAAAACA'+'gICA'.repeat(53));"
            L"const say=s=>chrome.webview.postMessage(s);a.play().then(()=>say('放得出'),e=>say(e.name))</script>");
        SAY("%s %s\n",i?"给了":"没给",u(wait_for(&finished,20000)?report:L"(没有回答)"));
        V(Ctl,ctl)->Close(ctl);
    }
}
// Tauri 开第二扇窗口：同一个环境、同一个网址。谁的网页要的就问谁，问错了程序会把事件发到别的窗口去。
static void views(void)
{
    static const LPCWSTR filters[]={L"http://app.localhost/*",L"http://ipc.localhost/*",NULL};
    static const LPCWSTR code=L"async()=>{const tag=u=>new Promise(k=>{const s=document.createElement('script');s.onload=()=>k(who);s.src=u;document.head.append(s)});"
        L"const r=[await tag('/who')];await tag('http://ipc.localhost/who');r.push(who);r.push((await(await fetch('/who')).text())[11]);"
        L"r.push((await(await fetch('http://ipc.localhost/who',{method:'POST',body:'x',headers:{'X-Kind':'a'}})).text())[11]);"
        L"const w=new Worker(URL.createObjectURL(new Blob([\"fetch('http://app.localhost/who').then(r=>r.text()).then(t=>postMessage(t[11]))\"])));"
        L"r.push(await new Promise(k=>w.onmessage=e=>k(e.data)));"
        L"return r.join()+' 用户代理 '+(agent===navigator.userAgent.replace(/ +/g,' '))+' '+/like Gecko\\)$/.test(agent)}";
    Obj *ctl[3];
    SAY("== 几扇网页共用一个环境\n");
    base=L"http://nowhere/"; silent=TRUE;
    for (int i=0;i<2;i++) { if (!(many[i]=open_site(&ctl[i],filters))) return; go(many[i],L"http://app.localhost/none"); }
    SAY("第一扇 %s\n",ask(many[0],code));
    SAY("第二扇 %s\n",ask(many[1],code));
    V(Ctl,ctl[0])->Close(ctl[0]);
    SAY("关了第一扇，第二扇 %s\n",ask(many[1],code));
    if (!(many[2]=open_site(&ctl[2],filters))) return;
    go(many[2],L"http://app.localhost/none");
    SAY("第三扇 %s\n",ask(many[2],code));
    SAY("第二扇 %s\n",ask(many[1],code));
    // 程序自己写的用户代理：问程序时一字不差，照样分得清，换得回来。第三扇占的是头一扇空出来的号，送出去的不带记号。
    for (int i=1;i<3;i++) {
        Obj *own=NULL;
        LPWSTR agent=NULL;
        V(Web,many[i])->get_Settings(many[i],&own);
        V(Settings,own)->get_UserAgent(own,&agent);
        HRESULT hr=V(Settings,own)->put_UserAgent(own,L"Mine/1.0 (a b) Tail/2");
        go(many[i],L"http://app.localhost/none");
        SAY("换用户代理 %08lx %s\n",hr,ask(many[i],L"async()=>(await(await fetch('/who')).text())"));
        hr=V(Settings,own)->put_UserAgent(own,agent);
        go(many[i],L"http://app.localhost/none");
        SAY("换回来 %08lx %s\n",hr,ask(many[i],code));
        CoTaskMemFree(agent); V(Settings,own)->Release(own);
    }
    V(Ctl,ctl[1])->Close(ctl[1]); V(Ctl,ctl[2])->Close(ctl[2]);
    silent=FALSE;
}
static void policy(void)
{
    static const LPCWSTR filters[]={L"http://app.localhost/*",NULL};
    Obj *ctl,*web=open_site(&ctl,filters);
    if (!web) return;
    BOOL end=go(web,L"http://app.localhost/policy");
    SAY("== 几万字的安全策略\n开页 %d %d %s\n",end,success,u(eval(web,L"[document.title,'准的',window.yes,'不准的',window.no,document.compatMode,document.body.textContent].join(' ')")));
    SAY("图 %s\n",ask(web,L"()=>new Promise(k=>{const i=new Image;i.onload=()=>k('装上');i.onerror=()=>k('拦下');i.src='/a.svg'})"));
    V(Ctl,ctl)->Close(ctl);
}
static void heavy(BOOL timing)
{
    static const LPCWSTR filters[]={L"http://app.localhost/*",NULL};
    big=malloc(Big);
    for (int i=0;i<Big;i++) big[i]=(BYTE)(i*31+(i>>13));
    Obj *ctl,*web=open_site(&ctl,filters);
    if (!web) return;
    silent=TRUE;
    base=L"http://nowhere/"; go(web,L"http://app.localhost/none");
    static const struct { LPCSTR name; LPCWSTR code; } jobs[]={
        {"取 40 MiB",L"async()=>{const b=new Uint8Array(await(await fetch('/big')).arrayBuffer());let ok=b.length===40<<20;"
            L"for(let i=0;i<b.length;i+=997)ok=ok&&b[i]===((i*31+(i>>13))&255);return ok}"},
        {"送 20 MiB 再取回",L"async()=>{const a=new Uint8Array(20<<20).map((_,i)=>i*7);const b=new Uint8Array(await(await fetch('/echo',{method:'POST',body:a})).arrayBuffer());"
            L"return b.length===a.length&&b.every((v,i)=>v===a[i])}"},
        {"300 个一起",L"async()=>{const r=await Promise.all([...Array(300).keys()].map(async i=>(await fetch('/small?'+i)).text()));return r.length===300&&r.every(x=>x==='ok')}"},
        {"100 个依次",L"async()=>{let ok=true;for(let i=0;i<100;i++)ok=ok&&await(await fetch('/small?s'+i)).text()==='ok';return ok}"},
    };
    SAY("== 大的和多的\n");
    for (int round=0;round<(timing?3:1);round++) for (int i=0;i<4;i++) {
        LARGE_INTEGER a,b,f;
        QueryPerformanceFrequency(&f); QueryPerformanceCounter(&a);
        LPCSTR r=ask(web,jobs[i].code);
        QueryPerformanceCounter(&b);
        SAY("%s %s",jobs[i].name,r);
        if (timing) SAY(" %.0f 毫秒",(b.QuadPart-a.QuadPart)*1000./f.QuadPart);
        SAY("\n");
    }
    // 脚本结果、消息来回都不限在六万字。
    if (!timing) {
        SAY("长结果 %d\n",(int)wcslen(eval(web,L"'字'.repeat(69990)")));
        static WCHAR letter[1<<20];
        for (int i=0;i<(1<<20)-1;i++) letter[i]=L'文';
        V(Web,web)->ExecuteScript(web,L"addEventListener('x',()=>0);chrome.webview.addEventListener('message',e=>chrome.webview.postMessage(String(e.data.length)))",NULL);
        finished=FALSE;
        V(Web,web)->PostWebMessageAsString(web,letter);
        SAY("长消息 %s\n",u(wait_for(&finished,20000)?report:L"(没有回答)"));
    }
    V(Ctl,ctl)->Close(ctl);
}
int wmain(int argc,WCHAR **argv)
{
    Create create=start_kit();
    option_args=L"--ignore-certificate-errors";
    if (!create || !(env=make_env(create,&options))) { SAY("环境 %08lx\n",last); return 1; }
    if (argc>1 && !wcscmp(argv[1],L"time")) { heavy(TRUE); ExitProcess(0); }
    static const LPCWSTR blazor[]={L"https://0.0.0.1/*",NULL},tauri[]={L"http://tauri.*",L"http://ipc.*",NULL},
        secure[]={L"https://app.example/*",L"https://ipc.example/*",NULL},wails[]={L"*",NULL};
    site(L"Blazor 的写法",L"https://0.0.0.1/",L"https://0.0.0.1",blazor);
    site(L"Tauri 的写法",L"http://tauri.localhost/",L"http://ipc.localhost",tauri);
    site(L"https 假主机",L"https://app.example/",L"https://ipc.example",secure);
    site(L"Wails 的写法",L"http://wails.localhost/",L"http://wails.localhost",wails);
    folders();
    if (argc>2) outside(_wtoi(argv[1]),_wtoi(argv[2]));
    views();
    policy();
    heavy(FALSE);
    sound(create);
    SAY("END\n");
    ExitProcess(0);
}
