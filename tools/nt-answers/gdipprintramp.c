/* SPDX-License-Identifier: MIT
 * 据微软 LinearGradientBrush、Graphics::EnumerateMetafile 和 [MS-EMFPLUS] 2.2.2.24、25。
 * 只画内存图。问非方框内渐变的方向、预设颜色和保留色。编法见 docs/research/questions-for-windows.md。 */
#include <windows.h>
#include <stdio.h>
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
API(CreateLineBrushFromRectI,const Rect *,DWORD,DWORD,int,int,void **);
API(SetLineBlend,void *,const float *,const float *,int);
API(SetLinePresetBlend,void *,const DWORD *,const float *,int);
API(DeleteBrush,void *);
API(FillRectangleI,void *,void *,int,int,int,int);
API(RecordMetafileI,HDC,int,const Rect *,int,const WCHAR *,void **);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);

enum { W=24,H=12,PIXEL=2,ARGB=0x26200a };
static const Rect frame={0,0,W,H};
static int errors;
struct pass { void *mf; int change; };
static BOOL CALLBACK visit(int type,UINT flags,UINT n,const BYTE *data,void *arg)
{
    struct pass *pass=arg;
    BYTE copy[256];
    if (type==0x4008 && flags>>8==1 && n>=48 && n<=sizeof(copy)) {
        memcpy(copy,data,n);
        if (pass->change&1) copy[40]^=255;
        if (pass->change&2) copy[44]^=255;
        data=copy;
        printf("brush flags=%04x bytes=%u",flags,n);
        for (UINT i=0;i+4<=n;i+=4) {
            DWORD v;
            memcpy(&v,data+i,4);
            printf(" %08lx",v);
        }
        putchar('\n');
    }
    int s=GdipPlayMetafileRecord(pass->mf,type,flags,n,data);
    if (s) {
        printf("record=%04x play=%d\n",type,s);
        if (!pass->change) errors++;
    }
    return TRUE;
}
#define TRY(call) do { int code=(call); if (code) { printf("line=%d status=%d\n",__LINE__,code); errors++; goto done; } } while (0)
static void draw(void *brush,void *mf,int change)
{
    DWORD rows[H][W]={0};
    void *bitmap=NULL,*g=NULL;
    struct pass pass={mf,change};
    printf("change=%d\n",change);
    TRY(GdipCreateBitmapFromScan0(W,H,W*4,ARGB,(BYTE *)rows,&bitmap));
    TRY(GdipGetImageGraphicsContext(bitmap,&g));
    TRY(GdipSetPageUnit(g,PIXEL));
    if (change<0) {
        TRY(GdipFillRectangleI(g,brush,0,0,W,H));
    } else {
        TRY(GdipEnumerateMetafileSrcRectDestRectI(g,mf,&frame,&frame,PIXEL,visit,&pass,NULL));
    }
done:
    if (g) GdipDeleteGraphics(g);
    if (bitmap) GdipDisposeImage(bitmap);
    for (int y=0;y<H;y+=3) {
        printf("y=%d",y);
        for (int x=0;x<W;x+=2) printf(" %08lx",rows[y][x]);
        putchar('\n');
    }
}
static void sample(HDC dc,int mode,int table)
{
    const Rect box={4,3,16,6};
    const float at[]={0,.25f,1},factors[]={.25f,1,0};
    const DWORD colors[]={0xff0000ff,0xff00ff00,0xffff0000};
    void *brush=NULL,*mf=NULL,*g=NULL;
    printf("mode=%d table=%d\n",mode,table);
    TRY(GdipCreateLineBrushFromRectI(&box,0xffff0000,0xff0000ff,mode,0,&brush));
    if (table==1) TRY(GdipSetLineBlend(brush,factors,at,3));
    if (table==2) TRY(GdipSetLinePresetBlend(brush,colors,at,3));
    TRY(GdipRecordMetafileI(dc,4,&frame,PIXEL,NULL,&mf));
    TRY(GdipGetImageGraphicsContext(mf,&g));
    TRY(GdipSetPageUnit(g,PIXEL));
    TRY(GdipFillRectangleI(g,brush,0,0,W,H));
    int s=GdipDeleteGraphics(g);g=NULL;
    TRY(s);
    for (int j=-1;j<=(mode==0 && table==1?3:0);j++) draw(brush,mf,j);
done:
    if (g) GdipDeleteGraphics(g);
    if (mf) GdipDisposeImage(mf);
    if (brush) GdipDeleteBrush(brush);
}
int main(void)
{
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    HDC dc=CreateCompatibleDC(NULL);
    if (dc) {
        for (int mode=0;mode<4;mode++) for (int table=0;table<3;table++) sample(dc,mode,table);
        DeleteDC(dc);
    } else errors++;
    GdiplusShutdown(token);
    return errors!=0;
}
