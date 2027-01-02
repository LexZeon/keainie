// SPDX-License-Identifier: LGPL-2.1-or-later
// 画进合成画面的控制器（ICoreWebView2CompositionController 1 到 5，WinUI 3 的网页控件走它）：
// 和控制器是不是同一个对象、可视块怎么记、没给可视块时看不看得见、关了以后。
#include "webview-kit.h"
static LONG held=1;
static HRESULT WINAPI visual_qi(IUnknown *u,REFIID i,void **p)
{
    if (!IsEqualIID(i,&IID_IUnknown)) { *p=NULL; return E_NOINTERFACE; }
    held++; *p=u; return S_OK;
}
static ULONG WINAPI visual_add(IUnknown *u) { (void)u; return ++held; }
static ULONG WINAPI visual_drop(IUnknown *u) { (void)u; return --held; }
static IUnknownVtbl visual_vtbl={visual_qi,visual_add,visual_drop};
static IUnknown visual={&visual_vtbl};
static BOOL same(Obj *a,Obj *b)
{
    IUnknown *x=NULL,*y=NULL;
    V(Ctl,a)->QueryInterface(a,&IID_IUnknown,(void**)&x); V(Ctl,b)->QueryInterface(b,&IID_IUnknown,(void**)&y);
    BOOL ok=x && x==y;
    x->lpVtbl->Release(x); y->lpVtbl->Release(y);
    return ok;
}
// 换了看不看得见，WebKit 晚一点才告诉网页。
static void seen(Obj *web,LPCSTR when,LPCWSTR want)
{
    LPCWSTR now=NULL;
    for (int i=0;i<100 && (!now || wcscmp(now,want));i++) { Sleep(10); now=eval(web,L"document.visibilityState"); }
    SAY("%s %s\n",when,u(now));
}
int wmain(void)
{
    env=make_env(start_kit(),NULL);
    if (!env) { SAY("环境 %08lx\n",last); return 1; }
    SAY("没有处理器 %08lx\n",V(Env,env)->CreateCoreWebView2CompositionController(env,win,NULL));
    SAY("没有窗口 %08lx\n",V(Env,env)->CreateCoreWebView2CompositionController(env,NULL,&object));
    HRESULT hr=V(Env,env)->CreateCoreWebView2CompositionController(env,win,&object);
    if (FAILED(hr) || !wait_for(&ready,15000) || FAILED(last)) { SAY("控制器 %08lx %08lx\n",hr,last); return 1; }
    Obj *face=got,*ctl=NULL,*back=NULL,*web=NULL;
    static const IID *all[]={&id_Face_CompositionController,&id_Face_CompositionController2,&id_Face_CompositionController3,
        &id_Face_CompositionController4,&id_Face_CompositionController5};
    SAY("问控制器 %08lx\n",V(Face,face)->QueryInterface(face,&id_Ctl_Controller,(void**)&ctl));
    for (int i=0;i<5;i++) {
        hr=V(Ctl,ctl)->QueryInterface(ctl,all[i],(void**)&back);
        SAY("再问回来 %d %08lx %d\n",i+1,hr,back==face);
        if (back) V(Face,back)->Release(back);
    }
    SAY("同一个对象 %d\n",same(face,ctl));
    V(Ctl,ctl)->get_CoreWebView2(ctl,&web);
    SAY("摆 %08lx\n",V(Ctl,ctl)->put_Bounds(ctl,(RECT){20,30,520,330}));
    IUnknown *target=&visual;
    SAY("可视块 %08lx",V(Face,face)->get_RootVisualTarget(face,&target)); SAY(" %d\n",target!=NULL);
    watch(web);
    show(web,L"<title>开了</title>");
    SAY("开页 %d\n",success);
    seen(web,"没给可视块",L"hidden");
    hr=V(Face,face)->put_RootVisualTarget(face,&visual); SAY("给 %08lx 计数 %ld\n",hr,held);
    seen(web,"给了",L"visible");
    SAY("取 %08lx",V(Face,face)->get_RootVisualTarget(face,&target)); SAY(" %d 计数 %ld\n",target==&visual,held);
    target->lpVtbl->Release(target);
    hr=V(Face,face)->put_RootVisualTarget(face,&visual); SAY("再给一次 %08lx 计数 %ld\n",hr,held);
    hr=V(Face,face)->put_RootVisualTarget(face,NULL); SAY("拿掉 %08lx 计数 %ld\n",hr,held);
    seen(web,"拿掉了",L"hidden");
    V(Face,face)->put_RootVisualTarget(face,&visual);
    HCURSOR cursor=NULL; UINT32 id=0; int region=-1; DWORD effect=7; Token t={0};
    SAY("光标 %08lx",V(Face,face)->get_Cursor(face,&cursor)); SAY(" %d\n",cursor!=NULL);
    SAY("光标号 %08lx",V(Face,face)->get_SystemCursorId(face,&id)); SAY(" %u\n",id);
    SAY("挪 %08lx\n",V(Face,face)->SendMouseInput(face,WM_MOUSEMOVE,0,0,(POINT){5,5}));
    SAY("哪一块 %08lx",V(Face,face)->GetNonClientRegionAtPoint(face,(POINT){5,5},&region)); SAY(" %d\n",region);
    SAY("拖过 %08lx",V(Face,face)->DragOver(face,0,(POINT){5,5},&effect)); SAY(" %lu\n",effect);
    SAY("登记 %08lx",V(Face,face)->add_CursorChanged(face,&done,&t)); SAY(" 撤 %08lx\n",V(Face,face)->remove_CursorChanged(face,t));
    hr=V(Ctl,ctl)->Close(ctl); SAY("关 %08lx 计数 %ld\n",hr,held);
    hr=V(Face,face)->put_RootVisualTarget(face,&visual); SAY("关了再给 %08lx 计数 %ld\n",hr,held);
    V(Web,web)->Release(web); V(Ctl,ctl)->Release(ctl);
    SAY("最后一份 %lu\n",V(Face,face)->Release(face));
    Obj *opt=NULL;
    V(Env,env)->CreateCoreWebView2ControllerOptions(env,&opt);
    hr=V(Env,env)->CreateCoreWebView2CompositionControllerWithOptions(env,win,opt,&object);
    BOOL came=wait_for(&ready,15000); SAY("带选项 %08lx %d %08lx\n",hr,came,last);
    V(Ctl,got)->QueryInterface(got,&id_Ctl_Controller,(void**)&ctl);
    V(Ctl,ctl)->Close(ctl);
    SAY("END\n");
    ExitProcess(0);
}
