/* SPDX-License-Identifier: MIT
 * 微软 [MS-EMFPLUS] 2.3.7、Graphics::BeginContainer、Nested Graphics Containers。
 * 用 GdiComment 指定两框的文件次序，分清录制和读取。只向内存图回放。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lgdi32 */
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
API(CreateMetafileFromEmf,HENHMETAFILE,BOOL,void **);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);
API(DrawImageRectRectI,void *,void *,int,int,int,int,int,int,int,int,int,void *,void *,void *);

enum { SIDE=128,PIXEL=2 };
struct trace { void *mf; int status,count; };

static BOOL CALLBACK visit(int type,UINT flags,UINT n,const BYTE *data,void *arg)
{
    struct trace *t=arg;
    if (type>=0x4025 && type<=0x4029) t->count++;
    int s=GdipPlayMetafileRecord(t->mf,type,flags,n,data);
    if (s && !t->status) t->status=s;
    return TRUE;
}

static int emit(HDC dc,UINT type,UINT flags,const void *p,UINT n)
{
    DWORD words[13]={0x2b464d45,type|(flags<<16),12+n,n};
    if (n>sizeof(words)-16) return 0;
    if (n) memcpy(words+4,p,n);
    return GdiComment(dc,16+n,(const BYTE *)words);
}

/* 第一框 (48,40,32,32)，第二框 (32,32,16,16)。在 (36,36) 画 8×8。
 * 互换映射方向会落在两个不同位置，原样画是第三个位置。 */
static HENHMETAFILE make_page(int kind)
{
    const RECT frame={0,0,3387,3387};
    HDC dc=CreateEnhMetaFileW(NULL,NULL,&frame,NULL);
    if (!dc) return NULL;
    DWORD head[]={0xdbc01002,1,96,96},index=1,body[9];
    float boxes[]={48,40,32,32,32,32,16,16};
    memcpy(body,boxes,32);
    body[8]=index;
    DWORD fill[]={0xff336699,1,36|(36<<16),8|(8<<16)};
    float scale=kind==5?2:1;
    int ok=emit(dc,0x4001,0,head,16) && emit(dc,0x4030,PIXEL,&scale,4);
    if (!kind) ok=ok && emit(dc,0x4027,PIXEL,body,36);
    else {
        ok=ok && emit(dc,0x402d,0,(float[]){10,6},8) &&
            emit(dc,0x4032,0,(float[]){32,32,8,16},16) && emit(dc,0x4028,0,&index,4);
        if (kind==2) ok=ok && emit(dc,0x402b,0,NULL,0);
        if (kind==3) ok=ok && emit(dc,0x4031,0,NULL,0);
        if (kind==4) ok=ok && emit(dc,0x4032,0,(float[]){38,32,20,16},16);
    }
    ok=ok && emit(dc,0x400a,0xc000,fill,16) && emit(dc,0x4029,0,&index,4) &&
        emit(dc,0x4002,0,NULL,0);
    HENHMETAFILE emf=CloseEnhMetaFile(dc);
    if (!ok && emf) { DeleteEnhMetaFile(emf); return NULL; }
    return emf;
}

static int run(int kind,int pass)
{
    DWORD pixels[SIDE][SIDE]={0};
    const Rect page={0,0,SIDE,SIDE};
    void *bitmap=NULL,*g=NULL;
    struct trace t={0};
    HENHMETAFILE emf=make_page(kind);
    int s=emf?GdipCreateMetafileFromEmf(emf,FALSE,&t.mf):-1;
    if (!s) s=GdipCreateBitmapFromScan0(SIDE,SIDE,SIDE*4,0x26200a,(BYTE *)pixels,&bitmap);
    if (!s) s=GdipGetImageGraphicsContext(bitmap,&g);
    if (!s) s=GdipSetPageUnit(g,PIXEL);
    if (!s && !pass) s=GdipEnumerateMetafileSrcRectDestRectI(g,t.mf,&page,&page,PIXEL,visit,&t,NULL);
    if (!s && pass) s=GdipDrawImageRectRectI(g,t.mf,0,0,SIDE,SIDE,0,0,SIDE,SIDE,PIXEL,NULL,NULL,NULL);
    if (g) GdipDeleteGraphics(g);
    if (bitmap) GdipDisposeImage(bitmap);
    if (t.mf) GdipDisposeImage(t.mf);
    if (emf) DeleteEnhMetaFile(emf);
    int x0=SIDE,y0=SIDE,x1=0,y1=0,ink=0;
    for (int y=0;y<SIDE;y++) for (int x=0;x<SIDE;x++) if (pixels[y][x]) {
        if (x<x0) x0=x;
        if (y<y0) y0=y;
        if (x>=x1) x1=x+1;
        if (y>=y1) y1=y+1;
        ink++;
    }
    printf("kind=%d pass=%d status=%d states=%d play=%d ink=%d box=%d,%d,%d,%d\n",
        kind,pass,s,t.count,t.status,ink,x0,y0,x1,y1);
    return s || t.status;
}

int main(void)
{
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    int errors=0;
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    for (int k=0;k<6;k++) for (int pass=0;pass<2;pass++) errors+=run(k,pass);
    GdiplusShutdown(token);
    return errors!=0;
}
