/* SPDX-License-Identifier: MIT
 * wincomp/abi.txt、controller.txt：按 wincomp-controller.cpp 的次序跑同一题。
 * 用 C 调公开方法表，另查一次未显示的桌面目标，确保两个 IID 都有对应的接口。 */
typedef struct Control Control;
typedef struct {
    IInspectableVtbl base;
    HRESULT (WINAPI *get)(Control *,ICompositor **);
    HRESULT (WINAPI *commit)(Control *);
    HRESULT (WINAPI *ensure)(Control *,IAsyncAction **);
    HRESULT (WINAPI *add)(Control *,IUnknown *,EventRegistrationToken *);
    HRESULT (WINAPI *remove)(Control *,EventRegistrationToken);
} ControlVtbl;
struct Control { const ControlVtbl *v; };
typedef struct {
    IInspectableVtbl base;
    HRESULT (WINAPI *top)(IInspectable *,boolean *);
} WindowVtbl;

static DWORD caller;
static LONG notices,callback_commit,holds;
static Control *control;
#define REQUIRE(x) do { HRESULT result_=(x); if (FAILED(result_)) { printf("error %08lx\n",result_); exit(1); } } while (0)

static void check_interface(IInspectable *i,const char *name,REFIID id,void **out)
{
    WCHAR s[40];
    REQUIRE(IInspectable_QueryInterface(i,id,out));
    StringFromGUID2(id,s,40);
    CharLowerBuffW(s,38);
    printf("%s %ls\n",name,s);
}

static ULONG WINAPI hold_notice(IUnknown *i) { return InterlockedIncrement(&holds); }
static ULONG WINAPI drop_notice(IUnknown *i) { return InterlockedDecrement(&holds); }
static HRESULT WINAPI query_notice(IUnknown *i,REFIID id,void **out)
{
    *out=NULL;
    if (!IsEqualIID(id,&IID_IUnknown) && !IsEqualIID(id,&IID_IAgileObject)) return E_NOINTERFACE;
    *out=i;
    hold_notice(i);
    return S_OK;
}
static HRESULT WINAPI on_notice(IUnknown *i,IInspectable *sender,IInspectable *args)
{
    printf("needed %ld caller %d args %d\n",InterlockedIncrement(&notices),GetCurrentThreadId()==caller,!!args);
    if (callback_commit) {
        REQUIRE(control->v->commit(control));
        puts("callback commit ok");
    }
    return S_OK;
}
static const struct {
    IUnknownVtbl base;
    HRESULT (WINAPI *invoke)(IUnknown *,IInspectable *,IInspectable *);
} notice_table={{query_notice,hold_notice,drop_notice},on_notice};
static IUnknown notice={&notice_table.base};

static void pump_for(DWORD ms)
{
    ULONGLONG end=GetTickCount64()+ms;
    do {
        MSG msg;
        while (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        MsgWaitForMultipleObjects(0,NULL,FALSE,10,QS_ALLINPUT);
    } while (GetTickCount64()<end);
}

static void observe(const char *name,IAsyncAction *a)
{
    IAsyncInfo *info;
    HRESULT result;
    AsyncStatus state;
    ULONGLONG end=GetTickCount64()+5000;
    REQUIRE(IAsyncAction_QueryInterface(a,&IID_IAsyncInfo,(void **)&info));
    REQUIRE(IAsyncInfo_get_Status(info,&state));
    printf("%s initial %d\n",name,state);
    while (state==Started && GetTickCount64()<end) {
        pump_for(10);
        REQUIRE(IAsyncInfo_get_Status(info,&state));
    }
    REQUIRE(IAsyncInfo_get_ErrorCode(info,&result));
    printf("%s final %d error %08lx\n",name,state,result);
    if (state==Completed) REQUIRE(IAsyncAction_GetResults(a));
    IAsyncInfo_Release(info);
    IAsyncAction_Release(a);
}

static const IID cid={0x2d75f35a,0x70a7,0x4395,{0xba,0x2d,0xce,0xf0,0xb1,0x83,0x99,0xf9}};
static int notifications(void)
{
    static const IID wid={0x6329d6ca,0x3366,0x490e,{0x9d,0xb3,0x25,0x31,0x29,0x29,0xac,0x51}};
    typedef HRESULT (WINAPI *Create)(DispatcherQueueOptions,IDispatcherQueueController **);
    DispatcherQueueOptions options={sizeof(options),DQTYPE_THREAD_CURRENT,DQTAT_COM_NONE};
    IDispatcherQueueController *q;
    IInspectable *instance,*target,*window;
    ICompositor *c;
    ISpriteVisual *sprite;
    IVisual *v;
    EventRegistrationToken token;
    IAsyncAction *a;
    HSTRING cls;
    Desktop *desktop;
    HWND w;
    boolean top=0;
    Create create;
    REQUIRE(RoInitialize(RO_INIT_SINGLETHREADED));
    caller=GetCurrentThreadId();
    create=(Create)GetProcAddress(LoadLibraryW(L"coremessaging.dll"),"CreateDispatcherQueueController");
    if (!create) return 2;
    REQUIRE(create(options,&q));
    REQUIRE(WindowsCreateString(controller_class,ARRAYSIZE(controller_class)-1,&cls));
    REQUIRE(RoActivateInstance(cls,&instance));
    WindowsDeleteString(cls);
    check_interface(instance,"ICompositorController",&cid,(void **)&control);
    REQUIRE(control->v->get(control,&c));
    REQUIRE(ICompositor_QueryInterface(c,&desktop_id,(void **)&desktop));
    w=CreateWindowW(L"STATIC",L"",WS_POPUP,0,0,16,16,NULL,NULL,NULL,NULL);
    if (!w) return 2;
    REQUIRE(desktop->lpVtbl->CreateDesktopWindowTarget(desktop,w,TRUE,&window));
    check_interface(window,"IDesktopWindowTarget",&wid,(void **)&target);
    REQUIRE(((const WindowVtbl *)target->lpVtbl)->top(target,&top));
    if (!top) return 2;
    IInspectable_Release(target);
    IInspectable_Release(window);
    IUnknown_Release((IUnknown *)desktop);
    DestroyWindow(w);
    puts("activated");
    REQUIRE(control->v->ensure(control,&a));
    observe("empty",a);
    REQUIRE(ICompositor_CreateSpriteVisual(c,&sprite));
    REQUIRE(ISpriteVisual_QueryInterface(sprite,&IID_IVisual,(void **)&v));
    REQUIRE(control->v->add(control,&notice,&token));
    REQUIRE(IVisual_put_Opacity(v,.1f));
    REQUIRE(IVisual_put_Opacity(v,.2f));
    printf("before pump %ld\n",notices);
    pump_for(150);
    printf("after pump %ld\n",notices);
    REQUIRE(control->v->commit(control));
    REQUIRE(control->v->ensure(control,&a));
    observe("previous",a);
    REQUIRE(IVisual_put_Opacity(v,.3f));
    REQUIRE(control->v->commit(control));
    pump_for(150);
    printf("early commit %ld\n",notices);
    callback_commit=1;
    REQUIRE(IVisual_put_Opacity(v,.4f));
    pump_for(150);
    REQUIRE(control->v->remove(control,token));
    printf("after callback %ld\n",notices);
    REQUIRE(IVisual_put_Opacity(v,.5f));
    pump_for(150);
    printf("removed %ld\n",notices);
    IVisual_Release(v);
    ISpriteVisual_Release(sprite);
    ICompositor_Release(c);
    IUnknown_Release((IUnknown *)control);
    IInspectable_Release(instance);
    REQUIRE(IDispatcherQueueController_ShutdownQueueAsync(q,&a));
    observe("shutdown",a);
    IDispatcherQueueController_Release(q);
    RoUninitialize();
    return holds!=0;
}
