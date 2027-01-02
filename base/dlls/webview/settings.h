// SPDX-License-Identifier: LGPL-2.1-or-later
// SDK ICoreWebView2Settings 到 Settings9、Profile 到 Profile8、ControllerOptions2、Controller3 和 4。
// 默认值照各属性的公开说明。WebKit 有对应公开接口的真生效，没有的只记住值，逐项见 docs/research/webmore.md。
static HRESULT configure(Obj *o,unsigned bit,BOOL value)
{
    CHECK(o);
    unsigned old=o->flags;
    o->flags=value?old|bit:old&~bit;
    HRESULT hr=command(o->web,Configure,0,0,NULL);
    if (FAILED(hr)) o->flags=old;
    return hr;
}
#define SETTING(name,bit) GET(Settings,name,BOOL,!!(o->flags&bit)) \
    HR Settings_put_##name(Obj *o,BOOL v) { return configure(o,bit,v); }
SETTING(IsScriptEnabled,FlagScript)
SETTING(IsWebMessageEnabled,FlagMessage)
SETTING(AreHostObjectsAllowed,FlagHost)
SETTING(AreDefaultContextMenusEnabled,FlagMenu)
SETTING(AreDevToolsEnabled,FlagTools)
SETTING(IsZoomControlEnabled,FlagZoom)
SETTING(AreDefaultScriptDialogsEnabled,FlagDialog)
SETTING(IsStatusBarEnabled,FlagStatus)
SETTING(IsBuiltInErrorPageEnabled,FlagErrorPage)
SETTING(AreBrowserAcceleratorKeysEnabled,FlagKeys)
SETTING(IsPinchZoomEnabled,FlagPinch)
SETTING(IsSwipeNavigationEnabled,FlagSwipe)
SETTING(IsReputationCheckingRequired,FlagReputation)
SETTING(IsNonClientRegionSupportEnabled,FlagRegion)
GET(Settings,HiddenPdfToolbarItems,int,o->status)
PUT(Settings,HiddenPdfToolbarItems,int,status)
// Settings2.UserAgent：读到的是网页真正送出去的那一份，不冒充 Edge。空串不改。
HR Settings_get_UserAgent(Obj *o,LPWSTR *p) { CHECK(o); return copy(o->text[0]?o->text[0]:agent,p); }
HR Settings_put_UserAgent(Obj *o,LPCWSTR s)
{
    CHECK(o);
    if (!s) return E_POINTER;
    if (!*s) return S_OK;
    if (wcspbrk(s,L"\r\n")) return E_INVALIDARG;
    HRESULT hr=command(o->web,SetAgent,0,0,s);
    return FAILED(hr)?hr:replace(&o->text[0],s);
}

// 同一个环境里配置文件的名字不分大小写。环境只借给它一个地址，环境没了先抹掉。
static Obj *find_profile(Obj *env,LPCWSTR name,BOOL secret)
{
    if (!name || !*name) name=L"Default";
    for (unsigned i=0;i<env->count;i++)
        if (env->items[i]->visible==!!secret && !_wcsicmp(env->items[i]->text[1],name)) return env->items[i];
    Obj *p=make(Profile);
    if (!p) return NULL;
    p->visible=!!secret; p->home=env; p->flags=2; p->bounds.left=2; // 通用自动填写开着，跟踪防护 BALANCED
    if (!(p->text[1]=_wcsdup(name)) || FAILED(append_item(env,p,env->count))) { release(p); return NULL; }
    release(p);
    return p;
}
// 和 Mac 那边说的存储夹：默认配置就是用户数据夹，别的名字和无痕各有一份。
static WCHAR *store_key(Obj *env,Obj *profile)
{
    size_t n=wcslen(env->text[0])+wcslen(profile->text[1])+16;
    WCHAR *s=calloc(n,sizeof(WCHAR));
    if (s) swprintf(s,n,!profile->visible && !_wcsicmp(profile->text[1],L"Default")?L"%ls":L"%ls\\%ls|%d",
                    env->text[0],profile->text[1],profile->visible);
    return s;
}
static Obj *next_view(Obj *profile,Obj *w)
{
    w=w?w->peer:profile->home?profile->home->peer:NULL;
    while (w && (w->profile!=profile || w->closed || !w->view)) w=w->peer;
    return w;
}
HR Profile_get_ProfileName(Obj *o,LPWSTR *p) { CHECK(o); return copy(o->text[1],p); }
// 哪份存储都不落盘（ADR 0351），默认的也照实答是无痕。
GET(Profile,IsInPrivateModeEnabled,BOOL,TRUE)
HR Profile_get_ProfilePath(Obj *o,LPWSTR *p)
{
    CHECK(o);
    if (!p) return E_POINTER;
    *p=NULL;
    if (!o->home) return E_FAIL;
    WCHAR path[32768];
    if (_snwprintf(path,32768,L"%ls\\EBWebView\\%ls",o->home->text[0],o->text[1])<0) return E_FAIL;
    return copy(path,p);
}
#define SHARED(name,bit) \
    GET(Profile,name,BOOL,!!(o->flags&bit)) \
    HR Profile_put_##name(Obj *o,BOOL v) { CHECK(o); o->flags=v?o->flags|bit:o->flags&~bit; return S_OK; } \
    HR Settings_get_##name(Obj *o,BOOL *p) { CHECK(o); return Profile_get_##name(o->web->profile,p); } \
    HR Settings_put_##name(Obj *o,BOOL v) { CHECK(o); return Profile_put_##name(o->web->profile,v); }
SHARED(IsPasswordAutosaveEnabled,1)
SHARED(IsGeneralAutofillEnabled,2)
GET(Profile,PreferredTrackingPreventionLevel,int,o->bounds.left)
HR Profile_put_PreferredTrackingPreventionLevel(Obj *o,int v)
{
    CHECK(o);
    if (v<0 || v>3) return E_INVALIDARG;
    o->bounds.left=v; return S_OK;
}
GET(Profile,PreferredColorScheme,int,o->status)
HR Profile_put_PreferredColorScheme(Obj *o,int v)
{
    CHECK(o);
    if (v<0 || v>2) return E_INVALIDARG;
    o->status=v;
    for (Obj *w=next_view(o,NULL);w;w=next_view(o,w)) command(w,SetScheme,0,v,NULL);
    return S_OK;
}
HR Profile_get_CookieManager(Obj *o,Obj **out)
{
    CHECK(o);
    if (!out) return E_POINTER;
    *out=NULL;
    Obj *w=next_view(o,NULL);
    return w?give(w->cookies,out):E_FAIL;
}
// Profile2.ClearBrowsingData。存储只活在开着的视图里，一个视图都没有时本来就是空的。
// WebKit 只能给起点，结束时间早于现在的那种不能照办，也不能多删。
static HRESULT clear_data(Obj *o,unsigned kinds,double start,double end,Handler *h)
{
    CHECK(o);
    if (!h) return E_POINTER;
    if (!isfinite(start) || end<start) return E_INVALIDARG;
    FILETIME now;
    GetSystemTimeAsFileTime(&now);
    double seconds=(((UINT64)now.dwHighDateTime<<32|now.dwLowDateTime)-116444736000000000ULL)/1e7;
    if (end<seconds-1) return E_NOTIMPL;
    Obj *w=next_view(o,NULL);
    if (!w) return o->home?later_status(o->home,h,S_OK):E_FAIL;
    Token t={0};
    HRESULT hr=subscribe(w,ClearResult,h,&t);
    if (SUCCEEDED(hr)) hr=send_fields(w,ClearData,t.value,kinds,start,NULL,NULL,NULL,NULL);
    if (FAILED(hr)) { Link *l=take(w,ClearResult,t.value); if (l) unlink_one(l); }
    return hr;
}
HR Profile_ClearBrowsingData(Obj *o,int kinds,Handler *h) { return clear_data(o,kinds,0,INFINITY,h); }
HR Profile_ClearBrowsingDataInTimeRange(Obj *o,int kinds,double a,double b,Handler *h) { return clear_data(o,kinds,a,b,h); }
HR Profile_ClearBrowsingDataAll(Obj *o,Handler *h) { return clear_data(o,0xffff,0,INFINITY,h); }

// ControllerOptions。名字只许文档列的那些字符，至多 64 个，不能以点和空格收尾。
HR ViewOptions_get_ProfileName(Obj *o,LPWSTR *p) { CHECK(o); return copy(o->text[0],p); }
HR ViewOptions_put_ProfileName(Obj *o,LPCWSTR s)
{
    CHECK(o);
    if (!s) return E_POINTER;
    size_t n=wcslen(s);
    if (n>64 || (n && (s[n-1]=='.' || s[n-1]==' '))) return E_INVALIDARG;
    for (LPCWSTR c=s;*c;c++) if (*c>127 || (!iswalnum(*c) && !wcschr(L"#@$()+-_~. ",*c))) return E_INVALIDARG;
    return replace(&o->text[0],s);
}
GET(ViewOptions,IsInPrivateModeEnabled,BOOL,o->visible)
PUT(ViewOptions,IsInPrivateModeEnabled,BOOL,visible)
HR ViewOptions_get_ScriptLocale(Obj *o,LPWSTR *p) { CHECK(o); return copy(o->text[1],p); }
HR ViewOptions_put_ScriptLocale(Obj *o,LPCWSTR s) { CHECK(o); return replace(&o->text[1],s); }
HR Env_CreateCoreWebView2ControllerOptions(Obj *o,Obj **out)
{
    CHECK(o);
    if (!out) return E_POINTER;
    *out=make(ViewOptions);
    return *out?S_OK:E_OUTOFMEMORY;
}
HR Env_CreateCoreWebView2Controller(Obj *o,HWND parent,Handler *h) { return create_view(o,parent,NULL,FALSE,FALSE,h); }
HR Env_CreateCoreWebView2CompositionController(Obj *o,HWND parent,Handler *h) { return create_view(o,parent,NULL,FALSE,TRUE,h); }
HR Env_CreateCoreWebView2ControllerWithOptions(Obj *o,HWND parent,Obj *options,Handler *h)
{
    CHECK(o);
    if (!options || options->v!=tables[ViewOptions]) return E_INVALIDARG;
    return create_view(o,parent,options->text[0],options->visible,FALSE,h);
}
HR Env_CreateCoreWebView2CompositionControllerWithOptions(Obj *o,HWND parent,Obj *options,Handler *h)
{
    CHECK(o);
    if (!options || options->v!=tables[ViewOptions]) return E_INVALIDARG;
    return create_view(o,parent,options->text[0],options->visible,TRUE,h);
}

// Controller3。Bounds 和缩放比的关系照 BoundsMode 的说明。没有自己改过时和换屏以前一样。
GET(Ctl,RasterizationScale,double,o->raster)
GET(Ctl,ShouldDetectMonitorScaleChanges,BOOL,o->detect)
GET(Ctl,BoundsMode,int,o->status)
static void track_scale(Obj *o)
{
    double now=GetDpiForWindow(o->parent)/96.;
    if (now<=0 || now==o->monitor) return;
    o->monitor=now;
    if (o->detect) o->raster=now;
    Ctl_NotifyParentWindowPositionChanged(o);
    if (o->detect) fire(o,RasterizationScaleChanged,NULL);
}
HR Ctl_put_RasterizationScale(Obj *o,double v)
{
    CHECK(o);
    if (!isfinite(v) || v<=0) return E_INVALIDARG;
    o->raster=v;
    return Ctl_NotifyParentWindowPositionChanged(o);
}
HR Ctl_put_ShouldDetectMonitorScaleChanges(Obj *o,BOOL v)
{
    CHECK(o);
    o->detect=!!v;
    if (o->detect) o->monitor=0; // 重新打开时马上对一次
    return S_OK;
}
HR Ctl_put_BoundsMode(Obj *o,int v)
{
    CHECK(o);
    if (v<0 || v>1) return E_INVALIDARG;
    o->status=v;
    return Ctl_NotifyParentWindowPositionChanged(o);
}
GET(Ctl,AllowExternalDrop,BOOL,!o->cancel)
HR Ctl_put_AllowExternalDrop(Obj *o,BOOL v)
{
    HRESULT hr=command(o->web,AllowDrop,0,!!v,NULL);
    if (SUCCEEDED(hr)) o->cancel=!v;
    return hr;
}
