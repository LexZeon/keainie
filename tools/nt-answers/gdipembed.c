/* SPDX-License-Identifier: MIT
 * 据微软 Graphics::DrawImage、Metafile::PlayRecord 和 [MS-EMFPLUS]
 * EmfPlusImage、EmfPlusDrawImage、EmfPlusDrawImagePoints。前五组手写记录，
 * 后五组用同一张非方形位图录制再读。默认问真机，--check 另核底座。
 * --packed 对照同位布局的 wic2 真机颜色，--packed-emf 输出给 print-emf.m。
 * MinGW-w64 -std=c11 -O1 -Wall -Wextra -Werror -static -lgdiplus -lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <math.h>
#include <string.h>

typedef struct { float x,y; } Pt;
typedef struct { float x,y,w,h; } Box;
typedef struct { int x,y,w,h; } Rect;
typedef BOOL (CALLBACK *Visit)(int,UINT,UINT,const BYTE *,void *);
#define API(name,...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(BitmapSetResolution,void *,float,float);
API(DisposeImage,void *);
API(GetImageGraphicsContext,void *,void **);
API(DeleteGraphics,void *);
API(SetPageUnit,void *,int);
API(ScaleWorldTransform,void *,float,float,int);
API(CreateImageAttributes,void **);
API(DisposeImageAttributes,void *);
API(SetImageAttributesWrapMode,void *,int,DWORD,BOOL);
API(DrawImagePointsRect,void *,void *,const Pt *,int,float,float,float,float,int,void *,void *,void *);
API(DrawImageRectRectI,void *,void *,int,int,int,int,int,int,int,int,int,void *,void *,void *);
API(RecordMetafile,HDC,int,const Box *,int,const WCHAR *,void **);
API(GetHemfFromMetafile,void *,HENHMETAFILE *);
API(CreateMetafileFromEmf,HENHMETAFILE,BOOL,void **);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);

enum { PIXEL=2,ARGB=0x26200a,OBJECT=0x4008,IMAGE=0x401a,IMAGE_POINTS=0x401b,
       W=96,H=80,PITCH=W+3,X=12,Y=8,ROW=X+2,ID=63,ATTR=62 };
static const char *const names[]={"rect","rect16","points","points16","relative",
                                  "pixel","point","inch","document","mm"};
static DWORD ref[H+2][PITCH],out[H+2][PITCH];
static const DWORD packed_formats[]={0x21005,0x21006,0x61007};
static int check,errors,cuts,accepted,guard,blank,failed[2],wrong[2];
struct trace {
    void *mf;
    int seen,play;
    DWORD attr,unit;
    Box src;
    DWORD scratch[7+ROW*Y];
};

static DWORD bits(float f)
{
    DWORD d;
    memcpy(&d,&f,4);
    return d;
}

static int emit(HDC dc,UINT type,UINT flags,const DWORD *data,UINT bytes)
{
    DWORD record[128]={0x2b464d45,type|(flags<<16),12+bytes,bytes};
    if (bytes>sizeof(record)-16) return 0;
    if (bytes) memcpy(record+4,data,bytes);
    return GdiComment(dc,16+bytes,(const BYTE *)record);
}

/* 三个顶点依次为左上、右上、左下。相对点第三步向左走。 */
static HENHMETAFILE manual(int kind,const Pt p[3],Box r,int attr,const DWORD *pixels,int indexed,DWORD format)
{
    const RECT paper={0,0,1270,1058};
    DWORD head[]={0xdbc01002,1,96,96},attrs[]={head[0],0,1,0,0,0};
    DWORD raw[7+ROW*Y]={head[0],1,X,Y,4*ROW,ARGB,0};
    DWORD data[13]={attr?ATTR:0xffffffff,PIXEL,bits(r.x),bits(r.y),bits(r.w),bits(r.h),3};
    UINT flags=ID,bytes,len=sizeof(raw);
    HDC dc=CreateEnhMetaFileW(NULL,NULL,&paper,NULL);
    if (!dc) return NULL;
    if (format) {
        /* wic2.c 第一行，每行错开三点。末尾四字节不是像素。 */
        raw[4]=ROW*2;
        raw[5]=format;
        BYTE *q=(BYTE *)(raw+7);
        for (int y=0;y<Y;y++,q+=ROW*2) {
            for (int x=0;x<2*X;x++) q[x]=((x+6*y)%16)*17+3;
            memset(q+2*X,0xa5,4);
        }
        len=28+ROW*2*Y;
    } else if (indexed) {
        /* EmfPlusPalette 后是高半字节在前的索引，每行末尾还留六字节。 */
        raw[4]=12;
        raw[5]=0x30402;
        raw[8]=16;
        for (int i=0;i<16;i++) raw[9+i]=0xff123456+i*0x090503;
        BYTE *q=(BYTE *)(raw+25);
        for (int y=0;y<Y;y++) for (int x=0;x<X;x++)
            q[12*y+x/2]|=((x+3*y)&15)<<(x%2?0:4);
        len=25*4+12*Y;
    } else memcpy(raw+7,pixels,ROW*Y*4);
    if (kind==0) {
        Box box={p[0].x,p[0].y,p[1].x-p[0].x,p[2].y-p[0].y};
        memcpy(data+6,&box,sizeof(box));
        bytes=40;
    } else if (kind==1) {
        short box[]={p[0].x,p[0].y,p[1].x-p[0].x,p[2].y-p[0].y};
        memcpy(data+6,box,sizeof(box));
        flags|=0x4000;
        bytes=32;
    } else if (kind==2) {
        memcpy(data+7,p,3*sizeof(*p));
        bytes=52;
    } else if (kind==3) {
        for (int i=0;i<3;i++) data[7+i]=(WORD)(int)p[i].x|((DWORD)(WORD)(int)p[i].y<<16);
        flags|=0x4000;
        bytes=40;
    } else {
        BYTE *q=(BYTE *)(data+7);
        for (int i=0;i<3;i++) {
            q[2*i]=(int)(p[i].x-(i?p[i-1].x:0))&127;
            q[2*i+1]=(int)(p[i].y-(i?p[i-1].y:0))&127;
        }
        flags|=0x800;
        bytes=36;
    }
    int ok=emit(dc,0x4001,0,head,sizeof(head)) &&
        emit(dc,0x4030,PIXEL,(const DWORD[]){bits(1)},4) &&
        emit(dc,OBJECT,0x500|ID,raw,len) &&
        (!attr || emit(dc,OBJECT,0x800|ATTR,attrs,sizeof(attrs))) &&
        emit(dc,kind<2?IMAGE:IMAGE_POINTS,flags,data,bytes) && emit(dc,0x4002,0,NULL,0);
    HENHMETAFILE emf=CloseEnhMetaFile(dc);
    if (!ok && emf) { DeleteEnhMetaFile(emf); return NULL; }
    return emf;
}

/* 横纵分别 144、72 DPI，选区用来源图的物理单位给出。 */
static Box convert(int kind,Box r)
{
    const float units[]={0,72,1,300,25.4f};
    float ux=kind==5?1:units[kind-5]/144,uy=kind==5?1:units[kind-5]/72;
    return (Box){r.x*ux,r.y*uy,r.w*ux,r.h*uy};
}

static HENHMETAFILE record(int kind,int dual,const Pt p[3],Box r,void *img,void *attr)
{
    Box frame={0,0,W/2,H/2};
    HDC dc=CreateCompatibleDC(NULL);
    HENHMETAFILE emf=NULL;
    void *mf,*g;
    if (!dc) return NULL;
    int s=GdipRecordMetafile(dc,4+dual,&frame,PIXEL,NULL,&mf);
    DeleteDC(dc);
    if (s) return NULL;
    s=GdipGetImageGraphicsContext(mf,&g);
    if (!s) {
        s=GdipSetPageUnit(g,PIXEL) ||
          GdipDrawImagePointsRect(g,img,p,3,r.x,r.y,r.w,r.h,kind-3,attr,NULL,NULL);
        if (GdipDeleteGraphics(g)) s=1;
    }
    if (!s) s=GdipGetHemfFromMetafile(mf,&emf);
    GdipDisposeImage(mf);
    return s?NULL:emf;
}

static void reject(void *mf,int type,UINT flags,UINT n,const void *data)
{
    cuts++;
    if (!GdipPlayMetafileRecord(mf,type,flags,n,data)) accepted++;
}

static BOOL CALLBACK visit(int type,UINT flags,UINT n,const BYTE *data,void *arg)
{
    struct trace *t=arg;
    int s;
    if (type==IMAGE || type==IMAGE_POINTS) {
        t->seen++;
        if (n>=24) {
            memcpy(&t->attr,data,4);
            memcpy(&t->unit,data+4,4);
            memcpy(&t->src,data+8,sizeof(t->src));
        }
        if (check && n>=32 && n<=52) {
            DWORD buf[14]={0};
            memcpy(buf,data,n);
            for (UINT i=0;i<n;i++) reject(t->mf,type,flags,i,data);
            reject(t->mf,type,flags,n+4,buf);
            reject(t->mf,type,(flags&~255)|64,n,buf);
            buf[0]=flags&255;
            reject(t->mf,type,flags,n,buf);
            buf[0]=0x10000;
            reject(t->mf,type,flags,n,buf);
            memcpy(buf,data,n);
            buf[2]=0x7fc00000;
            reject(t->mf,type,flags,n,buf);
            memcpy(buf,data,n);
            if (type==IMAGE_POINTS) {
                buf[6]=2;
                reject(t->mf,type,flags,n,buf);
                buf[6]=3;
            }
            if (!(flags&0x4800)) {
                buf[type==IMAGE_POINTS?7:6]=0x7f800000;
                reject(t->mf,type,flags,n,buf);
            }
        }
    }
    if (check && type==OBJECT && flags==(0x500|ID) && n>=36 && n<=sizeof(t->scratch)) {
        /* 对象放进表后，调用方会复用刚交给 PlayRecord 的缓冲区。 */
        memcpy(t->scratch,data,n);
        for (UINT i=0;i<n;i++) reject(t->mf,type,flags,i,data);
        t->scratch[4]=4;
        reject(t->mf,type,flags,n,t->scratch);
        memcpy(t->scratch,data,n);
        if (t->scratch[5]==0x30402) {
            t->scratch[8]=0xffffffff;
            reject(t->mf,type,flags,n,t->scratch);
            t->scratch[8]=16;
        }
        t->scratch[3]=0xffffffff;
        reject(t->mf,type,flags,n,t->scratch);
        t->scratch[3]=Y;
        s=GdipPlayMetafileRecord(t->mf,type,flags,n,(BYTE *)t->scratch);
        memset(t->scratch,0,sizeof(t->scratch));
    } else s=GdipPlayMetafileRecord(t->mf,type,flags,n,data);
    if (s && !t->play) t->play=s;
    return TRUE;
}

static int canvas(DWORD pixels[][PITCH],void **img,void **g)
{
    memset(pixels,0x55,sizeof(ref));
    for (int y=1;y<=H;y++) memset(pixels[y],0,W*4);
    return GdipCreateBitmapFromScan0(W,H,PITCH*4,ARGB,(BYTE *)pixels[1],img) ||
           GdipGetImageGraphicsContext(*img,g) || GdipSetPageUnit(*g,PIXEL);
}

#define TRY(call) do { if ((s=(call))) { printf("error line=%d status=%d\n",__LINE__,s); errors++; goto done; } } while (0)
/* 据 wic2/windows-2025.tsv，BGR555、BGR565、BGRA5551 转 BGRA。
 * 将直接绘制的来源和回放记录分开构造，避免两边用同一个转换器。 */
static DWORD packed_color(int format,int x,int y)
{
    static const DWORD colors[][8]={
        {0xff290018,0xff6b8c29,0xffb51039,0xfff79c4a,0xff39215a,0xff7bad6b,0xffc6317b,0xff00bd8c},
        {0xff108218,0xff31c729,0xff5a0839,0xff7b4d4a,0xff9c925a,0xffbdd76b,0xffe7187b,0xff005d8c},
        {0x00290018,0x006b8c29,0x00b51039,0x00f79c4a,0xff39215a,0xff7bad6b,0xffc6317b,0x0000bd8c}
    };
    return colors[format][(x+3*y)%8];
}

static int packed_files(void)
{
    for (int f=0;f<3;f++) for (int kind=0;kind<5;kind++) {
        Pt p[]={{5,6},{15,6},{5,12}};
        HENHMETAFILE emf=manual(kind,p,(Box){1,1,10,6},kind&1,NULL,0,packed_formats[f]);
        BYTE data[4096];
        if (!emf) return 1;
        UINT n=GetEnhMetaFileBits(emf,0,NULL);
        int ok=n && n<=sizeof(data) && GetEnhMetaFileBits(emf,n,data)==n;
        DeleteEnhMetaFile(emf);
        if (!ok) return 1;
        for (UINT i=0;i<n;i++) printf("%02x",data[i]);
        puts("");
    }
    return ferror(stdout)!=0;
}

static void run(int kind,int v,int format)
{
    struct trace t={0};
    DWORD pixels[Y][ROW];
    void *img=NULL,*a=NULL,*ga=NULL,*b=NULL,*gb=NULL,*attr=NULL;
    HENHMETAFILE emf=NULL;
    int scale=1+((v>>3)&1),s,ink=0,indexed=!!(v&16);
    Rect src={0,0,W/2,H/2},dst={0,0,src.w*scale,src.h*scale};
    Box r=v&2?(Box){2,2,8,4}:(Box){0,0,X,Y};
    Box input=kind<5?r:convert(kind,r);
    Pt p[]={{5,6},{29,6},{5,22}};
    if (v&4) {
        p[0].x=-3;
        if (kind>=2) { p[1].y=10; p[2].x=1; }
        else p[2].x=-3;
    }
    if (kind==0 || kind==2) for (int i=0;i<3;i++) p[i].y+=0.75f;
    for (int y=0;y<Y;y++) for (int x=0;x<ROW;x++)
        pixels[y][x]=format>=0?packed_color(format,x,y):indexed?0xff123456+((x+3*y)&15)*0x090503:
                      (kind<5 && (x+y)%3==0?0x99000000:0xff000000)|
                      ((13+x*15)<<16)|((26*y+7)<<8)|(x*7+y*9);
    TRY(GdipCreateBitmapFromScan0(X,Y,ROW*4,ARGB,(BYTE *)pixels,&img));
    TRY(GdipBitmapSetResolution(img,144,72));
    if (v&1) {
        TRY(GdipCreateImageAttributes(&attr));
        TRY(GdipSetImageAttributesWrapMode(attr,1,0,FALSE));
    }
    TRY(canvas(ref,&a,&ga));
    TRY(canvas(out,&b,&gb));
    TRY(GdipScaleWorldTransform(ga,scale,scale,0));
    TRY(GdipDrawImagePointsRect(ga,img,p,3,input.x,input.y,input.w,input.h,kind<5?PIXEL:kind-3,attr,NULL,NULL));
    emf=kind<5?manual(kind,p,r,v&1,&pixels[0][0],indexed,format>=0?packed_formats[format]:0):
               record(kind,!!(v&4),p,input,img,attr);
    TRY(!emf);
    TRY(GdipCreateMetafileFromEmf(emf,FALSE,&t.mf));
    for (int draw=0;draw<2;draw++) {
        for (int y=1;y<=H;y++) memset(out[y],0,W*4);
        if (draw) s=GdipDrawImageRectRectI(gb,t.mf,0,0,dst.w,dst.h,0,0,src.w,src.h,PIXEL,NULL,NULL,NULL);
        else s=GdipEnumerateMetafileSrcRectDestRectI(gb,t.mf,&dst,&src,PIXEL,visit,&t,NULL);
        int diff=0;
        ink=0;
        for (int y=0;y<H+2;y++) for (int x=0;x<PITCH;x++) {
            if (!y || y>H || x>=W) guard+=ref[y][x]!=0x55555555 || out[y][x]!=0x55555555;
            else { diff+=ref[y][x]!=out[y][x]; ink+=!!ref[y][x]; }
        }
        blank+=!ink;
        /* 回放须逐点一致，另独立检查物理单位写成像素后的范围。 */
        if (check && !draw && (t.unit!=PIXEL || !(fabsf(t.src.x-r.x)<0.00001f &&
            fabsf(t.src.y-r.y)<0.00001f && fabsf(t.src.w-r.w)<0.00001f &&
            fabsf(t.src.h-r.h)<0.00001f))) errors++;
        int bad=s || diff || (!draw && (t.play || t.seen!=1));
        failed[draw]+=!!bad;
        wrong[draw]+=diff;
        if ((!check || bad) && format>=0) printf("Packed/%lx ",packed_formats[format]);
        if (!check || bad)
            printf("%s v=%d draw=%d status=%d seen=%d play=%d attr=%lx unit=%lu src=%.9g,%.9g,%.9g,%.9g ink=%d diff=%d\n",
                names[kind],v,draw,s,t.seen,t.play,t.attr,t.unit,t.src.x,t.src.y,t.src.w,t.src.h,ink,diff);
    }
done:
    if (t.mf) GdipDisposeImage(t.mf);
    if (emf) DeleteEnhMetaFile(emf);
    if (attr) GdipDisposeImageAttributes(attr);
    if (gb) GdipDeleteGraphics(gb);
    if (b) GdipDisposeImage(b);
    if (ga) GdipDeleteGraphics(ga);
    if (a) GdipDisposeImage(a);
    if (img) GdipDisposeImage(img);
}

int main(int argc,char **argv)
{
    ULONG_PTR token;
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    if (argc==2 && !strcmp(argv[1],"--packed-emf")) return packed_files();
    check=argc==2 && !strcmp(argv[1],"--check");
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    if (argc==2 && !strcmp(argv[1],"--packed")) {
        for (int f=0;f<3;f++) for (int k=0;k<5;k++) for (int v=0;v<16;v++) run(k,v,f);
    } else for (int k=0;k<10;k++) for (int v=0;v<(k<5?32:16);v++) run(k,v,-1);
    GdiplusShutdown(token);
    for (int i=0;i<2;i++) printf("draw=%d failed=%d wrong=%d\n",i,failed[i],wrong[i]);
    printf("errors=%d blank=%d guard=%d cuts=%d accepted=%d\n",errors,blank,guard,cuts,accepted);
    return errors || blank || guard || (check && (accepted || failed[0] || failed[1]));
}
