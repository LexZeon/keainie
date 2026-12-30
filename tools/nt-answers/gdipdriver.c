/* SPDX-License-Identifier: MIT
 * 微软 Graphics::DrawDriverString、DriverStringOptions、GetEnhMetaFileBits、
 * [MS-EMFPLUS] EmfPlusDrawDriverString。只用内存图和内存 DC。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { float x,y; } Pt;
typedef struct { int x,y,w,h; } Rect;
#define API(name,...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(GetImageGraphicsContext,void *,void **);
API(SetPageUnit,void *,int);
API(DeleteGraphics,void *);
API(DisposeImage,void *);
API(CreateSolidFill,DWORD,void **);
API(DeleteBrush,void *);
API(CreateLineBrushFromRectI,const Rect *,DWORD,DWORD,int,int,void **);
API(SetLineBlend,void *,const float *,const float *,int);
API(CreateTexture,void *,int,void **);
typedef struct { float x,y,w,h; } Box;
API(DrawString,void *,const WCHAR *,int,void *,const Box *,void *,void *);
API(GetGenericFontFamilySansSerif,void **);
API(DeleteFontFamily,void *);
API(CreateFont,void *,float,int,int,void **);
API(DeleteFont,void *);
API(CreateMatrix2,float,float,float,float,float,float,void **);
API(DeleteMatrix,void *);
API(RecordMetafileI,HDC,int,const Rect *,int,const WCHAR *,void **);
API(GetHemfFromMetafile,void *,HENHMETAFILE *);
API(DrawDriverString,void *,const WCHAR *,int,void *,void *,const Pt *,int,void *);

enum { N=300, PIXEL=2 };
static DWORD pixels[N][N];
static DWORD read32(const BYTE *p)
{
    DWORD v;
    memcpy(&v,p,4);
    return v;
}

/* 打出完整记录，保留字形表和坐标表之间以及末尾的补齐。--emf 给离线 PDF 题整页。 */
static int records(HENHMETAFILE emf,int dump)
{
    UINT n=GetEnhMetaFileBits(emf,0,NULL);
    BYTE *b=n?malloc(n):NULL;
    int seen=0;
    if (!b || GetEnhMetaFileBits(emf,n,b)!=n) goto done;
    if (dump) {
        for (UINT i=0;i<n;i++) printf("%02x",b[i]);
        puts("");
        seen=1;
        goto done;
    }
    for (UINT at=0;n-at>=8;) {
        const BYTE *r=b+at;
        DWORD size=read32(r+4);
        if (size<8 || size>n-at) break;
        at+=size;
        if (read32(r)!=70 || size<16 || read32(r+12)!=0x2b464d45) continue;
        DWORD left=read32(r+8);
        if (left<4 || left>size-12) break;
        left-=4;
        for (const BYTE *p=r+16;left>=12;) {
            DWORD len=read32(p+4);
            if (len<12 || len>left) break;
            if (LOWORD(read32(p))==0x4036 || LOWORD(read32(p))==0x401c) {
                printf(" record=");
                for (DWORD j=0;j<len;j++) printf("%02x",p[j]);
                seen++;
            }
            p+=len;
            left-=len;
        }
    }
done:
    free(b);
    return seen;
}

static int page(HDC dc,void *font,void *brush,int k,int dump,int patterned)
{
    const Rect frame={0,0,N,N};
    Pt pos[]={{64,100},{164,146},{128,84},{90,176}};
    const int opts[]={1,1,1,3,5,9,1};
    int count=k==1?4:3;
    if (patterned && k==2) pos[1]=pos[2]=pos[0];
    const WCHAR *text=k==6?L"A\xd835\xdc65":L"HIHI";
    void *bmp=NULL,*g=NULL,*mf=NULL,*rec=NULL,*matrix=NULL;
    HENHMETAFILE emf=NULL;
    int error=1;
    memset(pixels,0,sizeof(pixels));
    if (GdipCreateBitmapFromScan0(N,N,N*4,0x26200a,(BYTE *)pixels,&bmp) ||
        GdipGetImageGraphicsContext(bmp,&g) || GdipSetPageUnit(g,PIXEL) ||
        GdipRecordMetafileI(dc,4,&frame,PIXEL,NULL,&mf) ||
        GdipGetImageGraphicsContext(mf,&rec) || GdipSetPageUnit(rec,PIXEL)) goto done;
    if (!patterned && k==2 && GdipCreateMatrix2(1,.25f,.5f,1,10,20,&matrix)) goto done;
    int a,b;
    if (patterned && !k) {
        const Box box={40,40,210,190};
        a=GdipDrawString(g,L"BOO\nHIH",7,font,&box,NULL,brush);
        b=GdipDrawString(rec,L"BOO\nHIH",7,font,&box,NULL,brush);
    } else {
        a=GdipDrawDriverString(g,text,count,font,brush,pos,opts[k],matrix);
        b=GdipDrawDriverString(rec,text,count,font,brush,pos,opts[k],matrix);
    }
    GdipDeleteGraphics(g);g=NULL;
    GdipDeleteGraphics(rec);rec=NULL;
    if (GdipGetHemfFromMetafile(mf,&emf)) goto done;
    if (!dump) {
        int alpha=0,ink=0,x0=N,y0=N,x1=0,y1=0;
        for (int y=0;y<N;y++) for (int x=0;x<N;x++) if (pixels[y][x]>>24) {
            ink++;alpha=max(alpha,(int)(pixels[y][x]>>24));
            x0=min(x0,x);y0=min(y0,y);x1=max(x1,x+1);y1=max(y1,y+1);
        }
        if (patterned) printf("Brush/%d maxAlpha=%d ",patterned,alpha);
        printf("Driver/%d opts=%d direct=%d draw=%d ink=%d box=%d,%d,%d,%d",
               k,opts[k],a,b,ink,x0,y0,x1,y1);
    }
    int seen=records(emf,dump);
    if (!dump) printf(" seen=%d\n",seen);
    error=dump && (b || !seen);
done:
    if (emf) DeleteEnhMetaFile(emf);
    if (matrix) GdipDeleteMatrix(matrix);
    if (g) GdipDeleteGraphics(g);
    if (rec) GdipDeleteGraphics(rec);
    if (bmp) GdipDisposeImage(bmp);
    if (mf) GdipDisposeImage(mf);
    return error;
}

/* 微软 Graphics::DrawString、DrawDriverString、TextureBrush 和 LinearGradientBrush。
 * 两种半透明画刷各问多行排版、分散的原点和重叠的原点。--brush-emf 只取前两项。 */
static int brushes(HDC dc,void *font,int dump)
{
    const Rect box={40,40,80,32};
    const float at[]={0,.25f,1},factors[]={.25f,1,0};
    DWORD tile[8][8];
    void *image=NULL,*ramp=NULL,*texture=NULL;
    int failed=1;
    for (int y=0;y<8;y++) for (int x=0;x<8;x++)
        tile[y][x]=((x<4)^(y<4))?0x80ff0000:0x800000ff;
    if (GdipCreateLineBrushFromRectI(&box,0x80ff0000,0x800000ff,0,1,&ramp) ||
        GdipSetLineBlend(ramp,factors,at,3) ||
        GdipCreateBitmapFromScan0(8,8,32,0x26200a,(BYTE *)tile,&image) ||
        GdipCreateTexture(image,0,&texture)) goto done;
    failed=0;
    for (int b=1;b<=2;b++) for (int k=0;k<(dump?2:3);k++)
        failed+=page(dc,font,b==1?ramp:texture,k,dump,b);
done:
    if (texture) GdipDeleteBrush(texture);
    if (image) GdipDisposeImage(image);
    if (ramp) GdipDeleteBrush(ramp);
    return failed;
}

int main(int argc,char **argv)
{
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    int dump=argc==2 && !strcmp(argv[1],"--emf"),failed=1;
    void *family=NULL,*font=NULL,*brush=NULL;
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    HDC dc=CreateCompatibleDC(NULL);
    if (dc && !GdipGetGenericFontFamilySansSerif(&family) && !GdipCreateFont(family,32,0,PIXEL,&font)
        && !GdipCreateSolidFill(0xff2040c0,&brush)) {
        if (argc==2 && (!strcmp(argv[1],"--brush") || !strcmp(argv[1],"--brush-emf")))
            failed=brushes(dc,font,!strcmp(argv[1],"--brush-emf"));
        else {
            failed=0;
            for (int k=0;k<(dump?2:7);k++) failed+=page(dc,font,brush,k,dump,0);
        }
    }
    if (brush) GdipDeleteBrush(brush);
    if (font) GdipDeleteFont(font);
    if (family) GdipDeleteFontFamily(family);
    if (dc) DeleteDC(dc);
    GdiplusShutdown(token);
    return failed;
}
