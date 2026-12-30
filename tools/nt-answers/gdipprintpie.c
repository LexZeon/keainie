/* SPDX-License-Identifier: MIT
 * 据微软 Graphics.DrawPie、Graphics.DrawArc、[MS-EMFPLUS] 2.3.4、2.3.5.1 和 GetEnhMetaFileBits。
 * 比较直接画和录下再画的重合半径、虚线起点。另录大图，只读自己生成的记录头。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { int x,y,w,h; } Rect;
typedef BOOL (CALLBACK *Visit)(int,UINT,UINT,const BYTE *,void *);
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
#define API(name,...) int WINAPI Gdip##name(__VA_ARGS__)
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(DisposeImage,void *);
API(GetImageGraphicsContext,void *,void **);
API(DeleteGraphics,void *);
API(SetPageUnit,void *,int);
API(CreatePen1,DWORD,float,int,void **);
API(SetPenDashStyle,void *,int);
API(DeletePen,void *);
API(CreateSolidFill,DWORD,void **);
API(DeleteBrush,void *);
API(DrawPieI,void *,void *,int,int,int,int,float,float);
API(DrawArcI,void *,void *,int,int,int,int,float,float);
API(FillPieI,void *,void *,int,int,int,int,float,float);
API(RecordMetafileI,HDC,int,const Rect *,int,const WCHAR *,void **);
API(GetHemfFromMetafile,void *,HENHMETAFILE *);
API(CreateMetafileFromEmf,HENHMETAFILE,BOOL,void **);
API(DrawImageRectI,void *,void *,int,int,int,int);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);

enum { W=96,H=64,LARGE=512,PIXEL=2,ARGB=0x26200a };
static int errors;
#define TRY(call) do { int code=(call); if (code) { printf("line=%d status=%d\n",__LINE__,code); errors++; goto done; } } while (0)

static DWORD word32(const BYTE *p)
{
    DWORD v;
    memcpy(&v,p,4);
    return v;
}

/* EMR_COMMENT_EMFPLUS 的标识后才是记录。先只按 Size 跨记录，不预设两个长度字段的次序。 */
static int headers(const BYTE *p,UINT n,int large)
{
    unsigned comments=0,records=0;
    while (n) {
        if (n<8) return 1;
        DWORD length=word32(p+4);
        if (length<8 || length>n) return 1;
        if (word32(p)==70 && length>=16 && word32(p+12)==0x2b464d45) {
            DWORD count=word32(p+8);
            if (count<4 || count>length-12) return 1;
            comments++;
            for (DWORD i=16;i<count+12;) {
                const BYTE *r=p+i;
                if (count+12-i<12) return 1;
                DWORD size=word32(r+4);
                if (size<12 || size>count+12-i) return 1;
                unsigned type=word32(r)&65535;
                if (large || (type>=0x4009 && type<=0x4019)) {
                    printf("comment=%u offset=%lu type=%04x flags=%04lx size=%lu words=",
                        comments,i-16,type,word32(r)>>16,size);
                    for (DWORD j=8;j+4<=size && j<24;j+=4) printf(" %08lx",word32(r+j));
                    putchar('\n');
                }
                records++;
                i+=size;
            }
        }
        p+=length;n-=length;
    }
    printf("comments=%u records=%u\n",comments,records);
    return !records;
}

static int paint(void *g,void *ink,int kind,float start,float sweep)
{
    if (kind==0) return GdipFillPieI(g,ink,8,12,80,40,start,sweep);
    if (kind==1) return GdipDrawArcI(g,ink,8,12,80,40,start,sweep);
    return GdipDrawPieI(g,ink,8,12,80,40,start,sweep);
}

/* 据 [MS-EMFPLUS] 2.3.4.2 和 2.3.4.12。录 DrawPie 时可能实际写成路径。
 * 另录一条弧，枚举回放时用相同的笔、矩形和布局，明确交给 DrawPie。 */
struct trial { void *mf; float start,sweep; int seen; };
static BOOL CALLBACK visit(int type,UINT flags,UINT n,const BYTE *data,void *arg)
{
    struct trial *t=arg;
    BYTE body[24];
    if (type==0x4012 && n==((flags&0x4000)?16u:24u)) {
        memcpy(body,data,n);
        memcpy(body,&t->start,4);
        memcpy(body+4,&t->sweep,4);
        type=0x4011;data=body;
        t->seen++;
    }
    int s=GdipPlayMetafileRecord(t->mf,type,flags,n,data);
    if (s || type==0x4011) printf("play=%04x status=%d\n",type,s);
    return TRUE;
}

static void sample(HDC dc,int kind,float start,float sweep)
{
    int large=kind==4;
    Rect frame={0,0,large?LARGE:W,large?LARGE:H};
    void *mf=NULL,*rec=NULL,*ink=NULL,*image=NULL,*bitmap=NULL,*g=NULL,*copy=NULL;
    HENHMETAFILE emf=NULL;
    BYTE *bytes=NULL;
    static DWORD pixels[LARGE*LARGE];
    DWORD rows[H][W];
    printf("kind=%d start=%g sweep=%g\n",kind,start,sweep);
    TRY(GdipRecordMetafileI(dc,4,&frame,PIXEL,NULL,&mf));
    TRY(GdipGetImageGraphicsContext(mf,&rec));
    TRY(GdipSetPageUnit(rec,PIXEL));
    if (large) {
        DWORD state=7;
        for (int i=0;i<LARGE*LARGE;i++) {
            state=1664525*state+1013904223;
            pixels[i]=0xff000000|(state>>8);
        }
        TRY(GdipCreateBitmapFromScan0(LARGE,LARGE,LARGE*4,ARGB,(BYTE *)pixels,&image));
        TRY(GdipDrawImageRectI(rec,image,0,0,LARGE,LARGE));
    } else {
        if (!kind) TRY(GdipCreateSolidFill(0xff0080ff,&ink));
        else TRY(GdipCreatePen1(0xff0080ff,4,0,&ink));
        if (kind==3 || kind==6) TRY(GdipSetPenDashStyle(ink,1));
        int status=kind>=5?paint(rec,ink,1,0,90):paint(rec,ink,kind,start,sweep);
        printf("record=%d\n",status);
    }
    int finish=GdipDeleteGraphics(rec);rec=NULL;
    TRY(finish);
    TRY(GdipGetHemfFromMetafile(mf,&emf));
    UINT n=GetEnhMetaFileBits(emf,0,NULL);
    if (!n || n>16*1024*1024 || !(bytes=malloc(n)) || GetEnhMetaFileBits(emf,n,bytes)!=n) {
        printf("read failed bytes=%u\n",n);errors++;goto done;
    }
    TRY(headers(bytes,n,large));
    if (large) goto done;
    TRY(GdipCreateMetafileFromEmf(emf,FALSE,&copy));
    for (int pass=0;pass<2;pass++) {
        memset(rows,0,sizeof(rows));
        TRY(GdipCreateBitmapFromScan0(W,H,W*4,ARGB,(BYTE *)rows,&bitmap));
        TRY(GdipGetImageGraphicsContext(bitmap,&g));
        TRY(GdipSetPageUnit(g,PIXEL));
        int s;
        if (!pass) s=paint(g,ink,kind,start,sweep);
        else if (kind<5) s=GdipDrawImageRectI(g,copy,0,0,W,H);
        else {
            struct trial t={copy,start,sweep,0};
            s=GdipEnumerateMetafileSrcRectDestRectI(g,copy,&frame,&frame,PIXEL,visit,&t,NULL);
            printf("replaced=%d\n",t.seen);
        }
        int close=GdipDeleteGraphics(g);g=NULL;
        TRY(close);
        GdipDisposeImage(bitmap);bitmap=NULL;
        int dots=0;
        for (int y=0;y<H;y++) for (int x=0;x<W;x++) dots+=rows[y][x]!=0;
        printf("pass=%d draw=%d ink=%d right=",pass,s,dots);
        for (int x=48;x<W;x++) putchar(rows[32][x]?'#':'.');
        printf(" down=");
        for (int y=32;y<H;y++) putchar(rows[y][48]?'#':'.');
        printf(" diagonal=");
        for (int i=0;i<28;i++) putchar(rows[32+i][48+i]?'#':'.');
        putchar('\n');
    }
done:
    if (g) GdipDeleteGraphics(g);
    if (bitmap) GdipDisposeImage(bitmap);
    if (copy) GdipDisposeImage(copy);
    if (rec) GdipDeleteGraphics(rec);
    if (mf) GdipDisposeImage(mf);
    if (emf) DeleteEnhMetaFile(emf);
    if (ink) { if (kind) GdipDeletePen(ink);else GdipDeleteBrush(ink); }
    if (image) GdipDisposeImage(image);
    free(bytes);
}

int main(void)
{
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    HDC dc=CreateCompatibleDC(NULL);
    if (dc) {
        const float sweeps[]={0,90,-90,360,-420};
        for (int kind=0;kind<=6;kind++) {
            if (kind==4) continue;
            for (int i=0;i<5;i++) sample(dc,kind,0,sweeps[i]);
            sample(dc,kind,45,135);
        }
        sample(dc,4,0,0);
        DeleteDC(dc);
    } else errors++;
    GdiplusShutdown(token);
    return errors!=0;
}
