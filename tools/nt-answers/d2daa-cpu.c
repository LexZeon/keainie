/* SPDX-License-Identifier: LGPL-2.1-or-later
 * d2daa.c、d2ddash.c 的无设备重放。只替换接口和画布，走绘制用的拉直、扩边和扫描。 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdbool.h>
#include <float.h>
#include <math.h>
#include <time.h>
#define D2D_RASTER_TEST
#define TRUE 1
#define FALSE 0
#define FAILED(x) ((x)<0)
#define SUCCEEDED(x) ((x)>=0)
#define max(a,b) ((a)>(b)?(a):(b))
enum { S_OK, S_FALSE, E_INVALIDARG=-1, E_OUTOFMEMORY=-2, D2DERR_WRONG_STATE=-3 };
typedef int BOOL,HRESULT,UINT32,D2D1_PATH_SEGMENT,D2D1_FILL_MODE,D2D1_CAP_STYLE,D2D1_LINE_JOIN;
enum { D2D1_CAP_STYLE_FLAT,D2D1_CAP_STYLE_SQUARE,D2D1_CAP_STYLE_ROUND,D2D1_CAP_STYLE_TRIANGLE };
enum { D2D1_LINE_JOIN_MITER,D2D1_LINE_JOIN_BEVEL,D2D1_LINE_JOIN_ROUND };
enum { D2D1_FILL_MODE_ALTERNATE,D2D1_FILL_MODE_WINDING };
enum { D2D1_STROKE_TRANSFORM_TYPE_FIXED=1,D2D1_STROKE_TRANSFORM_TYPE_HAIRLINE };
enum { D2D1_PATH_SEGMENT_FORCE_UNSTROKED=1,D2D1_PATH_SEGMENT_FORCE_ROUND_LINE_JOIN,D2D_GEOMETRY_STATE_CLOSED };
typedef struct { float x,y; } D2D1_POINT_2F;
typedef struct { float left,top,right,bottom; } D2D1_RECT_F;
typedef struct { float _11,_12,_21,_22,_31,_32; } D2D1_MATRIX_3X2_F;
typedef struct { D2D1_POINT_2F point; float radiusX,radiusY; } D2D1_ELLIPSE;
typedef struct { D2D1_RECT_F rect; float radiusX,radiusY; } D2D1_ROUNDED_RECT;
typedef struct { D2D1_POINT_2F point1,point2,point3; } D2D1_BEZIER_SEGMENT;
typedef struct { D2D1_POINT_2F point1,point2; } D2D1_QUADRATIC_BEZIER_SEGMENT;
typedef struct { D2D1_POINT_2F point; struct {float width,height;} size; float rotationAngle; unsigned arcSize,sweepDirection; } D2D1_ARC_SEGMENT;
typedef void ID2D1SimplifiedGeometrySink,ID2D1StrokeStyle;
#define ID2D1SimplifiedGeometrySink_SetSegmentFlags(...) exit(2)
#define ID2D1SimplifiedGeometrySink_BeginFigure(...) exit(2)
#define ID2D1SimplifiedGeometrySink_AddLines(...) exit(2)
#define ID2D1SimplifiedGeometrySink_AddBeziers(...) exit(2)
#define ID2D1SimplifiedGeometrySink_EndFigure(...) exit(2)
#define ID2D1SimplifiedGeometrySink_SetFillMode(...) exit(2)
#define ID2D1StrokeStyle_GetStartCap(s) 0
#define ID2D1StrokeStyle_GetEndCap(s) 0
#define ID2D1StrokeStyle_GetDashCap(s) 0
#define ID2D1StrokeStyle_GetLineJoin(s) 0
#define ID2D1StrokeStyle_GetMiterLimit(s) 10
#define ID2D1StrokeStyle_GetDashOffset(s) 0
#define ID2D1StrokeStyle_GetDashesCount(s) 2
#define ID2D1StrokeStyle_GetDashes(s,p,n) ((p)[0]=(p)[1]=2)
#define TABLE(x) struct ID2D1##x##Vtbl {int unused;}
TABLE(RectangleGeometry); TABLE(RoundedRectangleGeometry); TABLE(EllipseGeometry);
TABLE(PathGeometry1); TABLE(TransformedGeometry); TABLE(GeometryGroup);
#include "geom_stream.h"
struct d2d_geometry
{
    struct {const void *lpVtbl;} ID2D1Geometry_iface;
    union {
        struct { D2D1_RECT_F rect; } rectangle;
        struct { D2D1_ELLIPSE ellipse; } ellipse;
        struct { D2D1_ROUNDED_RECT rounded_rect; } rounded_rectangle;
        struct { D2D1_MATRIX_3X2_F transform; void *src_geometry; } transformed;
        struct { unsigned geometry_count; void **src_geometries; int fill_mode; } group;
        struct { int fill_mode,state; size_t command_count; struct geom_command *commands; } path;
    } u;
};
static const D2D1_MATRIX_3X2_F identity={1,0,0,1,0,0};
static void d2d_matrix_multiply(D2D1_MATRIX_3X2_F *a,const D2D1_MATRIX_3X2_F *b)
{
    /* 题目固定 96 DPI，不用嵌套变换。 */
    if (memcmp(b,&identity,sizeof(*b))) exit(2);
}
static int d2d_array_reserve(void **p,size_t *cap,size_t n,size_t size)
{
    if (n<=*cap) return 1;
    void *q=realloc(*p,(*cap=n*2+8)*size);
    if (q) *p=q;
    return !!q;
}
#include "geom_flat.h"
#include "geom_stroke.h"
#include "geom_raster.h"

static unsigned char px[48][96],layer[48][96];
static bool mask;
static struct aa_box clip;
static int mode,W=24,H=16;
static geom_matrix m;
static struct geom_command cmd[2010];
static struct d2d_geometry poly(const D2D1_POINT_2F *p,int n,int closed,int winding)
{
    struct d2d_geometry g={{&d2d_path_geometry_vtbl}};
    g.u.path.state=D2D_GEOMETRY_STATE_CLOSED;
    g.u.path.commands=cmd;
    g.u.path.command_count=n+1;
    g.u.path.fill_mode=winding;
    for (int i=0;i<n;i++) cmd[i]=(struct geom_command){i?GEOM_LINE:GEOM_MOVE,0,0,{p[i]}};
    cmd[n]=(struct geom_command){GEOM_END,0,closed};
    return g;
}
static size_t paint(struct d2d_geometry g,float width,float opacity,int kind,int bench)
{
    struct aa_mesh a={clip,mode};
    int hr=d2d_raster_geometry(&a,&g,&m,&identity,width!=0,width,kind<0?NULL:&g,kind);
    if (hr==S_FALSE && !bench)
    {
        D2D1_RECT_F r=g.u.rectangle.rect;
        if (!aa_rectangle(&a,(struct aa_box){r.left,r.top,r.right,r.bottom})) exit(2);
    }
    if (hr<0) exit(2);
    if (!bench) for (size_t i=0;i<a.count;i+=6)
    {
        struct aa_vertex *v=a.vertices+i;

        for (int y=v->y;y<v[5].y;y++) for (int x=v->x;x<v[5].x;x++)
        {
            int src=mask ? (lroundf(layer[y][x]*opacity)*lroundf(v->coverage*255)+127)/255
                    : lroundf(v->coverage*opacity*255);
            px[y][x]=src+(px[y][x]*(255-src)+127)/255;
        }
    }
    free(a.vertices); free(a.edges);
    return a.count;
}
static void show(const char *name)
{
    for (int y=0;y<H;y++)
    {
        if (!memcmp(px[y],(char[96]){0},W)) continue;
        printf("%s/%02d\t",name,y);
        for (int x=0;x<W;x++) printf("%02x",px[y][x]);
        puts("");
    }
    memset(px,0,sizeof(px));
}
static struct d2d_geometry rect(float l,float t,float r,float b)
{
    return (struct d2d_geometry){{&d2d_rectangle_geometry_vtbl},.u.rectangle={{l,t,r,b}}};
}
static struct aa_box bounds(D2D1_RECT_F r,int hard)
{
    struct aa_box c={W,H,0,0};
    for (int i=0;i<4;i++)
    {
        geom_pt p=gmap(&m,gp(i&1?r.left:r.right,i&2?r.top:r.bottom));
        c.l=fmin(c.l,p.x); c.t=fmin(c.t,p.y); c.r=fmax(c.r,p.x); c.b=fmax(c.b,p.y);
    }
    if (hard) c=(struct aa_box){ceilf(c.l-.5f),ceilf(c.t-.5f),ceilf(c.r-.5f),ceilf(c.b-.5f)};
    return (struct aa_box){fmax(0,c.l),fmax(0,c.t),fmin(W,c.r),fmin(H,c.b)};
}
static void questions(void)
{
    char name[96];
    geom_matrix ms[]={identity,{.8f,.6f,-.6f,.8f,8,-4},{.5,0,0,.5,.25,.25},{2.5,0,0,2.5,-3,-2}};
    const char *by[]={"","转","半","大"};
    struct aa_box full={0,0,W,H};
    clip=full; m=identity;
    for (int i=0;i<=32;i++)
    {
        paint(rect(3+i/32.f,2,9+i/64.f,3+i/32.f),0,1,-1,0);
        sprintf(name,"方块挪%02d",i); show(name);
    }
    for (int i=0;i<=16;i++)
    {
        float l=3+i/16.f,r=9+i/32.f;
        D2D1_POINT_2F v[]={{l,2},{r,2},{r,l},{l,l}};
        paint(poly(v,4,1,0),0,1,-1,0);
        sprintf(name,"路径挪%02d",i); show(name);
    }
    for (int i=1;i<=8;i++)
    {
        paint(rect(4.3,2.2,4.3f+i/8.f,9.7),0,1,-1,0);
        sprintf(name,"细条%d",i); show(name);
    }
    for (mode=0;mode<2;mode++) for (int k=0;k<4;k++)
    {
        struct d2d_geometry r=rect(3.4,2.3,17.6,11.8);
        struct d2d_geometry e={{&d2d_ellipse_geometry_vtbl},.u.ellipse={{{10.3,7.6},6.7,4.9}}};
        struct d2d_geometry o={{&d2d_rounded_rectangle_geometry_vtbl},.u.rounded_rectangle={{r.u.rectangle.rect,4,3}}};
        D2D1_POINT_2F line[]={{2.2,3.1},{19.7,12.4}},flat[]={{2.2,3.1},{19.7,3.1}};
        D2D1_POINT_2F star[]={{10,1},{15,14},{2,5},{18,5},{4,14}};
        m=ms[k];
#define OUT(s) do {sprintf(name,"%s平滑%s/%s",mode?"不":"",by[k],s); show(name);} while(0)
#define ONE(s,g,w) do {paint(g,w,1,-1,0); OUT(s);} while(0)
        ONE("方",r,0); ONE("椭圆",e,0); ONE("圆角",o,0);
        ONE("方框",r,1); ONE("粗框",r,2.5); ONE("椭圆框",e,1); ONE("圆角框",o,1.5);
        ONE("斜线",poly(line,2,0,0),1); ONE("粗斜线",poly(line,2,0,0),3);
        ONE("平线",poly(flat,2,0,0),1); ONE("细线",poly(line,2,0,0),.3);
        ONE("星交替",poly(star,5,1,0),0); ONE("星绕",poly(star,5,1,1),0);
        for (int c=0;c<2;c++)
        {
            clip=bounds((D2D1_RECT_F){5.4,3.7,12.3,9.2},c);
            ONE(c?"裁1":"裁0",e,0);
        }
        clip=full;

        paint(r,0,1,-1,0); memcpy(layer,px,sizeof(px)); memset(px,0,sizeof(px));
        mask=true; paint(e,0,.5,-1,0); mask=false;

        OUT("层"); ONE("图",r,0);
    }
    m=identity; mode=0;
    struct d2d_geometry l=rect(2,2,6.5,5),r=rect(6.5,2,11,5);
    paint(l,0,.5,-1,0); show("半透明");
    paint(l,0,.5,-1,0); paint(r,0,.5,-1,0); show("半透明并排");
    paint(l,0,1,-1,0); paint(r,0,1,-1,0); show("并排");
    paint(l,0,1,-1,0); paint(l,0,1,-1,0); show("两回");
    puts("END");
}
/* d2ddash「线宽」每题按原次序两种变换，不能按名字去重。 */
static void dash(void)
{
    const char *names[]={"线","框","椭圆","圆角","折线","三角"};
    D2D1_POINT_2F line[]={{6.5,9.25},{88.25,37.5}},v[]={{8,40},{30,8},{52,38},{86,12}};
    geom_matrix ms[]={{1.5,0,0,1.5,-20,-10},{.5,.2,-.3,1.2,20,-4}};
    W=96; H=48; clip=(struct aa_box){0,0,W,H};
    for (int i=0;i<6;i++) for (int kind=0;kind<3;kind++) for (int j=0;j<2;j++)
    {
        m=ms[j];
        struct d2d_geometry g=rect(10.5,8.25,84,38.5);
        if (!i) g=poly(line,2,0,0);
        if (i==2) g=(struct d2d_geometry){{&d2d_ellipse_geometry_vtbl},.u.ellipse={{{48,24},36.5,16.25}}};
        if (i==3) g=(struct d2d_geometry){{&d2d_rounded_rectangle_geometry_vtbl},.u.rounded_rectangle={{g.u.rectangle.rect,14,9}}};
        if (i>=4) g=poly(v,i==4?4:3,i==5,0);
        paint(g,3,1,kind,0);
        printf("线宽%d/%s 00000000",kind,names[i]);
        for (int y=0;y<H;y+=8) for (int x=0;x<W;x+=8)
        {
            unsigned sum=0;
            for (int k=0;k<64;k++) sum+=px[y+k/8][x+k%8];
            printf(" %d:%08x",y/8*12+x/8,((sum+32)/64)*0x01010101u);
        }
        puts("");
        memset(px,0,sizeof(px));
    }
}

/* d2dspeed.c 同样的几何。没有设备，不含旧版由显卡执行的步骤。 */
static void bench(void)
{
    D2D1_POINT_2F line[2001];
    const char *name[]={"方块","圆角","大圆","折线"};
    for (int i=0;i<=2000;i++) line[i]=(D2D1_POINT_2F){10+i,512+300*sin(i*.03)};
    struct d2d_geometry shapes[]={rect(.25,.25,14.25,12.25),
        {{&d2d_rounded_rectangle_geometry_vtbl},.u.rounded_rectangle={{{.25,.25,14.25,12.25},3,3}}},
        {{&d2d_ellipse_geometry_vtbl},.u.ellipse={{{1024,512},500,500}}},poly(line,2001,0,0)};
    clip=(struct aa_box){0,0,2048,1024};
    for (int i=0;i<4;i++)
    {
        int n=i<2?10000:1, loops=i<2?1:10;
        size_t vertices=0;
        clock_t start=clock();
        for (int j=0;j<loops;j++) for (int k=0;k<n;k++)
        {
            m=identity;
            m._31=(k%125)*16; m._32=(k/125)*12;
            vertices+=paint(shapes[i],i==3?2:0,1,-1,1);
        }
        printf("%s %d %zu %.3f ms\n",name[i],n,vertices/loops,(clock()-start)*1000./CLOCKS_PER_SEC/loops);
    }
}
/* d2daa 星绕、星交替。重复奇数次，或正反各加同样多次，覆盖应保持不变。
 * 用原来的短路径作对照，跨过长路径分桶、子列字边界和非整点裁剪。 */
static int crossings(void)
{
    const D2D1_POINT_2F star[]={{70,-9},{121,77},{-3,25},{140,22},{19,73}};
    for (int winding=0;winding<2;winding++) for (int reverse=0;reverse<2;reverse++)
    {
        struct aa_mesh a[2]={0};
        for (int many=0;many<2;many++)
        {
            a[many].clip=(struct aa_box){3.25f,1.5f,129.75f,73.25f};
            a[many].winding=winding;
            for (int j=0;j<(many?129:1);j++) for (int i=0;i<5;i++)
            {
                int dir=reverse && j%2 ? -1 : 1;
                D2D1_POINT_2F p=star[i],q=star[(i+5+dir)%5];
                if (!aa_edge(a+many,p.x,p.y,q.x,q.y)) return 1;
            }
            if (!aa_scan(a+many) || !a[many].count) return 1;
        }
        if (a[0].count!=a[1].count || memcmp(a[0].vertices,a[1].vertices,a[0].count*sizeof(*a[0].vertices))) return 1;
        for (int i=0;i<2;i++) {free(a[i].vertices); free(a[i].edges);}
    }
    puts("长短路径、反向重合和两种填充的顶点一致");
    return 0;
}

/* d2dgeom 的 limits 和 d2daa 细条：退化输入、超大坐标、几万段、跨越视口。
 * 同时按逐格枚举独立验证矩形与路径，检查块之间没有重复覆盖。 */
static int stress(void)
{
    struct aa_mesh a={{0,0,24,16}};
    float bad[]={NAN,INFINITY,-INFINITY,FLT_MAX};
    for (int i=0;i<4;i++)
    {
        struct d2d_geometry g=rect(0,0,1,1);
        m=identity; m._11=bad[i];
        if (i<3 && d2d_raster_geometry(&a,&g,&m,&identity,0,0,NULL,0)>=0) return 1;
        if (i<3 && aa_edge(&a,bad[i],0,3,4)) return 1;
        if (i<3 && aa_rectangle(&a,(struct aa_box){0,0,bad[i],5})) return 1;
    }
    if (!aa_rectangle(&a,(struct aa_box){1e9,1e9,2e9,2e9}) || a.count) return 1;
    if (!aa_rectangle(&a,(struct aa_box){2,2,2,12}) || a.count) return 1;
    if (!aa_edge(&a,-1e9,-1e9,-1e9,1e9) || !aa_edge(&a,1e9,1e9,1e9,-1e9)
            || !aa_scan(&a) || a.count!=6 || a.vertices[5].x!=24 || a.vertices[5].y!=16) return 1;
    free(a.edges); free(a.vertices);
    m=identity;
    clip=(struct aa_box){0,0,24,16};
    struct d2d_geometry e={{&d2d_ellipse_geometry_vtbl},.u.ellipse={{{0,0},1e9,1e9}}};
    paint(e,0,1,-1,0);
    if (px[8][10]!=255) return 1;
    memset(px,0,sizeof(px));
    struct d2d_geometry path=poly(NULL,0,0,0);
    path.u.path.command_count=50002;
    struct geom_command *v=calloc(path.u.path.command_count,sizeof(*v));
    if (!v) return 1;
    path.u.path.commands=v;
    for (int i=0;i<=50000;i++) v[i]=(struct geom_command){i?GEOM_LINE:GEOM_MOVE,0,0,{{i/2500.f,i%2?11:2}}};
    v[50001]=(struct geom_command){GEOM_END,0,1};
    paint(path,0,1,-1,1);
    free(v);
    puts("非有限数、零面积、十亿坐标、50000 段通过");
    for (int hard=0;hard<2;hard++) for (int i=0;i<4096;i++)
    {
        int l=(i*17%256)-32,t=(i*31%192)-32,r=l+(i*37%224),b=t+(i*41%192),s=hard?1:8;
        struct aa_box box={l/16.f,t/16.f,r/16.f,b/16.f};
        for (int path=0;path<2;path++)
        {
            struct aa_mesh mesh={clip,hard};
            int actual[16][24]={0};
            if (!path)
            {
                if (!aa_rectangle(&mesh,box)) return 1;
            }
            else if (!aa_edge(&mesh,box.l,box.t,box.l,box.b) || !aa_edge(&mesh,box.r,box.b,box.r,box.t)
                    || !aa_scan(&mesh)) return 1;
            for (size_t j=0;j<mesh.count;j+=6)
            {
                struct aa_vertex *p=mesh.vertices+j;
                if (p->x<0 || p->y<0 || p[5].x>24 || p[5].y>16) return 1;
                for (int y=p->y;y<p[5].y;y++) for (int x=p->x;x<p[5].x;x++)
                {
                    if (actual[y][x]) return 1;
                    actual[y][x]=p->coverage*s*s;
                }
            }
            for (int y=0;y<16;y++) for (int x=0;x<24;x++)
            {
                int nx=0,ny=0;
                for (int j=0;j<s;j++)
                {
                    int u=x*16+(2*j+1)*8/s,h=y*16+(2*j+1)*8/s;
                    nx+=l<=u && u<r;
                    ny+=t<=h && h<b;
                }
                if (actual[y][x]!=nx*ny) return 1;
            }
            free(mesh.edges); free(mesh.vertices);
        }
    }
    puts("两种模式各 4096 个矩形与路径逐格一致");
    return crossings();
}

int main(int argc,char **argv)
{
    if (argc>1 && !strcmp(argv[1],"dash")) { dash(); puts("END"); }
    else if (argc>1 && !strcmp(argv[1],"bench")) bench();
    else if (argc>1 && !strcmp(argv[1],"stress")) return stress();
    else questions();
    return 0;
}
