/* SPDX-License-Identifier: MIT
 * Learn：dispatcherqueue.h、Windows.System.DispatcherQueue、DispatcherQueueTimer、
 * DispatcherQueueController。每个参数单独起进程，只记顺序和结果。接口编号来自 Wine IDL。
 */
#define COBJMACROS
#define CONST_VTABLE
#define WIDL_using_Windows_Foundation
#define WIDL_using_Windows_System
#include "initguid.h"
#include <stdio.h>
#include "windows.h"
#include "roapi.h"
#include "winstring.h"
#include "windows.foundation.h"
#include "windows.system.h"
#include "dispatcherqueue.h"

#define LOG(x) loghr(#x,(x))
static HRESULT loghr(const char *s, HRESULT hr)
{
    printf("%s %08lx\n",s,hr);
    return hr;
}

static IDispatcherQueue *queue;
static IDispatcherQueueStatics *statics;
static HRESULT factory(const WCHAR *name, REFIID iid, void **out)
{
    HSTRING s = NULL;
    HRESULT hr;
    if (FAILED(hr = WindowsCreateString(name,wcslen(name),&s))) return hr;
    hr = RoGetActivationFactory(s,iid,out);
    WindowsDeleteString(s);
    return hr;
}

typedef ITypedEventHandler_DispatcherQueue_DispatcherQueueShutdownStartingEventArgs Starting;
typedef ITypedEventHandler_DispatcherQueue_IInspectable Done;
typedef ITypedEventHandler_DispatcherQueueTimer_IInspectable Tick;
typedef HRESULT (WINAPI *CreateFn)(DispatcherQueueOptions, IDispatcherQueueController **);
static HANDLE signal_work, signal_end;
static IDeferral *deferral,*second_deferral;
static int disorder,failures,hold,cancel_test;
static LONG started_event,finished_event;
static LONG count, ticks, bad, busy, accepted, refs;
static int expected, stress, defer_test;
static DWORD owner;

static void current(void)
{
    IDispatcherQueue *q = NULL;
    if (!statics) return;
    LOG(statics->lpVtbl->GetForCurrentThread(statics,&q));
    printf("current %s\n", !q ? "empty" : q == queue ? "same" : "other");
    if (q) IDispatcherQueue_Release(q);
}

static void access_test(void)
{
    IDispatcherQueue2 *q2 = NULL;
    boolean b = 0;
    if (SUCCEEDED(LOG(IDispatcherQueue_QueryInterface(queue,&IID_IDispatcherQueue2,(void **)&q2)))) {
        LOG(IDispatcherQueue2_get_HasThreadAccess(q2,&b));
        printf("access %d\n",b);
        IDispatcherQueue2_Release(q2);
    }
}

/* 静态委托活到进程结束，另计是否还欠引用。 */
#define DELEGATE(T,p,iid) \
static ULONG WINAPI p##_add(T *i) { return 2+InterlockedIncrement(&refs); } \
static ULONG WINAPI p##_rel(T *i) { return 2+InterlockedDecrement(&refs); } \
static HRESULT WINAPI p##_qi(T *i, REFIID id, void **v) { \
    *v = NULL; \
    if (!IsEqualGUID(id,&IID_IUnknown) && !IsEqualGUID(id,&IID_IAgileObject) && !IsEqualGUID(id,&iid)) return E_NOINTERFACE; \
    *v=i; p##_add(i); return S_OK; }
#define METHODS(p) p##_qi,p##_add,p##_rel,p##_call

DELEGATE(IDispatcherQueueHandler,job,IID_IDispatcherQueueHandler)
DELEGATE(Starting,begin,IID_ITypedEventHandler_DispatcherQueue_DispatcherQueueShutdownStartingEventArgs)
DELEGATE(Done,done,IID_ITypedEventHandler_DispatcherQueue_IInspectable)
DELEGATE(Tick,tick,IID_ITypedEventHandler_DispatcherQueueTimer_IInspectable)
DELEGATE(IAsyncActionCompletedHandler,end,IID_IAsyncActionCompletedHandler)

#define N 4096
struct job { IDispatcherQueueHandler iface; int id; LONG seen; };
static struct job jobs[4*N];
static LONG seq[4];
static void submit(int id,int priority);
static HRESULT WINAPI job_call(IDispatcherQueueHandler *i)
{
    struct job *j = (struct job *)i;
    LONG n;
    if (InterlockedIncrement(&busy) != 1) InterlockedIncrement(&bad);
    if (stress) {
        if (InterlockedIncrement(&j->seen)!=1 || GetCurrentThreadId()!=owner ||
            InterlockedIncrement(&seq[j->id/N])!=j->id%N+1) InterlockedIncrement(&bad);
    } else {
        printf("job %d\n",j->id);
        if (j->id == 1) {
            APTTYPE type = -1;
            APTTYPEQUALIFIER qual = 0;
            LOG(CoGetApartmentType(&type,&qual));
            printf("apt %d %d\n",type,qual);
            current();
            access_test();
            submit(6,10);
        }
        if (j->id == 13 && second_deferral) {
            LOG(IDeferral_Complete(second_deferral));
            if (disorder) LOG(IDeferral_Complete(second_deferral));
            IDeferral_Release(second_deferral);
            second_deferral=NULL;
            submit(14,0);
        }
        if (j->id == 8 && deferral) {
            LOG(IDeferral_Complete(deferral));
            IDeferral_Release(deferral);
            deferral=NULL;
            submit(9,0);
        }
    }
    n=InterlockedIncrement(&count);
    InterlockedDecrement(&busy);
    if (n == expected) SetEvent(signal_work);
    return S_OK;
}
static const IDispatcherQueueHandlerVtbl job_vt={METHODS(job)};

static void submit(int id,int priority)
{
    struct job *j=&jobs[id];
    boolean b=0;
    HRESULT hr;
    j->id=id;
    j->iface.lpVtbl=&job_vt;
    hr=priority ? IDispatcherQueue_TryEnqueueWithPriority(queue,priority,&j->iface,&b)
                : IDispatcherQueue_TryEnqueue(queue,&j->iface,&b);
    if (SUCCEEDED(hr) && b) InterlockedIncrement(&accepted);
    if (!stress) printf("submit %d %08lx %d\n",id,hr,b);
}
static DWORD WINAPI producer(void *p)
{
    int k=(int)(ULONG_PTR)p, j;
    if (!stress) { access_test(); submit(5,0); }
    else for (j=0;j<N;j++) submit(k*N+j,(k%3-1)*10);
    return 0;
}
static HRESULT WINAPI begin_call(Starting *i,IDispatcherQueue *q,IDispatcherQueueShutdownStartingEventArgs *a)
{
    InterlockedIncrement(&started_event);
    puts("starting");
    if (defer_test) {
        submit(7,0);
        LOG(IDispatcherQueueShutdownStartingEventArgs_GetDeferral(a,&deferral));
        if (disorder) {
            LOG(IDispatcherQueueShutdownStartingEventArgs_GetDeferral(a,&second_deferral));
            submit(13,10);
        }
        if (hold) SetEvent(signal_work);
        else submit(8,0);
    }
    return S_OK;
}
static HRESULT WINAPI done_call(Done *i,IDispatcherQueue *q,IInspectable *a)
{
    if (started_event!=1 || deferral || second_deferral) failures++;
    InterlockedIncrement(&finished_event);
    puts("completed");
    current();
    if (defer_test) submit(10,0);
    return S_OK;
}
static HRESULT WINAPI end_call(IAsyncActionCompletedHandler *i,IAsyncAction *a,AsyncStatus s)
{
    printf("action %d\n",s);
    SetEvent(signal_end);
    return S_OK;
}
static HRESULT WINAPI tick_call(Tick *i,IDispatcherQueueTimer *t,IInspectable *a)
{
    TimeSpan span={150000};
    boolean b=0;
    LOG(IDispatcherQueueTimer_get_IsRunning(t,&b));
    printf("tick %ld running %d\n",++ticks,b);
    if (ticks==1) LOG(IDispatcherQueueTimer_put_Interval(t,span));
    if (ticks==2) {
        LOG(IDispatcherQueueTimer_Stop(t));
        LOG(IDispatcherQueueTimer_put_IsRepeating(t,FALSE));
        LOG(IDispatcherQueueTimer_Start(t));
    }
    if (ticks==3) SetEvent(signal_work);
    return S_OK;
}
static const ITypedEventHandler_DispatcherQueue_DispatcherQueueShutdownStartingEventArgsVtbl begin_vt={METHODS(begin)};
static const ITypedEventHandler_DispatcherQueue_IInspectableVtbl done_vt={METHODS(done)};
static const ITypedEventHandler_DispatcherQueueTimer_IInspectableVtbl tick_vt={METHODS(tick)};
static const IAsyncActionCompletedHandlerVtbl end_vt={METHODS(end)};
static Starting begin_handler={&begin_vt};
static Done done_handler={&done_vt};
static Tick tick_handler={&tick_vt};
static IAsyncActionCompletedHandler end_handler={&end_vt};

static int pump(HANDLE event)
{
    MSG m;
    ULONGLONG until=GetTickCount64()+15000;
    while (GetTickCount64()<until) {
        DWORD r=MsgWaitForMultipleObjectsEx(1,&event,15000,QS_ALLINPUT,MWMO_INPUTAVAILABLE);
        if (r==WAIT_OBJECT_0) return 1;
        if (r!=WAIT_OBJECT_0+1) break;
        if (PeekMessageW(&m,NULL,0,0,PM_REMOVE)) DispatchMessageW(&m);
    }
    failures++;
    puts("timeout");
    return 0;
}

static void order(int get)
{
    MSG m;
    HANDLE thread;
    expected=6;
    PostThreadMessageW(owner,WM_APP+17,0,0);
    submit(1,-10); submit(2,0); submit(3,10); submit(4,10);
    thread=CreateThread(NULL,0,producer,NULL,0,NULL);
    if (thread) { WaitForSingleObject(thread,5000); CloseHandle(thread); }
    PostThreadMessageW(owner,WM_APP+18,0,0);
    printf("wait %lu\n",MsgWaitForMultipleObjects(0,NULL,FALSE,0,QS_ALLINPUT));
    for (unsigned turn=0;turn<128 && MsgWaitForMultipleObjectsEx(0,NULL,200,QS_ALLINPUT,MWMO_INPUTAVAILABLE)==WAIT_OBJECT_0;turn++) {
        if (!PeekMessageW(&m,NULL,0,0,PM_NOREMOVE)) break;
        puts("peek");
        if (get ? GetMessageW(&m,NULL,0,0)<=0 : !PeekMessageW(&m,NULL,0,0,PM_REMOVE)) break;
        puts(m.message==WM_APP+17?"before":m.message==WM_APP+18?"after":m.hwnd?"window":"thread");
        DispatchMessageW(&m);
        puts("dispatched");
    }
}
static void timers(void)
{
    IDispatcherQueueTimer *t=NULL;
    EventRegistrationToken token={0};
    TimeSpan span={0};
    boolean r=0,b=0;
    if (FAILED(LOG(IDispatcherQueue_CreateTimer(queue,&t)))) return;
    LOG(IDispatcherQueueTimer_get_Interval(t,&span));
    LOG(IDispatcherQueueTimer_get_IsRunning(t,&r));
    LOG(IDispatcherQueueTimer_get_IsRepeating(t,&b));
    printf("defaults %lld %d %d\n",span.Duration,r,b);
    span.Duration=300000;
    LOG(IDispatcherQueueTimer_put_Interval(t,span));
    LOG(IDispatcherQueueTimer_add_Tick(t,&tick_handler,&token));
    LOG(IDispatcherQueueTimer_Start(t));
    LOG(IDispatcherQueueTimer_Stop(t));
    LOG(IDispatcherQueueTimer_Start(t));
    pump(signal_work);
    LOG(IDispatcherQueueTimer_remove_Tick(t,token));
    IDispatcherQueueTimer_Release(t);
}
/* Learn：GetDeferral 允许继续投递。先让队列空下来，再从别的线程投递和完成。 */
static DWORD WINAPI release_later(void *param)
{
    IDeferral *d=param;
    submit(16,0);
    LOG(IDeferral_Complete(d));
    IDeferral_Release(d);
    return 0;
}

static void shutdown_test(IDispatcherQueueController *c)
{
    EventRegistrationToken t1={0},t2={0};
    IAsyncAction *a=NULL;
    IAsyncInfo *info=NULL;
    AsyncStatus status=Started;
    LOG(IDispatcherQueue_add_ShutdownStarting(queue,&begin_handler,&t1));
    LOG(IDispatcherQueue_add_ShutdownCompleted(queue,&done_handler,&t2));
    if (defer_test) submit(11,-10);
    if (FAILED(LOG(IDispatcherQueueController_ShutdownQueueAsync(c,&a)))) { failures++; return; }
    if (defer_test) submit(12,0);
    if (disorder) {
        IAsyncAction *second=NULL;
        LOG(IAsyncAction_GetResults(a));
        LOG(IDispatcherQueueController_ShutdownQueueAsync(c,&second));
        if (second) IAsyncAction_Release(second);
    }
    LOG(IAsyncAction_QueryInterface(a,&IID_IAsyncInfo,(void **)&info));
    if (cancel_test && info) {
        LOG(IAsyncInfo_Cancel(info));
        LOG(IAsyncInfo_get_Status(info,&status));
        printf("cancel status %d\n",status);
        LOG(IAsyncInfo_Close(info));
    }
    if (defer_test && info) {
        LOG(IAsyncInfo_get_Status(info,&status));
        printf("initial %d\n",status);
        if (status!=Started) failures++;
    }
    LOG(IAsyncAction_put_Completed(a,&end_handler));
    if (hold && info && pump(signal_work) && deferral) {
        HANDLE thread;
        MSG m;
        while (PeekMessageW(&m,NULL,0,0,PM_REMOVE)) DispatchMessageW(&m);
        LOG(IAsyncInfo_get_Status(info,&status));
        printf("held %d\n",status);
        if (status!=Started) failures++;
        thread=CreateThread(NULL,0,release_later,deferral,0,NULL);
        if (thread && WaitForSingleObject(thread,5000)==WAIT_OBJECT_0) deferral=NULL;
        else failures++;
        if (thread) CloseHandle(thread);
    }
    if (pump(signal_end)) {
        if (FAILED(LOG(IAsyncAction_GetResults(a)))) failures++;
        if (finished_event!=1) { puts("premature completion"); failures++; }
    }
    if (info) {
        LOG(IAsyncInfo_get_Status(info,&status));
        printf("final %d\n",status);
        if (status!=Completed) failures++;
        IAsyncInfo_Release(info);
    }
    LOG(IDispatcherQueue_remove_ShutdownStarting(queue,t1));
    LOG(IDispatcherQueue_remove_ShutdownCompleted(queue,t2));
    IAsyncAction_Release(a);
}

int main(int argc,char **argv)
{
    DispatcherQueueOptions o={sizeof(o),DQTYPE_THREAD_CURRENT,DQTAT_COM_NONE};
    IDispatcherQueueController *c=NULL,*second=NULL;
    IDispatcherQueueControllerStatics *cs=NULL;
    CreateFn create;
    const char *mode=argc>1?argv[1]:"peek";
    int k;
    setbuf(stdout,NULL);
    owner=GetCurrentThreadId();
    signal_work=CreateEventW(NULL,TRUE,FALSE,NULL);
    signal_end=CreateEventW(NULL,TRUE,FALSE,NULL);
    LOG(RoInitialize(RO_INIT_SINGLETHREADED));
    create=(CreateFn)GetProcAddress(LoadLibraryW(L"coremessaging.dll"),"CreateDispatcherQueueController");
    if (!create) return 2;
    LOG(factory(L"Windows.System.DispatcherQueue",&IID_IDispatcherQueueStatics,(void **)&statics));
    current();
    if (!strcmp(mode,"short")) {
        for (o.dwSize=0;o.dwSize<=sizeof(o)+1;o.dwSize++)
            if (o.dwSize!=sizeof(o)) printf("size %lu %08lx\n",o.dwSize,create(o,&c));
        return 0;
    }
    if (!strcmp(mode,"factory")) {
        if (SUCCEEDED(LOG(factory(L"Windows.System.DispatcherQueueController",&IID_IDispatcherQueueControllerStatics,(void **)&cs)))) {
            LOG(cs->lpVtbl->CreateOnDedicatedThread(cs,&c));
            cs->lpVtbl->Release(cs);
        }
    } else {
        if (!strncmp(mode,"dedicated",9)) o.threadType=DQTYPE_THREAD_DEDICATED;
        if (argc>2) o.apartmentType=atoi(argv[2]);
        LOG(create(o,&c));
    }
    if (!c || FAILED(LOG(IDispatcherQueueController_get_DispatcherQueue(c,&queue))) || !queue) return 2;
    current();
    access_test();
    stress=!strcmp(mode,"stress");
    cancel_test=!strcmp(mode,"cancel");
    hold=!strcmp(mode,"hold");
    disorder=!strcmp(mode,"disorder");
    defer_test=hold || disorder || !strcmp(mode,"defer");
    if (stress) {
        HANDLE threads[4];
        expected=4*N;
        for (k=0;k<4;k++) threads[k]=CreateThread(NULL,0,producer,(void *)(ULONG_PTR)k,0,NULL);
        pump(signal_work);
        if (WaitForMultipleObjects(4,threads,TRUE,5000)!=WAIT_OBJECT_0) return 3;
        for (k=0;k<4;k++) CloseHandle(threads[k]);
        printf("accepted %ld ran %ld bad %ld refs %ld\n",accepted,count,bad,refs);
    } else if (!strcmp(mode,"timer")) timers();
    else if (!strcmp(mode,"idle")) {
        MSG msg;
        while (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) DispatchMessageW(&msg);
        printf("idle wait %lu\n",MsgWaitForMultipleObjects(0,NULL,FALSE,300,QS_ALLINPUT));
    }
    else if (!strcmp(mode,"invalid")) {
        IDispatcherQueueTimer *t=NULL;
        TimeSpan span={-1};
        submit(15,1);
        if (SUCCEEDED(LOG(IDispatcherQueue_CreateTimer(queue,&t)))) {
            LOG(IDispatcherQueueTimer_Stop(t));
            LOG(IDispatcherQueueTimer_put_Interval(t,span));
            IDispatcherQueueTimer_Release(t);
        }
    }
    else if (!strcmp(mode,"peek") || !strcmp(mode,"get")) order(!strcmp(mode,"get"));
    else if (!strcmp(mode,"duplicate")) {
        LOG(create(o,&second));
        if (second) IDispatcherQueueController_Release(second);
    } else if (!defer_test) {
        expected=2;
        submit(1,0);
        pump(signal_work);
    }
    shutdown_test(c);
    current();
    IDispatcherQueue_Release(queue);
    IDispatcherQueueController_Release(c);
    if (statics) IDispatcherQueueStatics_Release(statics);
    CloseHandle(signal_work);
    CloseHandle(signal_end);
    RoUninitialize();
    return failures || (stress && (count!=expected || accepted!=expected || bad));
}
