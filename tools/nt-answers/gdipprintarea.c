/* SPDX-License-Identifier: MIT
 * 据微软 Graphics::Clear、SetClip、FillRegion、Metafile::PlayRecord 和
 * [MS-EMFPLUS] EmfPlusRegion。只画内存图，问清屏范围和区域记录里的节点数。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { int x,y,w,h; } Rect;
typedef BOOL (CALLBACK *Visit)(int,UINT,UINT,const BYTE *,void *);
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
#define API(name,...) int WINAPI Gdip##name(__VA_ARGS__)
API(RecordMetafileI,HDC,int,const Rect *,int,const WCHAR *,void **);
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(DisposeImage,void *);
API(GetImageGraphicsContext,void *,void **);
API(DeleteGraphics,void *);
API(SetPageUnit,void *,int);
API(GraphicsClear,void *,DWORD);
API(CreateRegionRectI,const Rect *,void **);
API(CombineRegionRectI,void *,const Rect *,int);
API(DeleteRegion,void *);
API(SetClipRegion,void *,void *,int);
API(CreateSolidFill,DWORD,void **);
API(DeleteBrush,void *);
API(FillRegion,void *,void *,void *);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);

enum { W=80,H=60,PIXEL=2 };
static DWORD pixels[2][H][W];
static int errors;

static BOOL CALLBACK visit(int type,UINT flags,UINT size,const BYTE *data,void *mf)
{
    int s=GdipPlayMetafileRecord(mf,type,flags,size,data);
    if (s) errors++;
    printf("record=%04x flags=%04x size=%u play=%d",type,flags,size,s);
    if (type==0x4008 || type==0x4009 || type==0x4013) {
        for (UINT i=0;i+4<=size && i<128;i+=4) {
            DWORD v;
            memcpy(&v,data+i,4);
            printf(" %08lx",v);
        }
    }
    putchar('\n');
    return TRUE;
}

#define TRY(call) do { int code=(call); if (code) { printf("line=%d status=%d\n",__LINE__,code); errors++; goto done; } } while (0)
static void probe(HDC dc,int layers,int fill)
{
    const Rect frame={0,0,W,H},outer={8,8,64,44},hole={20,16,40,28},island={32,24,16,12};
    void *images[2]={0},*g[2]={0},*mf=NULL,*record=NULL,*region=NULL,*brush=NULL;
    int s;
    memset(pixels,0,sizeof(pixels));
    printf("layers=%d fill=%d\n",layers,fill);
    TRY(GdipCreateRegionRectI(&outer,&region));
    if (layers>=1) TRY(GdipCombineRegionRectI(region,&hole,4));
    if (layers>=2) TRY(GdipCombineRegionRectI(region,&island,2));
    TRY(GdipCreateSolidFill(0xff0080ff,&brush));
    TRY(GdipRecordMetafileI(dc,4,&frame,PIXEL,NULL,&mf));
    TRY(GdipGetImageGraphicsContext(mf,&record));
    for (int j=0;j<2;j++) {
        TRY(GdipCreateBitmapFromScan0(W,H,W*4,0x26200a,(BYTE *)pixels[j],&images[j]));
        TRY(GdipGetImageGraphicsContext(images[j],&g[j]));
        TRY(GdipSetPageUnit(g[j],PIXEL));
    }
    for (int j=0;j<2;j++) {
        void *dst=j?record:g[0];
        if (j) TRY(GdipSetPageUnit(dst,PIXEL));
        TRY(GdipGraphicsClear(dst,0xffff0000));
        if (fill) TRY(GdipFillRegion(dst,brush,region));
        else {
            TRY(GdipSetClipRegion(dst,region,0));
            TRY(GdipGraphicsClear(dst,0xff0080ff));
        }
    }
    s=GdipDeleteGraphics(record);record=NULL;
    TRY(s);
    TRY(GdipEnumerateMetafileSrcRectDestRectI(g[1],mf,&frame,&frame,PIXEL,visit,mf,NULL));
    for (int j=0;j<2;j++) {
        s=GdipDeleteGraphics(g[j]);g[j]=NULL;
        TRY(s);
        int blue=0;
        for (int y=0;y<H;y++) for (int x=0;x<W;x++) blue+=pixels[j][y][x]==0xff0080ff;
        printf("%s blue=%d row=%08lx,%08lx,%08lx,%08lx\n",j?"replay":"direct",blue,
               pixels[j][30][4],pixels[j][30][12],pixels[j][30][24],pixels[j][30][40]);
    }
done:
    if (record) GdipDeleteGraphics(record);
    if (mf) GdipDisposeImage(mf);
    if (region) GdipDeleteRegion(region);
    if (brush) GdipDeleteBrush(brush);
    for (int j=0;j<2;j++) {
        if (g[j]) GdipDeleteGraphics(g[j]);
        if (images[j]) GdipDisposeImage(images[j]);
    }
}

int main(void)
{
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    HDC dc=CreateCompatibleDC(NULL);
    if (dc) {
        for (int layers=0;layers<=2;layers++)
            for (int fill=0;fill<=1;fill++) probe(dc,layers,fill);
        DeleteDC(dc);
    } else errors++;
    GdiplusShutdown(token);
    return errors!=0;
}
