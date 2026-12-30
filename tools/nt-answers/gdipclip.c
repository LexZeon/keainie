/* SPDX-License-Identifier: MIT
 * 据微软 Graphics::SetClip、ResetClip、Save、Restore、EnumerateMetafile
 * 和 [MS-EMFPLUS] Clipping Record Types。用矩形布尔运算逐点算图。
 * 默认问真机，--check 另核底座记录、读错时的状态和保护区。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { float x,y,w,h; } Box;
typedef struct { int x,y,w,h; } Rect;
typedef BOOL (CALLBACK *Visit)(int,UINT,UINT,const BYTE *,void *);
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
#define API(name,...) int WINAPI Gdip##name(__VA_ARGS__)
API(RecordMetafile,HDC,int,const Box *,int,const WCHAR *,void **);
API(GetHemfFromMetafile,void *,HENHMETAFILE *);
API(CreateMetafileFromEmf,HENHMETAFILE,BOOL,void **);
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(DisposeImage,void *);
API(GetImageGraphicsContext,void *,void **);
API(DeleteGraphics,void *);
API(SetPageUnit,void *,int);
API(TranslateWorldTransform,void *,float,float,int);
API(ScaleWorldTransform,void *,float,float,int);
API(ResetWorldTransform,void *);
API(CreateSolidFill,DWORD,void **);
API(DeleteBrush,void *);
API(FillRectangleI,void *,void *,int,int,int,int);
API(SetClipRectI,void *,int,int,int,int,int);
API(SetClipPath,void *,void *,int);
API(SetClipRegion,void *,void *,int);
API(SetClipHrgn,void *,HRGN,int);
API(SetClipGraphics,void *,void *,int);
API(CreateFromHDC,HDC,void **);
API(GetVisibleClipBounds,void *,Box *);
API(GetClipBounds,void *,Box *);
API(ResetClip,void *);
API(TranslateClipI,void *,int,int);
API(CreatePath,int,void **);
API(AddPathRectangleI,void *,int,int,int,int);
API(DeletePath,void *);
API(CreateRegionRectI,const Rect *,void **);
API(CombineRegionRectI,void *,const Rect *,int);
API(DeleteRegion,void *);
API(SaveGraphics,void *,UINT *);
API(RestoreGraphics,void *,UINT);
API(BeginContainer2,void *,UINT *);
API(BeginContainerI,void *,const Rect *,const Rect *,int,UINT *);
API(FillEllipseI,void *,void *,int,int,int,int);
API(FillRegion,void *,void *,void *);
API(IsVisiblePointI,void *,int,int,BOOL *);
API(EndContainer,void *,UINT);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(DrawImageRectRectI,void *,void *,int,int,int,int,int,int,int,int,int,void *,void *,void *);

enum { LAYERS=2, DIRECT=2 };
enum { W=88,H=72,PITCH=W+3,PIXEL=2,OBJECT=0x4008,RESET=0x4031,CLIP=0x4032,
       PATH=0x4033,REGION=0x4034,OFFSET=0x4035 };
static DWORD buf[H+2][PITCH];
static int check,errors,guards,leaks,cuts,accepted,changes,visibility;
static const DWORD red=0xffb73042,green=0xff149956,blue=0xff304aba;
static const char *const names[]={"rect","path","region","hrgn","graphics"};
struct result { int cases,failed,wrong,missing,extra; };
struct trace { void *mf; int status,resets,regions,offsets; };
static struct result total[5];

static int band(void *g,DWORD color,int y,int h)
{
    void *b;
    if (GdipCreateSolidFill(color,&b)) return 1;
    int s=GdipFillRectangleI(g,b,-10,y,60,h);
    return GdipDeleteBrush(b)||s;
}

/* B 是带矩形孔的区域。只用矩形的对照组没有孔。设置后立即释放来源。 */
static int second(void *g,int kind,int mode)
{
    Rect outer={8,6,24,20},hole={14,10,6,8};
    void *p,*bmp;
    HRGN r,h;
    int s;
    switch (kind) {
    case 0: return GdipSetClipRectI(g,8,6,24,20,mode);
    case 1:
        if (GdipCreatePath(0,&p)) return 1;
        s=GdipAddPathRectangleI(p,8,6,24,20)||GdipAddPathRectangleI(p,14,10,6,8)||
          GdipSetClipPath(g,p,mode);
        return GdipDeletePath(p)||s;
    case 2:
        if (GdipCreateRegionRectI(&outer,&p)) return 1;
        s=GdipCombineRegionRectI(p,&hole,4)||GdipSetClipRegion(g,p,mode);
        return GdipDeleteRegion(p)||s;
    case 3:
        r=CreateRectRgn(8,6,32,26);
        h=CreateRectRgn(14,10,20,18);
        s=!r||!h||!CombineRgn(r,r,h,RGN_DIFF)||GdipSetClipHrgn(g,r,mode);
        if (h) DeleteObject(h);
        if (r) DeleteObject(r);
        return s;
    default:
        if (GdipCreateBitmapFromScan0(40,32,0,0x26200a,NULL,&bmp)) return 1;
        s=GdipGetImageGraphicsContext(bmp,&p);
        if (!s) {
            s=GdipSetPageUnit(p,PIXEL)||GdipSetClipRectI(p,8,6,24,20,0)||
              GdipSetClipRectI(p,14,10,6,8,4)||GdipSetClipGraphics(g,p,mode)||
              GdipResetClip(p);
            if (GdipDeleteGraphics(p)) s=1;
        }
        return GdipDisposeImage(bmp)||s;
    }
}

static int paint(void *g,int kind,int mode,int reset,int variant)
{
    UINT id,inner;
    if (GdipSetPageUnit(g,PIXEL)||GdipSetClipRectI(g,4,3,20,20,0)) return 1;
    /* 来自设备的区域在设置时经过非恒等变换，填色前还原。 */
    if (kind>=3 && (variant&2) && (GdipTranslateWorldTransform(g,4,2,0)||
        GdipScaleWorldTransform(g,2,2,0))) return 1;
    if (second(g,kind,mode)||GdipResetWorldTransform(g)||band(g,red,-8,48)) return 1;
    if (!reset) return 0;
    return GdipSaveGraphics(g,&id)||GdipBeginContainer2(g,&inner)||GdipResetClip(g)||
           band(g,green,8,10)||GdipEndContainer(g,inner)||band(g,blue,12,3)||
           GdipResetClip(g)||GdipRestoreGraphics(g,id)||band(g,blue,20,3)||
           GdipResetClip(g)||band(g,green,27,9);
}

static DWORD layer_color(int x,int y,int kind,int mode,int v);

/* 据微软 Nested Graphics Containers，当前层与所有外层的裁剪取交集。
 * Save 只保存快照，不增加限制。按条带分开看子层、孙层和退栈后。 */
static int layers(void *g,int kind,int mode,int v,int direct)
{
    UINT outer,saved,inner;
    Rect frame={0,0,40,32};
    if (GdipSetPageUnit(g,PIXEL)||GdipSetClipRectI(g,6,0,20,32,(v&3)==1?4:0)) return 1;
    if ((v&3)==2 && GdipSetClipRectI(g,30,0,5,32,1)) return 1;
    if ((v&3)==3 && GdipSetClipRectI(g,14,0,4,32,4)) return 1;
    if ((v&4)?GdipBeginContainerI(g,&frame,&frame,PIXEL,&outer):GdipBeginContainer2(g,&outer)) return 1;
    if (GdipSetClipRectI(g,11,0,19,32,0)||GdipSaveGraphics(g,&saved)) return 1;
    if (mode>=6 && GdipResetClip(g)) return 1;
    if (mode!=6 && second(g,kind,mode==7?4:mode)) return 1;
    if (band(g,red,0,10)||GdipBeginContainer2(g,&inner)||GdipResetClip(g)) return 1;
    if ((v&4) && GdipSetClipRectI(g,2,0,19,32,0)) return 1;
    if (direct) {
        /* 区域填色另走一条画图路径。 */
        Rect strip={0,10,40,6};
        void *brush,*region;
        if (GdipCreateRegionRectI(&strip,&region)) return 1;
        int s=GdipCreateSolidFill(green,&brush);
        if (!s) {
            s=GdipFillRegion(g,brush,region);
            GdipDeleteBrush(brush);
        }
        GdipDeleteRegion(region);
        if (s) return 1;
        for (int x=0;x<40;x+=2) {
            BOOL visible=FALSE;
            if (GdipIsVisiblePointI(g,x,13,&visible)) return 1;
            if (!!visible!=!!layer_color(x,13,kind,mode,v)) visibility++;
        }
    } else if (band(g,green,10,6)) return 1;
    return (!(v&4)&&GdipEndContainer(g,inner))||GdipRestoreGraphics(g,saved)||
        band(g,blue,16,5)||GdipEndContainer(g,outer)||band(g,red,21,5)||
        GdipResetClip(g)||band(g,green,26,6);
}

static int record(void **out,int kind,int mode,int reset,int v)
{
    HDC dc=CreateCompatibleDC(NULL);
    Box frame={0,0,40,32};
    void *mf,*g;
    HENHMETAFILE emf=NULL;
    if (!dc) return 1;
    int s=GdipRecordMetafile(dc,4+(v&1),&frame,PIXEL,NULL,&mf);
    DeleteDC(dc);
    if (s) return 1;
    s=GdipGetImageGraphicsContext(mf,&g);
    if (!s) {
        s=reset==LAYERS?layers(g,kind,mode,v,0):paint(g,kind,mode,reset,v);
        if (GdipDeleteGraphics(g)) s=1;
    }
    if (!s) s=GdipGetHemfFromMetafile(mf,&emf);
    GdipDisposeImage(mf);
    if (s) return 1;
    s=GdipCreateMetafileFromEmf(emf,TRUE,out);
    if (s) DeleteEnhMetaFile(emf);
    return s;
}

static void reject(void *mf,int type,UINT flags,UINT size,const void *data)
{
    cuts++;
    if (!GdipPlayMetafileRecord(mf,type,flags,size,data)) accepted++;
}

static BOOL CALLBACK visit(int type,UINT flags,UINT size,const BYTE *data,void *arg)
{
    struct trace *t=arg;
    t->resets+=type==RESET;
    t->regions+=type==REGION;
    t->offsets+=type==OFFSET;
    if (check) {
        DWORD extra=0;
        if (type==RESET) reject(t->mf,type,flags,4,&extra);
        if (type==CLIP || type==REGION || type==PATH)
            reject(t->mf,type,flags|0xf00,size,data);
        if (type==CLIP || (type==OBJECT && (flags>>8)==4))
            for (UINT n=0;n<size;n++) reject(t->mf,type,flags,n,data);
    }
    int s=GdipPlayMetafileRecord(t->mf,type,flags,size,data);
    if (!t->status) t->status=s;
    return TRUE;
}

static DWORD expected(int x,int y,int kind,int mode,int reset)
{
    int a=x>=4 && x<24 && y>=3 && y<23;
    int b=x>=8 && x<32 && y>=6 && y<26 &&
          !(kind && x>=14 && x<20 && y>=10 && y<18);
    const int inside[]={b,a&&b,a||b,a!=b,a&&!b,b&&!a};
    if (reset) {
        if (inside[mode] && ((y>=12 && y<15)||(y>=20 && y<23))) return blue;
        /* 据 Nested Graphics Containers，第一次重置还受父层约束。 */
        if ((inside[mode] && y>=8 && y<18)||y>=27) return green;
    }
    return inside[mode]?red:0;
}

static DWORD layer_color(int x,int y,int kind,int mode,int v)
{
    int p=x>=6 && x<26;
    const int parent[]={p,!p,0,p && (x<14||x>=18)};
    int a=x>=11 && x<30,b=!!expected(x,y,kind,0,0);
    const int child[]={b,a&&b,a||b,a!=b,a&&!b,b&&!a,1,!b};
    if (y>=26) return green;
    if (!parent[v&3]) return 0;
    if (y>=21) return red;
    if (y>=16) return a?blue:0;
    if (!child[mode]) return 0;
    if (y>=10) return (!(v&4)||(x>=2 && x<21))?green:0;
    return red;
}

static int run(void *mf,int kind,int mode,int reset,int v,int draw)
{
    int scale=1+(reset==LAYERS?!!(v&4):v&1);
    Rect src=reset!=LAYERS && (v&2)?(Rect){2,2,34,28}:(Rect){0,0,40,32};
    Rect dst={4,4,src.w*scale,src.h*scale};
    Box after={0};
    void *bmp,*g;
    struct trace t={.mf=mf};
    memset(buf,0xcc,sizeof(buf));
    for (int y=1;y<=H;y++) memset(buf[y],0,W*4);
    if (GdipCreateBitmapFromScan0(draw==DIRECT?40:W,draw==DIRECT?32:H,4*PITCH,0x26200a,(BYTE *)buf[1],&bmp)) return 1;
    int s=GdipGetImageGraphicsContext(bmp,&g);
    if (!s && draw==DIRECT) {
        s=layers(g,kind,mode,v,1);
        if (GdipDeleteGraphics(g)) s=1;
    } else if (!s) {
        s=GdipSetPageUnit(g,PIXEL)||GdipSetClipRectI(g,6,5,73,60,0);
        if (!s) s=draw?GdipDrawImageRectRectI(g,mf,dst.x,dst.y,dst.w,dst.h,
                          src.x,src.y,src.w,src.h,PIXEL,NULL,NULL,NULL):
                       GdipEnumerateMetafileSrcRectDestRectI(g,mf,&dst,&src,PIXEL,visit,&t,NULL);
        if (GdipGetClipBounds(g,&after)||after.x!=6||after.y!=5||after.w!=73||after.h!=60) changes++;
        if (GdipDeleteGraphics(g)) s=1;
    }
    GdipDisposeImage(bmp);
    if (s) return 1;
    int wrong=0,missing=0,extra=0;
    for (int y=-1;y<=H;y++) for (int x=0;x<PITCH;x++) {
        DWORD got=buf[y+1][x];
        if (y<0||y>=H||x>=W) { guards+=got!=0xcccccccc; continue; }
        int visible=x>=6 && x<79 && y>=5 && y<65 && x<4+dst.w && y<4+dst.h;
        int u=src.x+(x-4)/scale,w=src.y+(y-4)/scale;
        if (draw==DIRECT) { visible=x<40 && y<32; u=x; w=y; }
        DWORD want=!visible?0:reset==LAYERS?layer_color(u,w,kind,mode,v):expected(u,w,kind,mode,reset);
        wrong+=got!=want;
        missing+=!got && want;
        extra+=got && !want;
        leaks+=!visible && got;
    }
    struct result *r=&total[draw+(reset==LAYERS?2:0)];
    r->cases++;
    r->failed+=wrong||t.status;
    r->wrong+=wrong;
    r->missing+=missing;
    r->extra+=extra;
    if (!draw && check && reset!=LAYERS && (t.resets!=3*reset || t.regions!=(kind>=2))) errors++;
    if (!check) printf("%s m=%d reset=%d v=%d draw=%d play=%d records=%d/%d diff=%d missing=%d extra=%d\n",
        names[kind],mode,reset,v,draw,t.status,t.resets,t.regions,wrong,missing,extra);
    return 0;
}

/* 每格写一个新区域。用完马上删除，跨两次对象表回绕再取回最早保存的裁剪。 */
static int stripes(void *g)
{
    HRGN empty=CreateRectRgn(0,0,0,0);
    void *bmp=NULL,*all=NULL;
    UINT id=0;
    int s=!empty||GdipCreateBitmapFromScan0(40,32,0,0x26200a,NULL,&bmp)||
        GdipGetImageGraphicsContext(bmp,&all)||GdipSetPageUnit(g,PIXEL)||
        second(g,3,0)||GdipSaveGraphics(g,&id);
    for (int i=0;i<160 && !s;i++) {
        int col=i%10,row=i/10;
        switch (i%5) {
        case 0: s=GdipSetClipHrgn(g,empty,0); break;
        case 1: s=GdipSetClipGraphics(g,all,0); break;
        default: s=second(g,i%5,0); break;
        }
        void *b;
        if (!s && !(s=GdipCreateSolidFill(red,&b))) {
            s=GdipFillRectangleI(g,b,col*4,row*2,4,2);
            GdipDeleteBrush(b);
        }
    }
    if (!s) s=GdipRestoreGraphics(g,id)||band(g,blue,11,4);
    if (all) GdipDeleteGraphics(all);
    if (bmp) GdipDisposeImage(bmp);
    if (empty) DeleteObject(empty);
    return s;
}

/* 据微软 Graphics::TranslateClip 和 [MS-EMFPLUS] EmfPlusOffsetClip。
 * 分开问录制变换与回放放大对位移的影响，暂不据此判分。 */
static int move_clip(void *g,int scale)
{
    return GdipSetPageUnit(g,PIXEL)||GdipScaleWorldTransform(g,scale,scale,0)||
        GdipSetClipRectI(g,2,3,6,4,0)||GdipTranslateClipI(g,3,2)||
        GdipResetWorldTransform(g)||band(g,red,0,32);
}

static int extra_case(int move,int v)
{
    Box frame={0,0,40,32};
    Rect src={0,0,40,32},dst={0,0,40,32};
    HDC dc=CreateCompatibleDC(NULL);
    void *mf=NULL,*g=NULL,*bmp=NULL;
    int scale=1+(v&1),wrong=0,ink=0,x0=W,y0=H;
    if (!dc) return 1;
    int s=GdipRecordMetafile(dc,4+(v&1),&frame,PIXEL,NULL,&mf);
    DeleteDC(dc);
    if (s) return 1;
    s=GdipGetImageGraphicsContext(mf,&g);
    if (!s) {
        s=move?move_clip(g,1+(v>>1)):stripes(g);
        if (GdipDeleteGraphics(g)) s=1;
    }
    struct trace t={.mf=mf};
    dst.w*=scale;
    dst.h*=scale;
    memset(buf,0,sizeof(buf));
    if (!s) s=GdipCreateBitmapFromScan0(W,H,4*PITCH,0x26200a,(BYTE *)buf[1],&bmp)||
              GdipGetImageGraphicsContext(bmp,&g);
    if (!s) {
        s=GdipSetPageUnit(g,PIXEL)||GdipEnumerateMetafileSrcRectDestRectI(g,mf,
            &dst,&src,PIXEL,visit,&t,NULL);
        if (GdipDeleteGraphics(g)) s=1;
    }
    if (bmp) GdipDisposeImage(bmp);
    GdipDisposeImage(mf);
    if (s) return 1;
    for (int y=0;y<H;y++) for (int x=0;x<W;x++) {
        DWORD got=buf[y+1][x];
        if (got) {
            ink++;
            if (x<x0) x0=x;
            if (y<y0) y0=y;
        }
        if (move) continue;
        int u=x/scale,w=y/scale,col=(u/4)%5;
        int b=!!expected(u,w,2,0,0);
        DWORD want=u>=40||w>=32?0:b && w>=11 && w<15?blue:
                   col==1 || (col>=2 && b)?red:0;
        wrong+=got!=want;
    }
    if (move) {
        printf("offset world=%d dest=%d records=%d play=%d x=%d y=%d ink=%d\n",
               1+(v>>1),scale,t.offsets,t.status,x0,y0,ink);
        return 0;
    }
    printf("tiles scale=%d regions=%d play=%d ink=%d diff=%d\n",scale,t.regions,t.status,ink,wrong);
    return check && (t.regions!=161||t.status||wrong);
}

/* 据微软 Graphics::GetVisibleClipBounds、TranslateClip 和 EndContainer。
 * 大小交替的外层之间插入只含一小格的 Save。末层挖孔后平移，
 * 跨层退回最外面再画蓝带。分别在内存位图和内存 DC 上取色。 */
static int deep(int depth,int dc)
{
    BITMAPINFO info={0};
    HDC hdc=NULL;
    HBITMAP dib=NULL;
    HGDIOBJ old=NULL;
    void *bitmap=NULL,*g=NULL,*bits=buf[0];
    Box local={0},visible={0};
    UINT outer=0,id;
    int s=0,wrong=0;
    if (dc) {
        info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
        info.bmiHeader.biWidth=40;
        info.bmiHeader.biHeight=-32;
        info.bmiHeader.biPlanes=1;
        info.bmiHeader.biBitCount=32;
        hdc=CreateCompatibleDC(NULL);
        if (hdc) dib=CreateDIBSection(hdc,&info,DIB_RGB_COLORS,&bits,NULL,0);
        if (dib) old=SelectObject(hdc,dib);
        s=!old || GdipCreateFromHDC(hdc,&g);
    } else {
        s=GdipCreateBitmapFromScan0(40,32,160,0x26200a,bits,&bitmap)||
            GdipGetImageGraphicsContext(bitmap,&g);
    }
    if (!s) {
        memset(bits,0,40*32*4);
        s=GdipSetPageUnit(g,PIXEL)||GdipSetClipRectI(g,6,2,22,28,0);
    }
    for (int i=0;!s && i<depth;i++) {
        s=GdipBeginContainer2(g,i?&id:&outer);
        if (s || i==depth-1) break;
        s=GdipSetClipRectI(g,1,1,1,1,0)||GdipSaveGraphics(g,&id)||
            GdipSetClipRectI(g,i==depth/2?12:1,3,29,25,0);
    }
    if (!s) s=GdipGetClipBounds(g,&local)||GdipGetVisibleClipBounds(g,&visible)||
        GdipSetClipRectI(g,14,0,7,32,4)||GdipTranslateClipI(g,2,0)||
        band(g,green,0,20)||GdipEndContainer(g,outer)||band(g,blue,20,12);
    if (g && GdipDeleteGraphics(g)) s=1;
    if (bitmap && GdipDisposeImage(bitmap)) s=1;
    if (dc && !GdiFlush()) s=1;
    if (!s) for (int y=0;y<32;y++) for (int x=0;x<40;x++) {
        int a=x>=6 && x<28 && y>=2 && y<30;
        int b=x>=12 && y>=3 && (x<16 || x>=23);
        DWORD want=!a?0:y>=20?blue:b?green:0;
        wrong+=!!((((DWORD *)bits)[40*y+x]^want)&0xffffff);
    }
    if (old) SelectObject(hdc,old);
    if (dib) DeleteObject(dib);
    if (hdc) DeleteDC(hdc);
    printf("depth=%d dc=%d status=%d local=%.0f,%.0f,%.0f,%.0f visible=%.0f,%.0f,%.0f,%.0f diff=%d\n",
        depth,dc,s,local.x,local.y,local.w,local.h,visible.x,visible.y,visible.w,visible.h,wrong);
    return s || (check && (wrong || visible.x!=12 || visible.y!=3 || visible.w!=16 || visible.h!=25));
}

/* 真机 gdipalpha 的 ddb_ellipse 和微软 Nested Graphics Containers。
 * 同一个兼容位图上画两遍，先整幅画，再分层剪。比较原图内的颜色和透明度。 */
static int ellipse(void)
{
    BITMAPINFO info={0};
    DWORD pixels[2][32][40]={0};
    HDC screen=GetDC(NULL),mem=screen?CreateCompatibleDC(screen):NULL;
    HBITMAP bitmap=mem?CreateCompatibleBitmap(screen,40,32):NULL;
    void *brush=NULL;
    int s=!bitmap||GdipCreateSolidFill(red,&brush),wrong=0,ink=0;
    info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth=40;
    info.bmiHeader.biHeight=-32;
    info.bmiHeader.biPlanes=1;
    info.bmiHeader.biBitCount=32;
    for (int pass=0;pass<2 && !s;pass++) {
        void *g=NULL;
        UINT id;
        if (SetDIBits(screen,bitmap,0,32,pixels[pass],&info,DIB_RGB_COLORS)!=32) { s=1; break; }
        HGDIOBJ old=SelectObject(mem,bitmap);
        s=!old||GdipCreateFromHDC(mem,&g)||GdipSetPageUnit(g,PIXEL);
        if (!s && pass) s=GdipSetClipRectI(g,7,3,19,20,0)||GdipBeginContainer2(g,&id)||
            GdipSetClipRectI(g,10,8,24,21,0);
        if (!s) s=GdipFillEllipseI(g,brush,2,2,36,28);
        if (!s && pass) s=GdipEndContainer(g,id);
        if (g && GdipDeleteGraphics(g)) s=1;
        if (old) SelectObject(mem,old);
        if (!s && GetDIBits(screen,bitmap,0,32,pixels[pass],&info,DIB_RGB_COLORS)!=32) s=1;
    }
    if (brush) GdipDeleteBrush(brush);
    if (bitmap) DeleteObject(bitmap);
    if (mem) DeleteDC(mem);
    if (screen) ReleaseDC(NULL,screen);
    for (int y=0;y<32;y++) for (int x=0;x<40;x++) {
        DWORD want=x>=10 && x<26 && y>=8 && y<23?pixels[0][y][x]:0;
        ink+=!!want;
        wrong+=pixels[1][y][x]!=want;
    }
    printf("ellipse status=%d ink=%d diff=%d\n",s,ink,wrong);
    return s || (check && (!ink||wrong));
}

int main(int argc,char **argv)
{
    ULONG_PTR token;
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    check=argc==2 && !strcmp(argv[1],"--check");
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    for (int kind=0;kind<5;kind++) for (int mode=0;mode<6;mode++)
    for (int reset=0;reset<2;reset++) for (int v=0;v<4;v++) {
        void *mf=NULL;
        if (record(&mf,kind,mode,reset,v)) { errors++; continue; }
        for (int draw=0;draw<2;draw++) errors+=!!run(mf,kind,mode,reset,v,draw);
        GdipDisposeImage(mf);
    }
    for (int kind=0;kind<3;kind++) for (int mode=0;mode<8;mode++)
    for (int v=0;v<8;v++) {
        void *mf=NULL;
        errors+=!!run(NULL,kind,mode,LAYERS,v,DIRECT);
        if (record(&mf,kind,mode,LAYERS,v)) { errors++; continue; }
        for (int draw=0;draw<2;draw++) errors+=!!run(mf,kind,mode,LAYERS,v,draw);
        GdipDisposeImage(mf);
    }
    for (int v=0;v<2;v++) errors+=extra_case(0,v);
    if (!check) for (int v=0;v<4;v++) errors+=extra_case(1,v);
    for (int dc=0;dc<2;dc++) {
        errors+=deep(9,dc);
        errors+=deep(17,dc);
        if (check) {
            errors+=deep(128,dc);
            errors+=deep(257,dc);
        }
    }
    errors+=ellipse();
    GdiplusShutdown(token);
    int failed=0;
    for (int i=0;i<5;i++) {
        struct result r=total[i];
        failed+=r.failed;
        if (i>=2) printf("layers ");
        printf("draw=%d cases=%d failed=%d wrong=%d missing=%d extra=%d\n",
            i>=2?i-2:i,r.cases,r.failed,r.wrong,r.missing,r.extra);
    }
    printf("visibility=%d\n",visibility);
    printf("errors=%d guard=%d leaks=%d changes=%d cuts=%d accepted=%d\n",
        errors,guards,leaks,changes,cuts,accepted);
    return errors || (check && (failed||visibility||guards||leaks||changes||accepted));
}
