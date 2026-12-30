/* SPDX-License-Identifier: MIT
 * 据微软 Pen::SetDashPattern、SetDashCap、Graphics::DrawPath、EnumerateMetafile
 * 和 [MS-EMFPLUS] EmfPlusPenOptionalData。默认问真机，--check 核底座，--before 只跑旧库可画的。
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
API(GetImageGraphicsContext,void *,void **);
API(DeleteGraphics,void *);
API(SetPageUnit,void *,int);
API(CreatePen1,DWORD,float,int,void **);
API(CreatePen2,void *,float,int,void **);
API(CreateHatchBrush,int,DWORD,DWORD,void **);
API(DeleteBrush,void *);
API(CreateAdjustableArrowCap,float,float,BOOL,void **);
API(DeleteCustomLineCap,void *);
API(SetPenCustomStartCap,void *,void *);
API(SetPenCustomEndCap,void *,void *);
API(SetPenDashArray,void *,const float *,int);
API(SetPenDashStyle,void *,int);
API(SetPenDashOffset,void *,float);
API(SetPenDashCap197819,void *,int);
API(SetPenStartCap,void *,int);
API(SetPenEndCap,void *,int);
API(SetPenLineJoin,void *,int);
API(SetPenMiterLimit,void *,float);
API(DeletePen,void *);
API(CreatePath,int,void **);
API(AddPathLineI,void *,int,int,int,int);
API(AddPathLine2I,void *,const POINT *,int);
API(AddPathBezierI,void *,int,int,int,int,int,int,int,int);
API(AddPathPolygonI,void *,const POINT *,int);
API(DrawPath,void *,void *,void *);
API(DeletePath,void *);
API(RecordMetafileI,HDC,int,const Rect *,int,const WCHAR *,void **);
API(GetHemfFromMetafile,void *,HENHMETAFILE *);
API(CreateMetafileFromEmf,HENHMETAFILE,BOOL,void **);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);

enum { W=128,H=56,PITCH=W+3,PIXEL=2,ARGB=0x26200a };
typedef DWORD Canvas[H+2][PITCH];
static const Rect frame={0,0,W,H};
static const float lengths[][8]={{3,2},{1,3,4,2},{2.5f,1.5f,1,2,3,1},{6,1,1,1,1,1,1,2},
                                 {1,2,4},{1,2147483648.f},{0.125f,0.125f}};
static const int counts[]={2,4,6,8,3,2,2};
static const int caps[]={0,2,3};
static int check,before,cases,failed,errors,wrong,guard,bad,pens,samples,miss;
struct trial {
    void *mf;
    int index,cap,extras,play,seen;
};

static DWORD word(const BYTE *p)
{
    DWORD v;
    memcpy(&v,p,4);
    return v;
}

/* 按公开记录的字段检查线型、线帽和每一段的长度，独立于回放。 */
static int inspect(const struct trial *t,UINT size,const BYTE *p)
{
    int n=counts[t->index];
    UINT flags=0x1a0u | (t->cap?0x40u:0) | (t->extras?0x1eu:0) | (t->extras==2?0x1800u:0);
    UINT pos=t->extras?36:20;
    if (!p || size<pos+12+(t->cap?4:0)+4*n+12 || word(p+8)!=flags || word(p+pos)!=5) return 1;
    pos+=4;
    if (t->cap) {
        if (word(p+pos)!=(UINT)t->cap) return 1;
        pos+=4;
    }
    return word(p+pos+4)!=(UINT)n || memcmp(p+pos+8,lengths[t->index],4*n);
}

static BOOL CALLBACK visit(int type,UINT flags,UINT size,const BYTE *p,void *ctx)
{
    struct trial *t=ctx;
    if (type==0x4008 && flags>>8==2) {
        pens++;
        t->seen++;
        if (check || before) bad+=inspect(t,size,p);
        else printf("pen=%u/%lx ",size,size>=12?word(p+8):0ul);
    }
    if (!t->play) t->play=GdipPlayMetafileRecord(t->mf,type,flags,size,p);
    return TRUE;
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

static int compare(Canvas ref,Canvas out)
{
    int diff=0;
    for (int y=0;y<H+2;y++) for (int x=0;x<PITCH;x++) {
        if (!y || y>H || x>=W) guard+=ref[y][x]!=0x55555555 || out[y][x]!=0x55555555;
        else diff+=ref[y][x]!=out[y][x];
    }
    return diff;
}

#define TRY(call) do { if ((s=(call))) { printf("error line=%d status=%d\n",__LINE__,s); errors++; goto done; } } while (0)

/* 整数线段的中线。宽笔避开两端边界，只检查明确属于线内或空隙的点。 */
static void sample(Canvas out,int index,int width)
{
    int left=8;
    for (int i=0;left<119;i=(i+1)%counts[index]) {
        int next=left+width*(int)lengths[index][i];
        for (int x=left+(width>1);x<next && x<119;x++) {
            samples++;
            miss+=(out[29][x]!=0)!=!(i&1);
        }
        left=next;
    }
}

static void run(HDC dc,int type,int width,int shape,int index,int cap,int extras,float offset)
{
    const POINT pts[]={{8,28},{32,10},{68,43},{92,16},{119,28}};
    struct trial t={.index=index,.cap=cap,.extras=extras};
    Canvas ref,out;
    void *path=NULL,*pen=NULL,*brush=NULL,*arrow=NULL,*mf=NULL,*rec=NULL,*a=NULL,*b=NULL,*ga=NULL,*gb=NULL;
    HENHMETAFILE emf=NULL;
    int s,diff=-1,paint=0,initial=bad+guard+miss;
    DWORD hash=0;
    cases++;
    TRY(GdipCreatePath(0,&path));
    switch (shape) {
    case 0: TRY(GdipAddPathLineI(path,8,28,119,28)); break;
    case 1: TRY(GdipAddPathLine2I(path,pts,5)); break;
    case 2: TRY(GdipAddPathPolygonI(path,pts,5)); break;
    default: TRY(GdipAddPathBezierI(path,9,47,27,2,90,3,119,44)); break;
    }
    if (extras) {
        TRY(GdipCreateHatchBrush(4,0xff224466,0x80aa1122,&brush));
        TRY(GdipCreatePen2(brush,(float)width,PIXEL,&pen));
        TRY(GdipSetPenStartCap(pen,1));
        TRY(GdipSetPenEndCap(pen,2));
        TRY(GdipSetPenLineJoin(pen,1));
        TRY(GdipSetPenMiterLimit(pen,5));
        if (extras==2) {
            TRY(GdipCreateAdjustableArrowCap(2,2,TRUE,&arrow));
            TRY(GdipSetPenCustomStartCap(pen,arrow));
            TRY(GdipSetPenCustomEndCap(pen,arrow));
            GdipDeleteCustomLineCap(arrow); arrow=NULL;
        }
    } else TRY(GdipCreatePen1(0xdf2070c0,(float)width,PIXEL,&pen));
    TRY(GdipSetPenDashArray(pen,lengths[index],counts[index]));
    TRY(GdipSetPenDashCap197819(pen,cap));
    TRY(GdipSetPenDashOffset(pen,offset));
    TRY(canvas(ref,&a,&ga));
    TRY(canvas(out,&b,&gb));
    TRY(GdipDrawPath(ga,pen,path));
    TRY(GdipRecordMetafileI(dc,type,&frame,PIXEL,NULL,&mf));
    TRY(GdipGetImageGraphicsContext(mf,&rec));
    TRY(GdipSetPageUnit(rec,PIXEL));
    TRY(GdipDrawPath(rec,pen,path));
    TRY(GdipSetPenDashStyle(pen,0));
    GdipDeletePen(pen); pen=NULL;
    GdipDeletePath(path); path=NULL;
    s=GdipDeleteGraphics(rec); rec=NULL;
    TRY(s);
    TRY(GdipGetHemfFromMetafile(mf,&emf));
    GdipDisposeImage(mf); mf=NULL;
    TRY(GdipCreateMetafileFromEmf(emf,FALSE,&t.mf));
    TRY(GdipEnumerateMetafileSrcRectDestRectI(gb,t.mf,&frame,&frame,PIXEL,visit,&t,NULL));
    diff=compare(ref,out);
    wrong+=diff;
    if (!shape && !cap && !extras && (index==0 || index==1 || index==3) && !offset)
        sample(out,index,width);
    for (int y=1;y<=H;y++) for (int x=0;x<W;x++) {
        paint+=ref[y][x]!=0;
        hash=hash*31+out[y][x];
    }
done:
    if (s || !paint || t.play || diff || t.seen!=1 || initial!=bad+guard+miss) failed++;
    if ((!check && !before) || (failed<=3 && (diff || t.play || initial!=bad+guard+miss)))
        printf("type=%d width=%d shape=%d index=%d cap=%d extra=%d off=%.1f play=%d paint=%d diff=%d hash=%08lx\n",
            type,width,shape,index,cap,extras,offset,t.play,paint,diff,hash);
    if (t.mf) GdipDisposeImage(t.mf);
    if (emf) DeleteEnhMetaFile(emf);
    if (rec) GdipDeleteGraphics(rec);
    if (mf) GdipDisposeImage(mf);
    if (ga) GdipDeleteGraphics(ga);
    if (gb) GdipDeleteGraphics(gb);
    if (a) GdipDisposeImage(a);
    if (b) GdipDisposeImage(b);
    if (path) GdipDeletePath(path);
    if (pen) GdipDeletePen(pen);
    if (brush) GdipDeleteBrush(brush);
    if (arrow) GdipDeleteCustomLineCap(arrow);
}

/* 拐角前向下，拐角后横走。切点恰好在角上时只放一次顶点。 */
static int section(void *path,int from,int step,int bend,int a,int b)
{
    int x=from+step*(a>bend?a-bend:0),y=8+(a<bend?a:bend);
    int u=from+step*(b>bend?b-bend:0),v=8+(b<bend?b:bend);
    if (bend<0) return GdipAddPathLineI(path,from+step*a,28,from+step*b,28);
    if (a<bend && bend<b) {
        POINT pts[]={{x,y},{from,v},{u,v}};
        return GdipAddPathLine2I(path,pts,3);
    }
    return GdipAddPathLineI(path,x,y,u,v);
}

/* 据 Pen::SetDashPattern，长度以笔宽为单位。将 3 画 2 空手工拆开，
 * 只在中间用虚线帽，整条线的起止仍用原笔帽。 */
static int segments(int width,int cap,int reverse,int style,int bend)
{
    Canvas ref,out;
    void *a=NULL,*b=NULL,*ga=NULL,*gb=NULL,*path=NULL,*pen=NULL;
    int s,diff=-1,from=reverse?119:8,step=reverse?-1:1;
    int span=(style?10:12)*width,period=style?4:5;
    TRY(canvas(ref,&a,&ga));
    TRY(canvas(out,&b,&gb));
    TRY(GdipCreatePen1(0xff335577,(float)width,PIXEL,&pen));
    TRY(GdipSetPenStartCap(pen,1));
    TRY(GdipSetPenEndCap(pen,1));
    TRY(GdipSetPenDashCap197819(pen,cap));
    if (style) TRY(GdipSetPenDashStyle(pen,1));
    else TRY(GdipSetPenDashArray(pen,lengths[0],2));
    TRY(GdipCreatePath(0,&path));
    TRY(section(path,from,step,bend,0,span));
    TRY(GdipDrawPath(gb,pen,path));
    GdipDeletePath(path); path=NULL;
    TRY(GdipSetPenDashStyle(pen,0));
    for (int i=0;i<span;i+=period*width) {
        int end=i+3*width;
        if (end>span) end=span;
        TRY(GdipSetPenStartCap(pen,i?cap:1));
        TRY(GdipSetPenEndCap(pen,end==span?1:cap));
        TRY(GdipCreatePath(0,&path));
        TRY(section(path,from,step,bend,i,end));
        TRY(GdipDrawPath(ga,pen,path));
        GdipDeletePath(path); path=NULL;
    }
    diff=compare(ref,out);
    if ((!check && !before) || diff)
        printf("segments width=%d cap=%d reverse=%d style=%d bend=%d diff=%d\n",width,cap,reverse,style,bend,diff);
done:
    if (ga) GdipDeleteGraphics(ga);
    if (gb) GdipDeleteGraphics(gb);
    if (a) GdipDisposeImage(a);
    if (b) GdipDisposeImage(b);
    if (pen) GdipDeletePen(pen);
    if (path) GdipDeletePath(path);
    return diff;
}

int main(int argc,char **argv)
{
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    HDC dc;
    int parts=0,broken=0,pixels=0;
    before=argc==2 && !strcmp(argv[1],"--before");
    check=argc==2 && !strcmp(argv[1],"--check");
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    dc=CreateCompatibleDC(NULL);
    if (!dc) return 2;
    if (check || before) {
        for (int width=1;width<=(before?1:4);width*=2) {
            int start=cases,f=failed,n=wrong;
            for (int type=4;type<=5;type++)
                for (int shape=0;shape<4;shape++)
                    for (int idx=0;idx<4;idx++)
                        for (int c=0;c<3;c++)
                            for (int e=0;e<2;e++) run(dc,type,width,shape,idx,caps[c],e,0);
            printf("width=%d cases=%d failed=%d wrong=%d\n",width,cases-start,failed-f,wrong-n);
        }
        if (check) {
            for (int type=4;type<=5;type++)
                for (int c=0;c<3;c++)
                    for (int i=0;i<4;i++) run(dc,type,4,1,i,caps[c],2,0);
            run(dc,4,1,0,5,0,0,0);
            run(dc,5,1,0,6,0,0,0);
        }
    } else {
        for (int width=1;width<=4;width*=4)
            for (int i=0;i<=4;i++)
                for (int c=0;c<3;c++)
                    for (int k=0;k<2;k++) run(dc,4+k,width,k,i,caps[c],k,k?1.5f:0);
    }
    for (int width=4;width<=8;width+=2)
        for (int c=0;c<3;c++)
            for (int r=0;r<2;r++)
                for (int style=0;style<2;style++) {
                    int diff=segments(width,caps[c],r,style,-1);
                    parts++;
                    broken+=diff!=0;
                    pixels+=diff;
                }
    printf("segments=%d failed=%d wrong=%d\n",parts,broken,pixels);
    if (!before) {
        int turns=0,err=0,n=0;
        for (int width=4;width<=8;width+=2)
            for (int c=0;c<3;c++)
                for (int r=0;r<2;r++)
                    for (int bend=2;bend<=5;bend++) {
                        int diff=segments(width,caps[c],r,0,bend*width);
                        turns++;
                        err+=diff!=0;
                        n+=diff;
                    }
        printf("turns=%d failed=%d wrong=%d\n",turns,err,n);
        broken+=err;
    }
    printf("total cases=%d failed=%d wrong=%d pens=%d bad=%d samples=%d miss=%d errors=%d guard=%d\n",
        cases,failed,wrong,pens,bad,samples,miss,errors,guard);
    DeleteDC(dc);
    GdiplusShutdown(token);
    return check && (errors || guard || failed || broken);
}
