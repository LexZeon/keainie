/* SPDX-License-Identifier: MIT
 * 据微软 TextureBrush、ImageAttributes::SetWrapMode、Graphics::EnumerateMetafile
 * 和 [MS-EMFPLUS]。问夹取时图外颜色、错切半格时的取样和录制。
 * 只画内存图。MinGW-w64 -std=c11 -O1 -static -lgdiplus -lgdi32 */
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
API(CreateImageAttributes,void **);
API(SetImageAttributesWrapMode,void *,int,DWORD,BOOL);
API(DisposeImageAttributes,void *);
API(CreateTextureIAI,void *,void *,int,int,int,int,void **);
API(CreateMatrix2,float,float,float,float,float,float,void **);
API(SetTextureTransform,void *,void *);
API(DeleteMatrix,void *);
API(DeleteBrush,void *);
API(FillRectangleI,void *,void *,int,int,int,int);
API(RecordMetafileI,HDC,int,const Rect *,int,const WCHAR *,void **);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);

enum { W=16,H=7,PIXEL=2,ARGB=0x26200a };
static int errors;
static BOOL CALLBACK visit(int type,UINT flags,UINT n,const BYTE *data,void *mf)
{
    int s=GdipPlayMetafileRecord(mf,type,flags,n,data);
    if (s) errors++;
    printf("record=%04x flags=%04x size=%u play=%d",type,flags,n,s);
    if (type==0x4008) for (UINT i=0;i+4<=n && i<68;i+=4) {
        DWORD v;
        memcpy(&v,data+i,4);
        printf(" %08lx",v);
    }
    putchar('\n');
    return TRUE;
}

#define TRY(call) do { int code=(call); if (code) { printf("line=%d status=%d\n",__LINE__,code); errors++; goto done; } } while (0)
static void sample(HDC dc,void *img,int wrap,DWORD outside,float shear)
{
    const Rect frame={0,0,W,H};
    DWORD rows[2][H][W]={0};
    void *attrs=NULL,*brush=NULL,*matrix=NULL,*mf=NULL,*record=NULL,*dst[2]={0},*g[2]={0};
    int s;
    printf("wrap=%d outside=%08lx shear=%.1f\n",wrap,outside,shear);
    TRY(GdipCreateImageAttributes(&attrs));
    TRY(GdipSetImageAttributesWrapMode(attrs,wrap,outside,FALSE));
    TRY(GdipCreateTextureIAI(img,attrs,0,0,4,3,&brush));
    TRY(GdipCreateMatrix2(1,0,shear,1,5,2,&matrix));
    TRY(GdipSetTextureTransform(brush,matrix));
    for (int j=0;j<2;j++) {
        TRY(GdipCreateBitmapFromScan0(W,H,W*4,ARGB,(BYTE *)rows[j],&dst[j]));
        TRY(GdipGetImageGraphicsContext(dst[j],&g[j]));
        TRY(GdipSetPageUnit(g[j],PIXEL));
    }
    TRY(GdipFillRectangleI(g[0],brush,0,0,W,H));
    s=GdipDeleteGraphics(g[0]);g[0]=NULL;
    TRY(s);
    TRY(GdipRecordMetafileI(dc,4,&frame,PIXEL,NULL,&mf));
    TRY(GdipGetImageGraphicsContext(mf,&record));
    TRY(GdipSetPageUnit(record,PIXEL));
    s=GdipFillRectangleI(record,brush,0,0,W,H);
    printf("record_fill=%d\n",s);
    s=GdipDeleteGraphics(record);record=NULL;
    TRY(s);
    TRY(GdipEnumerateMetafileSrcRectDestRectI(g[1],mf,&frame,&frame,PIXEL,visit,mf,NULL));
    s=GdipDeleteGraphics(g[1]);g[1]=NULL;
    TRY(s);
done:
    if (record) GdipDeleteGraphics(record);
    if (mf) GdipDisposeImage(mf);
    for (int j=0;j<2;j++) {
        if (g[j]) GdipDeleteGraphics(g[j]);
        if (dst[j]) GdipDisposeImage(dst[j]);
        for (int y=0;y<H;y++) {
            printf("%s y=%d",j?"replay":"direct",y);
            for (int x=0;x<W;x++) printf(" %08lx",rows[j][y][x]);
            putchar('\n');
        }
    }
    if (matrix) GdipDeleteMatrix(matrix);
    if (brush) GdipDeleteBrush(brush);
    if (attrs) GdipDisposeImageAttributes(attrs);
}

int main(void)
{
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    DWORD pixels[3][4];
    void *img=NULL;
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    HDC dc=CreateCompatibleDC(NULL);
    for (int y=0;y<3;y++) for (int x=0;x<4;x++) pixels[y][x]=0xff000000u+x*0x550000+y*0x7700;
    if (dc && !GdipCreateBitmapFromScan0(4,3,16,ARGB,(BYTE *)pixels,&img)) {
        for (int j=0;j<3;j++) {
            float shear=j==0?0:j==1?.5f:2;
            sample(dc,img,0,0,shear);
            sample(dc,img,3,0,shear);
            sample(dc,img,4,0,shear);
            sample(dc,img,4,0xff0000ff,shear);
        }
        GdipDisposeImage(img);
    } else errors++;
    if (dc) DeleteDC(dc);
    GdiplusShutdown(token);
    return errors!=0;
}
