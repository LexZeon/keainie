/* SPDX-License-Identifier: MIT
 * 据微软 Graphics::BeginContainer、EndContainer、Save、Restore 和 [MS-EMFPLUS]
 * State Record Types。仅从目标框算颜色，直接绘制和回放分别判。
 * 默认问真机，--check 另查底座对不完整记录的处理。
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
API(BitmapSetResolution,void *,float,float);
API(DisposeImage,void *);
API(GetImageGraphicsContext,void *,void **);
API(DeleteGraphics,void *);
API(SetPageUnit,void *,int);
API(GetDpiX,void *,float *);
API(GetDpiY,void *,float *);
API(TranslateWorldTransform,void *,float,float,int);
API(CreateSolidFill,DWORD,void **);
API(DeleteBrush,void *);
API(FillRectangle,void *,void *,float,float,float,float);
API(SetClipRect,void *,float,float,float,float,int);
API(SaveGraphics,void *,UINT *);
API(RestoreGraphics,void *,UINT);
API(BeginContainer,void *,const Box *,const Box *,int,UINT *);
API(BeginContainerI,void *,const Rect *,const Rect *,int,UINT *);
API(BeginContainer2,void *,UINT *);
API(EndContainer,void *,UINT);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(DrawImageRectRectI,void *,void *,int,int,int,int,int,int,int,int,int,void *,void *,void *);

enum { W=144,H=112,PITCH=W+3,PIXEL=2,SAVE=0x4025,BEGIN=0x4027,END=0x4029 };
static DWORD buf[H+2][PITCH];
static int check,errors,guards,cuts,accepted;
static const DWORD red=0xffb73042,green=0xff149956,blue=0xff304aba,yellow=0xffffdb41;
struct trace { void *mf; int status,begins,ends; };
struct result { int cases,failed,wrong,missing,extra; };
static struct result total[3];

static int fill(void *g,DWORD color,Box r)
{
    void *b;
    if (GdipCreateSolidFill(color,&b)) return 1;
    int s=GdipFillRectangle(g,b,r.x,r.y,r.w,r.h);
    return GdipDeleteBrush(b)||s;
}

/* 第 0 组用整数重载，其余组把同一个像素框换成来源单位。 */
static int begin(void *g,Box src,int kind,UINT *id)
{
    Box dst={12,10,32,24};
    if (!kind) {
        Rect a={12,10,32,24},b={src.x,src.y,src.w,src.h};
        return GdipBeginContainerI(g,&a,&b,PIXEL,id);
    }
    if (kind>1) {
        static const float per_inch[]={0,0,72,1,300,25.4f};
        float dx,dy;
        if (GdipGetDpiX(g,&dx)||GdipGetDpiY(g,&dy)||dx<=0||dy<=0) return 1;
        src.x*=per_inch[kind]/dx;
        src.y*=per_inch[kind]/dy;
        src.w*=per_inch[kind]/dx;
        src.h*=per_inch[kind]/dy;
    }
    return GdipBeginContainer(g,&dst,&src,kind+1,id);
}

static int paint(void *g,int kind,int shape,int v)
{
    UINT outer,saved,inner,plain,second;
    const float widths[]={16,32,64},heights[]={12,24,48};
    Box r={0,0,widths[shape%3],heights[shape/3]};
    if (v&1) { r.x=8; r.y=-4; }
    if ((v&3)==3) { r.x=4; r.y=6; }
    else if (v&2) { r.x=kind?-6.5f:-6; r.y=kind?9.5f:9; }
    Box middle={r.x+r.w/4,r.y+r.h/4,r.w/2,r.h/2};
    Box small={-3,5,8,12};
    if (GdipSetPageUnit(g,PIXEL)||((v&4)&&GdipTranslateWorldTransform(g,4,3,0))||
        ((v&4)&&GdipSetClipRect(g,0,0,52,48,0))||
        begin(g,r,kind,&outer)||fill(g,red,r)||GdipSaveGraphics(g,&saved)||
        GdipSetClipRect(g,middle.x,middle.y,middle.w,middle.h,0)||fill(g,green,r)||
        ((v&1)&&(GdipSaveGraphics(g,&second)||GdipTranslateWorldTransform(g,7,11,0)||
                 GdipSetClipRect(g,0,0,1,1,0)))||GdipRestoreGraphics(g,saved)) return 1;
    /* 再把另一个来源框映到中间的绿块，涂左半边。退出后回到上一层画蓝条。 */
    if (GdipBeginContainer(g,&middle,&small,PIXEL,&inner)||GdipBeginContainer2(g,&plain)||
        fill(g,yellow,(Box){-3,5,4,12})||(!(v&2)&&GdipEndContainer(g,plain))||
        GdipEndContainer(g,inner)||fill(g,blue,(Box){r.x,r.y,r.w,r.h/8})||
        GdipSetClipRect(g,r.x,r.y,1,1,0)||GdipEndContainer(g,outer)) return 1;
    return fill(g,green,(Box){48,36,6,4});
}

static int record(void **out,int kind,int shape,int v)
{
    Box frame={0,0,68,52};
    HDC dc=CreateCompatibleDC(NULL);
    void *mf,*g;
    HENHMETAFILE emf=NULL;
    if (!dc) return 1;
    int s=GdipRecordMetafile(dc,4+(v&1),&frame,PIXEL,NULL,&mf);
    DeleteDC(dc);
    if (s) return 1;
    s=GdipGetImageGraphicsContext(mf,&g);
    if (!s) {
        s=paint(g,kind,shape,v);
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
    t->begins+=type==BEGIN;
    t->ends+=type==END;
    /* 传回独立的载荷。前面没有记录头，单位只能取 flags 参数。 */
    DWORD copy[13]={0};
    if (check && type>=SAVE && type<=END) {
        if (size!=(type==BEGIN?36u:4u)) { errors++; return FALSE; }
        memcpy(copy+3,data,size);
        data=(const BYTE *)(copy+3);
        for (UINT n=0;n<size;n++) reject(t->mf,type,flags,n,data);
        reject(t->mf,type,flags,size+4,data);
        if (type==BEGIN) {
            reject(t->mf,type,0,size,data);
            reject(t->mf,type,7,size,data);
            DWORD old=copy[9];
            copy[9]=0;
            reject(t->mf,type,flags,size,data);
            copy[9]=old;
            for (int i=3;i<=10;i++) {
                old=copy[i];
                copy[i]=0x7fc00000;
                reject(t->mf,type,flags,size,data);
                copy[i]=old;
            }
        }
    }
    int s=GdipPlayMetafileRecord(t->mf,type,flags,size,data);
    if (!t->status) t->status=s;
    return TRUE;
}

/* 父层开裁剪时，末尾的绿块只有四列落在里面。 */
static DWORD expected(int x,int y,int clipped)
{
    if (clipped && x>=52) return 0;
    if (x>=48 && x<54 && y>=36 && y<40) return green;
    if (x<12 || x>=44 || y<10 || y>=34) return 0;
    if (y<13) return blue;
    if (x>=20 && x<36 && y>=16 && y<28) return x<28?yellow:green;
    return red;
}

static int run(void *mf,int kind,int shape,int v,int mode)
{
    void *bmp,*g;
    struct trace t={.mf=mf};
    int scale=mode && (v&2)?2:1;
    Rect src={0,0,68,52},dst={4,4,68*scale,52*scale};
    memset(buf,0xcc,sizeof(buf));
    for (int y=1;y<=H;y++) memset(buf[y],0,W*sizeof(DWORD));
    if (GdipCreateBitmapFromScan0(W,H,4*PITCH,0x26200a,(BYTE *)buf[1],&bmp)) return 1;
    int s=GdipBitmapSetResolution(bmp,144,72)||GdipGetImageGraphicsContext(bmp,&g);
    if (!s) {
        s=GdipSetPageUnit(g,PIXEL);
        if (!s && !mode) s=paint(g,kind,shape,v);
        if (!s && mode==1) s=GdipEnumerateMetafileSrcRectDestRectI(g,mf,&dst,&src,PIXEL,visit,&t,NULL);
        if (!s && mode==2) s=GdipDrawImageRectRectI(g,mf,dst.x,dst.y,dst.w,dst.h,
                                                    0,0,68,52,PIXEL,NULL,NULL,NULL);
        if (GdipDeleteGraphics(g)) s=1;
    }
    GdipDisposeImage(bmp);
    if (s) return 1;
    int wrong=0,missing=0,extra=0;
    for (int y=-1;y<=H;y++) for (int x=0;x<PITCH;x++) {
        DWORD got=buf[y+1][x];
        if (y<0||y>=H||x>=W) { guards+=got!=0xcccccccc; continue; }
        int u=mode?(x-4)/scale:x,w=mode?(y-4)/scale:y;
        DWORD want=expected(u-((v&4)?4:0),w-((v&4)?3:0),v&4);
        wrong+=got!=want;
        missing+=!got && want;
        extra+=got && !want;
    }
    struct result *r=&total[mode];
    r->cases++;
    r->failed+=wrong||t.status;
    r->wrong+=wrong;
    r->missing+=missing;
    r->extra+=extra;
    if (check && mode==1 && (t.begins!=2 || t.ends!=(v&2?2:3))) errors++;
    if (!check) printf("kind=%d shape=%d v=%d mode=%d play=%d stack=%d/%d diff=%d missing=%d extra=%d\n",
        kind,shape,v,mode,t.status,t.begins,t.ends,wrong,missing,extra);
    return 0;
}

int main(int argc,char **argv)
{
    ULONG_PTR token;
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    check=argc==2 && !strcmp(argv[1],"--check");
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    for (int kind=0;kind<6;kind++) for (int shape=0;shape<9;shape++) for (int v=0;v<8;v++) {
        void *mf=NULL;
        errors+=run(NULL,kind,shape,v,0);
        if (record(&mf,kind,shape,v)) { errors++; continue; }
        for (int mode=1;mode<=2;mode++) errors+=run(mf,kind,shape,v,mode);
        GdipDisposeImage(mf);
    }
    GdiplusShutdown(token);
    for (int i=0;i<3;i++) {
        struct result r=total[i];
        printf("mode=%d cases=%d failed=%d wrong=%d missing=%d extra=%d\n",
               i,r.cases,r.failed,r.wrong,r.missing,r.extra);
    }
    printf("errors=%d guard=%d cuts=%d accepted=%d\n",errors,guards,cuts,accepted);
    return errors || (check && (total[0].failed||total[1].failed||total[2].failed||guards||accepted));
}
