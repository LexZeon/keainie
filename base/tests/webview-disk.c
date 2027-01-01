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
