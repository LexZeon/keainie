// SPDX-License-Identifier: MIT
// 依据 Microsoft Learn 的 Windows Animation 接口。除单独的 timer 题外只用手推时间。
// gcc -O2 uianim.c -lole32 -luuid -o uianim.exe
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <uianimation.h>
#include <stdio.h>
#include <math.h>

typedef IUIAnimationManager Manager;
typedef IUIAnimationStoryboard Board;
typedef IUIAnimationVariable Var;
typedef IUIAnimationTransition Trans;
typedef IUIAnimationTransitionLibrary Library;
typedef UI_ANIMATION_KEYFRAME Key;
#define START ((Key)(INT_PTR)-1)
#define call(p,f,...) ((p)->lpVtbl->f((p), ##__VA_ARGS__))
#define drop(p) do { if(p) call(p,Release); } while(0)
#define create(name,p) CoCreateInstance(&CLSID_UIAnimation##name,NULL,CLSCTX_INPROC_SERVER, \
                                       &IID_IUIAnimation##name,(void **)&(p))
#define ask(expr) report(#expr,(expr))
static HRESULT report(const char *what,HRESULT hr)
{
    printf("%s %08lx\n",what,(long)hr);
    return hr;
}

static Board *first,*second;
static Var *watched;
static int board_id(Board *p) { return !p?0:p==first?1:p==second?2:3; }
static LONG held;
#define sink(name,type) \
static ULONG WINAPI name##_add(type *p) { return InterlockedIncrement(&held)+1; } \
static ULONG WINAPI name##_release(type *p) { return InterlockedDecrement(&held)+1; } \
static HRESULT WINAPI name##_qi(type *p,REFIID iid,void **out) \
{ \
    *out=NULL; \
    if(!IsEqualIID(iid,&IID_IUnknown) && !IsEqualIID(iid,&IID_##type)) return E_NOINTERFACE; \
    *out=p; name##_add(p); return S_OK; \
}
#define object(name,type,...) \
sink(name,type) \
static type##Vtbl name##_vt={name##_qi,name##_add,name##_release,__VA_ARGS__}; \
static type name={&name##_vt}

static HRESULT WINAPI manager_event(IUIAnimationManagerEventHandler *p,
        UI_ANIMATION_MANAGER_STATUS now,UI_ANIMATION_MANAGER_STATUS old)
{
    printf("!manager %d>%d\n",old,now); return S_OK;
}
static HRESULT WINAPI board_event(IUIAnimationStoryboardEventHandler *p,Board *b,
        UI_ANIMATION_STORYBOARD_STATUS now,UI_ANIMATION_STORYBOARD_STATUS old)
{
    UI_ANIMATION_STORYBOARD_STATUS s=99;
    HRESULT hr=call(b,GetStatus,&s);
    printf("!board%d %d>%d query=%lx/%d\n",board_id(b),old,now,hr,s); return S_OK;
}
static HRESULT WINAPI updated(IUIAnimationStoryboardEventHandler *p,Board *b)
{
    printf("!updated %d\n",board_id(b)); return S_OK;
}
static HRESULT WINAPI value_event(IUIAnimationVariableChangeHandler *p,Board *b,Var *v,double x,double old)
{
    if (watched) printf("!value %d/%d %.12g>%.12g\n",board_id(b),v==watched,old,x);
    return S_OK;
}
static HRESULT WINAPI integer_event(IUIAnimationVariableIntegerChangeHandler *p,Board *b,Var *v,INT32 x,INT32 old)
{
    printf("!integer %d/%d %d>%d\n",board_id(b),v==watched,old,x);
    return S_OK;
}
static int allow;
static HRESULT WINAPI deny(IUIAnimationPriorityComparison *p,Board *a,Board *b,UI_ANIMATION_PRIORITY_EFFECT e)
{ printf("!deny %d/%d effect=%d\n",board_id(a),board_id(b),e); return S_FALSE; }
static HRESULT WINAPI priority(IUIAnimationPriorityComparison *p,Board *a,Board *b,UI_ANIMATION_PRIORITY_EFFECT e)
{
    printf("!priority %d/%d effect=%d allow=%d\n",board_id(a),board_id(b),e,allow);
    return allow?S_OK:S_FALSE;
}
object(mh,IUIAnimationManagerEventHandler,manager_event);
object(bh,IUIAnimationStoryboardEventHandler,board_event,updated);
object(vh,IUIAnimationVariableChangeHandler,value_event);
object(ih,IUIAnimationVariableIntegerChangeHandler,integer_event);
object(no,IUIAnimationPriorityComparison,deny);
object(pc,IUIAnimationPriorityComparison,priority);

// Learn IUIAnimationInterpolator。自定一条 x(t)=x0+t²，检查调用顺序和时间单位。
typedef IUIAnimationInterpolator Interp;
static double origin,length;
static HRESULT WINAPI init(Interp *p,double x,double v)
{ printf("!init %g %g\n",x,v); origin=x; return S_OK; }
static HRESULT WINAPI set_time(Interp *p,double d)
{ printf("!set %g\n",d); length=d; return S_OK; }
static HRESULT WINAPI get_time(Interp *p,double *d)
{ puts("!duration"); *d=length; return S_OK; }
static HRESULT WINAPI final(Interp *p,double *x)
{ puts("!final"); *x=origin+length*length; return S_OK; }
static HRESULT WINAPI interpolate(Interp *p,double t,double *x)
{ printf("!sample %g\n",t); *x=origin+t*t; return S_OK; }
static HRESULT WINAPI velocity(Interp *p,double t,double *x)
{ printf("!velocity %g\n",t); *x=2*t; return S_OK; }
typedef UI_ANIMATION_DEPENDENCIES Dep;
static HRESULT WINAPI deps(Interp *p,Dep *x,Dep *v,Dep *d)
{
    puts("!dependencies"); *x=UI_ANIMATION_DEPENDENCY_INTERMEDIATE_VALUES|UI_ANIMATION_DEPENDENCY_FINAL_VALUE;
    *v=0; *d=UI_ANIMATION_DEPENDENCY_FINAL_VALUE|UI_ANIMATION_DEPENDENCY_FINAL_VELOCITY; return S_OK;
}
object(ip,IUIAnimationInterpolator,init,set_time,get_time,final,interpolate,velocity,deps);

static void duration(Trans *t)
{
    double d=-99;
    HRESULT k=call(t,IsDurationKnown),hr=call(t,GetDuration,&d);
    printf("duration known=%lx hr=%lx d=%.12g\n",k,hr,d);
}
static void sample(Manager *m,Board *b,Var *v,double time)
{
    UI_ANIMATION_UPDATE_RESULT u=99;
    UI_ANIMATION_MANAGER_STATUS a=99;
    UI_ANIMATION_STORYBOARD_STATUS s=99;
    Board *current=NULL;
    double elapsed=-99,x=-99,y=-99,z=-99;
    INT32 i=-99,j=-99,k=-99;
    HRESULT hr= time<0 ? S_FALSE : call(m,Update,time,&u);
    HRESULT ma=call(m,GetStatus,&a),bs=call(b,GetStatus,&s),et=call(b,GetElapsedTime,&elapsed);
    HRESULT vx=call(v,GetValue,&x),vy=call(v,GetPreviousValue,&y),vz=call(v,GetFinalValue,&z);
    HRESULT vi=call(v,GetIntegerValue,&i),vj=call(v,GetPreviousIntegerValue,&j),vk=call(v,GetFinalIntegerValue,&k);
    HRESULT cur=call(v,GetCurrentStoryboard,&current);
    printf("t=%g update=%lx/%d m=%lx/%d b=%lx/%d elapsed=%lx/%g current=%lx/%d "
           "x=%lx/%.12g prev=%lx/%.12g end=%lx/%.12g i=%lx/%d,%lx/%d,%lx/%d\n",
           time,hr,u,ma,a,bs,s,et,elapsed,cur,board_id(current),vx,x,vy,y,vz,z,vi,i,vj,j,vk,k);
    drop(current);
}
static HRESULT schedule(Board *b,double time)
{
    UI_ANIMATION_SCHEDULING_RESULT result=99;
    HRESULT hr=call(b,Schedule,time,&result);
    printf("schedule %d %g %lx/%d\n",board_id(b),time,hr,result);
    return hr;
}
static HRESULT transition(Library *l,int n,Trans **t)
{
    IUIAnimationTransitionFactory *f=NULL;
    HRESULT hr;
    switch(n)
    {
    case 0: return call(l,CreateInstantaneousTransition,10,t);
    case 1: return call(l,CreateConstantTransition,2,t);
    case 2: return call(l,CreateDiscreteTransition,.75,10,1.25,t);
    case 3: return call(l,CreateLinearTransition,2,10,t);
    case 4: return call(l,CreateLinearTransitionFromSpeed,4,10,t);
    case 5: return call(l,CreateSinusoidalTransitionFromVelocity,2,1.5,t);
    case 6: return call(l,CreateSinusoidalTransitionFromRange,2,-2,10,1.5,UI_ANIMATION_SLOPE_DECREASING,t);
    case 7: return call(l,CreateAccelerateDecelerateTransition,2,10,.25,.5,t);
    case 8: return call(l,CreateReversalTransition,2,t);
    case 9: return call(l,CreateCubicTransition,2,10,-1,t);
    case 10: case 13: return call(l,CreateSmoothStopTransition,2,10,t);
    case 11: return call(l,CreateParabolicTransitionFromAcceleration,10,2,2,t);
    case 12:
        length=2;
        hr=ask(create(TransitionFactory,f));
        if(SUCCEEDED(hr)) hr=call(f,CreateTransition,&ip,t);
        drop(f); return hr;
    case 14: return call(l,CreateParabolicTransitionFromAcceleration,-6,0,4,t);
    case 15: return call(l,CreateAccelerateDecelerateTransition,2,10,.25,.5,t);
    case 16: return call(l,CreateLinearTransition,-1,1,t);
    case 17: return call(l,CreateLinearTransitionFromSpeed,0,1,t);
    case 18: return call(l,CreateAccelerateDecelerateTransition,1,2,.8,.8,t);
    default: return call(l,CreateSinusoidalTransitionFromVelocity,2,0,t);
    }
}
static void curve(Library *l,int n)
{
    static const double times[]={0,.125,.25,.375,.5,.749,.75,.875,1,1.125,1.25,1.5,1.75,1.999,2,2.25,3,5};
    Manager *m=NULL; Board *b=NULL; Var *v=NULL; Trans *t=NULL;
    unsigned i;
    printf("\ncurve %d\n",n);
    if(FAILED(ask(transition(l,n,&t)))||!t||n>=16) goto done;
    duration(t);
    if(FAILED(ask(create(Manager,m)))||FAILED(ask(call(m,CreateAnimationVariable,2,&v)))||
       FAILED(ask(call(m,CreateStoryboard,&b)))) goto done;
    first=b; watched=v;
    ask(call(m,SetAnimationMode,UI_ANIMATION_MODE_ENABLED));
    ask(call(m,SetManagerEventHandler,&mh));
    ask(call(b,SetStoryboardEventHandler,&bh));
    ask(call(v,SetVariableChangeHandler,&vh));
    ask(call(v,SetVariableIntegerChangeHandler,&ih));
    sample(m,b,v,-1);
    ask(call(t,SetInitialVelocity,n==13?16:n==15?0:3));
    ask(call(t,SetInitialValue,2));
    duration(t);
    ask(call(b,AddTransition,v,t));
    duration(t);
    schedule(b,0); sample(m,b,v,-1); duration(t);
    if(n==3) ask(call(t,SetInitialValue,3));
    schedule(b,0);
    for(i=0;i<sizeof(times)/sizeof(*times);i++) sample(m,b,v,times[i]);
    duration(t);
    schedule(b,5); sample(m,b,v,5.5); ask(call(b,Abandon));
done:
    if(m) ask(call(m,Shutdown));
    drop(t); drop(b); drop(v); drop(m);
    printf("held=%ld\n",held);
}

static void scenario(Library *l,int n)
{
    Manager *m=NULL; Board *b=NULL,*c=NULL,*found=NULL;
    Trans *t=NULL,*r=NULL; Var *v=NULL,*w=NULL,*lookup=NULL;
    IUnknown *obj=NULL;
    UINT32 id=99;
    Key a=NULL,end=NULL;
    int i;
    printf("\ncase %d\n",n);
    if(FAILED(ask(create(Manager,m)))||FAILED(ask(call(m,CreateStoryboard,&b)))||
       FAILED(ask(call(m,CreateStoryboard,&c)))||FAILED(ask(call(m,CreateAnimationVariable,-1.5,&v)))||
       FAILED(ask(call(m,CreateAnimationVariable,5,&w)))||FAILED(ask(call(l,CreateLinearTransition,2,8,&t)))||
       FAILED(ask(call(l,CreateLinearTransition,1,-8,&r)))) goto done;
    first=b; second=c; watched=v;
    ask(call(m,SetAnimationMode,UI_ANIMATION_MODE_ENABLED));
    ask(call(m,SetManagerEventHandler,&mh));
    ask(call(b,SetStoryboardEventHandler,&bh));
    ask(call(c,SetStoryboardEventHandler,&bh));
    if(n==0)
    {
        ask(call(v,GetTag,&obj,&id)); drop(obj); obj=NULL;
        ask(call(v,SetTag,(IUnknown *)&mh,42)); ask(call(v,GetTag,&obj,&id));
        printf("tag=%u same=%d\n",id,obj==(IUnknown *)&mh); drop(obj); obj=NULL;
        ask(call(b,SetTag,NULL,43)); ask(call(b,GetTag,&obj,&id));
        printf("board tag=%u obj=%d\n",id,obj!=NULL); drop(obj);
        ask(call(m,GetVariableFromTag,NULL,999,&lookup));
        printf("missing=%d\n",lookup==NULL); drop(lookup); lookup=NULL;
        ask(call(m,GetVariableFromTag,(IUnknown *)&mh,42,&lookup));
        ask(call(m,GetStoryboardFromTag,NULL,43,&found));
        printf("lookup=%d/%d\n",lookup==v,found==b);
        ask(call(w,SetTag,(IUnknown *)&mh,42));
        { Var *ambiguous=NULL; ask(call(m,GetVariableFromTag,(IUnknown *)&mh,42,&ambiguous)); drop(ambiguous); }
        for(i=0;i<4;i++) { ask(call(v,SetRoundingMode,i)); sample(m,b,v,-1); }
        ask(call(v,SetLowerBound,-1)); ask(call(v,SetUpperBound,3.5));
        sample(m,b,v,-1); ask(call(v,SetLowerBound,4));
        ask(call(b,AddKeyframeAfterTransition,t,&a));
    }
    if(n==1||n==2)
    {
        ask(call(b,AddKeyframeAtOffset,START,.5,&a));
        ask(call(b,AddTransitionAtKeyframe,v,t,a));
        ask(call(b,AddKeyframeAfterTransition,t,&end));
        ask(call(b,AddTransitionBetweenKeyframes,w,r,a,end));
        ask(call(b,RepeatBetweenKeyframes,a,end,n==1?2:-1));
        ask(call(b,RepeatBetweenKeyframes,a,end,3));
    }
    else
    {
        ask(call(b,AddTransition,v,t));
        if(n==0) ask(call(b,AddTransition,v,t));
        if(n==3) ask(call(b,AddTransition,v,r));
        ask(call(b,HoldVariable,w));
    }
    if(n==11)
    {
        ask(call(b,AddKeyframeAfterTransition,t,&end));
        ask(call(b,RepeatBetweenKeyframes,START,end,-1));
    }
    schedule(b,n==12?1:0);
    sample(m,b,v,0); sample(m,b,v,.5);
    if(n==3) ask(call(b,Finish,.5));
    if(n==4) ask(call(b,Abandon));
    if(n==5) ask(call(m,Pause));
    if(n==6) ask(call(m,SetAnimationMode,UI_ANIMATION_MODE_DISABLED));
    if(n>=7)
    {
        allow=n!=7;
        if(n<=9) ask(call(m,SetTrimPriorityComparison,&pc));
        if(n==7||n==11) ask(call(m,SetCompressPriorityComparison,&no));
        if(n==10||n==11) ask(call(m,SetTrimPriorityComparison,&no));
        if(n==10) ask(call(m,SetCompressPriorityComparison,&pc));
        if(n==11) ask(call(m,SetConcludePriorityComparison,&pc));
        if(n==12) ask(call(m,SetCancelPriorityComparison,&pc));
        ask(call(c,SetLongestAcceptableDelay,n==9||n==11?3:n==10?.5:0));
        ask(call(c,AddTransition,n==13?w:v,r));
        schedule(c,.5);
        sample(m,c,n==13?w:v,-1);
    }
    for(i=2;i<=14;i++)
    {
        sample(m,b,v,i*.5);
        if(n==1||n==2||n==13) sample(m,b,w,-1);
        if(i==2&&n==2) ask(call(b,Conclude));
        if(i==3&&n==5) ask(call(m,Resume));
    }
    sample(m,b,v,6);
    ask(call(m,FinishAllStoryboards,0));
    ask(call(m,AbandonAllStoryboards));
    ask(call(m,Shutdown));
    ask(call(m,Update,8,NULL));
    { double x; ask(call(v,GetValue,&x)); }
    ask(call(m,Shutdown));
done:
    drop(found); drop(lookup); drop(t); drop(r); drop(b); drop(c); drop(v); drop(w); drop(m);
    first=second=NULL; printf("held=%ld\n",held);
}

// Learn Storyboard Overview。短段播完，长段还在，第二块板争短段的变量。
static void holding(Library *l,int hold)
{
    Manager *m=NULL;
    Board *b=NULL,*c=NULL;
    Var *v=NULL,*w=NULL;
    Trans *x=NULL,*y=NULL,*z=NULL;
    printf("\nhold %d\n",hold);
    if(FAILED(ask(create(Manager,m)))||FAILED(ask(call(m,CreateStoryboard,&b)))||
       FAILED(ask(call(m,CreateStoryboard,&c)))||FAILED(ask(call(m,CreateAnimationVariable,0,&v)))||
       FAILED(ask(call(m,CreateAnimationVariable,0,&w)))||FAILED(ask(call(l,CreateLinearTransition,1,8,&x)))||
       FAILED(ask(call(l,CreateLinearTransition,4,4,&y)))||FAILED(ask(call(l,CreateLinearTransition,1,16,&z)))) goto done;
    first=b; second=c; watched=v;
    ask(call(m,SetAnimationMode,UI_ANIMATION_MODE_ENABLED));
    ask(call(m,SetTrimPriorityComparison,&no));
    ask(call(m,SetCompressPriorityComparison,&no));
    ask(call(b,AddTransition,v,x)); ask(call(b,AddTransition,w,y));
    if(hold) ask(call(b,HoldVariable,v));
    ask(call(c,AddTransition,v,z));
    schedule(b,0);
    sample(m,b,v,0); sample(m,b,v,1.5);
    schedule(c,1.5);
    sample(m,c,v,2); sample(m,c,v,2.5); sample(m,b,v,3);
    ask(call(m,FinishAllStoryboards,.25));
    sample(m,b,w,3.25);
    ask(call(c,SetLongestAcceptableDelay,-1));
    schedule(c,3.25);
    ask(call(m,AbandonAllStoryboards));
    sample(m,c,v,4);
done:
    if(m) ask(call(m,Shutdown));
    drop(v); drop(w); drop(b); drop(c); drop(x); drop(y); drop(z); drop(m);
    first=second=NULL; printf("held=%ld\n",held);
}

static HRESULT WINAPI vector_change(IUIAnimationVariableChangeHandler2 *p,IUIAnimationStoryboard2 *b,
        IUIAnimationVariable2 *v,double *x,double *prev,UINT n)
{
    UINT i;
    printf("!vector %u",n);
    for(i=0;i<n;i++) printf(" %g>%g",prev[i],x[i]);
    puts("");
    return S_OK;
}
object(vh2,IUIAnimationVariableChangeHandler2,vector_change);
static void vector(void)
{
    IUIAnimationManager2 *m=NULL;
    IUIAnimationTransitionLibrary2 *l=NULL;
    IUIAnimationVariable2 *v=NULL;
    IUIAnimationTransition2 *t=NULL;
    IUIAnimationStoryboard2 *b=NULL;
    double x[]={-2,1,4},y[]={2,7,-6},a[3]={0},z[3]={0},next=-1;
    UINT dim=0;
    int i;
    puts("\nvector");
    if(FAILED(ask(create(Manager2,m)))||FAILED(ask(create(TransitionLibrary2,l)))||
       FAILED(ask(call(m,CreateAnimationVectorVariable,x,3,&v)))) goto done;
    ask(call(v,SetVariableChangeHandler,&vh2,TRUE));
    ask(call(v,GetDimension,&dim)); printf("dim=%u\n",dim);
    ask(call(v,GetVectorValue,a,2)); ask(call(v,GetValue,a));
    if(FAILED(ask(call(l,CreateLinearVectorTransition,2,y,3,&t)))||
       FAILED(ask(call(m,CreateStoryboard,&b)))) goto done;
    ask(call(m,SetAnimationMode,UI_ANIMATION_MODE_ENABLED));
    ask(call(b,AddTransition,v,t)); ask(call(b,Schedule,0,NULL));
    for(i=0;i<=10;i++)
    {
        next=-99;
        ask(call(m,Update,i*.25,NULL)); ask(call(m,EstimateNextEventTime,&next));
        ask(call(v,GetVectorValue,a,3)); ask(call(v,GetFinalVectorValue,z,3));
        printf("vector %d %g %g %g end=%g %g %g next=%g\n",i,a[0],a[1],a[2],z[0],z[1],z[2],next);
    }
    drop(t); t=NULL;
    if(SUCCEEDED(ask(call(l,CreateLinearVectorTransitionFromSpeed,2,x,3,&t))))
    {
        ask(call(t,SetInitialVectorValue,y,3));
        next=-99; ask(call(t,GetDuration,&next)); printf("speed before=%g\n",next);
        ask(call(m,ScheduleTransition,v,t,2.5));
        for(i=0;i<9;i++)
        {
            ask(call(m,Update,2.5+i,NULL));
            ask(call(v,GetVectorValue,a,3));
            printf("speed %d %g %g %g\n",i,a[0],a[1],a[2]);
        }
        next=-99; ask(call(t,GetDuration,&next)); printf("speed after=%g\n",next);
    }
done:
    if(m) ask(call(m,Shutdown));
    drop(t); drop(b); drop(v); drop(l); drop(m);
    printf("held=%ld\n",held);
}
static int pre,post;
static HRESULT WINAPI before(IUIAnimationTimerEventHandler *p) { ++pre; puts("!pre"); return S_OK; }
static HRESULT WINAPI after(IUIAnimationTimerEventHandler *p) { ++post; puts("!post"); return S_OK; }
static HRESULT WINAPI slow(IUIAnimationTimerEventHandler *p,UINT32 fps)
{ printf("!slow %u\n",fps); return S_OK; }
object(th,IUIAnimationTimerEventHandler,before,after,slow);

// 计时器单测只泵消息，不建窗口。用超时兜底，不把实际帧数当成固定答案。
static void timer_test(Library *l)
{
    IUIAnimationTimer *timer=NULL;
    IUIAnimationTimerUpdateHandler *u=NULL;
    Manager *m=NULL; Trans *t=NULL; Var *v=NULL;
    double now=0,x=0;
    MSG msg;
    DWORD start;
    puts("\ntimer");
    if(FAILED(ask(create(Timer,timer)))||FAILED(ask(create(Manager,m)))||
       FAILED(ask(call(m,QueryInterface,&IID_IUIAnimationTimerUpdateHandler,(void **)&u)))) goto done;
    ask(call(timer,IsEnabled)); ask(call(timer,SetFrameRateThreshold,20));
    ask(call(timer,Enable)); ask(call(timer,Enable)); ask(call(timer,IsEnabled));
    ask(call(timer,Disable)); ask(call(timer,Disable));
    ask(call(timer,SetTimerEventHandler,&th));
    ask(call(timer,SetTimerUpdateHandler,u,UI_ANIMATION_IDLE_BEHAVIOR_DISABLE));
    ask(call(m,SetAnimationMode,UI_ANIMATION_MODE_ENABLED));
    if(FAILED(ask(call(m,CreateAnimationVariable,0,&v)))||
       FAILED(ask(call(l,CreateLinearTransition,.12,1,&t)))) goto done;
    ask(call(timer,GetTime,&now));
    printf("clock finite=%d\n",!!isfinite(now));
    ask(call(m,ScheduleTransition,v,t,now));
    ask(call(timer,IsEnabled)); ask(call(timer,Enable));
    start=GetTickCount();
    while(GetTickCount()-start<400)
    {
        if(PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) DispatchMessageW(&msg);
        else Sleep(1);
    }
    ask(call(v,GetValue,&x));
    printf("timer x=%g pre=%d post=%d\n",x,pre,post);
    ask(call(timer,IsEnabled)); ask(call(timer,Disable));
    ask(call(timer,SetTimerUpdateHandler,NULL,UI_ANIMATION_IDLE_BEHAVIOR_DISABLE));
done:
    if(m) ask(call(m,Shutdown));
    drop(u); drop(t); drop(v); drop(m); drop(timer);
    printf("held=%ld\n",held);
}
static UINT seed=0x27182818;
static UINT draw(void) { seed=1664525u*seed+1013904223u; return seed>>8; }
static int random_test(Library *l)
{
    Manager *m=NULL;
    int n,j,errors=0,refs=0;
    double now=0;
    if(FAILED(ask(create(Manager,m)))) return 1;
    call(m,SetAnimationMode,UI_ANIMATION_MODE_ENABLED);
    for(n=0;n<4096;n++)
    {
        Var *v=NULL; Board *b=NULL; Trans *t=NULL;
        int count=1+draw()%6;
        double x;
        Key end;
        HRESULT hr=call(m,CreateAnimationVariable,0,&v);
        if(FAILED(hr)||FAILED(call(m,CreateStoryboard,&b))) { errors++; goto clean; }
        call(v,SetLowerBound,-5); call(v,SetUpperBound,5);
        call(v,SetVariableChangeHandler,&vh);
        for(j=0;j<count;j++)
        {
            double to=(int)(draw()%51)-25,d=(1+draw()%16)/16.;
            switch(draw()%5)
            {
            case 0: hr=call(l,CreateCubicTransition,d,to,3,&t); break;
            case 1: hr=call(l,CreateLinearTransition,d,to,&t); break;
            case 2: hr=call(l,CreateConstantTransition,d,&t); break;
            case 3: hr=call(l,CreateDiscreteTransition,d/2,to,d/2,&t); break;
            default: hr=call(l,CreateAccelerateDecelerateTransition,d,to,.25,.5,&t);
            }
            if(FAILED(hr)||FAILED(call(b,AddTransition,v,t))) { errors++; goto clean; }
            if(j==count-1 && draw()%3==0 && SUCCEEDED(call(b,AddKeyframeAfterTransition,t,&end)))
                if(FAILED(call(b,RepeatBetweenKeyframes,START,end,2))) errors++;
            drop(t); t=NULL;
        }
        if(FAILED(call(b,Schedule,now,NULL))) errors++;
        for(j=0;j<20;j++)
        {
            now+=.125;
            if(j==4 && draw()%4==0) call(b,Finish,.5);
            if(j==8 && draw()%4==0) call(b,Abandon);
            if(FAILED(call(m,Update,now,NULL))||FAILED(call(v,GetValue,&x))||!isfinite(x)||fabs(x)>5) errors++;
        }
        now+=30;
        if(FAILED(call(m,Update,now,NULL))||FAILED(call(v,GetValue,&x))||!isfinite(x)||fabs(x)>5) errors++;
clean:
        drop(t); drop(b); drop(v);
        if(held) refs++;
    }
    call(m,Shutdown); drop(m);
    printf("seed=27182818 boards=%d errors=%d retained=%d held=%ld\n",n,errors,refs,held);
    return errors||refs||held;
}
int main(int argc,char **argv)
{
    Library *l=NULL;
    int i,rc=0;
    setvbuf(stdout,NULL,_IONBF,0);
    if(FAILED(ask(CoInitialize(NULL)))) return 1;
    if(FAILED(ask(create(TransitionLibrary,l)))) rc=1;
    else if(argc>1 && !strcmp(argv[1],"random")) rc=random_test(l);
    else
    {
        Manager *m=NULL; Board *b=NULL; UI_ANIMATION_STORYBOARD_STATUS status=99;
        if(SUCCEEDED(ask(create(Manager,m))) && SUCCEEDED(ask(call(m,CreateStoryboard,&b))))
        {
            ask(call(b,GetStatus,&status));
            printf("initial=%d\n",status);
        }
        drop(b); drop(m);
        for(i=0;i<20;i++) curve(l,i);
        for(i=0;i<14;i++) scenario(l,i);
        holding(l,0); holding(l,1); vector(); timer_test(l);
    }
    drop(l); CoUninitialize();
    return rc;
}
