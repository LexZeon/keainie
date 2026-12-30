/* SPDX-License-Identifier: MIT
 * 据微软 Graphics::FillPath、GraphicsPath::SetFillMode、Metafile::PlayRecord。
 * 只录内存图，不开打印机。问没指定页面单位和非零环绕时的 EMF+ 记录与回放。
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
API(GetPageUnit,void *,int *);
API(CreateSolidFill,DWORD,void **);
API(DeleteBrush,void *);
API(CreatePath,int,void **);
API(AddPathRectangleI,void *,int,int,int,int);
API(FillPath,void *,void *,void *);
API(DeletePath,void *);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);

enum { SIDE=96,PIXEL=2 };
static DWORD pixels[SIDE][SIDE];
static int errors;

static BOOL CALLBACK visit(int type,UINT flags,UINT size,const BYTE *data,void *mf)
{
    int status=GdipPlayMetafileRecord(mf,type,flags,size,data);
    printf("record=%04x flags=%04x size=%u play=%d",type,flags,size,status);
    if (type==0x4008 || type==0x4014 || type==0x4030) {
        for (UINT j=0;j+4<=size && j<128;j+=4) {
            DWORD v;
            memcpy(&v,data+j,4);
            printf(" %08lx",v);
        }
    }
    printf("\n");
    return TRUE;
}

#define TRY(expr) do { if ((s=(expr))) { errors++; printf("line=%d status=%d\n",__LINE__,s); goto done; } } while (0)
static void run(HDC dc,int set_unit,int winding)
{
    const Rect frame={0,0,SIDE,SIDE};
    void *image=NULL,*canvas=NULL,*mf=NULL,*rec=NULL,*brush=NULL,*path=NULL;
    int s,unit=-1;
    printf("explicit=%d winding=%d\n",set_unit,winding);
    memset(pixels,0,sizeof(pixels));
    TRY(GdipCreateBitmapFromScan0(SIDE,SIDE,SIDE*4,0x26200a,(BYTE *)pixels,&image));
    TRY(GdipGetImageGraphicsContext(image,&canvas));
    TRY(GdipSetPageUnit(canvas,PIXEL));
    TRY(GdipRecordMetafileI(dc,4,&frame,PIXEL,NULL,&mf));
    TRY(GdipGetImageGraphicsContext(mf,&rec));
    if (set_unit) TRY(GdipSetPageUnit(rec,PIXEL));
    TRY(GdipGetPageUnit(rec,&unit));
    TRY(GdipCreateSolidFill(0xff0080ff,&brush));
    TRY(GdipCreatePath(winding,&path));
    TRY(GdipAddPathRectangleI(path,8,8,80,80));
    TRY(GdipAddPathRectangleI(path,32,32,32,32));
    TRY(GdipFillPath(rec,brush,path));
    s=GdipDeleteGraphics(rec); rec=NULL;
    TRY(s);
    TRY(GdipEnumerateMetafileSrcRectDestRectI(canvas,mf,&frame,&frame,PIXEL,visit,mf,NULL));
    s=GdipDeleteGraphics(canvas); canvas=NULL;
    TRY(s);
    printf("unit=%d outside=%08lx ring=%08lx center=%08lx\n",
        unit,pixels[2][2],pixels[20][20],pixels[48][48]);
done:
    if (rec) GdipDeleteGraphics(rec);
    if (canvas) GdipDeleteGraphics(canvas);
    if (path) GdipDeletePath(path);
    if (brush) GdipDeleteBrush(brush);
    if (mf) GdipDisposeImage(mf);
    if (image) GdipDisposeImage(image);
}

int main(void)
{
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    HDC dc=CreateCompatibleDC(NULL);
    if (dc) {
        for (int unit=0;unit<=1;unit++)
            for (int winding=0;winding<=1;winding++) run(dc,unit,winding);
        DeleteDC(dc);
    } else errors++;
    GdiplusShutdown(token);
    return errors!=0;
}
