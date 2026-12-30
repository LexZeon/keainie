/* SPDX-License-Identifier: MIT
 * 据微软 LinearGradientBrush 的两个矩形角度构造函数、RotateTransform、
 * PathGradientBrush::SetTransform 和 MatrixOrder。默认打印真机题，--check 核对等价画法。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lole32 */
#include <windows.h>
#include <stdio.h>
#include <math.h>
#include <string.h>

typedef struct { float x,y; } PointF;
typedef struct { float x,y,w,h; } RectF;
typedef struct { int x,y,w,h; } RectI;
typedef struct { float a,b,c,d,x,y; } Affine;

int WINAPI GdiplusStartup(ULONG_PTR *, const void *, void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
int WINAPI GdipCreateBitmapFromScan0(int,int,int,int,BYTE *,void **);
int WINAPI GdipGetImageGraphicsContext(void *,void **);
int WINAPI GdipSetWorldTransform(void *,void *);
int WINAPI GdipSetClipRectI(void *,int,int,int,int,int);
int WINAPI GdipFillRectangleI(void *,void *,int,int,int,int);
int WINAPI GdipDeleteGraphics(void *);
int WINAPI GdipDisposeImage(void *);
int WINAPI GdipCreateMatrix2(float,float,float,float,float,float,void **);
int WINAPI GdipGetMatrixElements(void *,float *);
int WINAPI GdipRotateMatrix(void *,float,int);
int WINAPI GdipDeleteMatrix(void *);
int WINAPI GdipCreateLineBrushFromRectWithAngleI(const RectI *,DWORD,DWORD,float,BOOL,int,void **);
int WINAPI GdipCreateLineBrushFromRectWithAngle(const RectF *,DWORD,DWORD,float,BOOL,int,void **);
int WINAPI GdipGetLineTransform(void *,void *);
int WINAPI GdipSetLineTransform(void *,void *);
int WINAPI GdipRotateLineTransform(void *,float,int);
int WINAPI GdipResetLineTransform(void *);
int WINAPI GdipCreatePath2(const PointF *,const BYTE *,int,int,void **);
int WINAPI GdipDeletePath(void *);
int WINAPI GdipCreatePathGradientFromPath(void *,void **);
int WINAPI GdipSetPathGradientCenterPoint(void *,const PointF *);
int WINAPI GdipSetPathGradientCenterColor(void *,DWORD);
int WINAPI GdipSetPathGradientSurroundColorsWithCount(void *,const DWORD *,int *);
int WINAPI GdipSetPathGradientTransform(void *,void *);
int WINAPI GdipGetPathGradientTransform(void *,void *);
int WINAPI GdipResetPathGradientTransform(void *);
int WINAPI GdipCloneBrush(void *,void **);
int WINAPI GdipDeleteBrush(void *);

#define N(a) ((int)(sizeof(a)/sizeof((a)[0])))
enum { W=80, H=64, STRIDE=W+3, ARGB=0x26200a };
typedef struct { DWORD px[H+2][STRIDE]; } Surface;
static Surface left,right;
static const Affine identity={1,0,0,1,0,0}, world={1,.25f,-.25f,1,12,-6};
static int total, bad, checking, errors, guard, cases, failed, pixels, matrices;
static const float angles[]={0,30,45,90,135,180,270,-35,375.5f};
static const RectI rects[]={{0,0,32,32},{7,5,40,20},{-4,-8,16,48}};

static int matrix(Affine m,void **out)
{
    return GdipCreateMatrix2(m.a,m.b,m.c,m.d,m.x,m.y,out);
}

static int read_matrix(void *brush,int path,float *v)
{
    void *m=NULL;
    int s=matrix(identity,&m);
    if (!s) s=path?GdipGetPathGradientTransform(brush,m):GdipGetLineTransform(brush,m);
    if (!s) s=GdipGetMatrixElements(m,v);
    if (m) GdipDeleteMatrix(m);
    return s;
}

/* 画在调用者的带行尾空隙的缓冲区。分块模拟只刷新部分窗口。 */
static int paint(void *brush,Surface *out,int use_world,int clip,int split)
{
    void *image=NULL,*g=NULL,*m=NULL;
    memset(out,0xa5,sizeof(*out));
    for (int y=1;y<=H;y++) memset(out->px[y],0,W*sizeof(DWORD));
    int s=GdipCreateBitmapFromScan0(W,H,STRIDE*4,ARGB,(BYTE *)out->px[1],&image);
    if (!s) s=GdipGetImageGraphicsContext(image,&g);
    if (!s && clip) s=GdipSetClipRectI(g,13,11,47,34,0);
    if (!s && use_world) s=matrix(world,&m);
    if (!s && m) s=GdipSetWorldTransform(g,m);
    if (!s && !split) s=GdipFillRectangleI(g,brush,-64,-64,224,192);
    if (!s && split) {
        for (int y=0;y<H && !s;y+=19)
            for (int x=0;x<W && !s;x+=27)
                s=GdipFillRectangleI(g,brush,x,y,27,19);
    }
    if (m) GdipDeleteMatrix(m);
    if (g) GdipDeleteGraphics(g);
    if (image) GdipDisposeImage(image);
    for (int y=0;y<H+2;y++) for (int x=0;x<STRIDE;x++) {
        if (!y || y>H || x>=W) guard+=out->px[y][x]!=0xa5a5a5a5;
        else if (clip && (x<13 || x>=60 || y<=11 || y>45)) guard+=out->px[y][x]!=0;
    }
    return s;
}

static void compare(void *a,void *b,int path,int use_world,int clip,int split,int op)
{
    float va[6]={0},vb[6]={0};
    int ma=read_matrix(a,path,va), mb=read_matrix(b,path,vb);
    int sa=paint(a,&left,use_world,clip,split), sb=paint(b,&right,use_world,clip,0);
    int diff=0, visible=0, mismatch=0;
    if (!path) for (int i=0;i<6;i++)
        mismatch|=!(fabsf(va[i]-vb[i])<0.0001f);
    for (int y=1;y<=H;y++) for (int x=0;x<W;x++) {
        diff+=left.px[y][x]!=right.px[y][x];
        visible+=right.px[y][x]!=0;
    }
    if (!checking) {
        printf("op=%d get=%d/%d fill=%d/%d m=",op,ma,mb,sa,sb);
        for (int i=0;i<6;i++) printf(" %.5f",va[i]);
        printf(" diff=%d visible=%d p=%08lx/%08lx q=%08lx/%08lx\n",diff,visible,
               left.px[21][25],right.px[21][25],left.px[31][43],right.px[31][43]);
    }
    ++cases;
    pixels+=diff;
    matrices+=mismatch;
    errors+=!!(op || ma || mb || sa || sb || !visible);
    failed+=!!(op || ma || mb || sa || sb || !visible || mismatch || diff);
}

static void summary(const char *name)
{
    if (checking) printf("%s cases=%d failed=%d matrices=%d pixels=%d\n",name,cases,failed,matrices,pixels);
    total+=cases; bad+=failed;
    cases=failed=matrices=pixels=0;
}

static int line(RectI r,float angle,int scale,int integer,int wrap,void **out)
{
    RectF f={r.x,r.y,r.w,r.h};
    if (integer) return GdipCreateLineBrushFromRectWithAngleI(&r,0xff120abc,0xffffef08,angle,scale,wrap,out);
    return GdipCreateLineBrushFromRectWithAngle(&f,0xff120abc,0xffffef08,angle,scale,wrap,out);
}

static void lines(void)
{
    for (int i=0;i<N(rects);i++) for (int j=0;j<N(angles);j++)
    for (int scale=0;scale<2;scale++) for (int wrap=0;wrap<4;wrap++) {
        void *a=NULL,*b=NULL;
        if (!checking && (i!=1 || wrap || j>4)) continue;
        if (line(rects[i],angles[j],scale,1,wrap,&a) || line(rects[i],angles[j],scale,0,wrap,&b))
            ++errors;
        else {
            if (!checking) printf("angle=%.1f scale=%d ",angles[j],scale);
            compare(a,b,0,wrap&1,wrap>>1,0,0);
        }
        if (a) GdipDeleteBrush(a);
        if (b) GdipDeleteBrush(b);
    }
}

static void rotate(void)
{
    const Affine base={1.25f,.25f,-.5f,1,15,4};
    for (int j=0;j<N(angles);j++) for (int order=0;order<2;order++) {
        void *a=NULL,*b=NULL,*m=NULL,*src=NULL;
        if (!checking && j!=3) continue;
        int s=line(rects[1],0,0,0,0,&src) || matrix(base,&m) || GdipSetLineTransform(src,m)
            || GdipCloneBrush(src,&a) || GdipCloneBrush(src,&b) || GdipRotateMatrix(m,angles[j],order)
            || GdipSetLineTransform(b,m);
        if (!s) {
            int op=GdipRotateLineTransform(a,angles[j],order);
            if (!checking) printf("rotate=%.1f order=%d ",angles[j],order);
            compare(a,b,0,1,1,0,op);
            if (checking) {
                s=GdipResetLineTransform(a) || GdipResetLineTransform(b);
                if (!s) compare(a,b,0,0,0,0,0);
            }
        }
        errors+=s;
        if (src) GdipDeleteBrush(src);
        if (a) GdipDeleteBrush(a);
        if (b) GdipDeleteBrush(b);
        if (m) GdipDeleteMatrix(m);
    }
}

static void tiles(void)
{
    for (int i=0;i<N(rects);i++) for (int j=0;j<N(angles);j++) {
        void *a=NULL;
        if (!checking && (i!=1 || j!=1)) continue;
        if (line(rects[i],angles[j],1,0,0,&a)) ++errors;
        else {
            if (!checking) printf("tiles angle=%.1f ",angles[j]);
            compare(a,a,0,0,0,1,0);
            GdipDeleteBrush(a);
        }
    }
}

static PointF map(Affine m,PointF p)
{
    return (PointF){m.a*p.x+m.c*p.y+m.x,m.b*p.x+m.d*p.y+m.y};
}

/* 对照组直接改所有顶点、控制点和中心，画刷矩阵留单位阵。 */
static int path_brush(int shape,Affine m,void **out)
{
    static const PointF points[][5]={
        {{8,6},{44,6},{44,38},{8,38}},
        {{6,8},{46,12},{36,42},{14,38}},
        {{6,38},{6,-4},{48,-4},{48,38},{26,42}}
    };
    static const BYTE types[][5]={{0,1,1,129},{0,1,1,129},{0,3,3,3,129}};
    static const DWORD edge[]={0xff44aa11,0xff0066ff,0xffff8833,0xff8800ff};
    PointF p[5],center=map(m,(PointF){23,20});
    void *path=NULL;
    int count=shape==2?5:4, colors=shape==1?4:1;
    for (int i=0;i<count;i++) p[i]=map(m,points[shape][i]);
    int s=GdipCreatePath2(p,types[shape],count,0,&path);
    if (!s) s=GdipCreatePathGradientFromPath(path,out);
    if (path) GdipDeletePath(path);
    if (!s) s=GdipSetPathGradientCenterPoint(*out,&center);
    if (!s) s=GdipSetPathGradientCenterColor(*out,0xffff0022);
    if (!s) s=GdipSetPathGradientSurroundColorsWithCount(*out,edge,&colors);
    return s;
}

static void paths(void)
{
    const Affine transforms[]={
        {1,0,0,1,20,10},{0,1,-1,0,57,2},{1.5f,0,0,.75f,2,12},
        {-1,0,0,1,64,5},{1,.25f,.5f,1,-7,0},{.75f,-.5f,.5f,.75f,4,18},
        {1,0,0,1,-10,-7},{1,0,0,1,.5f,.25f}
    };
    for (int i=0;i<N(transforms);i++) for (int shape=0;shape<3;shape++)
    for (int w=0;w<2;w++) for (int clip=0;clip<2;clip++) {
        void *a=NULL,*b=NULL,*m=NULL,*copy=NULL,*original=NULL;
        if (!checking && (shape || clip || i>1)) continue;
        int s=path_brush(shape,identity,&a) || path_brush(shape,transforms[i],&b)
            || matrix(transforms[i],&m) || GdipCloneBrush(a,&original)
            || GdipSetPathGradientTransform(a,m) || GdipCloneBrush(a,&copy)
            || GdipResetPathGradientTransform(a);
        if (!s) {
            if (!checking) printf("path=%d world=%d ",i,w);
            compare(copy,b,1,w,clip,0,0);
            if (checking) {
                compare(a,original,1,w,clip,0,0);
                if (!w && !clip) compare(copy,copy,1,0,0,1,0);
            }
        }
        errors+=s;
        if (copy) GdipDeleteBrush(copy);
        if (original) GdipDeleteBrush(original);
        if (a) GdipDeleteBrush(a);
        if (b) GdipDeleteBrush(b);
        if (m) GdipDeleteMatrix(m);
    }
}

/* 大坐标只用于本地边界检查。放大后左、右边界都在 INT 范围外，画布仍在矩形中间。
 * 另测整张移出画布，以及恢复原矩阵后同一支画刷能否继续用。 */
static void edges(void)
{
    const float k=536870912.0f;
    const Affine transforms[]={
        {k,0,0,1,-23*k,0},{1,0,0,k,0,-20*k},{k,0,0,k,-23*k,-20*k},
        {1,0,0,1,8*k,0},{1,0,0,1,-8*k,0},{1,0,0,1,0,8*k},{1,0,0,1,0,-8*k}
    };
    for (int i=0;i<N(transforms);i++) {
        void *a=NULL,*m=NULL;
        int n=0;
        int s=path_brush(0,identity,&a) || matrix(transforms[i],&m)
            || GdipSetPathGradientTransform(a,m) || paint(a,&left,0,0,0);
        if (!s) {
            for (int y=1;y<=H;y++) for (int x=0;x<W;x++) n+=left.px[y][x]!=0;
            int expected=i==0?W*32:i==1?H*36:i==2?W*H:0;
            if (n!=expected) printf("edge=%d visible=%d expected=%d\n",i,n,expected);
            s=n!=expected;
        }
        if (a && (GdipResetPathGradientTransform(a) || paint(a,&right,0,0,0)
                  || right.px[21][23]!=0xffff0022)) s=1;
        ++cases;
        failed+=s;
        if (m) GdipDeleteMatrix(m);
        if (a) GdipDeleteBrush(a);
    }
}

int main(int argc,char **argv)
{
    struct { UINT version; void *hook; BOOL thread,codecs; } start={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    if (argc>2 || (argc==2 && strcmp(argv[1],"--check"))) return 2;
    checking=argc==2;
    if (FAILED(CoInitialize(NULL)) || GdiplusStartup(&token,&start,NULL)) return 2;
    if (checking) { edges(); summary("edges"); }
    lines(); summary("angle");
    rotate(); summary("rotate");
    paths(); summary("path");
    tiles(); summary("tiles");
    printf("total cases=%d failed=%d errors=%d guard=%d\n",total,bad,errors,guard);
    GdiplusShutdown(token);
    CoUninitialize();
    return guard || (checking && (bad || errors));
}
