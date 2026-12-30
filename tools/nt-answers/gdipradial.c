/* SPDX-License-Identifier: MIT
 * 据微软 PathGradientBrush、Pen、Graphics::EnumerateMetafile 和 [MS-EMFPLUS]。
 * 默认卷问真机画刷记录和像素。--check 另按公开格式拼一份记录，与底座逐字节比。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { int x,y,w,h; } Rect;
typedef BOOL (CALLBACK *Visit)(int,UINT,UINT,const BYTE *,void *);
#define API(name,...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(DisposeImage,void *);
typedef struct { float x,y; } Point;
API(CreatePathGradientFromPath,void *,void **);
API(CreatePathGradient,const Point *,int,int,void **);
API(AddPathEllipse,void *,float,float,float,float);
API(GetPointCount,void *,int *);
API(GetPathPoints,void *,Point *,int);
API(GetPathTypes,void *,BYTE *,int);
API(SetPathGradientWrapMode,void *,int);
API(SetPathGradientGammaCorrection,void *,BOOL);
API(SetPathGradientFocusScales,void *,float,float);
API(SetPathGradientCenterPoint,void *,const Point *);
API(SetPathGradientCenterColor,void *,DWORD);
API(SetPathGradientSurroundColorsWithCount,void *,const DWORD *,int *);
API(SetPathGradientPresetBlend,void *,const DWORD *,const float *,int);
API(SetPathGradientBlend,void *,const float *,const float *,int);
API(SetPathGradientTransform,void *,void *);
API(CreateMatrix2,float,float,float,float,float,float,void **);
API(DeleteMatrix,void *);
API(DeleteBrush,void *);
API(CreatePen2,void *,float,int,void **);
API(DeletePen,void *);
API(GetImageGraphicsContext,void *,void **);
API(DeleteGraphics,void *);
API(SetPageUnit,void *,int);
API(FillRectangleI,void *,void *,int,int,int,int);
API(FillEllipseI,void *,void *,int,int,int,int);
API(DrawEllipseI,void *,void *,int,int,int,int);
API(CreatePath,int,void **);
API(AddPathPolygonI,void *,const POINT *,int);
API(FillPath,void *,void *,void *);
API(DrawPath,void *,void *,void *);
API(DeletePath,void *);
API(DrawRectangleI,void *,void *,int,int,int,int);
API(RecordMetafileI,HDC,int,const Rect *,int,const WCHAR *,void **);
API(GetHemfFromMetafile,void *,HENHMETAFILE *);
API(CreateMetafileFromEmf,HENHMETAFILE,BOOL,void **);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);

enum { W=36,H=28,PITCH=W+3,PIXEL=2,ARGB=0x26200a };
typedef DWORD Canvas[H+2][PITCH];
static const Rect frame={0,0,W,H};
static const float transforms[][6]={
    {1,0,0,1,0,0},{1,0,0,1,2,1},{0,1,-1,0,30,-3},{0.875f,0,0,0.875f,2,1}
};
static const char *names[]={"rect","ellipse","path","pen-rect","pen-ellipse","pen-path"};
static int check,cases,failed,rejected,wrong,objects,bad,empty,errors,guard;
static void *path;
static const Point triangle[]={{1.5f,1},{35,6},{15,27}};
static const Point center={17.25f,13};
static const DWORD edge[]={0x8f123456,0xff321234,0xff869101,0xff060809};
static const DWORD colors[]={0xff884422,0xff302111,0x60998979,0xf0533503};
static const float positions[]={0,0.25f,0.875f,1},stops[]={0,0.25f,1},factors[]={0.125f,1,0.5f};
static int cuts,accepted;
struct trial {
    void *mf;
    int shape,play,seen;
    DWORD data[96];
    UINT words;
};

static DWORD bits(float f)
{
    DWORD d;
    memcpy(&d,&f,4);
    return d;
}

/* [MS-EMFPLUS] 2.2.2.29、30。整点用有符号短数，曲线和三角形用浮点。
 * 逐项核对笔内和独立画刷，路径类型末端补到四字节。 */
static void expect(struct trial *t,int boundary,int matrix,int blend,int wrap,int n,
                   int count,const Point *pts,const BYTE *types)
{
    DWORD *p=t->data;
    *p++=0xdbc01002;
    *p++=3;
    *p++=1|(matrix?2:0)|(blend==1?4:blend==2?8:0)|(wrap%2?64:0)|(wrap==2?128:0);
    *p++=wrap;
    *p++=0xffff1099;
    *p++=bits(center.x);
    *p++=bits(center.y);
    *p++=n;
    for (int i=0;i<n;i++) *p++=edge[i];
    *p++=12+count*(boundary?8:4)+((count+3)&~3);
    *p++=0xdbc01002;
    *p++=count;
    *p++=boundary?0:0x4000;
    for (int i=0;i<count;i++) {
        if (!boundary) *p++=(WORD)pts[i].x|((DWORD)(WORD)pts[i].y<<16);
        else { *p++=bits(pts[i].x); *p++=bits(pts[i].y); }
    }
    memcpy(p,types,count);
    p+=(count+3)/4;
    if (matrix) for (int i=0;i<6;i++) *p++=bits(transforms[matrix][i]);
    if (blend) {
        /* 文件从中心往外量，接口从外往中心量。按手算的位置核对。 */
        static const float distances[][4]={{0,0.125f,0.75f,1},{0,0.75f,1}};
        int m=blend==1?4:3;
        *p++=m;
        for (int i=0;i<m;i++) *p++=bits(distances[blend-1][i]);
        for (int i=m-1;i>=0;i--) *p++=blend==1?colors[i]:bits(factors[i]);
    }
    if (wrap%2) { *p++=2; *p++=bits(0.25f); *p++=bits(0.75f); }
    t->words=(UINT)(p-t->data);
}

static BOOL CALLBACK visit(int type,UINT flags,UINT size,const BYTE *p,void *ctx)
{
    struct trial *t=ctx;
    if (type==0x4008 && (flags>>8)==(t->shape>=3?2u:1u)) {
        UINT off=t->shape>=3?24:0;
        t->seen++;
        objects++;
        if (!check) {
            printf("object=%x/%u",flags,size);
            for (UINT i=0;i<size/4;i++) {
                DWORD d;
                memcpy(&d,p+4*i,4);
                printf(" %08lx",d);
            }
            printf("\n");
        } else if (size!=off+t->words*4 || !p || memcmp(p+off,t->data,t->words*4)) bad++;
        else if (!t->shape && (t->data[2]&0x47)==0x47) {
            /* 只在底座自测。各字段中途截断，随后用同一编号重放完整记录。 */
            for (UINT i=1;i<size;i++) {
                cuts++;
                accepted+=!GdipPlayMetafileRecord(t->mf,type,flags,i,p);
            }
        }
    }
    if (!t->play) t->play=GdipPlayMetafileRecord(t->mf,type,flags,size,p);
    return TRUE;
}

static int draw(void *g,void *b,int shape)
{
    switch (shape) {
    case 0: return GdipFillRectangleI(g,b,2,2,31,23);
    case 1: return GdipFillEllipseI(g,b,2,2,31,23);
    case 2: return GdipFillPath(g,b,path);
    case 3: return GdipDrawRectangleI(g,b,4,4,26,18);
    case 4: return GdipDrawEllipseI(g,b,2,2,24,16);
    default: return GdipDrawPath(g,b,path);
    }
}

static int canvas(Canvas c,void **bitmap,void **g)
{
    int s;
    memset(c,0x55,sizeof(Canvas));
    for (int y=1;y<=H;y++) memset(c[y],0,W*4);
    s=GdipCreateBitmapFromScan0(W,H,PITCH*4,ARGB,(BYTE *)c[1],bitmap);
    if (!s) s=GdipGetImageGraphicsContext(*bitmap,g);
    if (!s) s=GdipSetPageUnit(*g,PIXEL);
    return s;
}

#define TRY(call) do { if ((s=(call))) { printf("error line=%d status=%d\n",__LINE__,s); errors++; goto done; } } while (0)

static void run(HDC dc,int type,int shape,int boundary,int blend,int matrix,int wrap)
{
    struct trial t={.shape=shape};
    DWORD hash=0;
    Canvas ref,out;
    Point pts[16];
    BYTE types[16]={0,1,1};
    void *brush=NULL,*outline=NULL,*m=NULL,*pen=NULL,*mf=NULL,*rec=NULL;
    void *a=NULL,*b=NULL,*ga=NULL,*gb=NULL,*ink;
    HENHMETAFILE emf=NULL;
    const float *f=transforms[matrix];
    int initial=errors+guard+bad,s,record=-1,diff=0,paint=0,count=3;
    int n=wrap%2?(boundary==2?3:4):1;
    cases++;
    if (boundary==2) {
        memcpy(pts,triangle,sizeof(triangle));
        TRY(GdipCreatePathGradient(triangle,3,wrap,&brush));
    } else {
        TRY(GdipCreatePath(0,&outline));
        if (boundary) TRY(GdipAddPathEllipse(outline,1.5f,1,33,26));
        else {
            const POINT corners[]={{-1,0},{36,0},{36,28},{-1,28}};
            TRY(GdipAddPathPolygonI(outline,corners,4));
        }
        TRY(GdipGetPointCount(outline,&count));
        if (count<2 || count>16) { errors++; goto done; }
        TRY(GdipGetPathPoints(outline,pts,count));
        TRY(GdipGetPathTypes(outline,types,count));
        TRY(GdipCreatePathGradientFromPath(outline,&brush));
        TRY(GdipSetPathGradientWrapMode(brush,wrap));
    }
    TRY(GdipSetPathGradientCenterPoint(brush,&center));
    TRY(GdipSetPathGradientCenterColor(brush,0xffff1099));
    TRY(GdipSetPathGradientSurroundColorsWithCount(brush,edge,&n));
    if (blend==1 || blend==3) TRY(GdipSetPathGradientPresetBlend(brush,colors,positions,4));
    if (blend==2 || blend==3) TRY(GdipSetPathGradientBlend(brush,factors,stops,3));
    if (wrap%2) TRY(GdipSetPathGradientFocusScales(brush,0.25f,0.75f));
    if (blend==4) TRY(GdipSetPathGradientFocusScales(brush,0,0.75f));
    if (wrap==2) TRY(GdipSetPathGradientGammaCorrection(brush,TRUE));
    TRY(GdipCreateMatrix2(f[0],f[1],f[2],f[3],f[4],f[5],&m));
    TRY(GdipSetPathGradientTransform(brush,m));
    if (check && blend<3) expect(&t,boundary,matrix,blend,wrap,n,count,pts,types);
    if (shape>=3) TRY(GdipCreatePen2(brush,4,PIXEL,&pen));
    ink=pen?pen:brush;
    TRY(canvas(ref,&a,&ga));
    TRY(canvas(out,&b,&gb));
    TRY(GdipRecordMetafileI(dc,type,&frame,PIXEL,NULL,&mf));
    TRY(GdipGetImageGraphicsContext(mf,&rec));
    TRY(GdipSetPageUnit(rec,PIXEL));
    if (matrix%2) TRY(draw(ga,ink,shape));
    record=draw(rec,ink,shape);
    if (record) rejected++;
    if (!(matrix%2)) TRY(draw(ga,ink,shape));
    if (pen) { GdipDeletePen(pen); pen=NULL; }
    TRY(GdipSetPathGradientCenterColor(brush,0));
    GdipDeleteBrush(brush); brush=NULL;
    if (outline) { GdipDeletePath(outline); outline=NULL; }
    s=GdipDeleteGraphics(rec); rec=NULL;
    TRY(s);
    TRY(GdipGetHemfFromMetafile(mf,&emf));
    GdipDisposeImage(mf); mf=NULL;
    TRY(GdipCreateMetafileFromEmf(emf,FALSE,&t.mf));
    TRY(GdipEnumerateMetafileSrcRectDestRectI(gb,t.mf,&frame,&frame,PIXEL,visit,&t,NULL));
    for (int y=0;y<H+2;y++) for (int x=0;x<PITCH;x++) {
        if (!y || y>H || x>=W) {
            guard+=ref[y][x]!=0x55555555 || out[y][x]!=0x55555555;
            continue;
        }
        diff+=ref[y][x]!=out[y][x];
        paint+=ref[y][x]!=0;
        hash=hash*31+out[y][x];
    }
    wrong+=diff;
    if (!paint) empty++;
done:
    /* 两类表并存、焦点只有一轴非零，底座先保留未实现，不能写半个对象。 */
    if (check && blend>=3) {
        if (s || record!=6 || t.play || t.seen || errors+guard+bad!=initial) failed++;
    } else if (!paint || s || record || diff || t.play || t.seen!=1 || errors+guard+bad!=initial) failed++;
    if (!check || (blend<3 && (!paint || (failed<4 && (t.play || diff || errors+guard+bad!=initial)))))
        printf("%s type=%d boundary=%d blend=%d wrap=%d matrix=%d record=%d play=%d paint=%d diff=%d hash=%08lx\n",
            names[shape],type,boundary,blend,wrap,matrix,record,t.play,paint,diff,hash);
    if (t.mf) GdipDisposeImage(t.mf);
    if (emf) DeleteEnhMetaFile(emf);
    if (rec) GdipDeleteGraphics(rec);
    if (mf) GdipDisposeImage(mf);
    if (ga) GdipDeleteGraphics(ga);
    if (gb) GdipDeleteGraphics(gb);
    if (a) GdipDisposeImage(a);
    if (b) GdipDisposeImage(b);
    if (pen) GdipDeletePen(pen);
    if (brush) GdipDeleteBrush(brush);
    if (outline) GdipDeletePath(outline);
    if (m) GdipDeleteMatrix(m);
}

int main(int argc,char **argv)
{
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    const POINT pts[]={{4,4},{30,6},{26,21},{6,22}};
    ULONG_PTR token;
    HDC dc;
    check=argc==2 && !strcmp(argv[1],"--check");
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    dc=CreateCompatibleDC(NULL);
    if (!dc || GdipCreatePath(0,&path) || GdipAddPathPolygonI(path,pts,4)) return 2;
    for (int shape=0;shape<6;shape++) {
        int old=failed,n=wrong;
        for (int type=4;type<=(check?5:4);type++)
            for (int boundary=0;boundary<3;boundary++)
                for (int blend=0;blend<3;blend++)
                    for (int matrix=0;matrix<4;matrix++)
                        for (int wrap=0;wrap<5;wrap++)
                            if (check || (matrix==blend && wrap==boundary+1))
                                run(dc,type,shape,boundary,blend,matrix,wrap);
        printf("%s failed=%d wrong=%d\n",names[shape],failed-old,wrong-n);
    }
    printf("total cases=%d failed=%d rejected=%d wrong=%d objects=%d bad=%d empty=%d errors=%d guard=%d cuts=%d accepted=%d\n",
        cases,failed,rejected,wrong,objects,bad,empty,errors,guard,cuts,accepted);
    int passed=cases,old=failed,prev=rejected;
    for (int blend=3;blend<=4;blend++)
        for (int type=4;type<=5;type++)
            for (int shape=0;shape<=3;shape+=3)
                run(dc,type,shape,0,blend,1,4);
    printf("limits cases=%d failed=%d rejected=%d\n",cases-passed,failed-old,rejected-prev);
    GdipDeletePath(path);
    DeleteDC(dc);
    GdiplusShutdown(token);
    return check && (failed || !cuts || accepted);
}
