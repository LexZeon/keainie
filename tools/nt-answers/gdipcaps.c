/* SPDX-License-Identifier: MIT
 * 据微软 CustomLineCap::GetStrokeCaps、SetStrokeCaps、SetStrokeJoin、Clone，
 * AdjustableArrowCap::SetFillState 和 GraphicsPath::Widen。默认打印真机题，
 * --draw 只比绘制，--check 还查读回和箭头副本。MinGW-w64 -lgdiplus -lole32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { float x,y; } Point;
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
int WINAPI GdipCreatePath2(const Point *,const BYTE *,int,int,void **);
int WINAPI GdipDeletePath(void *);
int WINAPI GdipCreateCustomLineCap(void *,void *,int,float,void **);
int WINAPI GdipSetCustomLineCapStrokeCaps(void *,int,int);
int WINAPI GdipSetCustomLineCapStrokeJoin(void *,int);
int WINAPI GdipCloneCustomLineCap(void *,void **);
int WINAPI GdipDeleteCustomLineCap(void *);
int WINAPI GdipCreatePen1(DWORD,float,int,void **);
int WINAPI GdipClonePen(void *,void **);
int WINAPI GdipDeletePen(void *);
int WINAPI GdipSetPenCustomStartCap(void *,void *);
int WINAPI GdipSetPenCustomEndCap(void *,void *);
int WINAPI GdipGetPenCustomStartCap(void *,void **);
int WINAPI GdipGetPenCustomEndCap(void *,void **);
int WINAPI GdipSetPenStartCap(void *,int);
int WINAPI GdipSetPenEndCap(void *,int);
int WINAPI GdipSetPenLineJoin(void *,int);
int WINAPI GdipCreateAdjustableArrowCap(float,float,BOOL,void **);
int WINAPI GdipSetAdjustableArrowCapFillState(void *,BOOL);
int WINAPI GdipGetAdjustableArrowCapFillState(void *,BOOL *);
int WINAPI GdipSetAdjustableArrowCapMiddleInset(void *,float);
int WINAPI GdipCreateBitmapFromScan0(int,int,int,int,BYTE *,void **);
int WINAPI GdipGetImageGraphicsContext(void *,void **);
int WINAPI GdipDrawPath(void *,void *,void *);
int WINAPI GdipDeleteGraphics(void *);
int WINAPI GdipDisposeImage(void *);

enum { W=112, PITCH=W+4, ARGB=0x26200a, PIXEL=2, FLAT=0, SQUARE=1, ROUND=2, TRIANGLE=3 };
typedef struct { DWORD p[W+2][PITCH]; } Canvas;
static Canvas actual,ref;
static int (WINAPI *read_caps)(void *,int *,int *);
static int probes,missed;
static int verbose,errors,guards,cases,failed,wrong,reads,stale;
static const DWORD ink=0xff2387cb;
static const struct {
    const char *name;
    int count;
    Point p[8];
    BYTE type[8];
} shape[]={
    {"bar",2,{{-4,2},{4,2}},{0,1}},
    {"corner",3,{{-4,2},{0,6},{4,2}},{0,1,1}},
    {"pair",4,{{-5,2},{-2,2},{2,4},{5,4}},{0,1,0,1}},
    {"curve",4,{{-5,2},{-3,7},{3,7},{5,2}},{0,3,3,3}},
    {"mixed",7,{{-5,1},{-2,1},{-2,4},{-5,4},{1,2},{3,5},{5,2}},{0,1,1,129,0,1,1}},
    {"loops",8,{{-5,2},{-4,5},{-2,5},{-1,2},{1,2},{2,5},{4,5},{5,2}},{0,1,1,129,0,1,1,129}}
};

#define TRY(call) do { if ((s=(call))) { printf("line=%d status=%d\n",__LINE__,s); errors++; goto done; } } while(0)

static int render(Canvas *c,void *pen,void *path)
{
    void *image=NULL,*g=NULL;
    int s;
    memset(c,0x55,sizeof(*c));
    for (int y=1;y<=W;y++) memset(c->p[y],0,W*sizeof(DWORD));
    s=GdipCreateBitmapFromScan0(W,W,PITCH*4,ARGB,(BYTE *)c->p[1],&image);
    if (!s) s=GdipGetImageGraphicsContext(image,&g);
    if (!s) s=GdipDrawPath(g,pen,path);
    if (g) GdipDeleteGraphics(g);
    if (image) GdipDisposeImage(image);
    for (int y=0;y<W+2;y++)
        for (int x=(y==0 || y==W+1)?0:W;x<PITCH;x++)
            guards+=c->p[y][x]!=0x55555555;
    return s;
}

static void check_pair(void *cap,int a,int b)
{
    int x=-1,y=-1,s;
    if (!read_caps) return;
    s=read_caps(cap,&x,&y);
    reads++;
    stale+=s || x!=a || y!=b;
    if (verbose) printf("read %d,%d status=%d got=%d,%d\n",a,b,s,x,y);
}

/* 据微软 LineCap 枚举。只查离边界有余量的点，方头外伸半个笔宽，平头不伸。
 * 两条断线间隔四个笔宽，中间不该有墨。坐标按画笔宽度换算，不调用路径函数。 */
static void probe(int dx,int dy,int u,int v,int painted)
{
    int x=56+dx*v+dy*u,y=56+dy*v-dx*u;
    int hit=actual.p[y+1][x]!=0;
    probes++;
    missed+=hit!=painted;
    if (verbose) printf("probe %d,%d ink=%d expect=%d\n",x,y,hit,painted);
}

/* 让线帽和主线分开。参照图用普通笔单画同样的路径，不经自定义线帽。 */
static void sample(int k,int a,int b,int join,int dir,int first,int width)
{
    int s,n=shape[k].count,diff=0,hits=0,expected=0;
    int dx[]={1,0,-1,0},dy[]={0,1,0,-1};
    Point end={56,56},other={56-32*dx[dir],56-32*dy[dir]};
    Point stem[]={first?end:other,first?other:end},points[8];
    BYTE line[]={0,1};
    void *path=NULL,*cap=NULL,*copy=NULL,*pen=NULL,*clone=NULL,*saved=NULL;
    void *axis=NULL,*plain=NULL,*outline=NULL;
    for (int i=0;i<n;i++) {
        Point p=shape[k].p[i];
        points[i].x=end.x+width*(dx[dir]*p.y+dy[dir]*p.x);
        points[i].y=end.y+width*(dy[dir]*p.y-dx[dir]*p.x);
    }
    TRY(GdipCreatePath2(shape[k].p,shape[k].type,n,0,&path));
    TRY(GdipCreateCustomLineCap(NULL,path,FLAT,0,&cap));
    TRY(GdipSetCustomLineCapStrokeCaps(cap,a,b));
    TRY(GdipSetCustomLineCapStrokeJoin(cap,join));
    TRY(GdipCloneCustomLineCap(cap,&copy));
    TRY(GdipSetCustomLineCapStrokeCaps(cap,b,a));
    check_pair(copy,a,b);
    TRY(GdipCreatePen1(ink,width,PIXEL,&pen));
    TRY(GdipSetPenLineJoin(pen,!join));
    TRY(first?GdipSetPenCustomStartCap(pen,copy):GdipSetPenCustomEndCap(pen,copy));
    TRY(GdipSetCustomLineCapStrokeCaps(copy,FLAT,FLAT));
    TRY(GdipClonePen(pen,&clone));
    GdipDeletePen(pen);
    pen=NULL;
    TRY(first?GdipGetPenCustomStartCap(clone,&saved):GdipGetPenCustomEndCap(clone,&saved));
    check_pair(saved,a,b);
    TRY(GdipCreatePath2(stem,line,2,0,&axis));
    TRY(render(&actual,clone,axis));
    if (k==0) {
        probe(dx[dir],dy[dir],0,2*width,1);
        if (a<=SQUARE) probe(dx[dir],dy[dir],-4*width-1,2*width,a==SQUARE);
        if (b<=SQUARE) probe(dx[dir],dy[dir],4*width+1,2*width,b==SQUARE);
    } else if (k==2) {
        probe(dx[dir],dy[dir],-3*width,2*width,1);
        probe(dx[dir],dy[dir],3*width,4*width,1);
        probe(dx[dir],dy[dir],0,3*width,0);
    }
    TRY(GdipCreatePen1(ink,width,PIXEL,&plain));
    TRY(GdipSetPenLineJoin(plain,join));
    TRY(GdipSetPenStartCap(plain,a));
    TRY(GdipSetPenEndCap(plain,b));
    TRY(GdipCreatePath2(points,shape[k].type,n,0,&outline));
    TRY(render(&ref,plain,outline));
    for (int y=0;y<W;y++) for (int x=0;x<W;x++) {
        if ((x-56)*dx[dir]+(y-56)*dy[dir]<=0) continue;
        hits+=actual.p[y+1][x]!=0;
        expected+=ref.p[y+1][x]!=0;
        diff+=actual.p[y+1][x]!=ref.p[y+1][x];
    }
    if (verbose) printf("%s caps=%d,%d join=%d dir=%d first=%d width=%d ink=%d ref=%d diff=%d\n",
                        shape[k].name,a,b,join,dir,first,width,hits,expected,diff);
done:
    cases++;
    failed+=s || !expected || diff;
    wrong+=diff;
    if (outline) GdipDeletePath(outline);
    if (axis) GdipDeletePath(axis);
    if (path) GdipDeletePath(path);
    if (plain) GdipDeletePen(plain);
    if (pen) GdipDeletePen(pen);
    if (clone) GdipDeletePen(clone);
    if (cap) GdipDeleteCustomLineCap(cap);
    if (copy) GdipDeleteCustomLineCap(copy);
    if (saved) GdipDeleteCustomLineCap(saved);
}

/* 将空心箭头的副本改成实心，和直接创建的实心箭头比整幅图，原件应仍为空心。 */
static void arrow(int a,int b,int first,int width)
{
    void *cap=NULL,*copy=NULL,*solid=NULL,*pen=NULL,*path=NULL;
    Point pts[]={{48,56},{88,56}};
    BYTE type[]={0,1};
    BOOL old=TRUE,now=FALSE;
    int s,diff=0;
    TRY(GdipCreatePath2(pts,type,2,0,&path));
    TRY(GdipCreateAdjustableArrowCap(5,6,FALSE,&cap));
    TRY(GdipSetCustomLineCapStrokeCaps(cap,a,b));
    TRY(GdipCloneCustomLineCap(cap,&copy));
    TRY(GdipSetAdjustableArrowCapFillState(copy,TRUE));
    TRY(GdipSetAdjustableArrowCapMiddleInset(copy,1));
    TRY(GdipGetAdjustableArrowCapFillState(copy,&now));
    TRY(GdipGetAdjustableArrowCapFillState(cap,&old));
    check_pair(copy,a,b);
    TRY(GdipCreatePen1(ink,width,PIXEL,&pen));
    TRY(first?GdipSetPenCustomStartCap(pen,copy):GdipSetPenCustomEndCap(pen,copy));
    TRY(render(&actual,pen,path));
    TRY(GdipCreateAdjustableArrowCap(5,6,TRUE,&solid));
    TRY(GdipSetAdjustableArrowCapMiddleInset(solid,1));
    TRY(first?GdipSetPenCustomStartCap(pen,solid):GdipSetPenCustomEndCap(pen,solid));
    TRY(render(&ref,pen,path));
    for (int y=1;y<=W;y++) for (int x=0;x<W;x++) diff+=actual.p[y][x]!=ref.p[y][x];
    if (verbose) printf("arrow first=%d old=%d new=%d diff=%d\n",first,old,now,diff);
done:
    cases++;
    failed+=s || old || !now || diff;
    wrong+=diff;
    if (path) GdipDeletePath(path);
    if (pen) GdipDeletePen(pen);
    if (cap) GdipDeleteCustomLineCap(cap);
    if (copy) GdipDeleteCustomLineCap(copy);
    if (solid) GdipDeleteCustomLineCap(solid);
}

int main(int argc,char **argv)
{
    struct { UINT version; void *hook; BOOL thread,codecs; } start={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    int draw=argc==2 && !strcmp(argv[1],"--draw");
    verbose=argc==1;
    if (!verbose && !draw && (argc!=2 || strcmp(argv[1],"--check"))) return 2;
    if (FAILED(CoInitialize(NULL)) || GdiplusStartup(&token,&start,NULL)) return 2;
    if (!draw) {
        FARPROC f=GetProcAddress(GetModuleHandleW(L"gdiplus.dll"),"GdipGetCustomLineCapStrokeCaps");
        memcpy(&read_caps,&f,sizeof(f));
        if (!read_caps) { printf("missing getter\n"); errors++; }
    }
    for (int k=0;k<6;k++) {
        int prev=failed,pixels=wrong;
        if (verbose) {
            sample(k,SQUARE,FLAT,0,0,0,6);
            sample(k,ROUND,TRIANGLE,1,1,1,6);
        } else for (int a=0;a<=3;a++) for (int b=0;b<=3;b++)
            for (int join=0;join<=1;join++) for (int d=0;d<4;d++) for (int first=0;first<2;first++)
                sample(k,a,b,join,d,first,first?4:6);
        if (!verbose) printf("%s failed=%d wrong=%d\n",shape[k].name,failed-prev,wrong-pixels);
    }
    if (!draw) for (int i=0;i<(verbose?2:64);i++) arrow(i%4,i/4%4,verbose?i:i/16%2,4+i/32*2);
    printf("probes=%d missed=%d\n",probes,missed);
    printf("total cases=%d failed=%d wrong=%d errors=%d guard=%d reads=%d stale=%d\n",
           cases,failed,wrong,errors,guards,reads,stale);
    GdiplusShutdown(token);
    CoUninitialize();
    return guards || errors || (!verbose && (failed || stale || missed));
}
