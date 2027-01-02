// SPDX-License-Identifier: LGPL-2.1-or-later
// 本地页：地址怎么写都认得、哪个盘都行，图片样式脚本从它自己那套东西里取，自己跳到下一页，嵌本地页；
// 读内容的（fetch、XMLHttpRequest、看嵌进来的页）和真浏览器一样不许。再把别的盘上的夹映射成网站。
// 微软《Use local content in WebView2 apps》、WHATWG《URL Standard》。Z 盘那份放在这次测试自己的临时夹里。
#include "webview-kit.h"

static void put(LPCWSTR folder,LPCWSTR name,LPCSTR data)
{
    WCHAR path[2000]; DWORD n;
    swprintf(path,2000,L"%ls\\%ls",folder,name);
    for (WCHAR *p=path+3;(p=wcschr(p,L'\\'));p++) { *p=0; CreateDirectoryW(path,NULL); *p=L'\\'; }
    HANDLE f=CreateFileW(path,GENERIC_WRITE,0,NULL,CREATE_ALWAYS,0,NULL);
    if (f==INVALID_HANDLE_VALUE) { SAY("写不了 %s %lu\n",u(path),GetLastError()); return; }
    WriteFile(f,data,(DWORD)strlen(data),&n,NULL); CloseHandle(f);
}
static void fill(LPCWSTR at)
{
    put(at,L"App\\ui\\0\\index.html","<!doctype html><meta charset=utf-8><title>零</title><link rel=stylesheet href=../css/a.css>"
        "<script src=../../lib/a.js></script><img id=i src='../../pic/a b.svg'><body>");
    put(at,L"App\\ui\\1\\index.html","<!doctype html><meta charset=utf-8><title>一</title><script src=../../lib/a.js></script>");
    put(at,L"App\\ui\\0\\frame.html","<!doctype html><meta charset=utf-8><script>addEventListener('load',()=>{let s;try{s=parent.document.title}catch(e){s=e.name}"
        "parent.postMessage('跑了 '+s,'*')})</script>");
    put(at,L"App\\ui\\css\\a.css","body{color:rgb(1,2,3)}");
    put(at,L"App\\lib\\a.js","window.fromLib='有'");
    put(at,L"App\\lib\\late.js","window.late='后来的也有'");
    put(at,L"App\\pic\\a b.svg","<svg xmlns='http://www.w3.org/2000/svg' width='7' height='5'/>");
    put(at,L"Downloads\\Other\\x.svg","<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'/>");
    put(at,L"Downloads\\App\\a.html","<!doctype html><title>下载</title>");
}
static LPCSTR job(Obj *web,LPCWSTR code)
{
    static WCHAR all[4000];
    swprintf(all,4000,L"window.r=null;(async()=>{%ls})().then(v=>window.r=String(v),e=>window.r='抛 '+e.name);0",code);
    eval(web,all);
    for (int i=0;i<500;i++) {
        LPCWSTR r=eval(web,L"window.r");
        if (wcscmp(r,L"null")) return u(r);
        Sleep(10);
    }
    return "(没有回答)";
}
static BOOL titled(Obj *web,LPCWSTR want)
{
    for (int i=0;i<500;i++) { if (!wcscmp(eval(web,L"document.title"),want)) return TRUE; Sleep(10); }
    return FALSE;
}
// 地址里临时夹每回不一样，只打它后面的
static LPCSTR place(Obj *web)
{
    LPWSTR s=NULL;
    static char out[600];
    V(Web,web)->get_Source(web,&s);
    LPCWSTR p=s?wcsstr(s,L"/App/"):NULL;
    snprintf(out,600,"%.9s … %s",u(s?s:L""),p?u(p):"?");
    char first[16]; snprintf(first,16,"%.10s",u(s?s:L""));
    snprintf(out,600,"%s … ",first);
    strncat(out,p?u(p):"?",500);
    CoTaskMemFree(s);
    return out;
}
static void pages(Obj *web,LPCWSTR uri)
{
    BOOL end=go(web,uri);
    SAY("导航 %d 成功 %d 在 %s\n",end,success,place(web));
    SAY("样式 %s\n",job(web,L"return getComputedStyle(document.body).color"));
    SAY("脚本 %s\n",job(web,L"return window.fromLib"));
    SAY("图 %s\n",job(web,L"const i=document.getElementById('i');await i.decode();return i.naturalWidth"));
    SAY("fetch %s\n",job(web,L"return (await fetch('index.html')).status"));
    SAY("XHR %s\n",job(web,L"return await new Promise(ok=>{const x=new XMLHttpRequest;x.open('GET','index.html');x.onload=()=>ok('读到 '+x.responseText.length);x.onerror=()=>ok('不许');x.send()})"));
    SAY("内嵌 %s\n",job(web,L"return await new Promise(ok=>{const f=document.createElement('iframe');addEventListener('message',e=>{let s;try{s=f.contentDocument?'看得见':'看不见'}catch(e){s='看不见'}ok(e.data+' '+s)},{once:true});f.src='frame.html';document.body.append(f);setTimeout(()=>ok('没跑'),4000)})"));
    SAY("换锚点后 %s\n",job(web,L"location.hash='#/two';return await new Promise(ok=>{const s=document.createElement('script');s.src='../../lib/late.js';s.onload=()=>ok(window.late+' '+location.hash);s.onerror=()=>ok('不给');document.head.append(s)})"));
    eval(web,L"location.href='../1/index.html';0");
    BOOL moved=titled(web,L"\"一\"");
    SAY("自己跳 %d 在 %s ",moved,place(web)); SAY("脚本 %s\n",job(web,L"return window.fromLib"));
}
// 连着去几次：每次都有开始和收场，顶掉的报「被取消」（WebErrorStatus 14），停在最后要去的那页。
static int starts,ends,canceled,good;
static HRESULT WINAPI on_start(Handler *h,Obj *w,Obj *e) { (void)h; (void)w; (void)e; starts++; return S_OK; }
static HRESULT WINAPI on_end(Handler *h,Obj *w,Obj *e)
{
    BOOL ok=FALSE; int why=0;
    (void)h; (void)w;
    V(Done,e)->get_IsSuccess(e,&ok); V(Done,e)->get_WebErrorStatus(e,&why);
    ends++; good+=ok; canceled+=!ok && why==14;
    return S_OK;
}
HANDLER(start_handler,event,on_start);
HANDLER(end_handler,event,on_end);
static void hurry(Obj *web,LPCWSTR *uris,int n,LPCWSTR title)
{
    BOOL never=FALSE;
    starts=ends=canceled=good=0;
    for (int i=0;i<n;i++) V(Web,web)->Navigate(web,uris[i]);
    BOOL there=titled(web,title);
    wait_for(&never,300);
    SAY("连去 %d 次：到了 %d，在 %s，开始和收场一样多 %d，成 %d，别的都是被取消 %d\n",n,there,place(web),starts==ends && starts>0,good,canceled==ends-good);
}
int wmain(int argc,WCHAR **argv)
{
    Create create=start_kit();
    if (!create || !(env=make_env(create,NULL))) { SAY("环境 %08lx\n",last); return 1; }
    Obj *web=NULL,*ctl=make_view(NULL,&web);
    if (!ctl) { SAY("视图 %08lx\n",last); return 1; }
    watch(web);
    static WCHAR z[1000],uri[1500],slash[1000];
    swprintf(z,1000,L"Z:%ls\\disk",argc>1?argv[1]:L"\\none");
    for (WCHAR *p=z;*p;p++) if (*p==L'/') *p=L'\\';
    wcscpy(slash,z);
    for (WCHAR *p=slash;*p;p++) if (*p==L'\\') *p=L'/';
    fill(L"C:\\site"); fill(z);
    SAY("== C 盘，一条斜杠\n"); pages(web,L"file:/C:/site/App/ui/0/index.html");
    SAY("== 反斜杠，小写盘符\n"); pages(web,L"file:\\\\\\c:\\site\\App\\ui\\0\\index.html");
    SAY("== Z 盘\n"); swprintf(uri,1500,L"file:///%ls/App/ui/0/index.html",slash); pages(web,uri);
    SAY("== 别人的东西\n");
    SAY("导航 %d %d\n",go(web,L"file:///C:/site/Downloads/App/a.html"),success);
    SAY("隔壁的图 %s\n",job(web,L"return await new Promise(ok=>{const i=new Image;i.onload=()=>ok('给了');i.onerror=()=>ok('不给');i.src='../Other/x.svg'})"));
    SAY("没有盘符 %08lx 没有这个盘 %d %d\n",V(Web,web)->Navigate(web,L"file://server/share/a.html"),go(web,L"file:///Q:/a.html"),success);
    SAY("== 连着去\n");
    Token t;
    V(Web,web)->add_NavigationStarting(web,&start_handler,&t); V(Web,web)->add_NavigationCompleted(web,&end_handler,&t);
    LPCWSTR zero=L"file:///C:/site/App/ui/0/index.html",one=L"file:///C:/site/App/ui/1/index.html";
    hurry(web,(LPCWSTR[]){zero,zero},2,L"\"零\""); hurry(web,(LPCWSTR[]){zero,one},2,L"\"一\"");
    hurry(web,(LPCWSTR[]){one,one,zero},3,L"\"零\""); hurry(web,(LPCWSTR[]){one},1,L"\"一\"");
    // 页面在临时夹里，图、样式、脚本写着 file: 的全地址；程序自己的夹是 C:\\probe。真 Windows 上哪个夹都给，
    // 这里只给页面自己那套和程序自己那套，别人的不给。
    SAY("== 写着全地址的\n");
    LPCSTR svg="<svg xmlns='http://www.w3.org/2000/svg' width='%d' height='3'/>"; char one_svg[200];
    snprintf(one_svg,200,svg,11); put(L"C:\\probe",L"art\\own.svg",one_svg);
    snprintf(one_svg,200,svg,12); put(L"C:\\other",L"art\\not.svg",one_svg);
    put(L"C:\\probe",L"art\\own.css","#css{color:rgb(4,5,6)}#url{background-image:url('file:///C:/probe/art/own.svg')}");
    put(L"C:\\probe",L"art\\own.js","window.own=(window.own||0)+1");
    LPCSTR made_page="<!doctype html><meta charset=utf-8><title>现拼的</title>"
        "<link rel=stylesheet href='file:///C:/probe/art/own.css'><script src=\"file:/c:/probe/art/own.js\"></script>"
        "<body><script>window.seen=window.own</script><img id=a src=file:///C:/probe/art/own.svg><img id=b src='file:///C:\\probe\\art\\own.svg'>"
        "<img id=c src='file:///C:/other/art/not.svg'><p id=css>x</p><p id=url>x</p><p id=say>写着 src=\"file:///C:/a.png\" 的字</p>";
    put(L"C:\\users\\Keainie\\AppData\\Local\\Temp",L"made.html",made_page); put(z,L"made.html",made_page);
    BOOL made=go(web,L"file:///C:/users/Keainie/AppData/Local/Temp/made.html");
#define WIDTH L"const width=i=>new Promise(ok=>{const t=setTimeout(()=>ok('没信'),4000),f=()=>{clearTimeout(t);ok(i.naturalWidth||'不给')};if(i.complete)f();else i.onload=i.onerror=f});"
    SAY("导航 %d 成功 %d\n",made,success);
    SAY("图 %s\n",job(web,WIDTH L"return [await width(a),await width(b),await width(c)].join()"));
    SAY("样式 %s\n",job(web,L"return getComputedStyle(css).color"));
    SAY("脚本 %s\n",job(web,L"return window.seen"));
    SAY("显示的字不动 %s\n",job(web,L"return say.textContent"));
    SAY("后来写的 %s\n",job(web,WIDTH L"const d=document.createElement('div');document.body.append(d);"
        "d.innerHTML='<img src=\"file:///C:/probe/art/own.svg\">';const e=new Image;e.src='file:///C:/probe/art/own.svg';"
        "const g=new Image;g.setAttribute('src','file:///C:/probe/art/own.svg');const n=new Image;n.src='file:///C:/other/art/not.svg';"
        "return [await width(d.firstChild),await width(e),await width(g),await width(n)].join()"));
    SAY("整页重写 %s\n",job(web,WIDTH L"document.open();document.write('<base href=\"file:/C:/probe/art/\"><link rel=stylesheet href=own.css><p id=css>y</p><img id=z src=own.svg>');"
        "document.close();await new Promise(ok=>setTimeout(ok,300));return [await width(z),getComputedStyle(css).color].join(' ')"));
    swprintf(uri,1500,L"file:///%ls/made.html",slash); made=go(web,uri);
    SAY("页面在别的盘 %d %d 图 %s\n",made,success,job(web,WIDTH L"return [await width(a),await width(b),await width(c)].join()"));
    SAY("读不到内容 %s\n",job(web,L"return (await fetch('file:///C:/probe/art/own.js')).status"));
    SAY("== 映射别的盘上的夹\n");
    WCHAR app[1100]; swprintf(app,1100,L"%ls\\App\\",z);
    HRESULT hr=V(Web,web)->SetVirtualHostNameToFolderMapping(web,L"app.example",app,0);
    BOOL end=go(web,L"https://app.example/ui/0/index.html");
    SAY("映射 %08lx 导航 %d 成功 %d 状态 %d\n",hr,end,success,http_status);
    SAY("脚本 %s\n",job(web,L"return window.fromLib"));
    SAY("fetch %s\n",job(web,L"return (await fetch('/lib/a.js')).status"));
    V(Ctl,ctl)->Close(ctl);
    SAY("END\n");
    ExitProcess(0);
}
