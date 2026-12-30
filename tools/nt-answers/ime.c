// SPDX-License-Identifier: MIT
// 微软「Input Method Manager」「WM_IME_COMPOSITION」「ITextStoreACP」。
// 不给参数问真 Windows。tsf、edit 另在隔离桌面复问，stage、ansi 等在不开窗口的底座上跑。
// 编译见 docs/research/ime.md。文字按 UTF-16 单元或 ANSI 字节输出。
#define _WIN32_WINNT 0x0a00
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <imm.h>
#include <msctf.h>
#include <textstor.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int ansi, quiet, bench, own, count, notify, move_focus;
static HWND second, field;
static int delayed, drop, busy, scroll, speed, letters;
static int movement, vertical, no_layout, undo, blur_mark;
static LARGE_INTEGER first;
static void grant(void);
static void layout_change(void);
static unsigned long long elapsed;
static void fields(HIMC h, DWORD flags)
{
    DWORD items[] = { GCS_COMPSTR, GCS_COMPATTR, GCS_COMPCLAUSE, GCS_CURSORPOS,
                      GCS_DELTASTART, GCS_RESULTSTR, GCS_RESULTCLAUSE };
    for (unsigned i = 0; i < sizeof(items)/sizeof(items[0]); i++) {
        DWORD k = items[i];
        if (!(flags & k)) continue;
        BYTE b[256] = {0};
        LONG n = ansi ? ImmGetCompositionStringA(h,k,b,sizeof(b)) : ImmGetCompositionStringW(h,k,b,sizeof(b));
        printf(" %lx=%ld",k,n);
        if (k == GCS_CURSORPOS || k == GCS_DELTASTART) continue;
        putchar('/');
        for (LONG j = 0; j < n && j < (LONG)sizeof(b); j++) printf("%02x",b[j]);
    }
}
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m==WM_TIMER && a==93) {
        KillTimer(w,93);
        SetFocus(second);
        return 0;
    }
    // 微软「SetWindowPos」「WM_DISPLAYCHANGE」：在组字过程中挪动无边框窗口。
    if (m==WM_KEYDOWN && movement) {
        int x=movement==1?240:movement==2?0:1200;
        int y=movement==2?0:80;
        int width=movement==2?GetSystemMetrics(SM_CXSCREEN):320;
        int height=movement==2?GetSystemMetrics(SM_CYSCREEN):160;
        SetWindowPos(w,NULL,x,y,width,height,SWP_NOZORDER|SWP_NOACTIVATE);
        printf("moved=%d,%d/%d,%d/%u\n",x,y,width,height,GetDpiForWindow(w));
    }
    if (m==WM_KEYDOWN && busy) { busy=0; puts("busy"); Sleep(2100); }
    if (m==WM_TIMER && a==91) { KillTimer(w,91); grant(); return 0; }
    if (m==WM_TIMER && a==92) { KillTimer(w,92); layout_change(); return 0; }
    if (speed && m==WM_KEYDOWN && !first.QuadPart) QueryPerformanceCounter(&first);
    if (speed && m==WM_CHAR) {
        if (a!=(WPARAM)(letters%2?0x597d:0x4f60)) puts("order-error");
        if (++letters==500) {
            LARGE_INTEGER end,freq;
            QueryPerformanceCounter(&end);
            QueryPerformanceFrequency(&freq);
            printf("letters=500 total_us=%lld\n",(end.QuadPart-first.QuadPart)*1000000/freq.QuadPart);
        }
    }
    if (m==WM_CLOSE && (field || (speed && letters<500))) return 0;
    // 微软「GetRawInputData」「ToUnicodeEx」。NOLEGACY 的程序自己记修饰键，
    // 只翻收到的按下事件，不靠 WM_CHAR 判断有没有收到键。
    if (m==WM_INPUT) {
        static BYTE keys[256];
        RAWINPUT in;
        UINT size=sizeof(in);
        if (GetRawInputData((HRAWINPUT)b,RID_INPUT,&in,&size,sizeof(RAWINPUTHEADER))!=(UINT)-1 &&
            in.header.dwType==RIM_TYPEKEYBOARD) {
            RAWKEYBOARD k=in.data.keyboard;
            UINT vk=k.VKey;
            if (vk==VK_LCONTROL || vk==VK_RCONTROL) vk=VK_CONTROL;
            if (vk==VK_LMENU || vk==VK_RMENU) vk=VK_MENU;
            if (vk<256) keys[vk]=k.Flags&RI_KEY_BREAK ? 0 : 128;
            if (!(k.Flags&RI_KEY_BREAK)) {
                WCHAR text[16]={0};
                int n=ToUnicodeEx(vk,k.MakeCode,keys,text,16,0,GetKeyboardLayout(0));
                printf("input=%02x/%d/%04x\n",vk,n,text[0]);
            }
        }
    }
    if (bench && m == WM_KEYDOWN) {
        elapsed += GetTickCount()-(DWORD)GetMessageTime();
        if (++count == 500)
            printf("keys=%d sum_ms=%llu\n",count,elapsed);
    }
    if (!speed && !bench && (m==WM_KEYDOWN || m==WM_CHAR || (!quiet &&
        (m==WM_IME_STARTCOMPOSITION || m==WM_IME_COMPOSITION || m==WM_IME_ENDCOMPOSITION || m==WM_IME_CHAR)))) {
        printf("msg=%04x w=%04lx l=%08lx",m,(DWORD)a,(DWORD)b);
        if (m==WM_IME_COMPOSITION) {
            HIMC h = ImmGetContext(w);
            fields(h,(DWORD)b);
            ImmReleaseContext(w,h);
        }
        puts("");
    }
    if (m==WM_APP+1) {
        HIMC h=ImmGetContext(w);
        if (notify) printf("finish=%d\n",ImmNotifyIME(h,NI_COMPOSITIONSTR,notify,0));
        ImmReleaseContext(w,h);
        if (move_focus) SetFocus(second);
        return 0;
    }
    if (m==WM_IME_COMPOSITION && (b&GCS_COMPSTR) && (notify || move_focus))
        PostMessageW(w,WM_APP+1,0,0);
    if (m==WM_IME_SETCONTEXT && own) b &= ~ISC_SHOWUICOMPOSITIONWINDOW;
    if (m==WM_IME_COMPOSITION && own) return 0;
    return ansi ? DefWindowProcA(w,m,a,b) : DefWindowProcW(w,m,a,b);
}

static void ask(HWND w)
{
    HIMC h=ImmGetContext(w);
    DWORD c=0,s=0;
    BOOL ok=ImmGetConversionStatus(h,&c,&s);
    printf("context=%d open=%d conversion=%d/%lx/%lx\n",!!h,ImmGetOpenStatus(h),ok,c,s);
    ok=ImmSetOpenStatus(h,TRUE);
    printf("open=%d/%d\n",ok,ImmGetOpenStatus(h));
    COMPOSITIONFORM f={CFS_POINT,{21,34},{0}}, g={0};
    CANDIDATEFORM d={0,CFS_EXCLUDE,{51,60},{48,56,90,72}}, e={0};
    ok=ImmSetCompositionWindow(h,&f);
    BOOL got=ImmGetCompositionWindow(h,&g);
    printf("composition=%d/%d/%lx/%ld/%ld\n",ok,got,g.dwStyle,g.ptCurrentPos.x,g.ptCurrentPos.y);
    ok=ImmSetCandidateWindow(h,&d);
    got=ImmGetCandidateWindow(h,0,&e);
    printf("candidate=%d/%d/%lx/%ld/%ld/%ld\n",ok,got,e.dwStyle,e.ptCurrentPos.x,e.ptCurrentPos.y,e.rcArea.bottom);
    for (unsigned i=0;i<2;i++) {
        ok=ImmSetCompositionStringW(h,SCS_SETSTR,L"ni",4,NULL,0);
        printf("set=%d",ok);
        fields(h,0x1b8);
        puts("");
        ok=ImmNotifyIME(h,NI_COMPOSITIONSTR,i?CPS_CANCEL:CPS_COMPLETE,0);
        printf("notify=%s/%d",i?"cancel":"complete",ok);
        fields(h,GCS_COMPSTR|GCS_RESULTSTR);
        puts("");
    }
    ImmReleaseContext(w,h);
    ok=ImmAssociateContextEx(w,NULL,0);
    HIMC current=ImmGetContext(w);
    printf("off=%d/%d\n",ok,!!current);
    if (current) ImmReleaseContext(w,current);
    ok=ImmAssociateContextEx(w,NULL,IACE_DEFAULT);
    current=ImmGetContext(w);
    printf("restore=%d/%d\n",ok,h==current);
    if (current) ImmReleaseContext(w,current);
}

// 微软「ITextStoreACP」「ITextStoreACPSink::OnLockGranted」。只实现这道题要用的
// 纯文本存储。通过真实的线程管理器、文档管理器和上下文收输入，不自己调用写入。
static ITfThreadMgr *mgr;
static ITfDocumentMgr *doc;
static ITextStoreACPSink *sink;
static HWND view;
static WCHAR content[1024];
static LONG used,refs=1;
static TS_SELECTION_ACP sel;
static BOOL writing,locked;
// 「ITfContextOwnerCompositionSink」「ITfRangeACP::GetExtent」：同时问组字的范围。
typedef ITfContextOwnerCompositionSink Owner;
static ITextStoreACP store;
static Owner owner;
static HRESULT WINAPI query(ITextStoreACP *p,REFIID id,void **out);
static HRESULT WINAPI owner_query(Owner *p,REFIID id,void **out)
{
    (void)p; return query(&store,id,out);
}
static ULONG WINAPI owner_add(Owner *p) { (void)p; return ++refs; }
static ULONG WINAPI owner_release(Owner *p) { (void)p; return --refs; }
static HRESULT log_range(const char *event,ITfCompositionView *v)
{
    ITfRange *r=NULL;
    ITfRangeACP *acp=NULL;
    LONG a=-1,n=-1;
    HRESULT hr=ITfCompositionView_GetRange(v,&r);
    if (SUCCEEDED(hr)) hr=ITfRange_QueryInterface(r,&IID_ITfRangeACP,(void**)&acp);
    if (SUCCEEDED(hr)) hr=ITfRangeACP_GetExtent(acp,&a,&n);
    printf("owner=%s/%ld/%ld/%08lx\n",event,a,n,(DWORD)hr);
    if (acp) ITfRangeACP_Release(acp);
    if (r) ITfRange_Release(r);
    return hr;
}
static HRESULT WINAPI begin_mark(Owner *p,ITfCompositionView *v,BOOL *accept)
{
    (void)p; *accept=TRUE; return log_range("start",v);
}
// 微软「GUID_PROP_ATTRIBUTE」「ITfCategoryMgr::GetGUID」「ITfDisplayAttributeInfo」。
// 绘制方只用公开接口枚举，不读 IMC，不从输入串推测样式。
static TfEditCookie cookie;
static int watch_edits;
static ITfCategoryMgr *category;
static ITfDisplayAttributeMgr *display;
// 微软「ITfContext::TrackProperties」：从只读属性的枚举器取同一个原子。
static HRESULT tracked_style(ITfContext *ctx, ITfRange *r, LONG atom,TfEditCookie ec)
{
    const GUID *id=&GUID_PROP_ATTRIBUTE;
    ITfReadOnlyProperty *prop=NULL;
    IEnumTfPropertyValue *items=NULL;
    VARIANT value={0};
    TF_PROPERTYVAL entry;
    ULONG got=0;
    HRESULT hr=ITfContext_TrackProperties(ctx,&id,1,NULL,0,&prop);
    if (SUCCEEDED(hr)) hr=ITfReadOnlyProperty_GetValue(prop,ec,r,&value);
    if (SUCCEEDED(hr) && V_VT(&value)!=VT_UNKNOWN) hr=E_FAIL;
    if (SUCCEEDED(hr)) hr=IUnknown_QueryInterface(V_UNKNOWN(&value),&IID_IEnumTfPropertyValue,(void**)&items);
    if (SUCCEEDED(hr)) hr=IEnumTfPropertyValue_Next(items,1,&entry,&got);
    if (SUCCEEDED(hr) && (got!=1 || !IsEqualGUID(&entry.guidId,id) ||
        V_VT(&entry.varValue)!=VT_I4 || V_I4(&entry.varValue)!=atom)) hr=E_FAIL;
    if (items) IEnumTfPropertyValue_Release(items);
    if (V_VT(&value)==VT_UNKNOWN && V_UNKNOWN(&value)) IUnknown_Release(V_UNKNOWN(&value));
    if (prop) ITfReadOnlyProperty_Release(prop);
    return hr;
}
static void read_styles(ITfRange *mark,TfEditCookie ec)
{
    ITfContext *ctx=NULL;
    ITfProperty *prop=NULL;
    IEnumTfRanges *ranges=NULL;
    ITfRange *r;
    HRESULT hr=ITfRange_GetContext(mark,&ctx);
    if (SUCCEEDED(hr)) hr=ITfContext_GetProperty(ctx,&GUID_PROP_ATTRIBUTE,&prop);
    if (SUCCEEDED(hr)) hr=ITfProperty_EnumRanges(prop,ec,&ranges,mark);
    while (SUCCEEDED(hr) && IEnumTfRanges_Next(ranges,1,&r,NULL)==S_OK) {
        ITfRangeACP *acp=NULL;
        ITfDisplayAttributeInfo *info=NULL;
        TF_DISPLAYATTRIBUTE style;
        GUID id;
        LONG a,n;
        VARIANT value={0};
        hr=ITfRange_QueryInterface(r,&IID_ITfRangeACP,(void**)&acp);
        if (SUCCEEDED(hr)) hr=ITfRangeACP_GetExtent(acp,&a,&n);
        if (SUCCEEDED(hr)) hr=ITfProperty_GetValue(prop,ec,r,&value);
        if (SUCCEEDED(hr) && V_VT(&value)!=VT_I4) hr=E_FAIL;
        if (SUCCEEDED(hr)) hr=tracked_style(ctx,r,V_I4(&value),ec);
        if (SUCCEEDED(hr)) hr=ITfCategoryMgr_GetGUID(category,V_I4(&value),&id);
        if (SUCCEEDED(hr)) hr=ITfDisplayAttributeMgr_GetDisplayAttributeInfo(display,&id,&info,NULL);
        if (SUCCEEDED(hr)) hr=ITfDisplayAttributeInfo_GetAttributeInfo(info,&style);
        if (SUCCEEDED(hr)) printf("style=%ld,%ld/%d/%d/%d\n",a,n,style.bAttr,style.lsStyle,style.fBoldLine);
        if (info) ITfDisplayAttributeInfo_Release(info);
        if (acp) ITfRangeACP_Release(acp);
        ITfRange_Release(r);
    }
    if (FAILED(hr)) printf("style-error=%08lx\n",(DWORD)hr);
    if (ranges) IEnumTfRanges_Release(ranges);
    if (prop) ITfProperty_Release(prop);
    if (ctx) ITfContext_Release(ctx);
}
// 微软「ITfTextEditSink::OnEndEdit」：像自绘框一样，在只读通知中取改变过的显示属性。
static ITfSource *source;
static DWORD subscription;
static HRESULT WINAPI listener_query(ITfTextEditSink *p,REFIID id,void **out)
{
    *out=NULL;
    if (!IsEqualIID(id,&IID_IUnknown) && !IsEqualIID(id,&IID_ITfTextEditSink)) return E_NOINTERFACE;
    *out=p;
    ++refs;
    return S_OK;
}
static ULONG WINAPI listener_add(ITfTextEditSink *p) { (void)p; return ++refs; }
static ULONG WINAPI listener_release(ITfTextEditSink *p) { (void)p; return --refs; }
static HRESULT WINAPI after_edit(ITfTextEditSink *p,ITfContext *ctx,TfEditCookie ec,ITfEditRecord *record)
{
    const GUID *id=&GUID_PROP_ATTRIBUTE;
    IEnumTfRanges *ranges=NULL;
    ITfRange *r;
    BOOL selection;
    (void)p; (void)ctx;
    if (!record) return E_INVALIDARG;
    HRESULT hr=ITfEditRecord_GetSelectionStatus(record,&selection);
    if (SUCCEEDED(hr)) hr=ITfEditRecord_GetTextAndPropertyUpdates(record,0,&id,1,&ranges);
    if (SUCCEEDED(hr)) {
        printf("after=%d\n",selection);
        while (IEnumTfRanges_Next(ranges,1,&r,NULL)==S_OK) {
            read_styles(r,ec);
            ITfRange_Release(r);
        }
        IEnumTfRanges_Release(ranges);
    }
    return hr;
}
static ITfTextEditSinkVtbl listener_methods={listener_query,listener_add,listener_release,after_edit};
static ITfTextEditSink listener={&listener_methods};
static HRESULT WINAPI change_mark(Owner *p,ITfCompositionView *v,ITfRange *r)
{
    if (notify) PostMessageW(view,WM_APP+1,0,0);
    if (blur_mark) SetTimer(view,93,50,NULL);
    (void)p;
    if (!watch_edits && display && category) read_styles(r,cookie);
    return log_range("update",v);
}
static HRESULT WINAPI end_mark(Owner *p,ITfCompositionView *v)
{
    (void)p; return log_range("end",v);
}
static ITfContextOwnerCompositionSinkVtbl owner_methods={
    owner_query,owner_add,owner_release,begin_mark,change_mark,end_mark
};
static Owner owner={&owner_methods};
static ULONG WINAPI add(ITextStoreACP *p) { (void)p; return ++refs; }
static ULONG WINAPI release(ITextStoreACP *p) { (void)p; return --refs; }
static HRESULT WINAPI query(ITextStoreACP *p,REFIID id,void **out)
{
    *out=NULL;
    if (IsEqualIID(id,&IID_ITfContextOwnerCompositionSink)) {
        *out=&owner; owner_add(&owner); return S_OK;
    }
    if (!IsEqualIID(id,&IID_IUnknown) && !IsEqualIID(id,&IID_ITextStoreACP)) return E_NOINTERFACE;
    *out=p; add(p); return S_OK;
}
static HRESULT WINAPI advise(ITextStoreACP *p,REFIID id,IUnknown *u,DWORD mask)
{
    (void)p; (void)mask;
    if (!IsEqualIID(id,&IID_ITextStoreACPSink)) return E_NOINTERFACE;
    return IUnknown_QueryInterface(u,id,(void**)&sink);
}
static HRESULT WINAPI unadvise(ITextStoreACP *p,IUnknown *u)
{
    (void)p; (void)u;
    if (sink) ITextStoreACPSink_Release(sink);
    sink=NULL;
    return S_OK;
}
// 微软「ITextStoreACP::RequestLock」。先返回 TS_S_ASYNC，等消息泵回到这里才授权。
// 故意保留一次旧接收器，验证弹出文档、换焦点再切回都不能写旧请求。
static ITextStoreACPSink *later;
static DWORD pending;
static int offset;
static void layout_change(void)
{
    offset=36;
    if (sink) ITextStoreACPSink_OnLayoutChange(sink,TS_LC_CHANGE,1);
}
static void grant(void)
{
    ITextStoreACPSink *saved=later;
    DWORD flags=pending;
    if (!saved) return;
    later=NULL;
    if (drop==1) { ITfThreadMgr_SetFocus(mgr,NULL); ITfThreadMgr_SetFocus(mgr,doc); }
    if (drop==2) ITfDocumentMgr_Pop(doc,TF_POPF_ALL);
    if (drop==3) { SetFocus(second); SetFocus(view); }
    if (drop==4) {
        locked=TRUE;
        HRESULT readonly=ITextStoreACPSink_OnLockGranted(saved,TS_LF_READ);
        printf("read=%08lx/%ld\n",(DWORD)readonly,used);
        locked=FALSE;
    }
    printf("grant=%lx\n",flags);
    locked=TRUE;
    writing=(flags&TS_LF_READWRITE)==TS_LF_READWRITE;
    HRESULT hr=ITextStoreACPSink_OnLockGranted(saved,flags);
    writing=locked=FALSE;
    printf("returned=%08lx\n",(DWORD)hr);
    ITextStoreACPSink_Release(saved);
}
static HRESULT WINAPI request(ITextStoreACP *p,DWORD flags,HRESULT *hr)
{
    (void)p;
    if (!sink || locked || later) { puts("overlap"); return E_FAIL; }
    if (delayed) {
        if (flags&TS_LF_SYNC) { puts("sync-refused"); *hr=TS_E_SYNCHRONOUS; return S_OK; }
        later=sink;
        ITextStoreACPSink_AddRef(later);
        pending=flags;
        *hr=TS_S_ASYNC;
        printf("async=%lx/%08lx\n",flags,(DWORD)*hr);
        SetTimer(view,91,100,NULL);
        return S_OK;
    }
    locked=TRUE;
    writing=(flags&TS_LF_READWRITE)==TS_LF_READWRITE;
    *hr=ITextStoreACPSink_OnLockGranted(sink,flags);
    writing=locked=FALSE;
    printf("lock=%lx/%08lx\n",flags,(DWORD)*hr);
    return S_OK;
}
static HRESULT WINAPI status(ITextStoreACP *p,TS_STATUS *s)
{
    (void)p; s->dwDynamicFlags=0; s->dwStaticFlags=TS_SS_NOHIDDENTEXT; return S_OK;
}
static HRESULT WINAPI getsel(ITextStoreACP *p,ULONG i,ULONG n,TS_SELECTION_ACP *s,ULONG *got)
{
    (void)p; (void)i;
    *got=n?1:0;
    if (n) *s=sel;
    return S_OK;
}
static HRESULT WINAPI setsel(ITextStoreACP *p,ULONG n,const TS_SELECTION_ACP *s)
{
    (void)p;
    if (!writing || !n || s->acpStart<0 || s->acpStart>s->acpEnd || s->acpEnd>used) return E_FAIL;
    sel=*s; printf("sel=%ld,%ld\n",sel.acpStart,sel.acpEnd);
    return S_OK;
}
static HRESULT WINAPI replace(ITextStoreACP *p,DWORD flags,LONG a,LONG b,const WCHAR *s,ULONG n,TS_TEXTCHANGE *c)
{
    (void)p; (void)flags;
    if (!writing || a<0 || a>b || b>used || n>1024 || used-b+a+(LONG)n>1024) return E_FAIL;
    memmove(content+a+n,content+b,(used-b)*sizeof(WCHAR));
    if (n) memcpy(content+a,s,n*sizeof(WCHAR));
    used+=a-b+n;
    if (c) { c->acpStart=a; c->acpOldEnd=b; c->acpNewEnd=a+n; }
    sel.acpStart=sel.acpEnd=a+n;
    printf("store=%ld,%ld/",a,b);
    for (LONG i=0;i<used;i++) printf("%04x",content[i]);
    puts("");
    return S_OK;
}
static HRESULT WINAPI insert(ITextStoreACP *p,DWORD flags,const WCHAR *s,ULONG n,LONG *a,LONG *b,TS_TEXTCHANGE *c)
{
    if (a) *a=sel.acpStart;
    if (b) *b=sel.acpStart+n;
    if (flags&TS_IAS_QUERYONLY) return S_OK;
    return replace(p,0,sel.acpStart,sel.acpEnd,s,n,c);
}
static HRESULT WINAPI active(ITextStoreACP *p,TsViewCookie *v) { (void)p; *v=1; return S_OK; }
static HRESULT WINAPI wnd(ITextStoreACP *p,TsViewCookie v,HWND *w) { (void)p; (void)v; *w=view; return S_OK; }
static HRESULT WINAPI ext(ITextStoreACP *p,TsViewCookie v,LONG a,LONG b,RECT *r,BOOL *clip)
{
    (void)p; (void)v;
    if (!locked) return E_FAIL;
    if (scroll && !offset) SetTimer(view,92,80,NULL);
    if (no_layout && offset) return TS_E_NOLAYOUT;
    if (vertical) SetRect(r,201,222+a*8,219,224+b*8);
    else SetRect(r,201+a*8,222-offset,203+b*8,240-offset);
    *clip=FALSE;
    printf("ext=%ld,%ld/%ld,%ld\n",a,b,r->left,r->top);
    return S_OK;
}
// 微软「ITextStoreACP」。每一格都要是同一调用约定的函数，纯文本框不支持嵌入对象。
static HRESULT WINAPI can_insert(ITextStoreACP *p,LONG a,LONG b,ULONG n,LONG *left,LONG *right)
{
    (void)p;
    if(a<0 || b<a || b>used || n>(ULONG)(1024-used+b-a)) return E_INVALIDARG;
    *left=a; *right=b; return S_OK;
}
static HRESULT WINAPI read_text(ITextStoreACP *p,LONG a,LONG b,WCHAR *text,ULONG size,ULONG *got,
                                TS_RUNINFO *runs,ULONG cap,ULONG *count,LONG *next)
{
    (void)p;
    if (b==-1) b=used;
    if (a<0 || a>b || b>used) return TS_E_INVALIDPOS;
    ULONG n=b-a;
    if (size && n>size) n=size;
    if ((size && !text) || (cap && !runs)) return E_INVALIDARG;
    if (size && n) memcpy(text,content+a,n*sizeof(WCHAR));
    if (got) *got=size?n:0;
    if (count) *count=cap && n;
    if (cap && n) { runs->uCount=n; runs->type=TS_RT_PLAIN; }
    if (next) *next=a+n;
    return S_OK;
}
static HRESULT WINAPI formatted(ITextStoreACP *p,LONG a,LONG b,IDataObject **obj)
{ (void)p; (void)a; (void)b; *obj=NULL; return E_NOTIMPL; }
static HRESULT WINAPI embedded(ITextStoreACP *p,LONG a,REFGUID g,REFIID i,IUnknown **obj)
{ (void)p; (void)a; (void)g; (void)i; *obj=NULL; return TS_E_NOOBJECT; }
static HRESULT WINAPI can_embed(ITextStoreACP *p,const GUID *g,const FORMATETC *f,BOOL *ok)
{ (void)p; (void)g; (void)f; *ok=FALSE; return S_OK; }
static HRESULT WINAPI embed(ITextStoreACP *p,DWORD f,LONG a,LONG b,IDataObject *obj,TS_TEXTCHANGE *c)
{ (void)p; (void)f; (void)a; (void)b; (void)obj; (void)c; return E_NOTIMPL; }
static HRESULT WINAPI embed_sel(ITextStoreACP *p,DWORD f,IDataObject *obj,LONG *a,LONG *b,TS_TEXTCHANGE *c)
{ (void)p; (void)f; (void)a; (void)b; (void)obj; (void)c; return E_NOTIMPL; }
static HRESULT WINAPI attrs(ITextStoreACP *p,DWORD f,ULONG n,const TS_ATTRID *ids)
{ (void)p; (void)f; (void)n; (void)ids; return S_OK; }
static HRESULT WINAPI at_pos(ITextStoreACP *p,LONG a,ULONG n,const TS_ATTRID *ids,DWORD f)
{ (void)a; return attrs(p,f,n,ids); }
static HRESULT WINAPI transition(ITextStoreACP *p,LONG a,LONG b,ULONG n,const TS_ATTRID *ids,DWORD f,
                                 LONG *next,BOOL *found,LONG *off)
{ (void)a; if(next)*next=b; if(found)*found=FALSE; if(off)*off=0; return attrs(p,f,n,ids); }
static HRESULT WINAPI fetch(ITextStoreACP *p,ULONG n,TS_ATTRVAL *attrs,ULONG *count)
{ (void)p; (void)n; (void)attrs; *count=0; return S_OK; }
static HRESULT WINAPI end_acp(ITextStoreACP *p,LONG *n) { (void)p; *n=used; return S_OK; }
static HRESULT WINAPI from_point(ITextStoreACP *p,TsViewCookie v,const POINT *pt,DWORD f,LONG *pos)
{ (void)p; (void)v; (void)pt; (void)f; (void)pos; return TS_E_INVALIDPOINT; }
static HRESULT WINAPI screen(ITextStoreACP *p,TsViewCookie v,RECT *r)
{ (void)p; (void)v; return GetWindowRect(view,r)?S_OK:E_FAIL; }
static ITextStoreACPVtbl methods={
    .QueryInsert=can_insert,.GetText=read_text,.GetFormattedText=formatted,.GetEmbedded=embedded,
    .QueryInsertEmbedded=can_embed,.InsertEmbedded=embed,.InsertEmbeddedAtSelection=embed_sel,
    .RequestSupportedAttrs=attrs,.RequestAttrsAtPosition=at_pos,.RequestAttrsTransitioningAtPosition=at_pos,
    .FindNextAttrTransition=transition,.RetrieveRequestedAttrs=fetch,.GetEndACP=end_acp,
    .GetACPFromPoint=from_point,.GetScreenExt=screen,
    .QueryInterface=query,.AddRef=add,.Release=release,.AdviseSink=advise,.UnadviseSink=unadvise,
    .RequestLock=request,.GetStatus=status,.GetSelection=getsel,.SetSelection=setsel,
    .SetText=replace,.InsertTextAtSelection=insert,.GetActiveView=active,.GetWnd=wnd,.GetTextExt=ext
};
static ITextStoreACP store={&methods};
static int attach(HWND w)
{
    TfClientId id=0;
    ITfContext *ctx=NULL;
    view=w;
    HRESULT hr=CoInitializeEx(NULL,COINIT_APARTMENTTHREADED);
    if (SUCCEEDED(hr)) hr=CoCreateInstance(&CLSID_TF_ThreadMgr,NULL,CLSCTX_INPROC_SERVER,&IID_ITfThreadMgr,(void**)&mgr);
    if (SUCCEEDED(hr)) hr=ITfThreadMgr_Activate(mgr,&id);
    if (SUCCEEDED(hr)) hr=ITfThreadMgr_CreateDocumentMgr(mgr,&doc);
    if (SUCCEEDED(hr)) hr=ITfDocumentMgr_CreateContext(doc,id,0,(IUnknown*)&store,&ctx,&cookie);
    if (SUCCEEDED(hr)) hr=ITfDocumentMgr_Push(doc,ctx);
    if (SUCCEEDED(hr)) hr=ITfThreadMgr_SetFocus(mgr,doc);
    if (SUCCEEDED(hr) && delayed) hr=CoCreateInstance(&CLSID_TF_CategoryMgr,NULL,CLSCTX_INPROC_SERVER,&IID_ITfCategoryMgr,(void**)&category);
    if (SUCCEEDED(hr) && delayed) hr=CoCreateInstance(&CLSID_TF_DisplayAttributeMgr,NULL,CLSCTX_INPROC_SERVER,&IID_ITfDisplayAttributeMgr,(void**)&display);
    if (SUCCEEDED(hr) && watch_edits) hr=ITfContext_QueryInterface(ctx,&IID_ITfSource,(void**)&source);
    if (SUCCEEDED(hr) && watch_edits) hr=ITfSource_AdviseSink(source,&IID_ITfTextEditSink,(IUnknown*)&listener,&subscription);
    if (ctx) ITfContext_Release(ctx);
    printf("tsf=%08lx sink=%d\n",(DWORD)hr,!!sink);
    return SUCCEEDED(hr) && sink;
}
static void detach(void)
{
    if (source) {
        ITfSource_UnadviseSink(source,subscription);
        ITfSource_Release(source);
    }
    ITfThreadMgr_SetFocus(mgr,NULL);
    ITfDocumentMgr_Pop(doc,TF_POPF_ALL);
    ITfDocumentMgr_Release(doc);
    ITfThreadMgr_Deactivate(mgr);
    ITfThreadMgr_Release(mgr);
    if (category) ITfCategoryMgr_Release(category);
    if (display) ITfDisplayAttributeMgr_Release(display);
    CoUninitialize();
}

int main(int argc,char **argv)
{
    const char *mode=argc>1?argv[1]:"ask";
    setvbuf(stdout,NULL,_IONBF,0);
    ansi=!strcmp(mode,"ansi");
    quiet=!strcmp(mode,"char");
    own=!strcmp(mode,"own");
    bench=!strcmp(mode,"bench");

    delayed=!strncmp(mode,"async",5);
    watch_edits=!strcmp(mode,"async-style");
    speed=!strcmp(mode,"speed");
    busy=!strcmp(mode,"busy");
    no_layout=!strcmp(mode,"no-layout");
    scroll=!strcmp(mode,"scroll") || no_layout;
    vertical=!strcmp(mode,"vertical");
    movement=!strcmp(mode,"move")?1:!strcmp(mode,"full")?2:!strcmp(mode,"cross")?3:0;
    undo=!strcmp(mode,"undo");
    blur_mark=!strcmp(mode,"async-rollback");
    if (!strcmp(mode,"async-read")) drop=4;
    if (!strcmp(mode,"async-doc")) drop=1;
    if (!strcmp(mode,"async-pop")) drop=2;
    if (!strcmp(mode,"async-blur")) drop=3;
    if (!strcmp(mode,"async-selection")) {
        memcpy(content,L"abcd",8); used=4;
        sel.acpStart=1; sel.acpEnd=3; sel.style.ase=TS_AE_END;
    }
    if (!strcmp(mode,"async-complete")) notify=CPS_COMPLETE;
    if (!strcmp(mode,"async-cancel")) notify=CPS_CANCEL;
    if (!strcmp(mode,"complete")) notify=CPS_COMPLETE;
    if (!strcmp(mode,"cancel")) notify=CPS_CANCEL;
    if (!strcmp(mode,"switch")) move_focus=1;
    if (!strcmp(mode,"disable")) ImmDisableIME(0);
    /* 微软「SetThreadDpiAwarenessContext」：失败不能当成测过了这个模式。 */
    if (argc>2) {
        DPI_AWARENESS_CONTEXT dpi=(DPI_AWARENESS_CONTEXT)(LONG_PTR)-atoi(argv[2]);
        if (!SetThreadDpiAwarenessContext(dpi) ||
            !AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(),dpi)) return 4;
    }
    WNDCLASSW wc={0};
    wc.lpfnWndProc=proc; wc.lpszClassName=L"TestIME"; wc.hInstance=GetModuleHandleW(NULL);
    WNDCLASSA ac={0};
    ac.lpfnWndProc=proc; ac.lpszClassName="TestANSI"; ac.hInstance=wc.hInstance;
    if (ansi) RegisterClassA(&ac); else RegisterClassW(&wc);
    DWORD style=WS_POPUP | (argc>1 ? WS_VISIBLE : 0);
    HWND w=ansi?CreateWindowA("TestANSI","",style,100,150,320,160,NULL,NULL,wc.hInstance,NULL):
                CreateWindowW(L"TestIME",L"",style,100,150,320,160,NULL,NULL,wc.hInstance,NULL);
    if (!w) return 2;
    if (move_focus || drop==3 || blur_mark) second=CreateWindowW(L"TestIME",L"",WS_CHILD|WS_VISIBLE,0,0,120,48,w,NULL,wc.hInstance,NULL);
    if (undo || !strcmp(mode,"edit") || !strcmp(mode,"password")) {
        field=CreateWindowW(L"EDIT",L"",WS_CHILD|WS_VISIBLE|(mode[0]=='p'?ES_PASSWORD:0),
                            0,0,200,48,w,NULL,wc.hInstance,NULL);
        if (!field) { DestroyWindow(w); return 5; }
    }
    SetFocus(field?field:w);
    if (undo) {
        SetWindowTextW(field,L"abcd");
        SendMessageW(field,EM_SETSEL,1,3);
    }
    if ((delayed || busy || scroll || vertical || !strcmp(mode,"tsf") || !strcmp(mode,"first-layout")) && !attach(w)) return 3;
    if (argc==1) ask(w);
    else {
        HIMC h=ImmGetContext(w);
        if (!strcmp(mode,"off")) ImmAssociateContext(w,NULL);
        if (!strcmp(mode,"closed")) ImmSetOpenStatus(h,FALSE);
        if (!strcmp(mode,"reopen")) {
            ImmSetOpenStatus(h,FALSE);
            ImmSetOpenStatus(h,TRUE);
            printf("reopen=%d\n",ImmGetOpenStatus(h));
        }
        if (!strcmp(mode,"raw")) {
            RAWINPUTDEVICE k={1,6,RIDEV_NOLEGACY,w};
            printf("raw=%d\n",RegisterRawInputDevices(&k,1,sizeof(k)));
        }
        if (!strcmp(mode,"point")) {
            COMPOSITIONFORM f={CFS_POINT,{21,34},{0}};
            ImmSetCompositionWindow(h,&f);
        }
        if (!strcmp(mode,"candidate") || !strcmp(mode,"exclude")) {
            CANDIDATEFORM d={0,mode[0]=='e'?CFS_EXCLUDE:CFS_CANDIDATEPOS,{51,60},{48,56,90,72}};
            ImmSetCandidateWindow(h,&d);
        }
        if (!field && strcmp(mode,"plain")) {
            CreateCaret(w,NULL,2,18);
            SetCaretPos(9,10);
        }
        ImmReleaseContext(w,h);
        // 微软「ITextStoreACPSink::OnLayoutChange」：第一次排好版时还没有任何按键。
        if (!strcmp(mode,"first-layout")) ITextStoreACPSink_OnLayoutChange(sink,TS_LC_CREATE,1);
        printf("ready=%lx acp=%u focus=%d target=%lx\n",(DWORD)(ULONG_PTR)w,GetACP(),(field?field:w)==GetFocus(),(DWORD)(ULONG_PTR)GetFocus());
        DWORD when=GetTickCount();
        MSG msg;
        while (GetTickCount()-when<8000 && letters<500 && count<500 && IsWindow(w)) {
            if ((ansi?PeekMessageA:PeekMessageW)(&msg,NULL,0,0,PM_REMOVE)) {
                TranslateMessage(&msg);
                if (ansi) DispatchMessageA(&msg); else DispatchMessageW(&msg);
            } else {
                if (field && GetTickCount()-when>750) break;
                Sleep(1);
            }
        }
        if (field) {
            WCHAR text[128];
            int n=GetWindowTextW(field,text,128);
            printf("edit=%d/",n);
            if (undo || !strcmp(mode,"edit")) for (int i=0;i<n;i++) printf("%04x",text[i]);
            puts("");
            // 微软「EM_UNDO」：标准 EDIT 连调两次，第二次撤销上次撤销。
            if (undo) for (int k=0;k<2;k++) {
                LRESULT ok=SendMessageW(field,EM_UNDO,0,0);
                n=GetWindowTextW(field,text,128);
                printf("undo=%d/",!!ok);
                for (int i=0;i<n;i++) printf("%04x",text[i]);
                puts("");
            }
        } else DestroyCaret();
        if (speed) printf("received=%d\n",letters);
    }
    // 微软「DestroyWindow」「SetFocus」：先让编辑框交还焦点，分开记录销毁和进程退出。
    if (field || doc) {
        SetFocus(NULL);
        if (field && IsWindow(field)) DestroyWindow(field);
        field=NULL;
        puts("blurred");
    }
    if (doc) detach();
    if (IsWindow(w)) DestroyWindow(w);
    if (argc>1) puts("destroyed");
    return 0;
}
