/* SPDX-License-Identifier: MIT
 * 据微软 [MS-EMFPLUS] Drawing Record Types、EmfPlusPoint、EmfPlusPointF、
 * EmfPlusPointR 和 Graphics::EnumerateMetafile。用 GdiComment 写入点列，
 * 另在内存图上直接画。默认问真机，--check 加底座的截断和错号测试。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { int x,y,w,h; } Rect;
typedef struct { float x,y; } Pt;
typedef BOOL (CALLBACK *Visit)(int,UINT,UINT,const BYTE *,void *);
#define API(name,...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(DisposeImage,void *);
API(GetImageGraphicsContext,void *,void **);
API(DeleteGraphics,void *);
API(SetPageUnit,void *,int);
API(ScaleWorldTransform,void *,float,float,int);
API(CreateSolidFill,DWORD,void **);
API(CreateHatchBrush,int,DWORD,DWORD,void **);
API(DeleteBrush,void *);
API(CreatePen1,DWORD,float,int,void **);
API(DeletePen,void *);
API(DrawLines,void *,void *,const Pt *,int);
API(DrawPolygon,void *,void *,const Pt *,int);
API(DrawBeziers,void *,void *,const Pt *,int);
API(DrawClosedCurve2,void *,void *,const Pt *,int,float);
API(DrawImageRectRectI,void *,void *,int,int,int,int,int,int,int,int,int,void *,void *,void *);
API(CreatePath,int,void **);
API(AddPathCurve3,void *,const Pt *,int,int,int,float);
API(DrawPath,void *,void *,void *);
API(DeletePath,void *);
API(FillPolygon,void *,void *,const Pt *,int,int);
API(FillClosedCurve2,void *,void *,const Pt *,int,float,int);
API(CreateMetafileFromEmf,HENHMETAFILE,BOOL,void **);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);

enum { W=128,H=128,PITCH=W+3,PIXEL=2,OBJECT=0x4008,POLY=0x400c,LINES=0x400d,
       FILL=0x4016,CLOSED=0x4017,CURVE=0x4018,BEZIER=0x4019,PEN=63,BRUSH=62 };
static DWORD ref[H+2][PITCH],out[H+2][PITCH];
static int image_failed,image_wrong;
static int check,errors,cuts,accepted,cases,failed,wrong,blank,guard;
static const int kinds[]={LINES,POLY,BEZIER,CURVE,CLOSED,FILL};
static const UINT encodings[]={0,0x4000,0x800};
struct test {
    void *mf;
    int kind,seen,play;
    UINT count_at;
};

static DWORD bits(float f)
{
    DWORD d;
    memcpy(&d,&f,4);
    return d;
}

static int emit(HDC dc,UINT type,UINT flags,const DWORD *data,UINT bytes)
{
    DWORD record[32]={0x2b464d45,type|(flags<<16),12+bytes,bytes};
    if (bytes>sizeof(record)-16) return 0;
    if (bytes) memcpy(record+4,data,bytes);
    return GdiComment(dc,16+bytes,(const BYTE *)record);
}

/* 第一对相对于原点，以下相对于前一点。奇数点的补齐字节不算点。 */
static UINT encode(DWORD *dst,const Pt *p,int n,UINT encoding)
{
    if (!encoding) {
        memcpy(dst,p,n*sizeof(*p));
        return n*sizeof(*p);
    }
    if (encoding==0x4000) {
        for (int i=0;i<n;i++) dst[i]=(WORD)(int)p[i].x|((DWORD)(WORD)(int)p[i].y<<16);
        return 4*n;
    }
    BYTE *q=(BYTE *)dst;
    for (int i=0;i<n;i++) {
        int x=p[i].x-(i?p[i-1].x:0),y=p[i].y-(i?p[i-1].y:0);
        q[2*i]=x&127;
        q[2*i+1]=y&127;
    }
    return (2*n+3)&~3;
}

static void reject(struct test *t,UINT flags,UINT size,const void *data)
{
    cuts++;
    if (!GdipPlayMetafileRecord(t->mf,t->kind,flags,size,data)) accepted++;
}

static BOOL CALLBACK visit(int type,UINT flags,UINT size,const BYTE *data,void *arg)
{
    struct test *t=arg;
    if (type==t->kind) {
        t->seen++;
        if (check && size<=96 && size>=4*(1+t->count_at)) {
            DWORD copy[26]={0};
            for (UINT i=0;i<size;i++) reject(t,flags,i,data);
            memcpy(copy,data,size);
            reject(t,flags,size+4,copy);
            if (type==POLY || type==FILL) {
                copy[0]=PEN;
                reject(t,flags&~0x8000,size,copy);
                copy[0]=256+BRUSH;
                reject(t,flags&~0x8000,size,copy);
            } else {
                reject(t,(flags&~255)|BRUSH,size,copy);
                reject(t,(flags&~255)|64,size,copy);
            }
            memcpy(copy,data,size);
            copy[t->count_at]=0;
            reject(t,flags,size,copy);
            copy[t->count_at]=0xffffffff;
            reject(t,flags,size,copy);
            memcpy(copy,data,size);
            if (flags&0x800) {
                ((BYTE *)(copy+t->count_at+1))[1]|=0x80;
                reject(t,flags,size,copy);
            } else if (!(flags&0x4000)) {
                copy[t->count_at+1]=0x7fc00000;
                reject(t,flags,size,copy);
            }
            if (type==BEZIER) {
                /* 去掉一个点，对齐后长度仍可能相同。 */
                memcpy(copy,data,size);
                UINT n=--copy[0],stride=flags&0x800?2:flags&0x4000?4:8;
                reject(t,flags,4+((n*stride+3)&~3u),copy);
            }
            if (type==CURVE) {
                memcpy(copy,data,size);
                copy[2]=0;
                reject(t,flags,size,copy);
                copy[2]=1;
                copy[1]=copy[3]-1;
                reject(t,flags,size,copy);
                copy[1]=0xffffffff;
                reject(t,flags,size,copy);
            }
        }
    }
    int s=GdipPlayMetafileRecord(t->mf,type,flags,size,data);
    if (s && !t->play) t->play=s;
    return TRUE;
}

static int canvas(DWORD pixels[][PITCH],void **image,void **g)
{
    memset(pixels,0x55,sizeof(ref));
    for (int y=1;y<=H;y++) memset(pixels[y],0,W*4);
    int s=GdipCreateBitmapFromScan0(W,H,PITCH*4,0x26200a,(BYTE *)pixels[1],image);
    if (!s) s=GdipGetImageGraphicsContext(*image,g);
    if (!s) s=GdipSetPageUnit(*g,PIXEL);
    return s;
}

#define TRY(call) do { if ((s=(call))) { printf("error line=%d status=%d\n",__LINE__,s); errors++; goto done; } } while (0)
static void run(int kind,UINT encoding,int v)
{
    struct test t={.kind=kind};
    Pt p[]={{5,16},{56,47},{13,51},{35,5},{54,23},{7,32},{21,9}};
    int wide=v>=8,n=7,off=v&1,scale=wide?1:1+(v>>2),s;
    int solid=!(v&1),fill=kind==POLY || kind==FILL;
    float tension=v&2?0.75f:0.25f,width=!wide && (v&1)?3:1;
    DWORD color=v&2?0xae3377ee:0xffdd2233;
    DWORD head[]={0xdbc01002,1,96,96};
    DWORD pen[]={head[0],0,0,PIXEL,bits(width),head[0],0,color};
    DWORD brush[]={head[0],1,4,color,0xff883377};
    DWORD data[24]={0};
    UINT flags=encoding|(fill?(solid?0x8000:0):PEN),words=0;
    void *a=NULL,*b=NULL,*ga=NULL,*gb=NULL,*br=NULL,*line=NULL,*path=NULL;
    HENHMETAFILE emf=NULL;
    HDC dc=NULL;
    const RECT paper={0,0,3387,3387};
    int side=wide?128:64;
    const Rect src={0,0,side,side},dst={0,0,side*scale,side*scale};
    if (v&2) {
        n=kind==BEZIER?4:kind==LINES && !(v&1)?2:6;
        p[0].x=-4;
    }
    /* 相对点的两个极值，另有从画框外穿过的负坐标。 */
    if (v==5 || v==7) {
        p[0].x=63;
        p[1].x=-1;
        p[2].x=62;
    }
    if (wide) {
        n=3;
        p[0]=(Pt){5,10};
        p[1]=(Pt){69,10};
        p[2]=(Pt){69,17};
    }
    if (!encoding) for (int i=0;i<n;i++) { p[i].x+=0.75f; p[i].y-=0.25f; }
    int segments=n-off-1-!!(v&2);
    TRY(canvas(ref,&a,&ga));
    TRY(canvas(out,&b,&gb));
    TRY(GdipScaleWorldTransform(ga,scale,scale,0));
    TRY(GdipCreatePen1(color,width,PIXEL,&line));
    if (solid) TRY(GdipCreateSolidFill(color,&br));
    else TRY(GdipCreateHatchBrush(4,color,brush[4],&br));
    if (fill) data[words++]=solid?color:BRUSH;
    if (kind==CURVE || kind==CLOSED || kind==FILL) data[words++]=bits(tension);
    switch (kind) {
    case POLY:
        TRY(GdipFillPolygon(ga,br,p,n,0));
        break;
    case LINES:
        if (!wide && (v&1)) { flags|=0x2000; TRY(GdipDrawPolygon(ga,line,p,n)); }
        else TRY(GdipDrawLines(ga,line,p,n));
        break;
    case FILL:
        if (v&2) flags|=0x200;
        TRY(GdipFillClosedCurve2(ga,br,p,n,tension,!!(v&2)));
        break;
    case CLOSED:
        TRY(GdipDrawClosedCurve2(ga,line,p,n,tension));
        break;
    case CURVE:
        data[words++]=off;
        data[words++]=segments;
        /* AddCurve 保留选段两侧的控制点。真机另问选段的回放像素是否相同。 */
        TRY(GdipCreatePath(0,&path));
        TRY(GdipAddPathCurve3(path,p,n,off,segments,tension));
        TRY(GdipDrawPath(ga,line,path));
        break;
    case BEZIER:
        TRY(GdipDrawBeziers(ga,line,p,n));
        break;
    }
    t.count_at=words;
    data[words++]=n;
    UINT bytes=words*4;
    if (wide) {
        /* 只问真机。混排时哪一组字节把第二点向右移 64？ */
        const BYTE raw[]={5,10,v==8?0x80:0xc0,v==8?0x40:0,0,0,7,0};
        memcpy(data+words,raw,sizeof(raw));
        bytes+=sizeof(raw);
    } else bytes+=encode(data+words,p,n,encoding);
    dc=CreateEnhMetaFileW(NULL,NULL,&paper,NULL);
    TRY(!dc);
    TRY(!emit(dc,0x4001,0,head,sizeof(head)));
    TRY(!emit(dc,0x4030,PIXEL,(const DWORD[]){bits(1)},4));
    TRY(!emit(dc,OBJECT,0x200|PEN,pen,sizeof(pen)));
    TRY(!emit(dc,OBJECT,0x100|BRUSH,brush,sizeof(brush)));
    TRY(!emit(dc,kind,flags,data,bytes));
    TRY(!emit(dc,0x4002,0,NULL,0));
    emf=CloseEnhMetaFile(dc); dc=NULL;
    TRY(!emf);
    TRY(GdipCreateMetafileFromEmf(emf,FALSE,&t.mf));
    TRY(GdipEnumerateMetafileSrcRectDestRectI(gb,t.mf,&dst,&src,PIXEL,visit,&t,NULL));
    int diff=0,ink=0;
    for (int y=0;y<H+2;y++) for (int x=0;x<PITCH;x++) {
        if (!y || y>H || x>=W) guard+=ref[y][x]!=0x55555555 || out[y][x]!=0x55555555;
        else { diff+=ref[y][x]!=out[y][x]; ink+=!!ref[y][x]; }
    }
    /* 常用的 DrawImage 入口会自己枚举，另核返回成功但没有画的情况。 */
    for (int y=1;y<=H;y++) memset(out[y],0,W*4);
    int draw=GdipDrawImageRectRectI(gb,t.mf,0,0,dst.w,dst.h,0,0,src.w,src.h,PIXEL,NULL,NULL,NULL);
    int image_diff=0;
    for (int y=0;y<H+2;y++) for (int x=0;x<PITCH;x++) {
        if (!y || y>H || x>=W) guard+=out[y][x]!=0x55555555;
        else image_diff+=ref[y][x]!=out[y][x];
    }
    if (wide) {
        printf("wide=%d play=%d diff=%d draw=%d image_diff=%d\n",v,t.play,diff,draw,image_diff);
        goto done;
    }
    image_failed+=draw || image_diff;
    image_wrong+=image_diff;
    cases++;
    wrong+=diff;
    blank+=!ink;
    failed+=diff || t.play || t.seen!=1 || !ink;
    if (!check || draw || image_diff || diff || t.play || t.seen!=1 || !ink)
        printf("type=%x flags=%04x v=%d seen=%d play=%d ink=%d diff=%d draw=%d image_diff=%d\n",
            kind,flags,v,t.seen,t.play,ink,diff,draw,image_diff);
done:
    if (path) GdipDeletePath(path);
    if (line) GdipDeletePen(line);
    if (br) GdipDeleteBrush(br);
    if (dc) DeleteEnhMetaFile(CloseEnhMetaFile(dc));
    if (t.mf) GdipDisposeImage(t.mf);
    if (emf) DeleteEnhMetaFile(emf);
    if (ga) GdipDeleteGraphics(ga);
    if (gb) GdipDeleteGraphics(gb);
    if (a) GdipDisposeImage(a);
    if (b) GdipDisposeImage(b);
}

int main(int argc,char **argv)
{
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    check=argc==2 && !strcmp(argv[1],"--check");
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    for (UINT i=0;i<sizeof(kinds)/sizeof(*kinds);i++)
        for (UINT j=0;j<sizeof(encodings)/sizeof(*encodings);j++)
            for (int v=0;v<8;v++) run(kinds[i],encodings[j],v);
    if (!check) {
        run(LINES,0x800,8);
        run(LINES,0x800,9);
    }
    printf("image_failed=%d image_wrong=%d\n",image_failed,image_wrong);
    printf("cases=%d failed=%d wrong=%d blank=%d guard=%d errors=%d cuts=%d accepted=%d\n",
        cases,failed,wrong,blank,guard,errors,cuts,accepted);
    GdiplusShutdown(token);
    return errors || (check && (failed || image_failed || guard || !cuts || accepted));
}
