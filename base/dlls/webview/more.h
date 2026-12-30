// SPDX-License-Identifier: LGPL-2.1-or-later
// SDK ICoreWebView2_3 到 _25、Environment5 到 14 里软件常用的。问得到接口就会被用，
// 没做的方法答什么、会不会让程序直接退出，逐条见 docs/research/webmore.md。
HR Env_get_UserDataFolder(Obj *o,LPWSTR *p) { CHECK(o); return copy(o->text[0],p); }
// 渲染、网络这些进程是 Mac 的，没有 Windows 进程号。拿自己的顶上，程序会等它退出甚至结束它。
GET(Web,BrowserProcessId,UINT32,0)
HR Env_GetProcessInfos(Obj *o,Obj **out)
{
    CHECK(o);
    if (!out) return E_POINTER;
    *out=make(Processes);
    return *out?S_OK:E_OUTOFMEMORY;
}
GET(Processes,Count,UINT32,0)
HR Processes_GetValueAtIndex(Obj *o,UINT32 i,Obj **out)
{
    (void)i; CHECK(o);
    if (!out) return E_POINTER;
    *out=NULL; return E_INVALIDARG;
}
// _3。TrySuspend 是尽力而为，做不到照文档答 S_OK 加 FALSE。看得见时答 ERROR_INVALID_STATE。
HR Web_TrySuspend(Obj *o,Handler *h)
{
    CHECK(o);
    if (!h) return E_POINTER;
    if (o->ctl->visible) return HRESULT_FROM_WIN32(ERROR_INVALID_STATE);
    return later(o,h,NULL,S_OK,NULL,NULL);
}
HR Web_Resume(Obj *o) { CHECK(o); return S_OK; }
GET(Web,IsSuspended,BOOL,FALSE)
GET(Web,MemoryUsageTargetLevel,int,o->status)
HR Web_put_MemoryUsageTargetLevel(Obj *o,int v)
{
    CHECK(o);
    if (v<0 || v>1) return E_INVALIDARG;
    o->status=v; return S_OK;
}
// WebKit 没有公开的打开检查器入口。页面在 Safari 的「开发」菜单里能查，这里不另报错。
HR Web_OpenDevToolsWindow(Obj *o) { CHECK(o); return S_OK; }
GET(Web,IsMuted,BOOL,FALSE)
HR Web_put_IsMuted(Obj *o,BOOL v) { CHECK(o); return v?E_NOTIMPL:S_OK; }
HR Web_get_StatusBarText(Obj *o,LPWSTR *p) { CHECK(o); return copy(NULL,p); }
// _9。没有默认的下载浮窗：一直是关着的，位置只记住。
GET(Web,IsDefaultDownloadDialogOpen,BOOL,FALSE)
HR Web_CloseDefaultDownloadDialog(Obj *o) { CHECK(o); return S_OK; }
GET(Web,DefaultDownloadDialogCornerAlignment,int,o->bounds.left)
PUT(Web,DefaultDownloadDialogCornerAlignment,int,bounds.left)
GET(Web,DefaultDownloadDialogMargin,POINT,o->point)
PUT(Web,DefaultDownloadDialogMargin,POINT,point)
// _14。从不接受「总是允许」，没有要清的记录。
HR Web_ClearServerCertificateErrorActions(Obj *o,Handler *h)
{
    CHECK(o);
    return h?later_status(o,h,S_OK):E_POINTER;
}
HR Web_PostWebMessageAsJsonWithAdditionalObjects(Obj *o,LPCWSTR s,Obj *objects)
{
    CHECK(o);
    return objects?E_NOTIMPL:Web_PostWebMessageAsJson(o,s);
}
// _21。
HR Web_ExecuteScriptWithResult(Obj *o,LPCWSTR s,Handler *h)
{
    return s && h?pending(o,ScriptAnswer,h,Evaluate,s):E_POINTER;
}
GET(Answer,Succeeded,BOOL,!o->flags)
STR(Answer,ResultAsJson,text[0])
HR Answer_TryGetResultAsString(Obj *o,LPWSTR *s,BOOL *ok)
{
    CHECK(o);
    if (!s || !ok) return E_POINTER;
    *ok=o->handled;
    return copy(o->handled?o->text[1]:NULL,s);
}
HR Answer_get_Exception(Obj *o,Obj **out)
{
    CHECK(o);
    if (!out) return E_POINTER;
    *out=NULL;
    if (!o->flags) return E_INVALIDARG;
    Obj *e=make(ScriptError);
    if (!e) return E_OUTOFMEMORY;
    if (!(e->text[0]=_wcsdup(o->text[1]))) { release(e); return E_OUTOFMEMORY; }
    RETURN_VALUE(out,e);
}
GET(ScriptError,LineNumber,UINT32,0)
GET(ScriptError,ColumnNumber,UINT32,0)
HR ScriptError_get_Name(Obj *o,LPWSTR *p) { CHECK(o); return copy(NULL,p); }
STR(ScriptError,Message,text[0])
HR ScriptError_get_ToJson(Obj *o,LPWSTR *p) { CHECK(o); return copy(L"{}",p); }

GET(Failure,Reason,int,0)
GET(Failure,ExitCode,int,1)
HR Failure_get_ProcessDescription(Obj *o,LPWSTR *p) { CHECK(o); return copy(NULL,p); }
HR Failure_get_FailureSourceModulePath(Obj *o,LPWSTR *p) { CHECK(o); return copy(NULL,p); }
GET(Start,NavigationKind,int,o->status)
HR Start_get_AdditionalAllowedFrameAncestors(Obj *o,LPWSTR *p) { CHECK(o); return copy(NULL,p); }
GET(Done,HttpStatusCode,int,(int)o->flags)
HR Message_get_AdditionalObjects(Obj *o,Obj **out)
{
    CHECK(o);
    if (!out) return E_POINTER;
    *out=NULL; return S_OK; // 没有随信附的对象
}
HR Popup_get_Name(Obj *o,LPWSTR *p) { CHECK(o); return copy(o->text[1],p); }
GET(Permission,Handled,BOOL,o->handled)
PUT(Permission,Handled,BOOL,handled)
GET(Permission,SavesInProfile,BOOL,!o->cancel)
HR Permission_put_SavesInProfile(Obj *o,BOOL v) { CHECK(o); o->cancel=!v; return S_OK; }
GET(Resource,RequestedSourceKind,int,1)
// 微软《WM_KEYDOWN》lParam 的位。按住不放的重复由 Mac 那边标在 count。
GET(Key,KeyEventLParam,INT,1|(INT)MapVirtualKeyW(o->flags,MAPVK_VK_TO_VSC)<<16|(o->status&2?1<<29:0)|
    (o->status&1?(INT)0xc0000000:o->initiated?1<<30:0))
HR Key_get_PhysicalKeyStatus(Obj *o,KeyStatus *p)
{
    CHECK(o);
    if (!p) return E_POINTER;
    *p=(KeyStatus){{1,MapVirtualKeyW(o->flags,MAPVK_VK_TO_VSC),0,!!(o->status&2),o->initiated || (o->status&1),o->status&1}};
    return S_OK;
}
GET(Key,IsBrowserAcceleratorKeyEnabled,BOOL,!o->cancel)
HR Key_put_IsBrowserAcceleratorKeyEnabled(Obj *o,BOOL v) { CHECK(o); o->cancel=!v; return S_OK; }

// PrintSettings2 的默认值照公开说明。PrintToPdf 收下它，纸张、边距还没有生效。
struct Paper { double size[7]; int choice[8]; };
HR Env_CreatePrintSettings(Obj *o,Obj **out)
{
    CHECK(o);
    if (!out) return E_POINTER;
    *out=NULL;
    Obj *p=make(Print);
    if (!p || !(p->paper=malloc(sizeof(struct Paper)))) { if (p) release(p); return E_OUTOFMEMORY; }
    *p->paper=(struct Paper){{1,8.5,11,1/2.54,1/2.54,1/2.54,1/2.54},{0,0,0,1,1}};
    RETURN_VALUE(out,p);
}
#define SIZE(name,i,ok) GET(Print,name,double,o->paper->size[i]) \
    HR Print_put_##name(Obj *o,double v) { CHECK(o); if (!isfinite(v) || !(ok)) return E_INVALIDARG; o->paper->size[i]=v; return S_OK; }
SIZE(ScaleFactor,0,v>=0.1 && v<=2)
SIZE(PageWidth,1,v>0)
SIZE(PageHeight,2,v>0)
SIZE(MarginTop,3,v>=0)
SIZE(MarginBottom,4,v>=0)
SIZE(MarginLeft,5,v>=0)
SIZE(MarginRight,6,v>=0)
GET(Print,Orientation,int,o->status)
HR Print_put_Orientation(Obj *o,int v) { CHECK(o); if (v<0 || v>1) return E_INVALIDARG; o->status=v; return S_OK; }
#define CHOICE(name,i,lo,hi) GET(Print,name,int,o->paper->choice[i]) \
    HR Print_put_##name(Obj *o,int v) { CHECK(o); if (v<lo || v>hi) return E_INVALIDARG; o->paper->choice[i]=v; return S_OK; }
CHOICE(ShouldPrintBackgrounds,0,INT_MIN,INT_MAX)
CHOICE(ShouldPrintSelectionOnly,1,INT_MIN,INT_MAX)
CHOICE(ShouldPrintHeaderAndFooter,2,INT_MIN,INT_MAX)
CHOICE(Copies,4,1,999)
CHOICE(Collation,5,0,2)
CHOICE(ColorMode,6,0,2)
CHOICE(Duplex,7,0,3)
GET(Print,PagesPerSide,INT32,o->paper->choice[3])
HR Print_put_PagesPerSide(Obj *o,INT32 v)
{
    CHECK(o);
    if (v!=1 && v!=2 && v!=4 && v!=6 && v!=9 && v!=16) return E_INVALIDARG;
    o->paper->choice[3]=v; return S_OK;
}
GET(Print,MediaSize,int,o->tag)
HR Print_put_MediaSize(Obj *o,int v) { CHECK(o); if (v<0 || v>1) return E_INVALIDARG; o->tag=v; return S_OK; }
#define WORDS(name,i) STR(Print,name,text[i]) \
    HR Print_put_##name(Obj *o,LPCWSTR s) { CHECK(o); return replace(&o->text[i],s?s:L""); }
WORDS(HeaderTitle,0)
WORDS(FooterUri,1)
WORDS(PageRanges,2)
WORDS(PrinterName,3)
