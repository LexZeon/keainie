/* SPDX-License-Identifier: MIT
 * 微软 Window Features、Keyboard Input Overview、Painting and Drawing、Timers、
 * About Messages and Message Queues 和各调用的同名文档。焦点按输入队列算。
 * 只在隔离测试桌面用。stressui 种子 线程数 步数 [保留的步号，逗号隔开]。
 * 每条线程一棵自己的窗口树，同步起步，操作不碰别人的树。调度次序由系统定。
 * --observe 在已有双屏的 Windows 测试桌面单问换父，不要求屏幕尺寸和排列。
 * 两种位数的编译、超时和资源核对见 stressui.py。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <imm.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { KIDS=4, LANES=4, PING=WM_APP+1, SELF=WM_APP+2, ALERT=WM_APP+3 };
typedef struct {
    int index, step, posted, timer, menu, made, gone, helpers;
    uint32_t state;
    HANDLE start, done, thread;
    HWND top[2], kid[KIDS], focus, destroy_in_call;
    int parent[KIDS];
    const char *op;
} Lane;
static const WCHAR name[]=L"StressUI";
static unsigned seed;
static HINSTANCE module;

static void fail(Lane *t, int line, const char *what)
{
    printf("FAIL seed=%u lane=%d step=%d op=%s line=%d error=%lu %s\n",
           seed,t->index,t->step,t->op,line,GetLastError(),what);
    ExitProcess(1);
}
#define CHECK(x) do { if (!(x)) fail(t,__LINE__,#x); } while (0)

/* WM_NCCREATE 和 WM_NCDESTROY 是一扇窗口的两头。用消息维护第二份焦点记录。
 * WM_DPICHANGED 的建议矩形只在回调里用。 */
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM a, LPARAM b)
{
    Lane *t=(Lane *)GetWindowLongPtrW(h,GWLP_USERDATA);
    if (m==WM_NCCREATE) {
        t=((CREATESTRUCTW *)b)->lpCreateParams;
        SetWindowLongPtrW(h,GWLP_USERDATA,(LONG_PTR)t);
        ++t->made;
    }
    if (!t) return DefWindowProcW(h,m,a,b);
    if (t->index<0 && (m==WM_DPICHANGED_BEFOREPARENT || m==WM_DPICHANGED_AFTERPARENT))
        printf("child message=%x dpi=%u\n",m,GetDpiForWindow(h));
    switch (m) {
    case WM_NCDESTROY:
        if (t->focus==h) t->focus=NULL;
        ++t->gone;
        break;
    case WM_KILLFOCUS: t->focus=NULL; break;
    case WM_SETFOCUS: CHECK(!t->focus || t->focus==h); t->focus=h; break;
    case WM_DPICHANGED: {
        RECT *r=(RECT *)b;
        CHECK(SetWindowPos(h,NULL,r->left,r->top,r->right-r->left,r->bottom-r->top,
                           SWP_NOACTIVATE|SWP_NOZORDER));
        return 0;
    }
    case WM_PAINT: {
        PAINTSTRUCT p;
        HDC dc=BeginPaint(h,&p);
        RECT r;
        CHECK(dc && GetClientRect(h,&r));
        if (t->index<0 && h==t->kid[2])
            printf("paint=%ld,%ld,%ld,%ld\n",p.rcPaint.left,p.rcPaint.top,p.rcPaint.right,p.rcPaint.bottom);
        else CHECK(IsRectEmpty(&p.rcPaint) || (p.rcPaint.left>=0 && p.rcPaint.top>=0 &&
                   p.rcPaint.right<=r.right && p.rcPaint.bottom<=r.bottom));
        PatBlt(dc,0,0,8,8,BLACKNESS);
        CHECK(EndPaint(h,&p));
        return 0;
    }
    case WM_INITMENUPOPUP: ++t->menu; break;
    case PING: return a+17;
    case ALERT: ++t->posted; return 0;
    case SELF: return DestroyWindow(h);
    case WM_WINDOWPOSCHANGING:
    case WM_STYLECHANGING:
        if (t->destroy_in_call==h) {
            t->destroy_in_call=NULL;
            CHECK(DestroyWindow(h));
            return 0;
        }
        break;
    case WM_TIMER:
        CHECK(KillTimer(h,a));
        ++t->timer;
        return 0;
    }
    return DefWindowProcW(h,m,a,b);
}

static INT_PTR CALLBACK dialog(HWND h, UINT m, WPARAM a, LPARAM b)
{
    (void)h; (void)a; (void)b;
    return m==WM_INITDIALOG;
}

static void pump(Lane *t)
{
    MSG m;
    for (int i=0; i<128; ++i) {
        if (!PeekMessageW(&m,NULL,0,0,PM_REMOVE)) return;
        DispatchMessageW(&m);
    }
    CHECK(0 && "queue");
}

/* 只给这条线程自己的弹出菜单投 Escape。Windows 的窗口题 w_ended.h 也由
 * 消息循环里关菜单。WM_INITMENUPOPUP 必须实际送过，取消时的零返回值不能证明弹过。 */
static void popup(Lane *t, HWND h)
{
    HMENU menu=CreatePopupMenu();
    int before=t->menu;
    CHECK(menu && AppendMenuW(menu,MF_STRING,1,L"Item"));
    CHECK(PostMessageW(h,WM_KEYDOWN,VK_ESCAPE,1));
    TrackPopupMenu(menu,TPM_RETURNCMD,100,100,0,h,NULL);
    CHECK(t->menu>before);
    CHECK(DestroyMenu(menu) && !IsMenu(menu));
}

static void box(Lane *t, HWND h)
{
    /* DLGTEMPLATE 后面跟三个空串，开无模式对话框，不等用户输入。 */
    union { DWORD align; struct { DLGTEMPLATE d; WORD empty[3]; } data; } form;
    memset(&form,0,sizeof form);
    form.data.d.style=WS_POPUP;
    form.data.d.cx=48;
    form.data.d.cy=24;
    HWND w=CreateDialogIndirectParamW(module,&form.data.d,h,dialog,0);
    if (!w) printf("dialog failed err=%lu size=%zu owner=%p\n",GetLastError(),sizeof(DLGTEMPLATE),(void *)h);
    CHECK(w && IsWindow(w));
    CHECK(DestroyWindow(w) && !IsWindow(w));
}

static HWND make(Lane *t, HWND parent, int x)
{
    HWND w=CreateWindowExW(0,name,L"",parent?WS_CHILD:WS_POPUP,x,20,128,96,
                           parent,NULL,module,t);
    CHECK(w);
    ShowWindow(w,SW_SHOWNOACTIVATE);
    return w;
}

static void child(Lane *t, int k, int side)
{
    t->parent[k]=side;
    t->kid[k]=make(t,t->top[side],k*12);
}

static void drop(Lane *t, int k, int self)
{
    HWND w=t->kid[k];
    CHECK(self ? SendMessageW(w,SELF,0,0) : DestroyWindow(w));
    CHECK(!IsWindow(w));
    t->kid[k]=NULL;
}

static void close_tree(Lane *t, int side)
{
    HWND w=t->top[side];
    CHECK(DestroyWindow(w) && !IsWindow(w));
    t->top[side]=NULL;
    for (int k=0; k<KIDS; ++k) {
        if (t->kid[k] && t->parent[k]==side) {
            CHECK(!IsWindow(t->kid[k]));
            t->kid[k]=NULL;
        }
    }
}

/* GetUpdateRect 在客户坐标给外包矩形。查完调用 UpdateWindow，
 * 由 BeginPaint/EndPaint 消掉它，不能把一开始就空当作画过。 */
static void verify(Lane *t, HWND w, HWND parent)
{
    RECT u,r;
    CHECK(IsWindow(w) && GetWindowThreadProcessId(w,NULL)==GetCurrentThreadId());
    CHECK(GetParent(w)==parent);
    if (parent) CHECK(IsChild(parent,w) && GetAncestor(w,GA_ROOT)==parent);
    CHECK(GetClientRect(w,&r));
    if (GetUpdateRect(w,&u,FALSE)) {
        /* 真机 Window/sk_border_only：只欠边框的可能答有，但客户区矩形为空。 */
        if (u.left<0 || u.top<0 || u.right>r.right || u.bottom>r.bottom) {
            printf("dpi=%u parent=%u\n",GetDpiForWindow(w),GetDpiForWindow(parent));
            printf("update=%ld,%ld,%ld,%ld client=%ld,%ld\n",u.left,u.top,u.right,u.bottom,r.right,r.bottom);
            CHECK(0 && "update");
        }
        HRGN region=CreateRectRgn(0,0,0,0);
        RECT bounds;
        CHECK(region && GetUpdateRgn(w,region,FALSE)!=ERROR);
        CHECK(GetRgnBox(region,&bounds)!=ERROR);
        CHECK(IsRectEmpty(&bounds) || (bounds.left>=u.left && bounds.top>=u.top &&
              bounds.right<=u.right && bounds.bottom<=u.bottom));
        CHECK(DeleteObject(region));
        CHECK(UpdateWindow(w));
        CHECK(!GetUpdateRect(w,&u,FALSE));
    }
}

/* EnumThreadWindows 包括隐藏的顶层窗口。输入法可以另建辅助窗，
 * 和自己类的窗口分开数，最后和底座窗口表对照。 */
static BOOL CALLBACK count_helper(HWND h, LPARAM param)
{
    Lane *t=(Lane *)param;
    if (h!=t->top[0] && h!=t->top[1]) {
        WCHAR cls[64];
        CHECK(GetClassNameW(h,cls,64) && lstrcmpW(cls,name) && !IsWindowVisible(h));
        ++t->helpers;
    }
    return TRUE;
}

static void verify_tree(Lane *t)
{
    int live=0;
    for (int i=0; i<2; ++i) if (t->top[i]) {
        verify(t,t->top[i],NULL);
        ++live;
    }
    for (int k=0; k<KIDS; ++k) if (t->kid[k]) {
        verify(t,t->kid[k],t->top[t->parent[k]]);
        ++live;
    }
    CHECK(t->made-t->gone==live);
    t->helpers=0;
    EnumThreadWindows(GetCurrentThreadId(),count_helper,(LPARAM)t);
    GUITHREADINFO g={.cbSize=sizeof g};
    CHECK(GetGUIThreadInfo(GetCurrentThreadId(),&g));
    if (g.hwndFocus!=GetFocus() || g.hwndFocus!=t->focus)
        printf("focus lane=%d info=%p current=%p msg=%p live=%d\n",
               t->index,(void *)g.hwndFocus,(void *)GetFocus(),(void *)t->focus,IsWindow(t->focus));
    CHECK(g.hwndFocus==GetFocus() && g.hwndFocus==t->focus);
    CHECK(!g.hwndFocus || (IsWindow(g.hwndFocus) &&
          GetWindowThreadProcessId(g.hwndFocus,NULL)==GetCurrentThreadId()));
}

/* 真机 Window/as_imc 和 ime 的 off、restore。只切本线程窗口的输入上下文，不动系统输入源。 */
static void ime(Lane *t, HWND w)
{
    HIMC old=ImmGetContext(w);
    CHECK(old && ImmReleaseContext(w,old));
    HIMC other=ImmCreateContext();
    CHECK(other && other!=old && ImmAssociateContext(w,other)==old);
    CHECK(ImmGetContext(w)==other && ImmReleaseContext(w,other));
    CHECK(ImmAssociateContextEx(w,NULL,0) && !ImmGetContext(w));
    CHECK(ImmAssociateContextEx(w,NULL,IACE_DEFAULT));
    HIMC again=ImmGetContext(w);
    CHECK(again==old && ImmReleaseContext(w,again));
    CHECK(ImmDestroyContext(other));
}

static void scale(Lane *t, HWND w)
{
    /* multi.c 的 1,2 布局。两块屏都是替身，左边 96，右边 192。 */
    int right=GetDpiForWindow(w)==96;
    CHECK(SetWindowPos(w,NULL,right?1150:80,40,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE));
    CHECK(GetDpiForWindow(w)==(right?192u:96u));
}

static const char *const ops[]={"create","destroy","parent","move","style","menu","dialog",
    "timer","send","self","ime","dpi","focus","paint","post","tree","dc"};
#define NOPS (sizeof ops/sizeof ops[0])

static void act(Lane *t, unsigned op, unsigned v)
{
    int k=v%KIDS, side=(v>>4)&1;
    HWND root=t->top[side];
    t->op=ops[op];
    if (!t->kid[k]) child(t,k,side);
    HWND w=t->kid[k];
    switch (op) {
    case 0: drop(t,k,0); child(t,k,side); break;
    case 1: drop(t,k,0); break;
    case 2: {
        int old=t->parent[k];
        CHECK(SetParent(w,t->top[!old])==t->top[old]);
        t->parent[k]=!old;
        break;
    }
    case 3: CHECK(MoveWindow(w,(v>>6)%50,(v>>9)%40,24+(v>>12)%64,24+(v>>16)%48,FALSE)); break;
    case 4: {
        LONG style=GetWindowLongW(w,GWL_STYLE);
        CHECK(SetWindowLongW(w,GWL_STYLE,style^WS_BORDER)==style);
        CHECK(SetWindowPos(w,NULL,0,0,0,0,SWP_FRAMECHANGED|SWP_NOMOVE|SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE));
        CHECK((GetWindowLongW(w,GWL_STYLE)^style)&WS_BORDER);
        break;
    }
    case 5: popup(t,root); break;
    case 6: box(t,root); break;
    case 7: {
        int before=t->timer;
        CHECK(SetTimer(w,33,10,NULL));
        DWORD start=GetTickCount();
        while (before==t->timer && GetTickCount()-start<1000) {
            MsgWaitForMultipleObjects(0,NULL,FALSE,20,QS_ALLINPUT);
            pump(t);
        }
        CHECK(t->timer==before+1);
        break;
    }
    case 8: CHECK(SendMessageW(w,PING,k,0)==k+17); break;
    case 9:
        /* DestroyWindow 成功后只查句柄失效，不猜外层改位置或样式的返回值。 */
        if (v&8) drop(t,k,1);
        else {
            t->destroy_in_call=w;
            if (v&4) {
                t->op="self-move";
                SetWindowPos(w,NULL,12,8,60,42,SWP_NOACTIVATE|SWP_NOZORDER);
            } else {
                t->op="self-style";
                SetWindowLongW(w,GWL_STYLE,GetWindowLongW(w,GWL_STYLE)^WS_BORDER);
            }
            CHECK(!t->destroy_in_call && !IsWindow(w));
            t->kid[k]=NULL;
        }
        break;
    case 10: ime(t,w); break;
    case 11: scale(t,root); break;
    case 12: SetFocus(w); CHECK(GetFocus()==w); break;
    case 13: {
        RECT r={-4,-8,19,22}, u;
        CHECK(InvalidateRect(w,&r,FALSE));
        CHECK(GetUpdateRect(w,&u,FALSE));
        break;
    }
    case 14: {
        int before=t->posted;
        CHECK(PostMessageW(w,ALERT,0,0));
        pump(t);
        CHECK(t->posted==before+1);
        break;
    }
    case 15: close_tree(t,side); t->top[side]=make(t,NULL,60+side*150); break;
    case 16: {
        HDC dc=GetDC(w);
        CHECK(dc && WindowFromDC(dc)==w);
        PatBlt(dc,0,0,5,5,WHITENESS);
        CHECK(ReleaseDC(w,dc));
        break;
    }
    }
}

enum { WARM=-3, OPEN=-2, CLOSE=-1 };
static unsigned char keep[513];

/* xorshift32 固定宽度。删步只跳过动作，后续的操作数和线程分配不漂移。 */
static DWORD WINAPI run(void *p)
{
    Lane *t=p;
    for (;;) {
        CHECK(WaitForSingleObject(t->start,20000)==WAIT_OBJECT_0);
        if (t->step==WARM || t->step==OPEN) {
            t->top[0]=make(t,NULL,60);
            t->top[1]=make(t,NULL,210);
            child(t,0,0);
            child(t,1,1);
        }
        if (t->step==WARM) {
            /* 首次用菜单、字体、对话框、输入上下文和两种倍数的缓存不算每步开销。 */
            box(t,t->top[1]);
            popup(t,t->top[0]);
            SetFocus(t->kid[0]);
            CHECK(GetFocus()==t->kid[0]);
            ime(t,t->kid[0]);
            scale(t,t->top[0]);
            scale(t,t->top[0]);
        }
        if (t->step==WARM || t->step==CLOSE) {
            close_tree(t,0);
            close_tree(t,1);
        }
        if (t->step>0) {
            uint32_t x=t->state;
            x^=x<<13; x^=x>>17; x^=x<<5;
            t->state=x;
            if (keep[t->step]) act(t,x%NOPS,x>>5);
        }
        verify_tree(t);
        pump(t);
        verify_tree(t);
        int closing=t->step==CLOSE;
        CHECK(SetEvent(t->done));
        if (closing) return 0;
    }
}

/* 微软 SetParent、WM_DPICHANGED_BEFOREPARENT、WM_DPICHANGED_AFTERPARENT。
 * 只记录，尚不假设换父时会收到和顶层跨屏时一样的消息或采纳相同的大小。 */
static BOOL CALLBACK another(HMONITOR monitor, HDC dc, RECT *r, LPARAM param)
{
    (void)dc;
    if (monitor!=MonitorFromPoint((POINT){0,0},MONITOR_DEFAULTTOPRIMARY)) {
        *(RECT *)param=*r;
        return FALSE;
    }
    return TRUE;
}

static int observe(Lane *t)
{
    RECT other={0};
    EnumDisplayMonitors(NULL,NULL,another,(LPARAM)&other);
    if (IsRectEmpty(&other)) { puts("skip: second monitor required"); return 2; }
    for (int i=0; i<2; ++i) t->top[i]=make(t,NULL,60+150*i);
    child(t,2,0);
    HWND h=t->kid[2];
    CHECK(SetWindowPos(t->top[0],NULL,other.left+50,other.top+50,0,0,
                       SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE));
    for (int i=0; i<3; ++i) {
        if (i) {
            SetLastError(0);
            HWND previous=SetParent(h,t->top[i%2]);
            printf("parent=%d error=%lu\n",previous==t->top[1-i%2],GetLastError());
        }
        RECT r={0},u={0},w={0};
        GetClientRect(h,&r);
        GetWindowRect(h,&w);
        GetUpdateRect(h,&u,FALSE);
        printf("pass=%d dpi=%u/%u client=%ld,%ld window=%ld,%ld update=%ld,%ld,%ld,%ld\n",
               i,GetDpiForWindow(h),GetDpiForWindow(GetParent(h)),r.right,r.bottom,
               w.right-w.left,w.bottom-w.top,u.left,u.top,u.right,u.bottom);
        pump(t);
    }
    DestroyWindow(t->top[0]);
    DestroyWindow(t->top[1]);
    return 0;
}

int main(int argc, char **argv)
{
    setvbuf(stdout,NULL,_IONBF,0);
    Lane lanes[LANES]={0}, main_lane={.index=-1,.op="main"};
    Lane *t=&main_lane;
    module=GetModuleHandleW(NULL);
    CHECK(SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2));
    WNDCLASSW cls={.lpfnWndProc=proc,.hInstance=module,.lpszClassName=name};
    CHECK(RegisterClassW(&cls));
    if (argc==2 && !strcmp(argv[1],"--observe")) return observe(t);
    if (argc<4 || argc>5) return 2;
    seed=strtoul(argv[1],NULL,10);
    unsigned n=strtoul(argv[2],NULL,10);
    unsigned steps=strtoul(argv[3],NULL,10);
    if (!seed || n<1 || n>LANES || !steps || steps>=sizeof keep) return 2;
    if (argc==4) memset(keep,1,sizeof keep);
    else for (char *s=strtok(argv[4],","); s; s=strtok(NULL,",")) {
        unsigned i=strtoul(s,NULL,10);
        if (!i || i>steps) return 2;
        keep[i]=1;
    }
    HANDLE done[LANES];
    for (unsigned i=0; i<n; ++i) {
        Lane *w=&lanes[i];
        w->index=i;
        w->state=seed+0x9e3779b9u*(i+1);
        if (!w->state) w->state=1;
        w->op="setup";
        w->start=CreateEventW(NULL,FALSE,FALSE,NULL);
        w->done=done[i]=CreateEventW(NULL,FALSE,FALSE,NULL);
        CHECK(w->start && w->done);
        w->thread=CreateThread(NULL,0,run,w,0,NULL);
        CHECK(w->thread);
    }
    for (int i=WARM; i<=(int)steps; ++i) {
        if (i==CLOSE || i==0) continue;
        t->step=i;
        printf("round %d\n",i);
        for (unsigned j=0; j<n; ++j) {
            lanes[j].op=i==WARM?"warm":i==OPEN?"open":"skip";
            lanes[j].step=i;
            CHECK(SetEvent(lanes[j].start));
            /* 首次聚焦切输入上下文会另建隐藏窗。各线程先后预热，以后每一步同时放行。 */
            if (i==WARM) CHECK(WaitForSingleObject(done[j],10000)==WAIT_OBJECT_0);
        }
        if (i!=WARM) CHECK(WaitForMultipleObjects(n,done,TRUE,10000)==WAIT_OBJECT_0);
        DWORD handles;
        CHECK(GetProcessHandleCount(GetCurrentProcess(),&handles));
        int live=0;
        for (unsigned j=0; j<n; ++j) live+=lanes[j].made-lanes[j].gone+lanes[j].helpers;
        /* FindWindowEx(HWND_MESSAGE) 另数仅收消息的窗口。线程都停好才看。 */
        HWND msg=NULL;
        t->helpers=0;
        while ((msg=FindWindowExW(HWND_MESSAGE,msg,NULL,NULL))) {
            DWORD pid=0;
            GetWindowThreadProcessId(msg,&pid);
            if (pid==GetCurrentProcessId()) count_helper(msg,(LPARAM)t);
            CHECK(t->helpers<64);
        }
        printf("check %lu %d",handles,live+t->helpers);
        for (unsigned j=0; j<n; ++j) printf(" %s",lanes[j].op);
        puts("");
    }
    for (unsigned j=0; j<n; ++j) {
        lanes[j].op="close";
        lanes[j].step=CLOSE;
        CHECK(SetEvent(lanes[j].start));
    }
    for (unsigned j=0; j<n; ++j) {
        CHECK(WaitForSingleObject(lanes[j].thread,10000)==WAIT_OBJECT_0);
        CHECK(CloseHandle(lanes[j].thread) && CloseHandle(lanes[j].start) && CloseHandle(done[j]));
    }
    DWORD handles;
    CHECK(GetProcessHandleCount(GetCurrentProcess(),&handles));
    CHECK(UnregisterClassW(name,module));
    printf("ok %u %u %u %lu\n",seed,n,steps,handles);
    return 0;
}
