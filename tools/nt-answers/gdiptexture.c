/* SPDX-License-Identifier: MIT
 * 据微软 TextureBrush、Pen、Graphics::EnumerateMetafile 和 [MS-EMFPLUS]。
 * 默认卷问真机选用的记录和画面。--check 另核底座写出的位图和变换。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lgdi32 -lole32 */
#define COBJMACROS
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { int x,y,w,h; } Rect;
typedef BOOL (CALLBACK *Visit)(int,UINT,UINT,const BYTE *,void *);
#define API(name,...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(SetImagePalette,void *,const DWORD *);
API(DisposeImage,void *);
API(CreateImageAttributes,void **);
API(SetImageAttributesRemapTable,void *,int,BOOL,UINT,const DWORD *);
API(SetImageAttributesWrapMode,void *,int,DWORD,BOOL);
API(DisposeImageAttributes,void *);
API(CreateTextureIAI,void *,void *,int,int,int,int,void **);
API(CreateMatrix2,float,float,float,float,float,float,void **);
API(SetTextureTransform,void *,void *);
API(SetTextureWrapMode,void *,int);
API(DeleteMatrix,void *);
API(DeleteBrush,void *);
API(CreatePen2,void *,float,int,void **);
API(DeletePen,void *);
API(GetImageGraphicsContext,void *,void **);
API(DeleteGraphics,void *);
API(SetPageUnit,void *,int);
API(FillRectangleI,void *,void *,int,int,int,int);
API(FillEllipseI,void *,void *,int,int,int,int);
API(DrawEllipseI,void *,void *,int,int,int,int);
API(CreatePath,int,void **);
API(AddPathPolygonI,void *,const POINT *,int);
API(FillPath,void *,void *,void *);
API(DrawPath,void *,void *,void *);
API(DeletePath,void *);
API(DrawRectangleI,void *,void *,int,int,int,int);
API(RecordMetafileI,HDC,int,const Rect *,int,const WCHAR *,void **);
API(RecordMetafileStreamI,IStream *,HDC,int,const Rect *,int,const WCHAR *,void **);
API(GetHemfFromMetafile,void *,HENHMETAFILE *);
API(CreateMetafileFromEmf,HENHMETAFILE,BOOL,void **);
API(EnumerateMetafileSrcRectDestRectI,void *,void *,const Rect *,const Rect *,int,Visit,void *,void *);
API(PlayMetafileRecord,void *,int,UINT,UINT,const BYTE *);

enum { W=36,H=28,PITCH=W+3,TW=9,TH=7,PIXEL=2,ARGB=0x26200a,RGB24=0x21808,INDEX4=0x30402 };
typedef DWORD Canvas[H+2][PITCH];
static const Rect frame={0,0,W,H};
static const float transforms[][6]={
    {1,0,0,1,0,0},{1,0,0,1,6,4},{0,1,-1,0,19,1},{2,0,0,2,4,3}
};
static const char *names[]={"rect","ellipse","path","pen-rect","pen-ellipse","pen-path"};
static int check,cases,failed,rejected,wrong,objects,bad,empty,errors,guard;
static void *path;
struct trial {
    void *mf;
    int wrap,matrix,shape,play,seen;
    DWORD tile[TW*TH];
};

static DWORD word(const BYTE *p)
{
    DWORD n;
    memcpy(&n,p,4);
    return n;
}

/* [MS-EMFPLUS] 的 EmfPlusBrush，或 EmfPlusPen 的末尾。测试的笔只设宽度。
 * 逐项读公开格式，避免写入和回放两边犯同一个错。 */
static int inspect(const struct trial *t,UINT size,const BYTE *p)
{
    UINT extra=t->matrix?24:0;
    if (t->shape>=3) {
        if (size<24 || word(p+8)!=0x80) return 1;
        p+=24;
        size-=24;
    }
    if (size!=44+extra+sizeof(t->tile) || word(p+4)!=2 || word(p+8)!=(extra?2u:0u) ||
        word(p+12)!=(UINT)t->wrap) return 1;
    if (extra && memcmp(p+16,transforms[t->matrix],extra)) return 1;
    p+=16+extra;
    return word(p+4)!=1 || word(p+8)!=TW || word(p+12)!=TH || word(p+16)!=TW*4 ||
           word(p+20)!=ARGB || word(p+24)!=0 || memcmp(p+28,t->tile,sizeof(t->tile));
}

static BOOL CALLBACK visit(int type,UINT flags,UINT size,const BYTE *p,void *ctx)
{
    struct trial *t=ctx;
    if (type==0x4008 && (flags>>8)==(t->shape>=3?2u:1u)) {
        t->seen++;
        objects++;
        if (check) bad+=!p || inspect(t,size,p);
        else printf("object=%x/%u ",flags,size);
    }
    if (!t->play) t->play=GdipPlayMetafileRecord(t->mf,type,flags,size,p);
    return TRUE;
}

static int draw(void *g,void *b,int shape)
{
    switch (shape) {
    case 0: return GdipFillRectangleI(g,b,2,2,31,23);
    case 1: return GdipFillEllipseI(g,b,2,2,31,23);
    case 2: return GdipFillPath(g,b,path);
    case 3: return GdipDrawRectangleI(g,b,4,4,26,18);
    case 4: return GdipDrawEllipseI(g,b,2,2,24,16);
    default: return GdipDrawPath(g,b,path);
    }
}

static int canvas(Canvas c,void **bitmap,void **g)
{
    int s;
    memset(c,0x55,sizeof(Canvas));
    for (int y=1;y<=H;y++) memset(c[y],0,W*4);
    s=GdipCreateBitmapFromScan0(W,H,PITCH*4,ARGB,(BYTE *)c[1],bitmap);
    if (!s) s=GdipGetImageGraphicsContext(*bitmap,g);
    if (!s) s=GdipSetPageUnit(*g,PIXEL);
    return s;
}

#define TRY(call) do { if ((s=(call))) { printf("error line=%d status=%d\n",__LINE__,s); errors++; goto done; } } while (0)

static void run(HDC dc,int type,int shape,int source,int wrap,int matrix)
{
    struct trial t={.wrap=wrap,.matrix=matrix,.shape=shape};
    DWORD pal[18]={0,16},map[2],hash=0;
    BYTE bits[9][48]={{0}};
    Canvas ref,out;
    void *src=NULL,*attrs=NULL,*texture=NULL,*m=NULL,*pen=NULL,*mf=NULL,*rec=NULL;
    void *a=NULL,*b=NULL,*ga=NULL,*gb=NULL,*ink;
    HENHMETAFILE emf=NULL;
    const float *f=transforms[matrix];
    int initial=errors+guard+bad,s,record=-1,diff=0,paint=0;
    int stride=source==1?-48:48,fmt=source==1?RGB24:source==2?INDEX4:ARGB;
    cases++;
    for (int i=0;i<16;i++) pal[i+2]=0xff205080u+i*0x090401u;
    map[0]=pal[4];
    map[1]=0xffab12de;
    /* 从有行尾的 11×9 图中取 (1,2) 起的 9×7，索引图从半字节开始。 */
    for (int y=0;y<9;y++) for (int x=0;x<11;x++) {
        BYTE *row=bits[stride<0?8-y:y];
        int index=(x+3*y)%16;
        DWORD color=pal[index+2];
        if (!source && x%2) color&=0x7fffffff;
        if (fmt==INDEX4) row[x/2]|=(BYTE)(index<<(x%2?0:4));
        else if (fmt==RGB24) memcpy(row+x*3,&color,3);
        else memcpy(row+x*4,&color,4);
        if (x>=1 && x<=TW && y>=2 && y<TH+2)
            t.tile[(y-2)*TW+x-1]=source==3 && color==map[0]?map[1]:color;
    }
    TRY(GdipCreateBitmapFromScan0(11,9,stride,fmt,bits[stride<0?8:0],&src));
    if (fmt==INDEX4) TRY(GdipSetImagePalette(src,pal));
    TRY(GdipCreateImageAttributes(&attrs));
    TRY(GdipSetImageAttributesWrapMode(attrs,wrap,0,FALSE));
    if (source==3) TRY(GdipSetImageAttributesRemapTable(attrs,1,TRUE,1,map));
    TRY(GdipCreateTextureIAI(src,attrs,1,2,TW,TH,&texture));
    TRY(GdipCreateMatrix2(f[0],f[1],f[2],f[3],f[4],f[5],&m));
    TRY(GdipSetTextureTransform(texture,m));
    if (shape>=3) TRY(GdipCreatePen2(texture,4,PIXEL,&pen));
    ink=pen?pen:texture;
    TRY(canvas(ref,&a,&ga));
    TRY(canvas(out,&b,&gb));
    TRY(GdipRecordMetafileI(dc,type,&frame,PIXEL,NULL,&mf));
    TRY(GdipGetImageGraphicsContext(mf,&rec));
    TRY(GdipSetPageUnit(rec,PIXEL));
    if (matrix%2) TRY(draw(ga,ink,shape));
    record=draw(rec,ink,shape);
    if (record) rejected++;
    if (!(matrix%2)) TRY(draw(ga,ink,shape));
    if (pen) { GdipDeletePen(pen); pen=NULL; }
    GdipDeleteBrush(texture); texture=NULL;
    GdipDisposeImageAttributes(attrs); attrs=NULL;
    GdipDisposeImage(src); src=NULL;
    memset(bits,0,sizeof(bits));
    s=GdipDeleteGraphics(rec); rec=NULL;
    TRY(s);
    TRY(GdipGetHemfFromMetafile(mf,&emf));
    GdipDisposeImage(mf); mf=NULL;
    TRY(GdipCreateMetafileFromEmf(emf,FALSE,&t.mf));
    TRY(GdipEnumerateMetafileSrcRectDestRectI(gb,t.mf,&frame,&frame,PIXEL,visit,&t,NULL));
    for (int y=0;y<H+2;y++) for (int x=0;x<PITCH;x++) {
        if (!y || y>H || x>=W) {
            guard+=ref[y][x]!=0x55555555 || out[y][x]!=0x55555555;
            continue;
        }
        diff+=ref[y][x]!=out[y][x];
        paint+=ref[y][x]!=0;
        hash=hash*31+out[y][x];
    }
    wrong+=diff;
    if (!paint) empty++;
done:
    if (!paint || s || record || diff || t.play || t.seen!=1 || errors+guard+bad!=initial) failed++;
    if (!check || !paint || (failed<4 && (t.play || diff || errors+guard+bad!=initial)))
        printf("%s type=%d src=%d wrap=%d matrix=%d record=%d play=%d paint=%d diff=%d hash=%08lx\n",
            names[shape],type,source,wrap,matrix,record,t.play,paint,diff,hash);
    if (t.mf) GdipDisposeImage(t.mf);
    if (emf) DeleteEnhMetaFile(emf);
    if (rec) GdipDeleteGraphics(rec);
    if (mf) GdipDisposeImage(mf);
    if (ga) GdipDeleteGraphics(ga);
    if (gb) GdipDeleteGraphics(gb);
    if (a) GdipDisposeImage(a);
    if (b) GdipDisposeImage(b);
    if (pen) GdipDeletePen(pen);
    if (texture) GdipDeleteBrush(texture);
    if (m) GdipDeleteMatrix(m);
    if (attrs) GdipDisposeImageAttributes(attrs);
    if (src) GdipDisposeImage(src);
}

/* Metafile(IStream*, ...) 和 [MS-EMFPLUS] 对象表。反复改变同一支画刷，
 * 录进互不重叠的格子，释放画刷和原图后，只用流中的字节重建画面。 */
struct page {
    void *mf;
    int play,count,reused;
    BYTE ids[256];
};

static BOOL CALLBACK replay(int type,UINT flags,UINT size,const BYTE *p,void *ctx)
{
    struct page *page=ctx;
    if (type==0x4008 && (flags>>8)==1) {
        page->count++;
        if (page->ids[flags&255]) page->reused++;
        page->ids[flags&255]=1;
    }
    if (!page->play) page->play=GdipPlayMetafileRecord(page->mf,type,flags,size,p);
    return TRUE;
}

static int sheet(HDC dc,int type)
{
    enum { COLS=12,ROWS=14,SW=37,SH=31 };
    struct page page={0};
    Canvas ref,out;
    DWORD bits[SH][SW];
    BYTE *bytes=NULL;
    void *src=NULL,*attrs=NULL,*brush=NULL,*mf=NULL,*rec=NULL,*m=NULL;
    void *a=NULL,*b=NULL,*ga=NULL,*gb=NULL;
    HENHMETAFILE emf=NULL;
    IStream *stream=NULL;
    LARGE_INTEGER zero={0};
    STATSTG st={0};
    ULONG got=0;
    int s,result=1,reject=0,diff=0,edge=-1;
    for (int y=0;y<SH;y++)
        for (int x=0;x<SW;x++) bits[y][x]=0xff000000u+0x501*x+0x30000*y;
    TRY(GdipCreateBitmapFromScan0(SW,SH,SW*4,ARGB,(BYTE *)bits,&src));
    TRY(GdipCreateImageAttributes(&attrs));
    TRY(GdipSetImageAttributesWrapMode(attrs,4,0xff00ffff,FALSE));
    TRY(GdipCreateTextureIAI(src,attrs,0,0,SW,SH,&brush));
    TRY(canvas(ref,&a,&ga));
    TRY(canvas(out,&b,&gb));
    TRY(CreateStreamOnHGlobal(NULL,TRUE,&stream));
    TRY(GdipRecordMetafileStreamI(stream,dc,type,&frame,PIXEL,NULL,&mf));
    TRY(GdipGetImageGraphicsContext(mf,&rec));
    TRY(GdipSetPageUnit(rec,PIXEL));
    /* 另问真机：设有边界外颜色时怎样录？底座暂不支持，不能影响后面的格子。 */
    TRY(GdipCreateMatrix2(1,0,0,1,50,50,&m));
    TRY(GdipSetTextureTransform(brush,m));
    GdipDeleteMatrix(m); m=NULL;
    edge=GdipFillRectangleI(rec,brush,0,0,W,H);
    for (int i=0;i<COLS*ROWS;i++) {
        int x=i%COLS*3,y=i/COLS*2;
        TRY(GdipSetTextureWrapMode(brush,i%4));
        TRY(GdipCreateMatrix2(1,0,0,1,i%13,i%11,&m));
        TRY(GdipSetTextureTransform(brush,m));
        GdipDeleteMatrix(m); m=NULL;
        TRY(GdipFillRectangleI(ga,brush,x,y,3,2));
        if (GdipFillRectangleI(rec,brush,x,y,3,2)) reject++;
    }
    GdipDeleteBrush(brush); brush=NULL;
    GdipDisposeImage(src); src=NULL;
    s=GdipDeleteGraphics(rec); rec=NULL;
    TRY(s);
    GdipDisposeImage(mf); mf=NULL;
    TRY(IStream_Stat(stream,&st,STATFLAG_NONAME));
    if (!st.cbSize.QuadPart || st.cbSize.QuadPart>16*1024*1024) goto done;
    bytes=malloc(st.cbSize.LowPart);
    if (!bytes) goto done;
    TRY(IStream_Seek(stream,zero,STREAM_SEEK_SET,NULL));
    TRY(IStream_Read(stream,bytes,st.cbSize.LowPart,&got));
    if (got!=st.cbSize.LowPart || !(emf=SetEnhMetaFileBits(got,bytes))) goto done;
    TRY(GdipCreateMetafileFromEmf(emf,FALSE,&page.mf));
    TRY(GdipEnumerateMetafileSrcRectDestRectI(gb,page.mf,&frame,&frame,PIXEL,replay,&page,NULL));
    for (int y=0;y<H+2;y++)
        for (int x=0;x<PITCH;x++) diff+=ref[y][x]!=out[y][x];
    printf("sheet type=%d edge=%d rejected=%d bytes=%lu count=%d reused=%d play=%d diff=%d\n",
        type,edge,reject,got,page.count,page.reused,page.play,diff);
    result=!edge || reject || page.count!=COLS*ROWS || !page.reused || page.play || diff;
done:
    if (page.mf) GdipDisposeImage(page.mf);
    if (emf) DeleteEnhMetaFile(emf);
    free(bytes);
    if (rec) GdipDeleteGraphics(rec);
    if (mf) GdipDisposeImage(mf);
    if (stream) IStream_Release(stream);
    if (ga) GdipDeleteGraphics(ga);
    if (gb) GdipDeleteGraphics(gb);
    if (a) GdipDisposeImage(a);
    if (b) GdipDisposeImage(b);
    if (brush) GdipDeleteBrush(brush);
    if (m) GdipDeleteMatrix(m);
    if (attrs) GdipDisposeImageAttributes(attrs);
    if (src) GdipDisposeImage(src);
    return result;
}

int main(int argc,char **argv)
{
    struct { UINT version; void *callback; BOOL thread,codecs; } input={1,NULL,FALSE,FALSE};
    const POINT pts[]={{4,4},{30,6},{26,21},{6,22}};
    ULONG_PTR token;
    HDC dc;
    check=argc==2 && !strcmp(argv[1],"--check");
    if (GdiplusStartup(&token,&input,NULL)) return 2;
    dc=CreateCompatibleDC(NULL);
    if (!dc || GdipCreatePath(0,&path) || GdipAddPathPolygonI(path,pts,4)) return 2;
    for (int shape=0;shape<6;shape++) {
        int old=failed,n=wrong;
        for (int type=4;type<=(check?5:4);type++)
            for (int src=0;src<4;src++)
                for (int wrap=0;wrap<5;wrap++)
                    for (int matrix=0;matrix<4;matrix++)
                        if (check || matrix==(wrap+src)%4) run(dc,type,shape,src,wrap,matrix);
        printf("%s failed=%d wrong=%d\n",names[shape],failed-old,wrong-n);
    }
    printf("total cases=%d failed=%d rejected=%d wrong=%d objects=%d bad=%d empty=%d errors=%d guard=%d\n",
        cases,failed,rejected,wrong,objects,bad,empty,errors,guard);
    int sheets=sheet(dc,4);
    sheets+=sheet(dc,5);
    GdipDeletePath(path);
    DeleteDC(dc);
    GdiplusShutdown(token);
    return check && (failed || sheets);
}
