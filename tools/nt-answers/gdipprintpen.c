/* SPDX-License-Identifier: MIT
 * 微软 Pen::SetDashOffset、Graphics::ScaleTransform、Metafile::PlayRecord。
 * 只画内存图。问缩放后像素笔的宽度和偏移一格的虚线，直画与单格式 EMF+ 回放各一份。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { int x,y,w,h; } Rect;
typedef BOOL (CALLBACK *Visit)(int,UINT,UINT,const BYTE *,void *);
#define API(name,...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(RecordMetafileI,HDC,int,const Rect *,int,const WCHAR *,void **);
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(DisposeImage,void *);
API(GetImageGraphicsContext,void *,void **);
API(DeleteGraphics,void *);
API(SetPageUnit,void *,int);
API(ScaleWorldTransform,void *,float,float,int);
API(CreatePen1,DWORD,float,int,void **);
API(SetPenDashArray,void *,const float *,int);
API(SetPenDashOffset,void *,float);
API(DeletePen,void *);
API(CreatePath,int,void **);
API(AddPathLineI,void *,int,int,int,int);
API(DrawPath,void *,void *,void *);
API(DeletePath,void *);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);

enum { W=192,H=96,PIXEL=2 };
static DWORD pixels[2][H][W];
static int errors;

static BOOL CALLBACK visit(int type,UINT flags,UINT size,const BYTE *data,void *mf)
{
    int status=GdipPlayMetafileRecord(mf,type,flags,size,data);
    if (status) errors++;
    printf("record=%04x flags=%04x size=%u play=%d",type,flags,size,status);
    if (type==0x4008 || type==0x4015 || type==0x402e || type==0x4030) {
        for (UINT j=0;j+4<=size && j<128;j+=4) {
            DWORD v;
            memcpy(&v,data+j,4);
            printf(" %08lx",v);
        }
    }
    printf("\n");
    return TRUE;
}

#define TRY(expr) do { int result=(expr); if (result) { errors++; printf("line=%d status=%d\n",__LINE__,result); goto done; } } while (0)
static void run(HDC dc,int unit,int scale,int dash)
{
    const Rect frame={0,0,W,H};
    const float pattern[]={3,2};
    void *image[2]={0},*g[2]={0},*mf=NULL,*rec=NULL,*pen=NULL,*path=NULL;
    int status;
    printf("unit=%d scale=%d dash=%d\n",unit,scale,dash);
    memset(pixels,0,sizeof(pixels));
    for (int i=0;i<2;i++) {
        TRY(GdipCreateBitmapFromScan0(W,H,W*4,0x26200a,(BYTE *)pixels[i],&image[i]));
        TRY(GdipGetImageGraphicsContext(image[i],&g[i]));
        TRY(GdipSetPageUnit(g[i],PIXEL));
    }
    TRY(GdipRecordMetafileI(dc,4,&frame,PIXEL,NULL,&mf));
    TRY(GdipGetImageGraphicsContext(mf,&rec));
    TRY(GdipSetPageUnit(rec,PIXEL));
    TRY(GdipCreatePath(0,&path));
    TRY(GdipAddPathLineI(path,8,24,88,24));
    TRY(GdipCreatePen1(0xff0080ff,4,unit,&pen));
    if (dash) {
        TRY(GdipSetPenDashArray(pen,pattern,2));
        if (dash==2) TRY(GdipSetPenDashOffset(pen,1));
    }
    TRY(GdipScaleWorldTransform(g[0],scale,scale,0));
    TRY(GdipScaleWorldTransform(rec,scale,scale,0));
    TRY(GdipDrawPath(g[0],pen,path));
    TRY(GdipDrawPath(rec,pen,path));
    status=GdipDeleteGraphics(rec); rec=NULL;
    TRY(status);
    TRY(GdipEnumerateMetafileSrcRectDestRectI(g[1],mf,&frame,&frame,PIXEL,visit,mf,NULL));
    for (int i=0;i<2;i++) {
        status=GdipDeleteGraphics(g[i]); g[i]=NULL;
        TRY(status);
        printf("%s rows=",i?"replay":"direct");
        for (int y=0;y<H;y++) {
            int ink=0;
            for (int x=0;x<W;x++) ink+=pixels[i][y][x]!=0;
            if (ink) printf("%d/%d,",y,ink);
        }
        printf(" center=");
        for (int x=0;x<W;x++) putchar(pixels[i][24*scale][x]?'#':'.');
        putchar('\n');
    }
done:
    if (rec) GdipDeleteGraphics(rec);
    if (pen) GdipDeletePen(pen);
    if (path) GdipDeletePath(path);
    if (mf) GdipDisposeImage(mf);
    for (int i=0;i<2;i++) {
        if (g[i]) GdipDeleteGraphics(g[i]);
        if (image[i]) GdipDisposeImage(image[i]);
    }
}

int main(void)
{
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    HDC dc=CreateCompatibleDC(NULL);
    if (dc) {
        for (int unit=0;unit<=PIXEL;unit+=PIXEL)
            for (int scale=1;scale<=2;scale++)
                for (int dash=0;dash<=2;dash++) run(dc,unit,scale,dash);
        DeleteDC(dc);
    } else errors++;
    GdiplusShutdown(token);
    return errors!=0;
}
