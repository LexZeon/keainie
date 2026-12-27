// SPDX-License-Identifier: MIT
// 依据 Microsoft Learn 的 Windows Animation、IDCompositionAnimation。
// 用记录调用的 COM 对象接曲线。不要设备、显卡和窗口。gcc uianim2.c -lole32 -luuid
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <uianimation.h>
#include <dcompanimation.h>
#include <stdio.h>
#include <string.h>

typedef IUIAnimationManager2 Manager;
typedef IUIAnimationStoryboard2 Board;
typedef IUIAnimationVariable2 Var;
typedef IUIAnimationTransition2 Trans;
typedef IUIAnimationTransitionLibrary2 Library;
typedef IDCompositionAnimation Curve;
typedef IUIAnimationLoopIterationChangeHandler2 Loop;
typedef IUIAnimationVariableCurveChangeHandler2 Changed;
typedef UI_ANIMATION_KEYFRAME Key;
#define START ((Key)(INT_PTR)-1)
#define call(p,f,...) ((p)->lpVtbl->f(p, ##__VA_ARGS__))
#define drop(p) do { if (p) call(p,Release); } while (0)
#define create(name,p) CoCreateInstance(&CLSID_UIAnimation##name,NULL,CLSCTX_INPROC_SERVER, \
                                       &IID_IUIAnimation##name,(void **)&(p))
#define ask(x) report(#x,(x))
#define need(x) do { if (FAILED(report(#x,(x)))) goto done; } while (0)
static HRESULT report(const char *what, HRESULT hr)
{
    printf("%s %08lx\n",what,(long)hr);
    return hr;
}

static LONG refs;
#define object(name,type,...) \
static ULONG WINAPI name##_add(type *p) { return InterlockedIncrement(&refs)+1; } \
static ULONG WINAPI name##_release(type *p) { return InterlockedDecrement(&refs)+1; } \
static HRESULT WINAPI name##_query(type *p, REFIID iid, void **out) \
{ \
    if (!out) return E_POINTER; \
    *out=NULL; \
    if (!IsEqualIID(iid,&IID_IUnknown) && !IsEqualIID(iid,&IID_##type)) return E_NOINTERFACE; \
    *out=p; name##_add(p); return S_OK; \
} \
static type##Vtbl name##_vt={name##_query,name##_add,name##_release,__VA_ARGS__}; \
static type name={&name##_vt}

static HRESULT WINAPI reset(Curve *c) { puts("!reset"); return S_OK; }
static HRESULT WINAPI absolute(Curve *c,LARGE_INTEGER at)
{ printf("!absolute zero=%d\n",at.QuadPart==0); return S_OK; }
static HRESULT WINAPI cubic(Curve *c,double at,float x,float v,float a,float b)
{ printf("!cubic %.9g %.9g %.9g %.9g %.9g\n",at,x,v,a,b); return S_OK; }
static HRESULT WINAPI sine(Curve *c,double at,float x,float a,float w,float phase)
{ printf("!sine %.9g %.9g %.9g %.9g %.9g\n",at,x,a,w,phase); return S_OK; }
static HRESULT WINAPI repeat(Curve *c,double at,double d)
{ printf("!repeat %.9g %.9g\n",at,d); return S_OK; }
static HRESULT WINAPI end(Curve *c,double at,float x)
{ printf("!end %.9g %.9g\n",at,x); return S_OK; }
object(curve,IDCompositionAnimation,reset,absolute,cubic,sine,repeat,end);
static HRESULT WINAPI iteration(Loop *p,Board *b,UINT_PTR id,UINT now,UINT old)
{ printf("!loop %u %u>%u\n",(UINT)id,old,now); return S_OK; }
object(loop,IUIAnimationLoopIterationChangeHandler2,iteration);
static HRESULT WINAPI changed(Changed *p,Var *v)
{ puts("!curve"); return S_OK; }
object(change,IUIAnimationVariableCurveChangeHandler2,changed);
static HRESULT WINAPI status(IUIAnimationStoryboardEventHandler2 *p,Board *b,
                             UI_ANIMATION_STORYBOARD_STATUS now,UI_ANIMATION_STORYBOARD_STATUS old)
{
    double t=-99;
    UI_ANIMATION_STORYBOARD_STATUS s=99;
    HRESULT a=call(b,GetStatus,&s),h=call(b,GetElapsedTime,&t);
    printf("!status %d>%d query=%lx/%d elapsed=%lx/%g\n",old,now,a,s,h,t);
    return S_OK;
}
static HRESULT WINAPI updated(IUIAnimationStoryboardEventHandler2 *p,Board *b)
{ puts("!updated"); return S_OK; }
object(events,IUIAnimationStoryboardEventHandler2,status,updated);

// Learn RepeatBetweenKeyframes、GetCurve。问首圈编号、整圈边界、跳帧、分数终点和结束后的输出。
static void playback(Library *l,int kind,double count,UI_ANIMATION_REPEAT_MODE mode)
{
    static const double times[]={0,.25,.5,.999,1,1.25,1.75,2,2.5,3,5,8};
    Manager *m=NULL;
    Board *b=NULL;
    Var *v=NULL;
    Trans *t=NULL;
    Key k=NULL;
    UINT i;
    HRESULT hr;
    printf("\nplay %d count=%g mode=%d\n",kind,count,mode);
    need(create(Manager2,m));
    need(call(m,SetAnimationMode,UI_ANIMATION_MODE_ENABLED));
    need(call(m,CreateAnimationVariable,2,&v));
    need(call(m,CreateStoryboard,&b));
    ask(call(v,SetVariableCurveChangeHandler,&change));
    ask(call(b,SetStoryboardEventHandler,&events,FALSE,FALSE));
    ask(call(v,GetCurve,&curve));
    switch (kind)
    {
    case 1: need(call(l,CreateCubicTransition,2,10,-1,&t)); break;
    case 2: need(call(l,CreateSinusoidalTransitionFromVelocity,2,1.5,&t)); break;
    case 3: need(call(l,CreateAccelerateDecelerateTransition,2,10,.25,.5,&t)); break;
    case 4: need(call(l,CreateParabolicTransitionFromAcceleration,10,2,2,&t)); break;
    case 5: need(call(l,CreateDiscreteTransition,.5,8,1,&t)); break;
    default: need(call(l,CreateLinearTransition,1,10,&t)); break;
    }
    ask(call(t,SetInitialVelocity,3));
    need(call(b,AddTransition,v,t));
    if (!kind)
    {
        need(call(b,AddKeyframeAfterTransition,t,&k));
        ask(call(b,RepeatBetweenKeyframes,START,k,count,mode,&loop,37,TRUE));
    }
    need(call(b,Schedule,0,NULL));
    ask(call(v,GetCurve,&curve));
    for (i=0;i<sizeof(times)/sizeof(times[0]);i++)
    {
        double x=-99,y=-99,next=-99;
        UI_ANIMATION_UPDATE_RESULT r=99;
        printf("at %g\n",times[i]);
        hr=call(m,Update,times[i],&r);
        ask(call(v,GetValue,&x)); ask(call(v,GetFinalValue,&y));
        printf("estimate %lx ",call(m,EstimateNextEventTime,&next));
        printf("next=%g update=%lx/%d x=%.12g end=%.12g\n",next,hr,r,x,y);
        if (kind==2) printf("sine=%.17g\n",x);
        if (i==2 || i==11) ask(call(v,GetCurve,&curve));
        if (i==5 && count<0) ask(call(b,Conclude));
    }
done:
    if (m) ask(call(m,Shutdown));
    drop(t); drop(b); drop(v); drop(m);
    printf("refs=%ld\n",refs);
}

// Learn GetVectorCurve。问维数不符时是否已经写入第一条，以及播放中、压缩后怎样改基准。
static void vector(Library *l)
{
    Manager *m=NULL;
    Board *b=NULL;
    Var *v=NULL;
    Trans *t=NULL;
    double x[]={1,-1},y[]={5,7};
    Curve other={&curve_vt},*out[]={&curve,&other};
    puts("\nvector");
    need(create(Manager2,m));
    need(call(m,SetAnimationMode,UI_ANIMATION_MODE_ENABLED));
    need(call(m,CreateAnimationVectorVariable,x,2,&v));
    need(call(m,CreateStoryboard,&b));
    ask(call(v,SetVariableCurveChangeHandler,&change));
    need(call(l,CreateLinearVectorTransition,2,y,2,&t));
    need(call(b,AddTransition,v,t));
    need(call(b,Schedule,0,NULL));
    ask(call(v,GetVectorCurve,out,1));
    ask(call(v,GetVectorCurve,out,2));
    ask(call(m,Update,.5,NULL));
    ask(call(b,Finish,.5));
    ask(call(v,GetVectorCurve,out,2));
    ask(call(b,Abandon));
    ask(call(v,GetVectorCurve,out,2));
done:
    if (m) ask(call(m,Shutdown));
    drop(t); drop(b); drop(v); drop(m);
    printf("refs=%ld\n",refs);
}

static Board *boards[3];
static int number(Board *b)
{ return !b ? 0 : b==boards[0] ? 1 : b==boards[1] ? 2 : b==boards[2] ? 3 : 4; }
static HRESULT WINAPI deny(IUIAnimationPriorityComparison2 *p,Board *a,Board *b,UI_ANIMATION_PRIORITY_EFFECT e)
{ printf("!deny %d/%d effect=%d\n",number(a),number(b),e); return S_FALSE; }
object(no,IUIAnimationPriorityComparison2,deny);
static HRESULT WINAPI allow(IUIAnimationPriorityComparison2 *p,Board *a,Board *b,UI_ANIMATION_PRIORITY_EFFECT e)
{ printf("!allow %d/%d effect=%d\n",number(a),number(b),e); return S_OK; }
object(yes,IUIAnimationPriorityComparison2,allow);

// Learn Scheduling a Storyboard。板 3 等甲空出来时会撞上将来的乙。
// 另问拒绝、压缩、剪掉后撤销，两个变量会不会一起回退。
static void chain(Library *l,int kind)
{
    Manager *m=NULL;
    Var *v[2]={NULL,NULL};
    Trans *t[4]={NULL,NULL,NULL,NULL};
    int i,j;
    UI_ANIMATION_SCHEDULING_RESULT result=99;
    printf("\nchain %d\n",kind);
    need(create(Manager2,m));
    need(call(m,SetAnimationMode,UI_ANIMATION_MODE_ENABLED));
    need(call(m,SetCancelPriorityComparison,&no));
    need(call(m,SetTrimPriorityComparison,kind==3?&yes:&no));
    need(call(m,SetCompressPriorityComparison,kind==2?&yes:&no));
    for (i=0;i<2;i++) need(call(m,CreateAnimationVariable,0,&v[i]));
    for (i=0;i<4;i++) need(call(l,CreateLinearTransition,i<2?2:.75,(i+1)*4,&t[i]));
    for (i=0;i<3;i++) need(call(m,CreateStoryboard,&boards[i]));
    need(call(boards[0],AddTransition,v[0],t[0]));
    need(call(boards[1],AddTransition,v[1],t[1]));
    need(call(boards[2],AddTransition,v[0],t[2]));
    need(call(boards[2],AddTransition,v[1],t[3]));
    need(call(boards[1],Schedule,1.5,NULL));
    need(call(boards[0],Schedule,0,NULL));
    need(call(m,Update,.25,NULL));
    need(call(boards[2],SetLongestAcceptableDelay,kind==0?4:kind==3?0:2));
    ask(call(boards[2],Schedule,.25,&result));
    printf("result=%d\n",result);
    for (i=1;i<=18;i++)
    {
        double now=i*.25;
        if (kind==3 && i==2) ask(call(boards[2],Abandon));
        ask(call(m,Update,now,NULL));
        printf("time=%g",now);
        for (j=0;j<2;j++)
        {
            Board *cur=NULL;
            double x=-99,y=-99;
            HRESULT hr=call(v[j],GetValue,&x),f=call(v[j],GetFinalValue,&y);
            HRESULT h=call(v[j],GetCurrentStoryboard,&cur);
            printf(" v%d=%lx/%g end=%lx/%g board=%lx/%d",j,hr,x,f,y,h,number(cur));
            drop(cur);
        }
        puts("");
    }
done:
    if (m) ask(call(m,Shutdown));
    for (i=0;i<4;i++) drop(t[i]);
    for (i=0;i<3;i++) { drop(boards[i]); boards[i]=NULL; }
    for (i=0;i<2;i++) drop(v[i]);
    drop(m);
    printf("refs=%ld\n",refs);
}

// 真机第一卷 2521 到 2533 只看到泵消息结束时的状态。这里在每次回调中查停表时点。
static IUIAnimationTimer *timer;
static IUIAnimationVariable *scalar;
static void clock_state(const char *event)
{
    double x=-99;
    HRESULT a=call(timer,IsEnabled),b=call(scalar,GetValue,&x);
    printf("!%s enabled=%lx value=%lx/%g\n",event,a,b,x);
}
static HRESULT WINAPI pre(IUIAnimationTimerEventHandler *p) { clock_state("pre"); return S_OK; }
static HRESULT WINAPI post(IUIAnimationTimerEventHandler *p) { clock_state("post"); return S_OK; }
static HRESULT WINAPI slow(IUIAnimationTimerEventHandler *p,UINT fps)
{ printf("!slow %u\n",fps); return S_OK; }
object(tick,IUIAnimationTimerEventHandler,pre,post,slow);
static void timing(int constant)
{
    IUIAnimationManager *m=NULL;
    IUIAnimationTransitionLibrary *l=NULL;
    IUIAnimationTransition *t=NULL;
    IUIAnimationTimerUpdateHandler *u=NULL;
    double now;
    DWORD started;
    MSG msg;
    printf("\ntimer constant=%d\n",constant);
    need(create(Timer,timer));
    need(create(Manager,m));
    need(create(TransitionLibrary,l));
    need(call(m,SetAnimationMode,UI_ANIMATION_MODE_ENABLED));
    need(call(m,CreateAnimationVariable,0,&scalar));
    need(call(m,QueryInterface,&IID_IUIAnimationTimerUpdateHandler,(void **)&u));
    need(call(timer,SetTimerEventHandler,&tick));
    need(call(timer,SetTimerUpdateHandler,u,UI_ANIMATION_IDLE_BEHAVIOR_DISABLE));
    if (constant) need(call(l,CreateConstantTransition,.12,&t));
    else need(call(l,CreateLinearTransition,.12,1,&t));
    need(call(timer,GetTime,&now));
    need(call(m,ScheduleTransition,scalar,t,now));
    started=GetTickCount();
    while (GetTickCount()-started<400)
    {
        if (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) DispatchMessageW(&msg);
        else Sleep(1);
    }
    clock_state("done");
done:
    if (timer)
    {
        ask(call(timer,Disable));
        ask(call(timer,SetTimerUpdateHandler,NULL,UI_ANIMATION_IDLE_BEHAVIOR_DISABLE));
    }
    if (m) ask(call(m,Shutdown));
    drop(t); drop(scalar); drop(u); drop(m); drop(l); drop(timer);
    timer=NULL; scalar=NULL;
    printf("refs=%ld\n",refs);
}

// 第一卷 25、29、90 只在回调中查了状态。这里同时查时间，再问负时长和高速起步。
static HRESULT WINAPI status1(IUIAnimationStoryboardEventHandler *p,IUIAnimationStoryboard *b,
                              UI_ANIMATION_STORYBOARD_STATUS now,UI_ANIMATION_STORYBOARD_STATUS old)
{
    double t=-99;
    UI_ANIMATION_STORYBOARD_STATUS s=99;
    HRESULT a=call(b,GetStatus,&s),h=call(b,GetElapsedTime,&t);
    printf("!status1 %d>%d query=%lx/%d elapsed=%lx/%g\n",old,now,a,s,h,t);
    return S_OK;
}
static HRESULT WINAPI updated1(IUIAnimationStoryboardEventHandler *p,IUIAnimationStoryboard *b)
{
    double t=-99;
    HRESULT h=call(b,GetElapsedTime,&t);
    printf("!updated1 elapsed=%lx/%g\n",h,t);
    return S_OK;
}
object(events1,IUIAnimationStoryboardEventHandler,status1,updated1);

static void limits(int kind)
{
    IUIAnimationManager *m=NULL;
    IUIAnimationTransitionLibrary *l=NULL;
    IUIAnimationVariable *v=NULL;
    IUIAnimationStoryboard *b=NULL;
    IUIAnimationTransition *t=NULL;
    int i;
    double d=-99;
    UI_ANIMATION_SCHEDULING_RESULT r=99;
    printf("\nlimits %d\n",kind);
    need(create(TransitionLibrary,l));
    need(create(Manager,m));
    need(call(m,SetAnimationMode,UI_ANIMATION_MODE_ENABLED));
    need(call(m,CreateAnimationVariable,2,&v));
    need(call(m,CreateStoryboard,&b));
    ask(call(b,SetStoryboardEventHandler,&events1));
    switch (kind)
    {
    case 0: need(call(l,CreateLinearTransition,-1,10,&t)); break;
    case 1: need(call(l,CreateAccelerateDecelerateTransition,2,10,.25,.5,&t)); break;
    case 2: need(call(l,CreateParabolicTransitionFromAcceleration,3,2,2,&t)); break;
    default: need(call(l,CreateLinearTransition,2,10,&t)); break;
    }
    ask(call(t,SetInitialValue,2));
    ask(call(t,IsDurationKnown));
    ask(call(t,SetInitialVelocity,16));
    ask(call(t,GetDuration,&d));
    printf("duration=%.12g\n",d);
    need(call(b,AddTransition,v,t));
    need(call(b,Schedule,0,&r));
    printf("result=%d\n",r);
    for (i=0;i<=8;i++)
    {
        double x=-99;
        if (kind==3 && i==2) { ask(call(m,Pause)); ask(call(m,Resume)); }
        ask(call(m,Update,i*.25,NULL));
        ask(call(v,GetValue,&x));
        printf("t=%g x=%.12g\n",i*.25,x);
    }
done:
    if (m) ask(call(m,Shutdown));
    drop(t); drop(b); drop(v); drop(l); drop(m);
    printf("refs=%ld\n",refs);
}

int main(int argc,char **argv)
{
    Library *l=NULL;
    int i;
    if (FAILED(ask(CoInitialize(NULL)))) return 1;
    if (argc>1 && !strcmp(argv[1],"timer")) { timing(0); timing(1); }
    else if (SUCCEEDED(ask(create(TransitionLibrary2,l))))
    {
        playback(l,0,2,UI_ANIMATION_REPEAT_MODE_NORMAL);
        playback(l,0,2,UI_ANIMATION_REPEAT_MODE_ALTERNATE);
        playback(l,0,2.5,UI_ANIMATION_REPEAT_MODE_ALTERNATE);
        playback(l,0,.5,UI_ANIMATION_REPEAT_MODE_NORMAL);
        playback(l,0,7,UI_ANIMATION_REPEAT_MODE_NORMAL);
        playback(l,0,-1,UI_ANIMATION_REPEAT_MODE_ALTERNATE);
        for (i=1;i<=5;i++) playback(l,i,0,UI_ANIMATION_REPEAT_MODE_NORMAL);
        vector(l);
        for (i=0;i<4;i++) chain(l,i);
        for (i=0;i<4;i++) limits(i);
        drop(l);
    }
    CoUninitialize();
    return refs!=0;
}
