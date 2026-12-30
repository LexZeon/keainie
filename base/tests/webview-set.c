// SPDX-License-Identifier: LGPL-2.1-or-later
// SDK ICoreWebView2Settings 到 Settings9、Controller3 和 4、Profile 到 8、ICoreWebView2_3 到 _25。
// 默认值和错误码照各接口的公开说明。128 版以后才有的接口问不到。webview-more.py 编和跑。
#include <winsock2.h>
#include "webview-kit.h"

static void versions(LPCSTR what,Obj *o,const IID *const *ids,int count)
{
    int have=0;
    for (int i=0;i<count;i++) {
        Obj *x=NULL;
        HRESULT hr=V(Env,o)->QueryInterface(o,ids[i],(void**)&x);
        if (hr==S_OK && x) { have++; V(Env,x)->Release(x); }
    }
    SAY("%s 问到 %d/%d\n",what,have,count);
}
#define S(n) &id_Settings_Settings##n
#define W(n) &id_Web__##n
#define E(n) &id_Env_Environment##n
#define P(n) &id_Profile_Profile##n
static void interfaces(Obj *web,Obj *ctl,Obj *set,Obj *profile)
{
    static const IID *const settings[]={&id_Settings_Settings,S(2),S(3),S(4),S(5),S(6),S(7),S(8),S(9)};
    static const IID *const pages[]={&id_Web_Base,W(2),W(3),W(4),W(5),W(6),W(7),W(8),W(9),W(10),W(11),W(12),W(13),
        W(14),W(15),W(16),W(17),W(18),W(19),W(20),W(21),W(22),W(23),W(24),W(25)};
    static const IID *const envs[]={&id_Env_Environment,E(2),E(3),E(4),E(5),E(6),E(7),E(8),E(9),E(10),E(11),E(12),E(13),E(14)};
    static const IID *const profiles[]={&id_Profile_Profile,P(2),P(3),P(4),P(5),P(6),P(7),P(8)};
    static const IID *const ctls[]={&id_Ctl_Controller,&id_Ctl_Controller2,&id_Ctl_Controller3,&id_Ctl_Controller4};
    // ICoreWebView2_26 和 Environment15，SDK 1.0.2849.39、1.0.3405.78 才有。
    static const IID newer[]={{0x806268b8,0xf897,0x5685,{0x88,0xe5,0xc4,0x5f,0xca,0x0b,0x1a,0x48}},
        {0x2ac5ebfb,0xe654,0x5961,{0xa6,0x67,0x79,0x71,0x88,0x5c,0x7b,0x27}}};
    const IID *next[]={&newer[0]},*later[]={&newer[1]};
    versions("Settings",set,settings,9);
    versions("ICoreWebView2",web,pages,25);
    versions("Environment",env,envs,14);
    versions("Profile",profile,profiles,8);
    versions("Controller",ctl,ctls,4);
    versions("ICoreWebView2_26",web,next,1);
    versions("Environment15",env,later,1);
}
#define TOGGLE(name) do { BOOL a=-1,b=-1; HRESULT r=V(Settings,set)->get_##name(set,&a), \
    p=V(Settings,set)->put_##name(set,!a),q=V(Settings,set)->get_##name(set,&b); \
    SAY(#name " 读 %08lx %d 写 %08lx 再读 %08lx %d\n",r,a,p,q,b); V(Settings,set)->put_##name(set,a); } while (0)
static void settings(Obj *set,Obj *profile)
{
    TOGGLE(IsScriptEnabled); TOGGLE(IsWebMessageEnabled); TOGGLE(AreDefaultScriptDialogsEnabled);
    TOGGLE(IsStatusBarEnabled); TOGGLE(AreDevToolsEnabled); TOGGLE(AreDefaultContextMenusEnabled);
    TOGGLE(AreHostObjectsAllowed); TOGGLE(IsZoomControlEnabled); TOGGLE(IsBuiltInErrorPageEnabled);
    TOGGLE(AreBrowserAcceleratorKeysEnabled); TOGGLE(IsPasswordAutosaveEnabled); TOGGLE(IsGeneralAutofillEnabled);
    TOGGLE(IsPinchZoomEnabled); TOGGLE(IsSwipeNavigationEnabled); TOGGLE(IsReputationCheckingRequired);
    TOGGLE(IsNonClientRegionSupportEnabled);
    int items=-1;
    V(Settings,set)->get_HiddenPdfToolbarItems(set,&items);
    HRESULT hr=V(Settings,set)->put_HiddenPdfToolbarItems(set,5);
    int now=-1;
    V(Settings,set)->get_HiddenPdfToolbarItems(set,&now);
    SAY("HiddenPdfToolbarItems %d 写 %08lx 再读 %d\n",items,hr,now);
    // Settings4、Profile6：两边是同一个值。
    BOOL b=-1;
    V(Settings,set)->put_IsPasswordAutosaveEnabled(set,TRUE);
    V(Profile,profile)->get_IsPasswordAutosaveEnabled(profile,&b);
    V(Profile,profile)->put_IsPasswordAutosaveEnabled(profile,FALSE);
    BOOL c=-1;
    V(Settings,set)->get_IsPasswordAutosaveEnabled(set,&c);
    SAY("自动存密码跟着配置文件 %d %d\n",b,c);
}
static void agent(Obj *web,Obj *set)
{
    LPWSTR ua=NULL;
    HRESULT hr=V(Settings,set)->get_UserAgent(set,&ua);
    show(web,L"<title>a</title>");
    WCHAR quoted[600];
    swprintf(quoted,600,L"\"%ls\"",ua);
    SAY("UserAgent %08lx 和网页一样 %d\n",hr,!wcscmp(quoted,eval(web,L"navigator.userAgent")));
    CoTaskMemFree(ua);
    hr=V(Settings,set)->put_UserAgent(set,L"Probe/1");
    HRESULT empty=V(Settings,set)->put_UserAgent(set,L"");
    V(Settings,set)->get_UserAgent(set,&ua);
    show(web,L"<title>b</title>");
    SAY("改成 %08lx %08lx %s 网页 %s\n",hr,empty,u(ua),u(eval(web,L"navigator.userAgent")));
    CoTaskMemFree(ua);
}
static void controller(Obj *ctl)
{
    double scale=0,other=0;
    BOOL detect=-1,drop=-1;
    int mode=-1,now=-1;
    V(Ctl,ctl)->get_RasterizationScale(ctl,&scale);
    V(Ctl,ctl)->get_ShouldDetectMonitorScaleChanges(ctl,&detect);
    V(Ctl,ctl)->get_BoundsMode(ctl,&mode);
    V(Ctl,ctl)->get_AllowExternalDrop(ctl,&drop);
    SAY("缩放比和屏幕一样 %d 跟着屏幕 %d Bounds %d 拖入 %d\n",scale==GetDpiForWindow(win)/96.,detect,mode,drop);
    HRESULT a=V(Ctl,ctl)->put_ShouldDetectMonitorScaleChanges(ctl,FALSE),b=V(Ctl,ctl)->put_RasterizationScale(ctl,2.5);
    HRESULT c=V(Ctl,ctl)->put_BoundsMode(ctl,1),d=V(Ctl,ctl)->put_AllowExternalDrop(ctl,FALSE);
    V(Ctl,ctl)->get_RasterizationScale(ctl,&other);
    V(Ctl,ctl)->get_BoundsMode(ctl,&now);
    V(Ctl,ctl)->get_AllowExternalDrop(ctl,&drop);
    SAY("改 %08lx %08lx %08lx %08lx 得 %g %d %d 不许 %08lx %08lx\n",a,b,c,d,other,now,drop,
        V(Ctl,ctl)->put_RasterizationScale(ctl,0),V(Ctl,ctl)->put_BoundsMode(ctl,2));
    V(Ctl,ctl)->put_BoundsMode(ctl,0); V(Ctl,ctl)->put_AllowExternalDrop(ctl,TRUE);
    V(Ctl,ctl)->put_RasterizationScale(ctl,scale); V(Ctl,ctl)->put_ShouldDetectMonitorScaleChanges(ctl,TRUE);
    SAY("MoveFocus");
    for (int i=0;i<4;i++) SAY(" %08lx",V(Ctl,ctl)->MoveFocus(ctl,i));
    SAY("\n");
}
static void profiles(Obj *web,Obj *profile)
{
    int scheme=-1;
    V(Profile,profile)->get_PreferredColorScheme(profile,&scheme);
    SAY("配色 %d",scheme);
    static const LPCWSTR dark=L"matchMedia('(prefers-color-scheme: dark)').matches";
    for (int i=1;i<3;i++) {
        V(Profile,profile)->put_PreferredColorScheme(profile,i);
        eval(web,L"1"); Sleep(200);
        SAY(" %d %s",i,u(eval(web,dark)));
    }
    SAY("\n");
    LPWSTR name=NULL,path=NULL;
    V(Profile,profile)->get_ProfileName(profile,&name); V(Profile,profile)->get_ProfilePath(profile,&path);
    SAY("配置 %s %s",u(name),u(path));
    CoTaskMemFree(name); CoTaskMemFree(path);
    // 无痕的那份和默认的互相看不见。
    Obj *opt=NULL,*other=NULL,*jar=NULL,*mine=NULL,*cookie=NULL,*private=NULL;
    V(Env,env)->CreateCoreWebView2ControllerOptions(env,&opt);
    HRESULT bad=V(ViewOptions,opt)->put_ProfileName(opt,L"a/b"),good=V(ViewOptions,opt)->put_ProfileName(opt,L"Second");
    V(ViewOptions,opt)->put_IsInPrivateModeEnabled(opt,TRUE);
    Obj *ctl=make_view(opt,&other);
    if (!ctl) return;
    BOOL secret=-1;
    V(Web,other)->get_Profile(other,&private);
    V(Profile,private)->get_IsInPrivateModeEnabled(private,&secret);
    V(Profile,private)->get_ProfileName(private,&name);
    SAY(" 另一份 %08lx %08lx %s 无痕 %d\n",bad,good,u(name),secret);
    CoTaskMemFree(name);
    V(Profile,profile)->get_CookieManager(profile,&mine); V(Web,other)->get_CookieManager(other,&jar);
    V(Cookies,mine)->CreateCookie(mine,L"k",L"v",L"127.0.0.1",L"/",&cookie);
    V(Cookies,mine)->AddOrUpdateCookie(mine,cookie);
    UINT32 n[3]={9,9,9};
    Obj *from[]={mine,jar,mine};
    for (int i=0;i<3;i++) {
        if (i==2) { V(Profile,profile)->ClearBrowsingData(profile,0x40,&status); SAY("清 Cookie %d %08lx\n",wait_for(&ready,10000),last); }
        V(Cookies,from[i])->GetCookies(from[i],NULL,&object);
        if (wait_for(&ready,10000) && got) V(List,got)->get_Count(got,&n[i]);
    }
    SAY("Cookie 默认 %u 无痕 %u 清完 %u\n",n[0],n[1],n[2]);
    V(Ctl,ctl)->Close(ctl);
}
static void scripts(Obj *web)
{
    static const LPCWSTR lines[]={L"({a:1})",L"'字'",L"undefined",L"null.x"};
    for (int i=0;i<4;i++) {
        BOOL ok=-1,str=-1;
        LPWSTR json=NULL,s=NULL;
        Obj *e=NULL;
        HRESULT hr=V(Web,web)->ExecuteScriptWithResult(web,lines[i],&object);
        if (FAILED(hr) || !wait_for(&ready,10000) || !got) { SAY("脚本没有回答 %08lx\n",hr); continue; }
        V(Answer,got)->get_Succeeded(got,&ok); V(Answer,got)->get_ResultAsJson(got,&json);
        V(Answer,got)->TryGetResultAsString(got,&s,&str);
        HRESULT x=V(Answer,got)->get_Exception(got,&e);
        SAY("脚本 %d %s 字串 %d [%s] 异常 %08lx\n",ok,u(json),str,u(s),x);
        CoTaskMemFree(json); CoTaskMemFree(s);
    }
}
static void misc(Obj *ctl,Obj *web)
{
    UINT32 pid=9,n=9;
    BOOL b=-1;
    Obj *list=NULL,*print=NULL;
    double w=0;
    HRESULT a=V(Web,web)->get_BrowserProcessId(web,&pid),c=V(Env,env)->GetProcessInfos(env,&list);
    V(Processes,list)->get_Count(list,&n);
    SAY("进程 %08lx %u %08lx %u\n",a,pid,c,n);
    a=V(Web,web)->TrySuspend(web,&string);
    V(Ctl,ctl)->put_IsVisible(ctl,FALSE);
    c=V(Web,web)->TrySuspend(web,&string);
    BOOL answered=wait_for(&ready,5000);
    V(Web,web)->get_IsSuspended(web,&b);
    SAY("挂起 看得见 %08lx 看不见 %08lx 回答 %d %08lx 挂着 %d 恢复 %08lx\n",a,c,answered,last,b,V(Web,web)->Resume(web));
    V(Ctl,ctl)->put_IsVisible(ctl,TRUE);
    V(Env,env)->CreatePrintSettings(env,&print);
    V(Print,print)->get_PageWidth(print,&w);
    SAY("打印设置 %g 坏值 %08lx 静音 %08lx %08lx\n",w,V(Print,print)->put_ScaleFactor(print,3),
        V(Web,web)->put_IsMuted(web,FALSE),V(Web,web)->put_IsMuted(web,TRUE));
    Token t;
    int fine=0;
#define TRY(name) do { t.value=0; if (SUCCEEDED(V(Web,web)->add_##name(web,&loading,&t)) && t.value && \
    SUCCEEDED(V(Web,web)->remove_##name(web,t))) fine++; } while (0)
    TRY(FrameNavigationStarting); TRY(FrameNavigationCompleted); TRY(FrameCreated); TRY(ClientCertificateRequested);
    TRY(BasicAuthenticationRequested); TRY(IsMutedChanged); TRY(IsDocumentPlayingAudioChanged); TRY(StatusBarTextChanged);
    TRY(IsDefaultDownloadDialogOpenChanged); TRY(FaviconChanged); TRY(LaunchingExternalUriScheme);
    TRY(NotificationReceived); TRY(SaveAsUIShowing);
    SAY("能登记的事件 %d/13\n",fine);
}
// Settings.IsBuiltInErrorPageEnabled、ContentLoadingEventArgs.IsErrorPage。刚放开的端口没有人听，连过去就是拒绝。
static void failures(Obj *web,Obj *set)
{
    WSADATA wsa;
    WSAStartup(0x202,&wsa);
    SOCKET s=socket(AF_INET,SOCK_STREAM,0);
    struct sockaddr_in at={.sin_family=AF_INET,.sin_addr.s_addr=htonl(INADDR_LOOPBACK)};
    int size=sizeof(at);
    bind(s,(struct sockaddr*)&at,size); getsockname(s,(struct sockaddr*)&at,&size); closesocket(s);
    WCHAR address[64];
    swprintf(address,64,L"http://127.0.0.1:%d/x",ntohs(at.sin_port));
    for (int i=1;i>=0;i--) {
        V(Settings,set)->put_IsBuiltInErrorPageEnabled(set,i);
        BOOL end=go(web,address);
        SAY("连不上 完成 %d 成功 %d 错误 %d 出错页 %d",end,success,web_error,error_page);
        SAY(" 有字 %s 地址 ",u(eval(web,L"document.body.innerText.trim().length>0")));
        LPWSTR uri=NULL;
        V(Web,web)->get_Source(web,&uri);
        SAY("%d\n",!wcscmp(uri,address));
        CoTaskMemFree(uri);
    }
    BOOL end=show(web,L"<title>好</title>");
    SAY("之后 完成 %d 成功 %d 出错页 %d\n",end,success,error_page);
}
int wmain(void)
{
    Create create=start_kit();
    if (!create) { SAY("没有加载器\n"); return 1; }
    static const LPCWSTR args[]={L"--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required",
        L"--proxy-server=http://127.0.0.1:9",L"--lang=\"a b\" --proxy-pac-url=x"};
    option_lang=L"zh-CN"; option_target=L"140.0.3485.44";
    for (int i=2;i>=0;i--) {
        option_args=args[i]; env=make_env(create,&options);
        SAY("启动参数 %d 环境 %d %08lx\n",i,env!=NULL,last);
    }
    Obj *web=NULL,*set=NULL,*profile=NULL,*ctl=env?make_view(NULL,&web):NULL;
    if (!ctl) return 1;
    watch(web);
    V(Web,web)->get_Settings(web,&set); V(Web,web)->get_Profile(web,&profile);
    interfaces(web,ctl,set,profile);
    settings(set,profile);
    agent(web,set);
    controller(ctl);
    profiles(web,profile);
    scripts(web);
    misc(ctl,web);
    failures(web,set);
    V(Ctl,ctl)->Close(ctl);
    SAY("END\n");
    ExitProcess(0);
}
