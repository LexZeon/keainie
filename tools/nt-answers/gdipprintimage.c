/* SPDX-License-Identifier: MIT
 * 据微软 Graphics::DrawImage、SetInterpolationMode、SetPixelOffsetMode 和
 * [MS-EMFPLUS] EmfPlusDrawImagePoints。问来源框有小数时的取样和录制。
 * 只画内存图。MinGW-w64 -std=c11 -O1 -static -lgdiplus -lgdi32 */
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
API(SetInterpolationMode,void *,int);
API(SetPixelOffsetMode,void *,int);
API(DrawImageRectRect,void *,void *,float,float,float,float,float,float,float,float,int,void *,void *,void *);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);

enum { W=20,H=8,PIXEL=2,ARGB=0x26200a };
static DWORD pixels[2][H][W],source[4][6];
static int errors;

static BOOL CALLBACK visit(int type,UINT flags,UINT n,const BYTE *data,void *mf)
{
    int s=GdipPlayMetafileRecord(mf,type,flags,n,data);
    if (s) errors++;
    printf("record=%04x flags=%04x size=%u play=%d",type,flags,n,s);
    if (type==0x4008 || type==0x401a || type==0x401b) {
        for (UINT i=0;i+4<=n && i<36;i+=4) {
            DWORD v;
            memcpy(&v,data+i,4);
            printf(" %08lx",v);
        }
    }
    putchar('\n');
    return TRUE;
}

#define TRY(call) do { int code=(call); if (code) { printf("line=%d status=%d\n",__LINE__,code); errors++; goto done; } } while (0)
static void sample(HDC dc,void *img,int mode,int offset,float left)
{
    const Rect frame={0,0,W,H};
    void *images[2]={0},*g[2]={0},*mf=NULL,*record=NULL;
    int s;
    memset(pixels,0,sizeof(pixels));
    printf("mode=%d offset=%d left=%.2f\n",mode,offset,left);
    TRY(GdipRecordMetafileI(dc,4,&frame,PIXEL,NULL,&mf));
    TRY(GdipGetImageGraphicsContext(mf,&record));
    for (int j=0;j<2;j++) {
        TRY(GdipCreateBitmapFromScan0(W,H,W*4,ARGB,(BYTE *)pixels[j],&images[j]));
        TRY(GdipGetImageGraphicsContext(images[j],&g[j]));
        TRY(GdipSetPageUnit(g[j],PIXEL));
    }
    for (int j=0;j<2;j++) {
        void *dst=j?record:g[0];
        if (j) TRY(GdipSetPageUnit(dst,PIXEL));
        if (mode) TRY(GdipSetInterpolationMode(dst,mode));
        if (offset) TRY(GdipSetPixelOffsetMode(dst,offset));
        TRY(GdipDrawImageRectRect(dst,img,2,2,16,4,left,1,4,2,PIXEL,NULL,NULL,NULL));
    }
    s=GdipDeleteGraphics(record);record=NULL;
    TRY(s);
    TRY(GdipEnumerateMetafileSrcRectDestRectI(g[1],mf,&frame,&frame,PIXEL,visit,mf,NULL));
    for (int j=0;j<2;j++) {
        s=GdipDeleteGraphics(g[j]);g[j]=NULL;
        TRY(s);
        printf("%s",j?"replay":"direct");
        for (int x=0;x<W;x++) printf(" %08lx",pixels[j][4][x]);
        putchar('\n');
    }
done:
    if (record) GdipDeleteGraphics(record);
    if (mf) GdipDisposeImage(mf);
    for (int j=0;j<2;j++) {
        if (g[j]) GdipDeleteGraphics(g[j]);
        if (images[j]) GdipDisposeImage(images[j]);
    }
}

int main(void)
{
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    void *img=NULL;
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    HDC dc=CreateCompatibleDC(NULL);
    for (int y=0;y<4;y++) for (int x=0;x<6;x++) source[y][x]=0xff000000u+x*0x333333;
    if (dc && !GdipCreateBitmapFromScan0(6,4,24,ARGB,(BYTE *)source,&img)) {
        for (int mode=0;mode<=5;mode+=5) for (int offset=0;offset<=4;offset+=4)
            for (int j=0;j<4;j++) sample(dc,img,mode,offset,1+j*.25f);
        GdipDisposeImage(img);
    } else errors++;
    if (dc) DeleteDC(dc);
    GdiplusShutdown(token);
    return errors!=0;
}
