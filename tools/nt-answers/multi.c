/* SPDX-License-Identifier: MIT
 * 微软 MonitorFromPoint/Rect/Window、EnumDisplayMonitors、WM_DISPLAYCHANGE、
 * WM_DPICHANGED、MINMAXINFO、TrackPopupMenuEx 和 GetMenuItemRect。
 * 默认只枚举。--observe 在 Windows 测试桌面记录窗口、菜单和随后 30 秒的通知。
 * --stage 由 tools/dpi-probe/multi.py 接手。程序不改显示配置，不请求休眠。链接 -luser32 -lgdi32。
 * --dc 在接缝上开小窗，查带 DC 的枚举后退出。
 * --nested 在询问尺寸或通知子窗时再挪隐藏窗口。
 * --pos 在左右相接的屏上挪隐藏窗口，记录窗口过程改位置后的落点。
 * --iconic 在隔离测试桌面上最大化、跨屏、最小化，查选屏和还原。加 check 核对底座。
 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

static HMONITOR ids[16];
static RECT screens[16], work[16];
static int count, primary, errors, changes, powers, offers, menus;
static HWND top, child;
static HMENU menu;
static POINT anchor;
static const RECT *zoom_target;
static int custom, scripted, clips, wake_width;
static int refuse_open;

#define CHECK(test) do { if (!(test)) { printf("FAIL %d %s\n", __LINE__, #test); errors++; } } while (0)
#define XY(r) (r).left,(r).top,(r).right,(r).bottom

static BOOL CALLBACK collect(HMONITOR id, HDC dc, RECT *r, LPARAM data)
{
    MONITORINFOEXA info = {.cbSize=sizeof info};
    POINT a = {r->left,r->top}, b = {r->right-1,r->bottom-1};
    CHECK(!dc && GetMonitorInfoA(id,(MONITORINFO *)&info));
    CHECK(EqualRect(&info.rcMonitor,r));
    CHECK(MonitorFromPoint(a,0)==id && MonitorFromPoint(b,0)==id && MonitorFromRect(r,0)==id);
    if (info.dwFlags & MONITORINFOF_PRIMARY) primary=count;
    printf("enum %d %s primary=%lu rect=%ld,%ld,%ld,%ld\n",count,info.szDevice,info.dwFlags,XY(*r));
    ids[count]=id;
    screens[count]=*r;
    work[count++]=info.rcWork;
    (void)data;
    return count < 16;
}

static BOOL CALLBACK clipped(HMONITOR id, HDC dc, RECT *r, LPARAM data)
{
    RECT *clip=(RECT *)data, intersection;
    int i;
    for (i=0;i<count && ids[i]!=id;i++) {}
    CHECK(!dc && i<count && IntersectRect(&intersection,clip,&screens[i]) && EqualRect(&intersection,r));
    if (scripted && !clips) CHECK(i==primary);
    ++clips;
    printf("clip %d\n",i);
    return TRUE;
}

static void enumerate(void)
{
    count=0;
    primary=-1;
    EnumDisplayMonitors(NULL,NULL,collect,0);
    CHECK(primary>=0 && count==GetSystemMetrics(SM_CMONITORS));
    if (primary<0) return;
    if (scripted) CHECK(primary==0);
    RECT p=screens[primary];
    POINT outside={GetSystemMetrics(SM_XVIRTUALSCREEN)-100,GetSystemMetrics(SM_YVIRTUALSCREEN)-100};
    CHECK(!MonitorFromPoint(outside,0) && MonitorFromPoint(outside,1)==ids[primary]);
    if (scripted) {
        /* MonitorFromRect / Point：在最右屏往外一点，三种回退不能混用。 */
        int right=0;
        for (int i=1;i<count;i++) if (screens[i].right>screens[right].right) right=i;
        LONG x=screens[right].right+12, y=screens[right].top+80;
        RECT beyond={x,y,x+4,y+4};
        CHECK(MonitorFromPoint((POINT){x,y},MONITOR_DEFAULTTONEAREST)==ids[right]);
        CHECK(!MonitorFromRect(&beyond,0) && MonitorFromRect(&beyond,1)==ids[primary]);
        CHECK(MonitorFromRect(&beyond,MONITOR_DEFAULTTONEAREST)==ids[right]);
    }
    for (int i=0;i<count;i++) {
        RECT q=screens[i], r;
        if (i==primary) continue;
        LONG y=max(p.top,q.top), x=max(p.left,q.left);
        if ((p.right==q.left || p.left==q.right) && y<min(p.bottom,q.bottom)) {
            LONG edge=p.right==q.left ? p.right : p.left;
            r=(RECT){edge-5,y,edge+5,y+1};
        } else if ((p.bottom==q.top || p.top==q.bottom) && x<min(p.right,q.right)) {
            LONG edge=p.bottom==q.top ? p.bottom : p.top;
            r=(RECT){x,edge-5,x+1,edge+5};
        } else continue;
        printf("tie %d primary=%d\n",i,MonitorFromRect(&r,0)==ids[primary]);
        clips=0;
        CHECK(EnumDisplayMonitors(NULL,&r,clipped,(LPARAM)&r));
        CHECK(clips==2);
        if (q.left==p.right) r.right++;
        else if (q.right==p.left) r.left--;
        else if (q.top==p.bottom) r.bottom++;
        else r.top--;
        CHECK(MonitorFromRect(&r,0)==ids[i]);
    }
}

/* 微软 EnumDisplayMonitors、MonitorEnumProc，真机 Window/dm_enum_window_dc_clip。
 * 回调矩形在传入 DC 的坐标里。回调 DC 的裁剪框另查，真机只记录，不推定顺序。 */
struct pieces {
    HDC source;
    RECT clip;
    POINT origin;
    unsigned seen;
    int stop;
    LONG shift;
};

static BOOL CALLBACK piece(HMONITOR id, HDC dc, RECT *r, LPARAM data)
{
    struct pieces *s=(struct pieces *)data;
    RECT part, box={0};
    int i;
    for (i=0;i<count && ids[i]!=id;i++) {}
    if (i==count || !dc) {
        CHECK(i<count && dc);
        return FALSE;
    }
    CHECK(dc!=s->source && !(s->seen & (1u<<i)));
    s->seen|=1u<<i;
    part=screens[i];
    OffsetRect(&part,-s->origin.x,-s->origin.y);
    CHECK(IntersectRect(&part,&part,&s->clip));
    int kind=GetClipBox(dc,&box);
    printf("%s %d stop=%d rect=%ld,%ld,%ld,%ld box=%ld,%ld,%ld,%ld kind=%d\n",
           s->shift?"shift":"dc",i,s->stop,XY(*r),XY(box),kind);
    if (scripted) {
        CHECK(kind==SIMPLEREGION && EqualRect(&part,&box));
        /* 微软 PtVisible：两角能画，紧挨着的外面四个点都不能画。 */
        CHECK(PtVisible(dc,part.left,part.top) && PtVisible(dc,part.right-1,part.bottom-1));
        CHECK(!PtVisible(dc,part.left-1,part.top) && !PtVisible(dc,part.right,part.top));
        CHECK(!PtVisible(dc,part.left,part.top-1) && !PtVisible(dc,part.left,part.bottom));
    }
    OffsetRect(&part,-s->shift,-s->shift);
    if (scripted || !s->shift) CHECK(EqualRect(&part,r));
    return !s->stop;
}

static void seam_dc(int i, LONG x, LONG y)
{
    HWND w=CreateWindowExW(WS_EX_NOACTIVATE,L"STATIC",L"",WS_POPUP|WS_VISIBLE,
                          x,y,80,80,NULL,NULL,GetModuleHandleW(NULL),NULL);
    if (!w) { CHECK(w); return; }
    struct pieces s={.source=GetDC(w),.clip={9,7,75,73},.stop=1};
    RECT limit={9,3,78,73}, box={0}, empty={0,0,6,6};
    BOOL ready=s.source && ClientToScreen(w,&s.origin);
    CHECK(ready);
    if (ready) {
        /* 真机 Window/clip_intersect：交成矩形也答 3，GetClipBox 才答 2。 */
        CHECK(IntersectClipRect(s.source,6,7,75,76)==COMPLEXREGION);
        CHECK(!EnumDisplayMonitors(s.source,&limit,piece,(LPARAM)&s));
        CHECK(s.seen && !(s.seen & (s.seen-1)));
        s.stop=0;
        s.seen=0;
        CHECK(EnumDisplayMonitors(s.source,&empty,piece,(LPARAM)&s) && !s.seen);
        CHECK(EnumDisplayMonitors(s.source,&limit,piece,(LPARAM)&s));
        CHECK(s.seen==((1u<<primary)|(1u<<i)));
        CHECK(GetClipBox(s.source,&box)==SIMPLEREGION && EqualRect(&box,&(RECT){6,7,75,76}));
        /* 微软 SetViewportOrgEx：设备原点平移，逻辑裁剪反向挪。选 float 也能精确表示的数。
         * 这时原点加上窗口坐标可能超出 LONG，但两块交集的四条边都能装下。真机另记。 */
        s.shift=2147483520;
        s.seen=0;
        BOOL moved=SetViewportOrgEx(s.source,s.shift,s.shift,NULL);
        OffsetRect(&limit,-s.shift,-s.shift);
        BOOL ok=moved && EnumDisplayMonitors(s.source,&limit,piece,(LPARAM)&s);
        printf("viewport moved=%d ok=%d seen=%x\n",moved,ok,s.seen);
        if (scripted) CHECK(ok && s.seen==((1u<<primary)|(1u<<i)));
    }
    if (s.source) ReleaseDC(w,s.source);
    DestroyWindow(w);
}

/* 窗口大半留在主屏，接缝两侧各有一截。避开同面积选屏和工作区边界。 */
static void check_dc(void)
{
    RECT p=screens[primary];
    int tested=0;
    for (int i=0;i<count;i++) {
        RECT q=screens[i];
        LONG y=max(p.top,q.top)+50, x=max(p.left,q.left)+50;
        if (i==primary) continue;
        if ((p.right==q.left || p.left==q.right) && y+80<min(p.bottom,q.bottom))
            seam_dc(i,p.right==q.left ? p.right-60 : p.left-20,y);
        else if ((p.bottom==q.top || p.top==q.bottom) && x+80<min(p.right,q.right))
            seam_dc(i,x,p.bottom==q.top ? p.bottom-60 : p.top-20);
        else continue;
        ++tested;
    }
    printf("seams=%d errors=%d\n",tested,errors);
    if (scripted) CHECK(tested==count-1);
}

/* 微软 WM_WINDOWPOSCHANGING、SetWindowPos。直接挪和回调里改到同一位置，
 * 都保留大小。SWP_NOSIZE 时 cx、cy 换个数，不该影响选屏。 */
static HWND redirect;
static POINT target;
static int variant;

static void check_position(WNDCLASSW *wc)
{
    RECT p=screens[primary];
    for (int i=0;i<count;i++) {
        RECT q=screens[i], first={0};
        UINT dpi=0;
        if (i==primary || (p.right!=q.left && p.left!=q.right)) continue;
        LONG edge=max(p.left,q.left), y=max(p.top,q.top)+40;
        if (y+120>min(p.bottom,q.bottom)) continue;
        target=(POINT){edge-60,y};
        for (variant=0;variant<6;variant++) {
            RECT r={0};
            HWND h=CreateWindowW(wc->lpszClassName,L"",WS_POPUP,80,80,variant>=4?60:180,120,
                                 NULL,NULL,wc->hInstance,NULL);
            CHECK(h!=NULL);
            if (!h) return;
            if (variant) redirect=h;
            UINT flags=SWP_NOACTIVATE|SWP_NOZORDER;
            if (variant!=3) flags|=SWP_NOSIZE;
            CHECK(SetWindowPos(h,NULL,variant?100:target.x,variant?100:target.y,60,120,flags));
            CHECK(!redirect);
            redirect=NULL;
            CHECK(GetWindowRect(h,&r));
            printf("pos %d case=%d dpi=%u rect=%ld,%ld,%ld,%ld\n",i,variant,GetDpiForWindow(h),XY(r));
            if (!variant) {
                first=r;
                dpi=GetDpiForWindow(h);
            } else if (scripted) CHECK(EqualRect(&r,&first) && GetDpiForWindow(h)==dpi);
            DestroyWindow(h);
        }
    }
}

/* 微软 WM_GETDPISCALEDSIZE、WM_DPICHANGED_BEFOREPARENT、WM_DPICHANGED 和
 * GetDpiForWindow。跨屏还没办完就再挪，比较直接挪到同一点。
 * 另测第二扇窗口改第一扇的宽高，让原来的尺寸询问失效。
 * 两窗互挪至多六次，不靠系统拦递归。真机只记录，不预设通知次数和落点。 */
enum motion { DIRECT, SELF, CHILD, PAIR, BACK, GONE, PAIR_SIZE, SELF_SIZE };
static struct {
    HWND a, b, kid;
    enum motion how;
    POINT dest;
    int asks, depth, peak, before, after, changed;
    RECT offer;
} nest;

static void relocate(HWND h, POINT p)
{
    CHECK(SetWindowPos(h,NULL,p.x,p.y,0,0,SWP_NOACTIVATE|SWP_NOZORDER|SWP_NOSIZE));
}

static LRESULT CALLBACK nested_proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m==WM_GETDPISCALEDSIZE && (h==nest.a || h==nest.b)) {
        ++nest.asks;
        ++nest.depth;
        nest.peak=max(nest.peak,nest.depth);
        if ((nest.how==PAIR_SIZE && nest.asks==2) || (nest.how==SELF_SIZE && nest.asks==1)) {
            CHECK(SetWindowPos(nest.a,NULL,nest.dest.x,nest.dest.y,104,72,SWP_NOACTIVATE|SWP_NOZORDER));
        } else if (nest.how==PAIR_SIZE && nest.asks==1) {
            relocate(nest.b,nest.dest);
        } else if (nest.how==PAIR && nest.asks<=6) {
            POINT p=nest.dest;
            p.x+=4*nest.asks;
            relocate(h==nest.a ? nest.b : nest.a,p);
        } else if (nest.asks==1) {
            if (nest.how==SELF) relocate(h,nest.dest);
            if (nest.how==BACK) relocate(h,(POINT){100,100});
            if (nest.how==GONE) CHECK(DestroyWindow(h));
        }
        --nest.depth;
        *(SIZE *)l=(SIZE){222,144};
        return TRUE;
    }
    if (h==nest.kid && m==WM_DPICHANGED_BEFOREPARENT) {
        if (++nest.before==1 && nest.how==CHILD) relocate(nest.a,nest.dest);
    }
    if (h==nest.kid && m==WM_DPICHANGED_AFTERPARENT) ++nest.after;
    if (m==WM_DPICHANGED && (h==nest.a || h==nest.b)) {
        if (h==nest.a) {
            ++nest.changed;
            nest.offer=*(RECT *)l;
        }
        return 0;
    }
    return DefWindowProcW(h,m,w,l);
}

static void check_nested(void)
{
    WNDCLASSW wc={.lpfnWndProc=nested_proc,.hInstance=GetModuleHandleW(NULL),.lpszClassName=L"NestedDpi"};
    if (!RegisterClassW(&wc)) { CHECK(0); return; }
    for (int i=0;i<count;i++) {
        if (i==primary) continue;
        UINT dpi=0;
        RECT first={0}, offer={0};
        for (int k=DIRECT;k<=SELF_SIZE;k++) {
            memset(&nest,0,sizeof nest);
            nest.how=k;
            nest.dest=(POINT){screens[i].left+120,screens[i].top+120};
            nest.a=CreateWindowW(wc.lpszClassName,L"",WS_POPUP,80,80,96,64,NULL,NULL,wc.hInstance,NULL);
            nest.b=CreateWindowW(wc.lpszClassName,L"",WS_POPUP,80,80,96,64,NULL,NULL,wc.hInstance,NULL);
            if (!nest.a || !nest.b) { CHECK(0); return; }
            nest.kid=CreateWindowW(wc.lpszClassName,L"",WS_CHILD,2,4,20,10,nest.a,NULL,wc.hInstance,NULL);
            CHECK(nest.kid!=NULL);
            UINT old=GetDpiForWindow(nest.a);
            POINT p=nest.dest;
            if (k!=DIRECT) p.x-=40;
            relocate(nest.a,p);
            RECT r={0};
            int live=IsWindow(nest.a);
            if (live) CHECK(GetWindowRect(nest.a,&r));
            UINT a=GetDpiForWindow(nest.a), b=GetDpiForWindow(nest.b), kid=GetDpiForWindow(nest.kid);
            printf("nested %d case=%d live=%d dpi=%u,%u,%u ask=%d peak=%d msgs=%d,%d,%d at=%ld,%ld offer=%ld,%ld,%ld,%ld\n",
                   i,k,live,a,kid,b,nest.asks,nest.peak,nest.before,nest.changed,nest.after,r.left,r.top,XY(nest.offer));
            if (k==DIRECT) { first=r; offer=nest.offer; dpi=a; }
            if (scripted && i==1) CHECK(old!=dpi);
            if (scripted && old==dpi) CHECK(live && a==old && kid==old && !nest.asks && !nest.changed);
            if (scripted && old!=dpi) {
                if (k==DIRECT) CHECK(offer.right-offer.left==222 && offer.bottom-offer.top==144);
                if (k==PAIR_SIZE) CHECK(a==dpi && kid==dpi && b==dpi);
                if (k==SELF || k==CHILD) CHECK(EqualRect(&r,&first) && EqualRect(&nest.offer,&offer));
                if (k==PAIR) CHECK(b==dpi && nest.peak==2);
                if (k<=PAIR) CHECK(a==dpi && kid==dpi && nest.changed==1 && nest.before==1 && nest.after==1);
                if (k==BACK) CHECK(a==old && kid==old && !nest.changed);
                if (k==GONE) CHECK(!live && !nest.changed);
            }
            if (k==BACK && live && old!=dpi) {
                nest.how=DIRECT;
                relocate(nest.a,nest.dest);
                printf("retry %d dpi=%u,%u msgs=%d,%d,%d\n",i,GetDpiForWindow(nest.a),
                       GetDpiForWindow(nest.kid),nest.before,nest.changed,nest.after);
                if (scripted) CHECK(GetDpiForWindow(nest.a)==dpi && GetDpiForWindow(nest.kid)==dpi);
            }
            if (live) DestroyWindow(nest.a);
            DestroyWindow(nest.b);
        }
    }
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (h==top && m==WM_QUERYOPEN && refuse_open) return FALSE;
    if (m==WM_WINDOWPOSCHANGING && h==redirect) {
        WINDOWPOS *pos=(WINDOWPOS *)l;
        redirect=NULL;
        /* 第 4 组重入一次改宽，第 5 组撤掉 SWP_NOSIZE，直接指定新宽。 */
        if (variant==4) CHECK(SetWindowPos(h,NULL,0,0,180,120,SWP_NOMOVE|SWP_NOZORDER|SWP_NOACTIVATE));
        pos->x=target.x;
        pos->y=target.y;
        if (variant==5) pos->flags&=~SWP_NOSIZE;
        else pos->flags|=SWP_NOSIZE;
        pos->cx=(variant==2 || variant==5)?180:0;
        pos->cy=(variant==2 || variant==5)?120:0;
        return 0;
    }
    if (m==WM_ENTERIDLE && w==MSGF_MENU && menu) {
        RECT item={0}, popup={0};
        CHECK(GetMenuItemRect(NULL,menu,0,&item) && GetWindowRect((HWND)l,&popup));
        printf("menu at=%ld,%ld popup=%ld,%ld,%ld,%ld item=%ld,%ld,%ld,%ld\n",
               anchor.x,anchor.y,XY(popup),XY(item));
        CHECK(MonitorFromPoint(anchor,0)==MonitorFromRect(&item,0));
        CHECK(item.left>=popup.left && item.top>=popup.top && item.right<=popup.right && item.bottom<=popup.bottom);
        if (scripted) CHECK(popup.left==anchor.x && popup.top==anchor.y);
        menus++;
        EndMenu();
    }
    if (m==WM_DISPLAYCHANGE) {
        RECT r={0};
        GetWindowRect(h,&r);
        printf("display %s %u %ux%u dpi=%u rect=%ld,%ld,%ld,%ld\n",
               h==top?"top":"child",(UINT)w,LOWORD(l),HIWORD(l),GetDpiForWindow(h),XY(r));
        if (h==top) {
            changes++;
            if (scripted) CHECK(w==32 && LOWORD(l)==GetSystemMetrics(0) && HIWORD(l)==GetSystemMetrics(1));
        }
    }
    if (h==top && m==WM_POWERBROADCAST) {
        printf("power %u width=%d\n",(UINT)w,GetSystemMetrics(0));
        const UINT sequence[]={4,18,7};
        if (scripted) CHECK(w==sequence[powers%3]);
        if (scripted && (w==18 || w==7)) CHECK(GetSystemMetrics(0)==wake_width);
        powers++;
        return TRUE;
    }
    if (h==top && m==WM_GETDPISCALEDSIZE && custom) {
        *(SIZE *)l=(SIZE){222,144};
        return TRUE;
    }
    if (h==top && m==WM_DPICHANGED) {
        RECT r=*(RECT *)l;
        printf("offer %u rect=%ld,%ld,%ld,%ld\n",LOWORD(w),XY(r));
        CHECK(LOWORD(w)==HIWORD(w) && GetDpiForWindow(h)==LOWORD(w));
        if (custom) CHECK(r.right-r.left==222 && r.bottom-r.top==144);
        offers++;
        if (zoom_target) r=*zoom_target;
        SetWindowPos(h,NULL,r.left,r.top,r.right-r.left,r.bottom-r.top,SWP_NOACTIVATE|SWP_NOZORDER);
        return 0;
    }
    return DefWindowProcW(h,m,w,l);
}

static void visit(int i)
{
    RECT r={0}, c={0};
    POINT pt={7,9};
    LONG x=work[i].left+120, y=work[i].top+100;
    int before=offers;
    UINT old=GetDpiForWindow(top);
    custom=1;
    CHECK(SetWindowPos(top,NULL,x,y,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE));
    custom=0;
    CHECK(GetWindowRect(top,&r) && MonitorFromWindow(top,0)==ids[i]);
    CHECK(offers-before==(old!=GetDpiForWindow(top)));
    CHECK(SetWindowPos(child,NULL,17,19,70,40,SWP_NOZORDER|SWP_NOACTIVATE));
    CHECK(GetWindowRect(child,&c) && ClientToScreen(child,&pt));
    printf("visit %d dpi=%u top=%ld,%ld child=%ld,%ld pt=%ld,%ld\n",
           i,GetDpiForWindow(top),r.left,r.top,c.left,c.top,pt.x,pt.y);
    CHECK(c.left==r.left+17 && c.top==r.top+19 && pt.x==c.left+7 && pt.y==c.top+9);
    CHECK(MonitorFromWindow(child,0)==ids[i] && GetDpiForWindow(child)==GetDpiForWindow(top));
    anchor=pt;
    CHECK(ScreenToClient(child,&pt) && pt.x==7 && pt.y==9);
    menu=CreatePopupMenu();
    CHECK(menu && AppendMenuW(menu,MF_STRING,1,L"Test"));
    before=menus;
    TrackPopupMenuEx(menu,TPM_RETURNCMD,anchor.x,anchor.y,top,NULL);
    CHECK(menus==before+1);
    DestroyMenu(menu);
    menu=NULL;
}

static void maximized(void)
{
    RECT r={0};
    MONITORINFO m={.cbSize=sizeof m};
    CHECK(IsZoomed(top) && GetWindowRect(top,&r) && GetMonitorInfoW(MonitorFromWindow(top,0),&m));
    printf("max rect=%ld,%ld,%ld,%ld work=%ld,%ld,%ld,%ld\n",XY(r),XY(m.rcWork));
    if (scripted) CHECK(EqualRect(&r,&m.rcWork));
}

/* 微软 SetWindowPos、WM_DPICHANGED。让程序明确选目标工作区。
 * 还原位置的具体选择只记录，等 Windows 双屏实测。 */
static void move_max(int i)
{
    RECT r=work[i];
    zoom_target=&work[i];
    CHECK(SetWindowPos(top,NULL,r.left,r.top,r.right-r.left,r.bottom-r.top,SWP_NOACTIVATE|SWP_NOZORDER));
    zoom_target=NULL;
    CHECK(GetWindowRect(top,&r));
    printf("cross %d zoom=%d dpi=%u rect=%ld,%ld,%ld,%ld\n",i,IsZoomed(top),GetDpiForWindow(top),XY(r));
    CHECK(MonitorFromRect(&r,0)==MonitorFromWindow(top,0));
    if (scripted) CHECK(IsZoomed(top) && EqualRect(&r,&work[i]));
}

static int screen_no(HMONITOR id)
{
    for (int i=0;i<count;i++) if (id==ids[i]) return i;
    return -1;
}

static RECT start_on(int src)
{
    RECT r=work[src];
    r.left+=64;
    r.top+=64;
    r.right=r.left+240;
    r.bottom=r.top+160;
    zoom_target=&r;
    CHECK(SetWindowPos(top,NULL,r.left,r.top,240,160,SWP_NOACTIVATE|SWP_NOZORDER));
    zoom_target=NULL;
    CHECK(MonitorFromWindow(top,0)==ids[src]);
    return r;
}

/* 微软 MonitorFromWindow 说最小化时看最小化前的矩形。Window/zm_max_min 和
 * zo_back_* 分开问普通位置和最大化状态。普通位置与最大化落在不同屏时再问一次。
 * 不替窗口挑还原的屏，只有主动挪过去那一步在 WM_DPICHANGED 里指定工作区。 */
static void check_iconic(int check)
{
    const int minimize[]={SW_MINIMIZE,SW_SHOWMINIMIZED,SW_SHOWMINNOACTIVE};
    const int reopen[]={SW_RESTORE,SW_SHOWNOACTIVATE,SW_SHOWMAXIMIZED};
    int cases=0, wrong=0, lost=0;
    for (int src=0;src<count;src++) for (int dst=0;dst<count;dst++) {
        RECT start=start_on(src);
        ShowWindow(top,SW_MAXIMIZE);
        move_max(dst);
        for (int k=0;k<9;k++) {
            RECT before={0}, after={0};
            WINDOWPLACEMENT a={.length=sizeof a}, b={.length=sizeof b};
            int cmd=minimize[k/3], back=reopen[k%3];
            CHECK(IsZoomed(top) && GetWindowRect(top,&before) && GetWindowPlacement(top,&a));
            int was=screen_no(MonitorFromRect(&before,0));
            CHECK(was==dst);
            ShowWindow(top,cmd);
            CHECK(IsIconic(top) && GetWindowPlacement(top,&b));
            if (k%3==1) {
                refuse_open=1;
                ShowWindow(top,SW_RESTORE);
                refuse_open=0;
                CHECK(IsIconic(top));
            }
            if (k%3==2) {
                ShowWindow(top,SW_HIDE);
                ShowWindow(top,SW_SHOW);
                CHECK(IsIconic(top));
            }
            int n=screen_no(MonitorFromWindow(top,MONITOR_DEFAULTTONULL));
            int p=screen_no(MonitorFromWindow(top,MONITOR_DEFAULTTOPRIMARY));
            int t=screen_no(MonitorFromWindow(top,MONITOR_DEFAULTTONEAREST));
            int same=EqualRect(&a.rcNormalPosition,&b.rcNormalPosition);
            ShowWindow(top,back);
            CHECK(IsZoomed(top) && GetWindowRect(top,&after));
            int actual=screen_no(MonitorFromRect(&after,0));
            CHECK(actual==screen_no(MonitorFromWindow(top,0)));
            printf("iconic %d>%d cmd=%d,%d was=%d min=%d,%d,%d back=%d normal=%d flags=%u rect=%ld,%ld,%ld,%ld\n",
                   src,dst,cmd,back,was,n,p,t,actual,same,b.flags,XY(after));
            cases++;
            wrong+=n!=was || p!=was || t!=was;
            lost+=actual!=was;
            if (check) CHECK(same && (b.flags&WPF_RESTORETOMAXIMIZED));
            if (actual!=dst) move_max(dst);
        }
        ShowWindow(top,SW_RESTORE);
        RECT r={0};
        CHECK(!IsIconic(top) && !IsZoomed(top) && GetWindowRect(top,&r));
        printf("normal %d>%d rect=%ld,%ld,%ld,%ld\n",src,dst,XY(r));
        if (check) CHECK(EqualRect(&start,&r));
        ShowWindow(top,SW_MINIMIZE);
        CHECK(MonitorFromWindow(top,0)==MonitorFromRect(&r,0));
        ShowWindow(top,SW_RESTORE);
        /* WINDOWPLACEMENT 另给普通位置时选哪台屏、是否保留回到最大化的标志，先记答案。 */
        if (!check && src!=dst) {
            ShowWindow(top,SW_MAXIMIZE);
            move_max(dst);
            ShowWindow(top,SW_MINIMIZE);
            WINDOWPLACEMENT p={.length=sizeof p};
            CHECK(GetWindowPlacement(top,&p));
            OffsetRect(&p.rcNormalPosition,24,16);
            CHECK(SetWindowPlacement(top,&p));
            int changed=screen_no(MonitorFromWindow(top,0));
            CHECK(GetWindowPlacement(top,&p));
            ShowWindow(top,SW_RESTORE);
            printf("placement %d>%d min=%d flags=%u back=%d zoom=%d normal=%ld,%ld,%ld,%ld\n",
                   src,dst,changed,p.flags,screen_no(MonitorFromWindow(top,0)),IsZoomed(top),XY(p.rcNormalPosition));
            if (IsZoomed(top)) ShowWindow(top,SW_RESTORE);
        }
    }
    printf("iconic result cases=%d wrong=%d lost=%d errors=%d\n",cases,wrong,lost,errors);
    if (check) CHECK(!wrong && !lost);
}

static void pump(int ms, int display, int power)
{
    ULONGLONG until=GetTickCount64()+ms;
    MSG msg;
    while (GetTickCount64()<until && (changes<display || powers<power)) {
        if (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) DispatchMessageW(&msg);
        else Sleep(5);
    }
}

static void change(const char *command, int width, int monitors, int delta, int power)
{
    int d=changes+delta, p=powers+power;
    wake_width=width;
    puts(command);
    fflush(stdout);
    pump(2500,d,p);
    pump(80,d+1,p);
    CHECK(changes==d && powers==p);
    CHECK(GetSystemMetrics(0)==width && GetSystemMetrics(SM_CMONITORS)==monitors);
    enumerate();
    CHECK(MonitorFromWindow(top,0)!=NULL);
}

int main(int argc, char **argv)
{
    WNDCLASSW wc={.lpfnWndProc=proc,.hInstance=GetModuleHandleW(NULL),.lpszClassName=L"MultiTest"};
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    scripted=argc==3 && !strcmp(argv[1],"--stage");
    enumerate();
    if (scripted) {
        if (!strcmp(argv[2],"left-up")) {
            CHECK(count==3 && screens[1].left==-800 && screens[2].top==-1200);
        } else {
            CHECK(count==2 && screens[1].left==(!strcmp(argv[2],"1,2")?1000:2000));
        }
    }
    if (primary>=0 && (scripted || (argc==2 && !strcmp(argv[1],"--dc")))) {
        check_dc();
        if (!scripted) return errors!=0;
    }
    if (primary>=0 && (scripted || (argc==2 && !strcmp(argv[1],"--nested")))) {
        check_nested();
        if (!scripted) return errors!=0;
    }
    int positions=argc==2 && !strcmp(argv[1],"--pos");
    int iconic=argc>=2 && !strcmp(argv[1],"--iconic");
    if (primary<0 || (!scripted && !positions && !iconic && (argc!=2 || strcmp(argv[1],"--observe")))) return errors!=0;
    if (!RegisterClassW(&wc)) return 2;
    if (scripted || positions) check_position(&wc);
    if (positions) return errors!=0;
    top=CreateWindowW(wc.lpszClassName,L"Multi",WS_POPUP|WS_VISIBLE,80,80,180,120,NULL,NULL,wc.hInstance,NULL);
    child=CreateWindowW(wc.lpszClassName,L"",WS_CHILD|WS_VISIBLE,10,10,70,40,top,NULL,wc.hInstance,NULL);
    if (!top || !child) return 3;
    if (iconic) {
        check_iconic(argc==3 && !strcmp(argv[2],"check"));
        DestroyWindow(top);
        return errors!=0;
    }
    if (count>1) {
        RECT restored={0};
        ShowWindow(top,SW_MAXIMIZE);
        move_max(primary ? 0 : 1);
        move_max(primary);
        ShowWindow(top,SW_RESTORE);
        CHECK(GetWindowRect(top,&restored));
        printf("cross restore=%ld,%ld,%ld,%ld\n",XY(restored));
    }
    for (int i=0;i<count;i++) {
        visit(i);
        ShowWindow(top,SW_MINIMIZE);
        CHECK(IsIconic(top) && MonitorFromWindow(top,0)==ids[i]);
        ShowWindow(top,SW_RESTORE);
        ShowWindow(top,SW_MAXIMIZE);
        maximized();
        CHECK(MonitorFromWindow(top,0)==ids[i]);
        ShowWindow(top,SW_RESTORE);
        CHECK(MonitorFromWindow(top,0)==ids[i]);
    }
    if (!scripted) pump(30000,1000,1000);
    else if (count==3) {
        /* 原来在主屏上方。整扇落在桌面外，先回工作区，再从替身重读三屏。 */
        change("screens 2",2400,1,1,0);
        change("resume",2000,3,1,3);
    } else if (count==2) {
        int width=GetSystemMetrics(0);
        ShowWindow(top,SW_MAXIMIZE);
        change("screens 2,1",2000,2,1,0);
        maximized();
        change("screens wide",2400,2,1,0);
        maximized();
        change("screens 2",2400,1,1,0);
        maximized();
        ShowWindow(top,SW_RESTORE);
        RECT r={0};
        CHECK(GetWindowRect(top,&r) && MonitorFromWindow(top,0)==ids[0]);
        printf("restore rect=%ld,%ld,%ld,%ld\n",XY(r));
        change("resume",width,2,1,3);
        change("resume",width,2,0,3);
    }
    /* ADR 0339：只在无头台子上拔屏。普通位置留在主屏，最大化的位置整扇消失。 */
    if (scripted && count>1) {
        RECT normal=start_on(primary), parked={0}, r={0};
        WINDOWPLACEMENT a={.length=sizeof a}, b={.length=sizeof b};
        int width=GetSystemMetrics(0), total=count;
        ShowWindow(top,SW_MAXIMIZE);
        move_max(count-1);
        ShowWindow(top,SW_MINIMIZE);
        CHECK(IsIconic(top) && MonitorFromWindow(top,0)==ids[count-1] && GetWindowRect(top,&parked));
        CHECK(GetWindowPlacement(top,&a));
        change("screens 2",2400,1,1,0);
        /* ADR 0339：屏外的 GetWindowRect 也随参照屏换单位。另比系统单位里的停放点。 */
        CHECK(IsIconic(top) && GetWindowRect(top,&r) && !MonitorFromRect(&r,0));
        CHECK(GetWindowPlacement(top,&b) && a.ptMinPosition.x==b.ptMinPosition.x &&
              a.ptMinPosition.y==b.ptMinPosition.y);
        printf("parked %ld,%ld -> %ld,%ld min=%ld,%ld -> %ld,%ld\n",parked.left,parked.top,r.left,r.top,
               a.ptMinPosition.x,a.ptMinPosition.y,b.ptMinPosition.x,b.ptMinPosition.y);
        ShowWindow(top,SW_RESTORE);
        maximized();
        ShowWindow(top,SW_RESTORE);
        CHECK(GetWindowRect(top,&r) && MonitorFromWindow(top,0)==ids[0]);
        printf("unplug normal=%ld,%ld,%ld,%ld now=%ld,%ld,%ld,%ld\n",XY(normal),XY(r));
        change("resume",width,total,1,3);
        CHECK(GetWindowRect(top,&r) && EqualRect(&r,&normal));
    }
    DestroyWindow(top);
    printf("result errors=%d changes=%d powers=%d offers=%d menus=%d\n",errors,changes,powers,offers,menus);
    return errors!=0;
}
