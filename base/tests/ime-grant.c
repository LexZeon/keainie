// SPDX-License-Identifier: LGPL-2.1-or-later
// ADR 0337。取 msctf 的实际队列和写入分支，文本库只存一个选区，允许回调里切走焦点。
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
typedef int HRESULT, BOOL, LONG, TsViewCookie, ITfRange;
typedef unsigned DWORD, ULONG;
typedef wchar_t WCHAR;
typedef long long LONGLONG;
typedef void *HWND;
typedef struct { int dwDynamicFlags; } TS_STATUS;
typedef struct { LONG acpStart, acpEnd; struct { int ase; } style; } TS_SELECTION_ACP;
typedef struct { LONG acpStart, acpNewEnd; } TS_TEXTCHANGE;
enum { FALSE, TRUE, TS_AE_END, TS_S_ASYNC, TS_LF_READWRITE=6, TS_E_NOLOCK=-2, S_OK=0, E_FAIL=-1 };
#define FAILED(x) ((x)<0)
#define SUCCEEDED(x) ((x)>=0)
#define min(a,b) ((a)<(b)?(a):(b))
#define TS_SD_READONLY 1
#define list_empty(x) 1
#define ITfContext_AddRef(x) ((void)0)
#define ITfContext_Release(x) ((void)0)
#define refresh_position(c,e) ((void)0)
#define notify_edit(c,s,t) ((void)(t))
#define mark_range(v,r) (*(r)=NULL,E_FAIL)
#define ITfRange_Release(r) ((void)(r))
#define ITfContextOwnerCompositionSink_OnUpdateComposition(s,v,r) ((void)0)
#define ITfContextOwnerCompositionSink_OnEndComposition(s,v) (++ends)
typedef struct { const void *lpVtbl; } View;
#define ITfCompositionView View
static int mark_methods, ends, refuse, blur;
typedef struct { WCHAR text[16]; } ITextStoreACP;
typedef int ITfContextOwnerCompositionSink;
struct mac_edit { struct mac_edit *next; BOOL result; ULONG length, cursor; const WCHAR *text; };
typedef struct {
    struct mac_edit *head, *tail, *marked;
    BOOL waiting, draining, rollback, layout, connected;
    HWND target, himc;
    DWORD epoch;
    LONG mark_start, mark_end;
    TS_SELECTION_ACP selection;
    WCHAR *original;
    View mark_view;
    ITextStoreACP *pITextStoreACP;
    ITfContextOwnerCompositionSink *pITfContextOwnerCompositionSink;
} Context;
#define current(c,e) ((c)->epoch==(e))
#define ITextStoreACP_GetStatus(s,v) ((v)->dwDynamicFlags=0)
#define ITextStoreACP_GetActiveView(s,v) (*(v)=0)
#define ITextStoreACP_GetWnd(s,v,w) ((void)(v),*(w)=ctx->target,S_OK)
#define ITextStoreACP_GetSelection(s,i,n,v,count) (*(count)=1,(v)->acpEnd=2,S_OK)
#define ITextStoreACP_SetSelection(s,n,v) ((void)0)
#define ITextStoreACP_GetText(s,a,b,p,n,g,r,m,k,next) (*(k)=0,wmemcpy(p,(s)->text,n),*(g)=n,*(next)=b,S_OK)
static BOOL send_edit(Context *ctx, const WCHAR *text, BOOL result);
// ITfThreadMgr::SetFocus。回调切回后，用户打的下一笔已经在等这次授权。
static void clear_queue(Context *ctx);
static HRESULT start_edit(Context *ctx)
{
    if (blur) {
        clear_queue(ctx);
        if (blur==2) send_edit(ctx,L"好",TRUE);
    }
    return S_OK;
}
#define ITfContextOwnerCompositionSink_OnStartComposition(s,v,a) start_edit(ctx)
#define ITextStoreACP_InsertTextAtSelection(s,f,p,n,a,b,d) (*(a)=0,*(b)=n,put(s,p,n,d))
#define ITextStoreACP_SetText(s,f,a,b,p,n,d) put(s,p,n,d)
#define ITextStoreACP_RequestLock(s,f,r) (*(r)=grant_input(ctx,f),S_OK)
static HRESULT put(ITextStoreACP *store,const WCHAR *text,ULONG len,TS_TEXTCHANGE *change)
{
    if (refuse) { refuse=0; return E_FAIL; }
    if (!text || len>=16) return E_FAIL;
    wmemcpy(store->text,text,len);
    store->text[len]=0;
    change->acpStart=0;
    change->acpNewEnd=len;
    return S_OK;
}
#include "ime-grant.inc"

static BOOL send_edit(Context *ctx, const WCHAR *text, BOOL result)
{
    struct mac_edit *e=calloc(1,sizeof(*e));
    if (!e) return FALSE;
    e->text=text;
    e->length=wcslen(text);
    e->result=result;
    ctx->head=ctx->tail=e;
    return request_input(ctx);
}
int main(void)
{
    int sink=1;
    ITextStoreACP store={L"原文"};
    Context ctx={.connected=1,.target=&store,.pITextStoreACP=&store,.pITfContextOwnerCompositionSink=&sink};
    if (!send_edit(&ctx,L"ni",0) || wcscmp(store.text,L"ni")) return 2;
    refuse=1;
    BOOL fallback=!send_edit(&ctx,L"你",1);
    BOOL restored=!wcscmp(store.text,L"原文") && ends==1;
    reset_input(&ctx);
    ctx.target=&store;
    blur=1;
    BOOL consumed=send_edit(&ctx,L"ma",0);
    ctx.target=&store;
    blur=2;
    send_edit(&ctx,L"ma",0);
    BOOL next=!wcscmp(store.text,L"好");
    printf("restore=%d fallback=%d blur_consumed=%d next=%d\n",restored,fallback,consumed,next);
    reset_input(&ctx);
    return !restored || !fallback || !consumed || !next;
}
