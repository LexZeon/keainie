// SPDX-License-Identifier: LGPL-2.1-or-later
// SDK NewWindowRequestedEventArgs、WindowFeatures。只接同一环境、还没有导航过的新视图。
HR Popup_put_NewWindow(Obj *o,Obj *w)
{
    CHECK(o);
    if (!o->waiting || !w || w->v!=tables[Web]) return E_INVALIDARG;
    CHECK(w);
    if (w==o->owner || w->env!=o->owner->env || w->navigated) return E_INVALIDARG;
    retain(w);
    Obj *old=o->operation; o->operation=w;
    if (old) release(old);
    return S_OK;
}
HR Popup_get_NewWindow(Obj *o,Obj **out)
{
    CHECK(o);
    if (!o->operation) RETURN_VALUE(out,NULL);
    return give(o->operation,out);
}
CHILD(Popup,WindowFeatures,headers)
GET(Features,HasPosition,BOOL,!!(o->flags&2))
GET(Features,HasSize,BOOL,!!(o->flags&4))
GET(Features,Left,UINT32,o->bounds.left)
GET(Features,Top,UINT32,o->bounds.top)
GET(Features,Width,UINT32,o->bounds.right)
GET(Features,Height,UINT32,o->bounds.bottom)
GET(Features,ShouldDisplayMenuBar,BOOL,!!(o->flags&8))
GET(Features,ShouldDisplayStatus,BOOL,!!(o->flags&16))
GET(Features,ShouldDisplayToolbar,BOOL,!!(o->flags&32))
GET(Features,ShouldDisplayScrollBars,BOOL,!!(o->flags&64))

// SDK ContextMenuRequested：未登记时不打断原生菜单。处理器也可自行显示菜单并标记 Handled。
HR Web_add_ContextMenuRequested(Obj *o,Handler *h,Token *t)
{
    HRESULT hr=subscribe(o,ContextMenuRequested,h,t);
    if (FAILED(hr)) return hr;
    hr=command(o,WatchMenu,0,1,NULL);
    if (FAILED(hr)) {
        Link *l=take(o,ContextMenuRequested,t->value);
        if (l) unlink_one(l);
    }
    return hr;
}
HR Web_remove_ContextMenuRequested(Obj *o,Token t)
{
    CHECK(o);
    Link *l=take(o,ContextMenuRequested,t.value);
    if (l) unlink_one(l);
    for (l=o->links;l;l=l->next) if (l->kind==ContextMenuRequested) return S_OK;
    return command(o,WatchMenu,0,0,NULL);
}
GET(Menu,Location,POINT,o->point)
GET(Menu,Handled,BOOL,o->handled)
PUT(Menu,Handled,BOOL,handled)
GET(Menu,SelectedCommandId,INT32,o->status)
PUT(Menu,SelectedCommandId,INT32,status)
CHILD(Menu,ContextMenuTarget,request)
CHILD(Menu,MenuItems,headers)
GET(MenuTarget,Kind,int,o->status)
GET(MenuTarget,IsEditable,BOOL,!!(o->flags&1))
GET(MenuTarget,IsRequestedForMainFrame,BOOL,TRUE)
STR(MenuTarget,PageUri,text[0])
STR(MenuTarget,FrameUri,text[0])
GET(MenuTarget,HasLinkUri,BOOL,!!*o->text[1])
GET(MenuTarget,HasSourceUri,BOOL,!!*o->text[2])
GET(MenuTarget,HasSelection,BOOL,!!*o->text[3])
GET(MenuTarget,HasLinkText,BOOL,o->headers && *o->headers->text[0])
#define OPTIONAL_STRING(name,field) HR MenuTarget_get_##name(Obj *o,LPWSTR *p) { \
    CHECK(o); if (!p) return E_POINTER; *p=NULL; return *(field)?copy(field,p):E_FAIL; }
OPTIONAL_STRING(LinkUri,o->text[1])
OPTIONAL_STRING(SourceUri,o->text[2])
OPTIONAL_STRING(SelectionText,o->text[3])
OPTIONAL_STRING(LinkText,o->headers->text[0])
GET(MenuItems,Count,UINT32,o->count)
HR MenuItems_GetValueAtIndex(Obj *o,UINT32 i,Obj **out)
{
    CHECK(o);
    return i<o->count?give(o->items[i],out):E_INVALIDARG;
}
HR MenuItems_RemoveValueAtIndex(Obj *o,UINT32 i)
{
    CHECK(o);
    if (i>=o->count) return E_INVALIDARG;
    remove_item(o,i); return S_OK;
}
HR MenuItems_InsertValueAtIndex(Obj *o,UINT32 i,Obj *item)
{
    CHECK(o);
    if (!item || i>o->count) return E_INVALIDARG;
    // WebKit 默认项不公开为 WebView2 ContextMenuItem，不能收下后丢掉。
    return E_NOTIMPL;
}
static BOOL menu_args(Obj *e,Packet *p)
{
    e->point=(POINT){p->left,p->top}; e->status=-1;
    e->headers=make(MenuItems);
    Obj *t=e->request=make(MenuTarget);
    if (!t || !e->headers || !(t->headers=make(Headers))) return FALSE;
    t->status=p->value>>1; t->flags=p->value;
    LPCWSTR a=p->text;
    for (int i=0;i<4;i++,a=next(a)) if (!(t->text[i]=_wcsdup(a))) return FALSE;
    WCHAR *separator=wcschr(t->text[1],L'\n');
    if (separator) *separator++=0;
    t->headers->text[0]=_wcsdup(separator?separator:L"");
    return t->headers->text[0]!=NULL;
}
