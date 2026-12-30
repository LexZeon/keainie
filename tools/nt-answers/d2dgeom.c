// SPDX-License-Identifier: MIT
// Microsoft Learn 的 ID2D1Geometry、ID2D1PathGeometry 和两个接收器。
// 按公开次序接收回调，同时抄进路径，问回面积、边界和格点。网格单独按叉积算。
// 编译加 -ld2d1 -ldxguid -lole32。只收标准输出，题旁不要放别的 d2d1.dll。
#define COBJMACROS
#include <stdio.h>
#include <math.h>
#include <initguid.h>
#include <d2d1_1.h>
#include <float.h>

typedef D2D1_POINT_2F P;
typedef ID2D1Geometry G;
typedef ID2D1GeometrySink S;
typedef ID2D1PathGeometry Path;
#define DROP(p) IUnknown_Release((IUnknown *)(p))
#define PT(x,y) ((P){x,y})
static ID2D1Factory *factory;
static S *copy;
static Path *result;
static unsigned count;
static double area;
static D2D1_RECT_F box;
static unsigned char grid[100];
static char trace[1048576];
static size_t used;
static int silent;
static P origin,prev;

// d2dgeom2 cut、clip：一个回调能跨过多个细分点。压力模式先用 Simplify
// 记下两个单图输入的折线，再沿原分点算布尔输出的鞋带面积。
struct polyline { P v[8192]; unsigned segment[8192],flags; int n; };
static struct polyline inputs[2],*recording;
static int combining;

static void record_point(P p)
{
    if ((size_t)recording->n>=sizeof(recording->v)/sizeof(P)) exit(3);
    int i=recording->n++;
    recording->v[i]=p;
    // curve/0/lines、arc/0/lines：首弦之后的弦带强制圆角标记。
    unsigned next=!(recording->flags&D2D1_PATH_SEGMENT_FORCE_ROUND_LINE_JOIN);
    recording->segment[i]=i ? recording->segment[i-1]+next : 0;
}

static void logpart(const char *format,...)
{
    va_list ap;
    if (silent || used>=sizeof(trace)) return;
    va_start(ap,format);
    used+=vsnprintf(trace+used,sizeof(trace)-used,format,ap);
    va_end(ap);
}

static void point(P p) { logpart(" %.6g %.6g",p.x,p.y); }
static HRESULT WINAPI query(void *s,REFIID id,void **p)
{
    (void)s; (void)id; *p=NULL;
    return E_NOINTERFACE;
}
static ULONG WINAPI ref(void *s) { (void)s; return 1; }
static HRESULT WINAPI close_sink(void *s) { (void)s; return S_OK; }
static void WINAPI mode(void *s,UINT n)
{
    (void)s; logpart(" F%u",n);
    if (copy) ID2D1GeometrySink_SetFillMode(copy,n);
}
static void WINAPI flags(void *s,UINT n)
{
    if (recording) { recording->flags=n; return; }
    (void)s; logpart(" S%u",n);
    if (copy) ID2D1GeometrySink_SetSegmentFlags(copy,n);
}
static void WINAPI begin(void *s,P p,UINT n)
{
    if (recording) { record_point(p); return; }
    if (silent) origin=prev=p;
    (void)s; logpart(" M%u",n); point(p);
    if (copy) ID2D1GeometrySink_BeginFigure(copy,p,n);
}
static void WINAPI end(void *s,UINT n)
{
    if (recording) return;
    if (silent) area+=((double)prev.x*origin.y-(double)prev.y*origin.x)*.5;
    (void)s; logpart(" E%u",n); count+=!!n;
    if (copy) ID2D1GeometrySink_EndFigure(copy,n);
}
static void WINAPI line(void *s,P p)
{
    if (recording) { record_point(p); return; }
    if (silent) { area+=((double)prev.x*p.y-(double)prev.y*p.x)*.5; prev=p; }
    (void)s; logpart(" L"); point(p); ++count;
    if (copy) ID2D1GeometrySink_AddLine(copy,p);
}
static void WINAPI lines(void *s,const P *p,UINT n)
{
    for (UINT i=0;i<n;i++) line(s,p[i]);
}
static void trace_arc(void *s,P end_point)
{
    int chord=0;
    for (int k=0;k<2;k++)
    {
        const struct polyline *path=inputs+k;
        for (int i=0;i<path->n;i++)
        {
            if (path->v[i].x!=prev.x || path->v[i].y!=prev.y) continue;
            for (int j=0;j<path->n;j++)
            {
                if (i==j || path->v[j].x!=end_point.x || path->v[j].y!=end_point.y) continue;
                // 自交时同一点会出现多次，合并的子弧只来自同一段。
                if (path->segment[min(i,j)+1]!=path->segment[max(i,j)]) continue;
                // 两端恰有一条直线相连时，优先取曲线上带分点的区间。
                if (abs(i-j)==1) { chord=1; continue; }
                while (i!=j)
                {
                    i+=i<j?1:-1;
                    line(s,path->v[i]);
                }
                return;
            }
        }
    }
    if (chord) line(s,end_point);
    else area=NAN;
}

static void WINAPI cubic(void *s,const D2D1_BEZIER_SEGMENT *p)
{
    if (combining) { trace_arc(s,p->point3); return; }
    if (silent) { line(s,p->point3); return; }
    (void)s; logpart(" C"); point(p->point1); point(p->point2); point(p->point3); ++count;
    if (copy) ID2D1GeometrySink_AddBezier(copy,p);
}
static void WINAPI cubics(void *s,const D2D1_BEZIER_SEGMENT *p,UINT n)
{
    for (UINT i=0;i<n;i++) cubic(s,p+i);
}
static void WINAPI quad(void *s,const D2D1_QUADRATIC_BEZIER_SEGMENT *p)
{
    (void)s; logpart(" Q"); point(p->point1); point(p->point2); ++count;
    if (copy) ID2D1GeometrySink_AddQuadraticBezier(copy,p);
}
static void WINAPI quads(void *s,const D2D1_QUADRATIC_BEZIER_SEGMENT *p,UINT n)
{
    for (UINT i=0;i<n;i++) quad(s,p+i);
}
static void WINAPI arc(void *s,const D2D1_ARC_SEGMENT *a)
{
    (void)s; logpart(" A"); point(a->point);
    logpart(" %.6g %.6g %.6g %u %u",a->size.width,a->size.height,a->rotationAngle,a->sweepDirection,a->arcSize);
    ++count;
    if (copy) ID2D1GeometrySink_AddArc(copy,a);
}

static double cross(P a,P b,P c)
{
    return ((double)b.x-a.x)*(c.y-a.y)-((double)b.y-a.y)*(c.x-a.x);
}
static P sample(int i) { return PT(i%10*4-5.37f,i/10*4-6.19f); }
static void WINAPI triangles(void *s,const D2D1_TRIANGLE *p,UINT n)
{
    (void)s;
    for (;n;n--,p++)
    {
        P a=p->point1,b=p->point2,c=p->point3,v[]={a,b,c};
        double z=cross(a,b,c);
        area+=fabs(z)/2;
        logpart(" T");
        for (int i=0;i<3;i++)
        {
            point(v[i]);
            if (!count && !i) box=(D2D1_RECT_F){a.x,a.y,a.x,a.y};
            box.left=fmin(box.left,v[i].x); box.right=fmax(box.right,v[i].x);
            box.top=fmin(box.top,v[i].y); box.bottom=fmax(box.bottom,v[i].y);
        }
        ++count;
        for (int i=0;i<100 && z;i++)
        {
            P q=sample(i);
            grid[i]|=cross(a,b,q)*z>=0 && cross(b,c,q)*z>=0 && cross(c,a,q)*z>=0;
        }
    }
}
static void *vt[]={query,ref,ref,mode,flags,begin,lines,cubics,end,close_sink,line,cubic,quad,quads,arc};
static void *mt[]={query,ref,ref,triangles,close_sink};
static void **sink=vt,**mesh=mt;
#define DEST ((ID2D1SimplifiedGeometrySink *)&sink)

static Path *open_path(S **out)
{
    Path *path=NULL;
    if (FAILED(ID2D1Factory_CreatePathGeometry(factory,&path)) || FAILED(ID2D1PathGeometry_Open(path,out)))
        exit(2);
    return path;
}
static HRESULT finish(S *s)
{
    HRESULT hr=ID2D1GeometrySink_Close(s);
    DROP(s);
    return hr;
}
static void reset(int path)
{
    if (path) result=open_path(&copy);
    area=used=count=0;
    trace[0]=0;
    box=(D2D1_RECT_F){0};
    memset(grid,0,sizeof(grid));
}
static void report(const char *name,HRESULT hr)
{
    HRESULT check=S_OK;
    if (result)
    {
        G *g=(G *)result;
        float a=0;
        check=finish(copy);
        copy=NULL;
        if (SUCCEEDED(check)) check=ID2D1Geometry_GetBounds(g,NULL,&box);
        if (SUCCEEDED(check)) check=ID2D1Geometry_ComputeArea(g,NULL,.005f,&a);
        area=a;
        for (int i=0;i<100 && SUCCEEDED(check);i++)
        {
            BOOL hit=0;
            check=ID2D1Geometry_FillContainsPoint(g,sample(i),NULL,.005f,&hit);
            grid[i]=!!hit;
        }
        DROP(result); result=NULL;
    }
    printf("%s\t%08lx %08lx %u %.6g %.6g %.6g %.6g %.6g ",name,hr,check,count,area,
            box.left,box.top,box.right,box.bottom);
    for (int i=0;i<100;i++) putchar('0'+grid[i]);
    printf("\t%s\n",used>=sizeof(trace)?"OVERFLOW":trace);
}

static const char *names[]={"rect","ellipse","round","cross","hole","wind","open","curve","arc",
        "hollow","flags","group","trans","zero","flat","empty","zero-round","zero-path","zero-group","zero-trans"};
static G *shape[32];
static D2D1_MATRIX_3X2_F matrix={{{1,.25f,-.4f,1.5f,3,-2}}};
static int prepare(void)
{
    D2D1_RECT_F r={0,0,20,16},z={2,3,2,3};
    D2D1_ELLIPSE e={{10,9},8,6},flat={{0,0},0,5};
    D2D1_ROUNDED_RECT rr={r,4,3},rz={z,1,1};
    D2D1_BEZIER_SEGMENT c={{-4,28},{24,-10},{20,16}};
    D2D1_QUADRATIC_BEZIER_SEGMENT q={{10,26},{2,14}};
    D2D1_ARC_SEGMENT a={{18,12},{12,8},25,1,1};
    P v[]={{20,0},{20,16},{0,16}},u[]={{15,4},{15,12},{5,12}};
    if (FAILED(D2D1CreateFactory(0,&IID_ID2D1Factory,NULL,(void **)&factory))) return 0;
#define CREATE(k,expr) do { HRESULT status=(expr); if (FAILED(status)) {printf("%s/create\t%08lx\n",names[k],status);return 0;} } while(0)
    CREATE(0,ID2D1Factory_CreateRectangleGeometry(factory,&r,(ID2D1RectangleGeometry **)&shape[0]));
    CREATE(1,ID2D1Factory_CreateEllipseGeometry(factory,&e,(ID2D1EllipseGeometry **)&shape[1]));
    CREATE(2,ID2D1Factory_CreateRoundedRectangleGeometry(factory,&rr,(ID2D1RoundedRectangleGeometry **)&shape[2]));
    for (int i=3;i<=17;i++)
    {
        S *s;
        if (i>10 && i!=15 && i!=17) continue;
        shape[i]=(G *)open_path(&s);
        ID2D1GeometrySink_SetFillMode(s,i==5);
        if (i!=15)
        {
            ID2D1GeometrySink_BeginFigure(s,PT(0,0),i==9);
            if (i==3)
            {
                ID2D1GeometrySink_AddLine(s,v[1]); ID2D1GeometrySink_AddLine(s,v[2]);
                ID2D1GeometrySink_AddLine(s,v[0]);
            }
            else if (i==7) { ID2D1GeometrySink_AddBezier(s,&c); ID2D1GeometrySink_AddQuadraticBezier(s,&q); }
            else if (i==8) ID2D1GeometrySink_AddArc(s,&a);
            else if (i==17) ID2D1GeometrySink_AddLine(s,PT(0,0));
            else if (i==10)
            {
                ID2D1GeometrySink_SetSegmentFlags(s,1); ID2D1GeometrySink_AddLine(s,v[0]);
                ID2D1GeometrySink_SetSegmentFlags(s,2); ID2D1GeometrySink_AddLines(s,v+1,2);
            }
            else ID2D1GeometrySink_AddLines(s,v,3);
            ID2D1GeometrySink_EndFigure(s,i!=6 && i!=10);
            if (i==4 || i==5)
            {
                ID2D1GeometrySink_BeginFigure(s,PT(5,4),0);
                ID2D1GeometrySink_AddLines(s,u,3);
                ID2D1GeometrySink_EndFigure(s,1);
            }
        }
        CREATE(i,finish(s));
    }
    CREATE(11,ID2D1Factory_CreateGeometryGroup(factory,0,shape,2,(ID2D1GeometryGroup **)&shape[11]));
    CREATE(12,ID2D1Factory_CreateTransformedGeometry(factory,shape[7],&matrix,(ID2D1TransformedGeometry **)&shape[12]));
    CREATE(13,ID2D1Factory_CreateRectangleGeometry(factory,&z,(ID2D1RectangleGeometry **)&shape[13]));
    CREATE(14,ID2D1Factory_CreateEllipseGeometry(factory,&flat,(ID2D1EllipseGeometry **)&shape[14]));
    CREATE(16,ID2D1Factory_CreateRoundedRectangleGeometry(factory,&rz,(ID2D1RoundedRectangleGeometry **)&shape[16]));
    CREATE(18,ID2D1Factory_CreateGeometryGroup(factory,1,shape+13,2,(ID2D1GeometryGroup **)&shape[18]));
    CREATE(19,ID2D1Factory_CreateTransformedGeometry(factory,shape[13],&matrix,(ID2D1TransformedGeometry **)&shape[19]));
    return 1;
}
static void ask(int i,int j)
{
    G *g=shape[i],*b=shape[4];
    const D2D1_MATRIX_3X2_F *m=j==1?&matrix:NULL;
    float t=((float[]){.25f,.25f,.01f,2,0,-1})[j],x=0;
    D2D1_GEOMETRY_RELATION rel=0;
    D2D1_RECT_F r={0};
    HRESULT hr;
    BOOL hit;
    P p={0},v={0},tests[]={{10,8},{.1f,.1f},{0,0},{-1,8},{30,30}};
    char key[100];
#define KEY(k) (snprintf(key,sizeof(key),"%s/%d/%s",names[i],j,k),key)
#define BOX(k) printf("%s\t%08lx %.6g %.6g %.6g %.6g\n",KEY(k),hr,r.left,r.top,r.right,r.bottom)
    hr=ID2D1Geometry_GetBounds(g,m,&r); BOX("bounds");
    hr=ID2D1Geometry_ComputeArea(g,m,t,&x); printf("%s\t%08lx %.6g\n",KEY("area"),hr,x);
    hr=ID2D1Geometry_ComputeLength(g,m,t,&x); printf("%s\t%08lx %.6g\n",KEY("length"),hr,x);
    hr=ID2D1Geometry_CompareWithGeometry(g,b,m,t,&rel); printf("%s\t%08lx %u\n",KEY("relation"),hr,rel);
    for (int k=0;k<5;k++)
    {
        float d=((float[]){-1,0,7,20,1000})[k];
        hr=ID2D1Geometry_ComputePointAtLength(g,d,m,t,&p,&v);
        printf("%s%d\t%08lx %.6g %.6g %.6g %.6g\n",KEY("at"),k,hr,p.x,p.y,v.x,v.y);
        hit=0; hr=ID2D1Geometry_FillContainsPoint(g,tests[k],m,t,&hit);
        printf("%s%d\t%08lx %d\n",KEY("fill"),k,hr,hit);
    }
    reset(0); report(KEY("mesh"),ID2D1Geometry_Tessellate(g,m,t,(ID2D1TessellationSink *)&mesh));
    reset(1); report(KEY("outline"),ID2D1Geometry_Outline(g,m,t,DEST));
    for (int k=0;k<3;k++)
    {
        reset(1); report(KEY(((char *[]){"cubics","lines","bad-option"})[k]),ID2D1Geometry_Simplify(g,k,m,t,DEST));
    }
    for (int k=0;k<5;k++)
    {
        reset(1); report(KEY(((char *[]){"union","intersect","xor","exclude","bad-mode"})[k]),
                ID2D1Geometry_CombineWithGeometry(g,b,k,m,t,DEST));
    }
    if ((i>=3 && i<=10) || i==15 || i==17)
    {
        // Learn「ID2D1PathGeometry1::ComputePointAndSegmentAtLength」，在原接口之后一格。
        ID2D1PathGeometry1 *extended=NULL;
        hr=IUnknown_QueryInterface((IUnknown *)g,&IID_ID2D1PathGeometry1,(void **)&extended);
        printf("%s\t%08lx\n",KEY("path1"),hr);
        if (extended)
        {
            for (int k=0;k<3;k++)
            {
                D2D1_POINT_DESCRIPTION d={0};
                typedef HRESULT (WINAPI *Measure)(void *,float,UINT,const D2D1_MATRIX_3X2_F *,float,D2D1_POINT_DESCRIPTION *);
                hr=((Measure)(*(void ***)extended)[21])(extended,7,k==2?999u:(UINT)k,m,t,&d);
                printf("%s%d\t%08lx %.6g %.6g %.6g %.6g %u %u %.6g\n",KEY("segment"),k,hr,
                        d.point.x,d.point.y,d.unitTangentVector.x,d.unitTangentVector.y,d.endSegment,d.endFigure,d.lengthToEndSegment);
            }
            DROP(extended);
        }
        reset(1); report(KEY("stream"),ID2D1PathGeometry_Stream((Path *)g,(S *)&sink));
    }
    for (int k=0;k<11;k++)
    {
        ID2D1StrokeStyle *style=NULL;
        float dash[]={1,.5f,2,1},width=k==9?-1:k==10?0:2;
        D2D1_STROKE_STYLE_PROPERTIES desc={k%4,(k+1)%4,k%4,k%4,2,k<4?0:k-3,.5f};
        char title[30];
        if (k && k<9)
        {
            hr=ID2D1Factory_CreateStrokeStyle(factory,&desc,k==8?dash:NULL,k==8?4:0,&style);
            printf("%s%d\t%08lx\n",KEY("style"),k,hr);
            if (FAILED(hr)) continue;
        }
        hr=ID2D1Geometry_GetWidenedBounds(g,width,style,m,t,&r);
        snprintf(title,sizeof(title),"wide%d",k); BOX(title);
        for (int l=0;l<5;l++)
        {
            hit=0; hr=ID2D1Geometry_StrokeContainsPoint(g,tests[l],width,style,m,t,&hit);
            printf("%s%d-%d\t%08lx %d\n",KEY("stroke"),k,l,hr,hit);
        }
        snprintf(title,sizeof(title),"widen%d",k);
        reset(1); report(KEY(title),ID2D1Geometry_Widen(g,width,style,m,t,DEST));
        if (style) DROP(style);
    }
}

// Learn 的可选参数也分别问。必填地址留空可能抛异常，另起无窗口进程。
static HRESULT missing(G *g,int k)
{
    P p={1,1};
    D2D1_GEOMETRY_RELATION r;
    switch (k)
    {
    case 0: return ID2D1Geometry_GetBounds(g,NULL,NULL);
    case 1: return ID2D1Geometry_GetWidenedBounds(g,2,NULL,NULL,.25f,NULL);
    case 2: return ID2D1Geometry_StrokeContainsPoint(g,p,2,NULL,NULL,.25f,NULL);
    case 3: return ID2D1Geometry_FillContainsPoint(g,p,NULL,.25f,NULL);
    case 4: return ID2D1Geometry_CompareWithGeometry(g,NULL,NULL,.25f,&r);
    case 5: return ID2D1Geometry_Simplify(g,1,NULL,.25f,NULL);
    case 6: return ID2D1Geometry_Tessellate(g,NULL,.25f,NULL);
    case 7: return ID2D1Geometry_CombineWithGeometry(g,NULL,0,NULL,.25f,DEST);
    case 8: return ID2D1Geometry_Outline(g,NULL,.25f,NULL);
    case 9: return ID2D1Geometry_ComputeArea(g,NULL,.25f,NULL);
    case 10: return ID2D1Geometry_ComputeLength(g,NULL,.25f,NULL);
    case 11: return ID2D1Geometry_ComputePointAtLength(g,3,NULL,.25f,NULL,NULL);
    case 12: return ID2D1Geometry_Widen(g,2,NULL,NULL,.25f,NULL);
    case 13: return ID2D1Geometry_ComputePointAtLength(g,3,NULL,.25f,&p,NULL);
    case 14: return ID2D1Geometry_ComputePointAtLength(g,3,NULL,.25f,NULL,&p);
    case 15: return ID2D1Geometry_CompareWithGeometry(g,shape[0],NULL,.25f,NULL);
    case 16: return ID2D1Geometry_CombineWithGeometry(g,shape[0],0,NULL,.25f,NULL);
    default: return ID2D1PathGeometry_Stream((Path *)g,NULL);
    }
}
static void children(int i)
{
    WCHAR exe[MAX_PATH],cmd[512];
    if (!GetModuleFileNameW(NULL,exe,MAX_PATH)) exit(3);
    for (int k=0;k<17+(i==3);k++)
    {
        PROCESS_INFORMATION pi;
        STARTUPINFOW si={0};
        DWORD code=0,wait=WAIT_FAILED;
        si.cb=sizeof(si);
        swprintf(cmd,512,L"probe child %d %d",i,k);
        if (CreateProcessW(exe,cmd,NULL,NULL,FALSE,CREATE_NO_WINDOW,NULL,NULL,&si,&pi))
        {
            wait=WaitForSingleObject(pi.hProcess,15000);
            GetExitCodeProcess(pi.hProcess,&code);
            CloseHandle(pi.hThread); CloseHandle(pi.hProcess);
        }
        printf("%s/null/%d\t%08lx %08lx\n",names[i],k,wait,code);
        if (wait!=WAIT_OBJECT_0) exit(4);
    }
}
static void bench(void)
{
    LARGE_INTEGER start,end,freq;
    QueryPerformanceFrequency(&freq);
    for (int i=0;i<2;i++)
    {
        G *g=shape[i];
        D2D1_RECT_F r;
        float a;
        BOOL hit;
        HRESULT hr=0;
        QueryPerformanceCounter(&start);
        for (int n=0;n<200000;n++)
        {
            hr|=ID2D1Geometry_GetBounds(g,&matrix,&r);
            hr|=ID2D1Geometry_ComputeArea(g,&matrix,.25f,&a);
            hr|=ID2D1Geometry_FillContainsPoint(g,PT(n%20,7),&matrix,.25f,&hit);
        }
        QueryPerformanceCounter(&end);
        printf("%s 200000 %08lx %.6g ms\n",names[i],hr,1000.*(end.QuadPart-start.QuadPart)/freq.QuadPart);
    }
}
// 固定种子，生成重复边、自交、空段和曲线。用鞋带公式独立累加输出，
// 不把布尔结果再交回同一个 ComputeArea 当作答案。
static unsigned seed=0x151d2d;
static unsigned draw(void)
{
    seed=1664525u*seed+1013904223u;
    return seed>>8;
}
static P pick(void)
{
    int x=(int)(draw()%41)-20;
    int y=(int)(draw()%41)-20;
    return PT(x,y);
}
static G *random_path(int n)
{
    S *s;
    Path *path=open_path(&s);
    P a=pick();
    int size=3+draw()%6;
    ID2D1GeometrySink_SetFillMode(s,draw()%2);
    ID2D1GeometrySink_BeginFigure(s,a,0);
    for (int i=1;i<size;i++)
    {
        P p=pick();
        if (i==1 && n%17==0)
        {
            D2D1_BEZIER_SEGMENT c={0};
            c.point1=pick(); c.point2=pick(); c.point3=p;
            ID2D1GeometrySink_AddBezier(s,&c);
        }
        else if (i==2 && n%31==0)
        {
            D2D1_ARC_SEGMENT arcseg={p,{19,11},35,n%2,n%3==0};
            ID2D1GeometrySink_AddArc(s,&arcseg);
        }
        else ID2D1GeometrySink_AddLine(s,n%13==0 && i==2?a:p);
    }
    ID2D1GeometrySink_EndFigure(s,draw()%2);
    if (FAILED(finish(s))) { DROP(path); return NULL; }
    return (G *)path;
}
static unsigned long long heap_bytes(void)
{
    PROCESS_HEAP_ENTRY e={0};
    HANDLE heap=GetProcessHeap();
    unsigned long long bytes=0;
    if (!HeapLock(heap)) return 0;
    while (HeapWalk(heap,&e))
        if (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) bytes+=e.cbData;
    HeapUnlock(heap);
    return bytes;
}
// Learn 的 Tessellate 和 ComputeArea 描述同一填充。随机网格第 415 例：
// 自交后的小圈套在大圈里，奇偶填充要挖掉它。用共线三次段走曲线网格。
static int nested_mesh(void)
{
    S *s;
    Path *path=open_path(&s);
    P p={20,2},q={15,-12},rest[]={{8,3},{15,-9},{-12,0},{-15,18}};
    D2D1_BEZIER_SEGMENT c={p,q,q};
    float filled=0;
    ID2D1GeometrySink_BeginFigure(s,p,0);
    ID2D1GeometrySink_AddBezier(s,&c);
    ID2D1GeometrySink_AddLines(s,rest,4);
    ID2D1GeometrySink_EndFigure(s,1);
    HRESULT hr=finish(s);
    reset(0);
    if (SUCCEEDED(hr)) hr=ID2D1Geometry_ComputeArea((G *)path,NULL,100,&filled);
    if (SUCCEEDED(hr)) hr=ID2D1Geometry_Tessellate((G *)path,NULL,100,(ID2D1TessellationSink *)&mesh);
    DROP(path);
    printf("nested %08lx area=%.6g mesh=%.6g\n",hr,filled,area);
    return FAILED(hr) || !count || !isfinite(area) || !isfinite(filled) || fabs(area-filled)>.001;
}

static int stress(void)
{
    double worst=0;
    unsigned bad=0;
    silent=1;
    if (nested_mesh()) return 1;
    for (int pass=0;pass<3;pass++)
    {
        seed=0x151d2d;
        for (int n=0;n<20000;n++)
        {
            G *a=random_path(n),*b=random_path(n+1);
            float x=0,y=0;
            double u,v,err;
            HRESULT hr;
            if (!a || !b) { printf("create %d\n",n); return 2; }
            hr=ID2D1Geometry_ComputeArea(a,NULL,.25f,&x);
            hr|=ID2D1Geometry_ComputeArea(b,NULL,.25f,&y);
            for (int k=0;k<2;k++)
            {
                recording=inputs+k;
                recording->n=recording->flags=0;
                hr|=ID2D1Geometry_Simplify((k?b:a),D2D1_GEOMETRY_SIMPLIFICATION_OPTION_LINES,NULL,.25f,DEST);
            }
            recording=NULL;
            combining=1;
            reset(0);
            hr|=ID2D1Geometry_CombineWithGeometry(a,b,0,NULL,.25f,DEST);
            u=fabs(area);
            reset(0);
            hr|=ID2D1Geometry_CombineWithGeometry(a,b,1,NULL,.25f,DEST);
            v=fabs(area);
            combining=0;
            reset(0);
            hr|=ID2D1Geometry_Widen(a,1+n%5,NULL,NULL,.25f,DEST);
            err=fabs(u+v-(double)x-y);
            if (FAILED(hr) || !isfinite(err) || !isfinite(area) || err>.001 || v>fmin(x,y)+.001
                    || (x>0 && (!count || !area)))
            {
                if (++bad<=8) printf("case %d %08lx %.6g %.6g %.6g %.6g %.6g\n",n,hr,x,y,u,v,area);
            }
            worst=fmax(worst,err);
            DROP(a); DROP(b);
            if ((n+1)%5000==0)
            {
                printf("pass=%d pairs=%d bad=%u max=%.6g heap=%llu\n",pass+1,n+1,bad,worst,heap_bytes());
                fflush(stdout);
            }
        }
    }
    return bad!=0;
}

// 非有限坐标和极小容差只在本地压力模式单独试，避免拖住 Windows 正常题。
static void limits(void)
{
    float values[]={NAN,INFINITY,-INFINITY,FLT_MAX};
    for (int i=0;i<4;i++)
    {
        S *s;
        Path *path=open_path(&s);
        D2D1_RECT_F r;
        D2D1_MATRIX_3X2_F m=matrix;
        D2D1_BEZIER_SEGMENT c={{3,4},{10,values[i]},{1,2}};
        HRESULT hr;
        m._11=values[i];
        ID2D1GeometrySink_BeginFigure(s,PT(0,0),0);
        ID2D1GeometrySink_AddBezier(s,&c);
        ID2D1GeometrySink_EndFigure(s,1);
        hr=finish(s);
        printf("limit %d close=%08lx bounds=%08lx simplify=%08lx\n",i,hr,
                ID2D1Geometry_GetBounds(shape[1],&m,&r),
                ID2D1Geometry_Simplify(shape[7],1,NULL,FLT_MIN,DEST));
        DROP(path);
    }
}

int main(int argc,char **argv)
{
    SetErrorMode(SEM_FAILCRITICALERRORS|SEM_NOGPFAULTERRORBOX);
    if (!prepare()) return 1;
    if (argc==4 && !strcmp(argv[1],"child"))
    {
        unsigned i=atoi(argv[2]),k=atoi(argv[3]);
        if (i>=20 || k>17 || (k==17 && i!=3)) return 2;
        return missing(shape[i],k);
    }
    int rc=0;
    if (argc==2 && !strcmp(argv[1],"bench")) bench();
    else if (argc==2 && !strcmp(argv[1],"limits")) limits();
    else if (argc==2 && !strcmp(argv[1],"stress")) rc=stress();
    else
    {
        for (int i=0;i<20;i++)
        {
            for (int j=0;j<6;j++) ask(i,j);
            fflush(stdout);
        }
        if (argc==1)
            for (int i=0;i<=12;i++)
                if (i<4 || i>=11) children(i);
        puts("END");
    }
    for (int i=0;i<20;i++) DROP(shape[i]);
    DROP(factory);
    return rc;
}
