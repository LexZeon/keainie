/* SPDX-License-Identifier: MIT
 * 粗糙的输入：带大块私有数据的 TIFF、Exif 坏掉一项的 JPEG、长度写错的 EMF+ 记录，
 * 还有给新建的图、旋转过的图、没列全的标签设属性。
 * 据微软 GdipLoadImageFromStream、GdipSetPropertyItem、Property Item Descriptions、
 * TIFF 6.0、CIPA Exif、[MS-EMFPLUS] 的记录头 Size、DataSize。每行一问，照样能问真机。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lgdi32 -lole32 -luuid */
#define COBJMACROS
#include <windows.h>
#include <ole2.h>
#include <stdio.h>
#include <string.h>

typedef struct { ULONG id,length; WORD type; void *value; } Item;
#define API(name,...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(LoadImageFromStream,IStream *,void **);
API(SaveImageToStream,void *,IStream *,const CLSID *,const void *);
API(GetImageWidth,void *,UINT *);
API(GetImageHeight,void *,UINT *);
API(ImageRotateFlip,void *,int);
API(SetPropertyItem,void *,const Item *);
API(GetPropertyItemSize,void *,ULONG,UINT *);
API(GetPropertyItem,void *,ULONG,UINT,Item *);
API(DisposeImage,void *);
API(GetImageGraphicsContext,void *,void **);
API(DeleteGraphics,void *);
API(GraphicsClear,void *,DWORD);
API(BitmapGetPixel,void *,int,int,DWORD *);
API(DrawImageRectI,void *,void *,int,int,int,int);
API(CreateMetafileFromEmf,HENHMETAFILE,BOOL,void **);

static const CLSID jpeg_codec={0x557cf401,0x1a04,0x11d3,{0x9a,0x73,0,0,0xf8,0x1e,0xf3,0x2e}};
static const CLSID tiff_codec={0x557cf405,0x1a04,0x11d3,{0x9a,0x73,0,0,0xf8,0x1e,0xf3,0x2e}};

static void word(BYTE **p,WORD v) { memcpy(*p,&v,2); *p+=2; }
static void dword(BYTE **p,DWORD v) { memcpy(*p,&v,4); *p+=4; }
static void entry(BYTE **p,WORD tag,WORD type,DWORD count,DWORD value)
{
    word(p,tag); word(p,type); dword(p,count); dword(p,value);
}

static IStream *stream_of(const void *data,SIZE_T size)
{
    IStream *s=NULL;
    HGLOBAL g=GlobalAlloc(GMEM_MOVEABLE,size);
    void *to=GlobalLock(g);
    memcpy(to,data,size);
    GlobalUnlock(g);
    CreateStreamOnHGlobal(g,TRUE,&s);
    return s;
}

static void opened(const char *name,IStream *s)
{
    void *image=NULL;
    UINT w=0,h=0;
    int rc=GdipLoadImageFromStream(s,&image);
    if (!rc) { GdipGetImageWidth(image,&w); GdipGetImageHeight(image,&h); GdipDisposeImage(image); }
    printf("Rough/%s\topen=%d size=%ux%u\n",name,rc,w,h);
    IStream_Release(s);
}

/* 4×4 灰度，标签 37724（Photoshop 的 ImageSourceData）带 count 字节真数据 */
static void big_private(const char *name,DWORD count)
{
    BYTE *file=calloc(1,count+512),*p=file;
    DWORD after=8+2+10*12+4;
    memcpy(p,"II*\0",4); p+=4;
    dword(&p,8);
    word(&p,10);
    entry(&p,256,4,1,4); entry(&p,257,4,1,4); entry(&p,258,3,1,8); entry(&p,259,3,1,1);
    entry(&p,262,3,1,1); entry(&p,273,4,1,after); entry(&p,277,3,1,1); entry(&p,278,4,1,4);
    entry(&p,279,4,1,16); entry(&p,37724,7,count,after+16);
    dword(&p,0);
    for (int i=0;i<16;i++) p[i]=i*16;
    opened(name,stream_of(file,after+16+count));
    free(file);
}

static BYTE jpeg[4096];
static ULONG jpeg_size;
static void make_jpeg(void)
{
    void *image=NULL;
    IStream *s=NULL;
    LARGE_INTEGER zero={{0}};
    GdipCreateBitmapFromScan0(8,8,0,0x21808,NULL,&image);
    CreateStreamOnHGlobal(NULL,TRUE,&s);
    GdipSaveImageToStream(image,s,&jpeg_codec,NULL);
    IStream_Seek(s,zero,STREAM_SEEK_SET,NULL);
    IStream_Read(s,jpeg,sizeof(jpeg),&jpeg_size);
    IStream_Release(s);
    GdipDisposeImage(image);
}

/* 在 SOI 后面塞一段 Exif：方向是好的，另一项的个数写坏 */
static IStream *with_exif(DWORD count)
{
    BYTE file[8192],*p=file,*length;
    *p++=0xff; *p++=0xd8; *p++=0xff; *p++=0xe1;
    length=p; p+=2;
    memcpy(p,"Exif\0\0II*\0",10); p+=10;
    dword(&p,8);
    word(&p,2);
    entry(&p,0x0112,3,1,1);
    entry(&p,0x013b,2,count,8);
    dword(&p,0);
    length[0]=(p-length)>>8; length[1]=p-length;
    memcpy(p,jpeg+2,jpeg_size-2); p+=jpeg_size-2;
    return stream_of(file,p-file);
}

static void set(const char *name,void *image,ULONG id,WORD type,const void *value,ULONG length)
{
    Item item={id,length,type,(void *)value};
    BYTE back[256];
    UINT size=0;
    int rc=GdipSetPropertyItem(image,&item),got=GdipGetPropertyItemSize(image,id,&size),same=0;
    if (!got && size<=sizeof(back) && !GdipGetPropertyItem(image,id,size,(Item *)back)) {
        Item *read=(Item *)back;
        same=read->type==type && read->length==length && !memcmp(read->value,value,length);
    }
    printf("Rough/%s\tset=%d get=%d same=%d\n",name,rc,got,same);
}

static int saves(void *image,const CLSID *codec)
{
    IStream *s=NULL;
    CreateStreamOnHGlobal(NULL,TRUE,&s);
    int rc=GdipSaveImageToStream(image,s,codec,NULL);
    IStream_Release(s);
    return rc;
}

static void properties(void)
{
    static const WORD upright=1;
    static const DWORD third[]={1,3},delay[]={10,10};
    static const BYTE version[]={2,3,0,0};
    void *image=NULL;
    IStream *s;
    GdipCreateBitmapFromScan0(4,4,0,0x26200a,NULL,&image);
    set("new_turn",image,0x0112,3,&upright,2);
    set("new_artist",image,0x013b,2,"Ann",4);
    set("new_delay",image,0x5100,4,delay,8);
    printf("Rough/new_saves\tjpeg=%d tiff=%d\n",saves(image,&jpeg_codec),saves(image,&tiff_codec));
    GdipDisposeImage(image);
    s=with_exif(4);
    if (GdipLoadImageFromStream(s,&image)) { puts("Rough/jpeg\tnone"); return; }
    set("jpeg_gps",image,0x0000,1,version,4);
    set("jpeg_gps_ref",image,0x0001,2,"N",2);
    set("jpeg_exposure",image,0x829a,5,third,8);
    set("jpeg_time_short",image,0x0132,2,"2026",5);
    printf("Rough/jpeg_saves\tjpeg=%d tiff=%d\n",saves(image,&jpeg_codec),saves(image,&tiff_codec));
    printf("Rough/turned\trotate=%d\n",GdipImageRotateFlip(image,1));
    set("turned_turn",image,0x0112,3,&upright,2);
    GdipDisposeImage(image);
    IStream_Release(s);
}

static LONG WINAPI crashed(EXCEPTION_POINTERS *e)
{
    printf("crash=%08lx\n",e->ExceptionRecord->ExceptionCode);
    fflush(stdout);
    ExitProcess(3);
}

static void *canvas;
static HENHMETAFILE emf;
static DWORD WINAPI draw(void *unused)
{
    void *graphics=NULL,*mf=NULL;
    (void)unused;
    GdipGetImageGraphicsContext(canvas,&graphics);
    GdipGraphicsClear(graphics,0xffffffff);
    int rc=GdipCreateMetafileFromEmf(emf,FALSE,&mf);
    if (!rc) { rc=GdipDrawImageRectI(graphics,mf,0,0,64,64); GdipDisposeImage(mf); }
    GdipDeleteGraphics(graphics);
    return rc;
}

/* 一条注释里：开头、写坏长度的那条。注释后面是普通 EMF 的黑色实心块，再一条正常收尾的注释 */
static void bad_record(const char *name,WORD type,DWORD size,DWORD bytes,DWORD count)
{
    RECT box={0,0,1000,1000};
    HDC dc=CreateEnhMetaFileW(NULL,NULL,&box,NULL);
    BYTE data[256]={0},*p=data;
    HANDLE t;
    DWORD rc=~0u,color=0;
    memcpy(p,"EMF+",4); p+=4;
    /* EmfPlusHeader，双份 */
    word(&p,0x4001); word(&p,1); dword(&p,28); dword(&p,16);
    dword(&p,0xdbc01002); dword(&p,0); dword(&p,96); dword(&p,96);
    word(&p,type); word(&p,0x4000); dword(&p,size); dword(&p,bytes);
    dword(&p,count);
    for (int i=0;i<8;i++) dword(&p,0x00100010*i);
    GdiComment(dc,p-data,data);
    p=data;
    memcpy(p,"EMF+",4); p+=4;
    /* GetDC：下面的普通记录要画 */
    word(&p,0x4004); word(&p,0); dword(&p,12); dword(&p,0);
    GdiComment(dc,p-data,data);
    PatBlt(dc,0,0,1000,1000,BLACKNESS);
    p=data+4;
    word(&p,0x4002); word(&p,0); dword(&p,12); dword(&p,0);
    GdiComment(dc,p-data,data);
    emf=CloseEnhMetaFile(dc);
    printf("Rough/%s\t",name);
    fflush(stdout);
    t=CreateThread(NULL,0,draw,NULL,0,NULL);
    if (WaitForSingleObject(t,4000)) { puts("stuck"); fflush(stdout); ExitProcess(2); }
    GetExitCodeThread(t,&rc);
    CloseHandle(t);
    GdipBitmapGetPixel(canvas,8,8,&color);
    printf("draw=%lu pixel=%08lx\n",rc,color);
    DeleteEnhMetaFile(emf);
}

int main(int argc,char **argv)
{
    ULONG_PTR token;
    struct { UINT version; void *callback; BOOL a,b; } start={1};
    CoInitialize(NULL);
    GdiplusStartup(&token,&start,NULL);
    SetUnhandledExceptionFilter(crashed);
    const char *only=argc>1?argv[1]:"";
    make_jpeg();
    if (!*only || !strcmp(only,"open")) {
        big_private("tiff_private_1m",1<<20);
        big_private("tiff_private_17m",17<<20);
        opened("jpeg_exif",with_exif(4));
        opened("jpeg_count",with_exif(0x7fffffff));
    }
    if (!*only || !strcmp(only,"props")) properties();
    GdipCreateBitmapFromScan0(64,64,0,0x26200a,NULL,&canvas);
    if (!*only || !strcmp(only,"lines")) {
        bad_record("record_good",0x400d,28+20,36,8);
        bad_record("record_data_long",0x400d,12,0x7fffff00,0x400000);
        bad_record("object_data_long",0x4008,12,0x7fffff00,0xdbc01002);
        bad_record("record_size_long",0x400d,0xfffffff0,36,8);
    }
    if (!*only || !strcmp(only,"zero")) bad_record("record_size_0",0x400d,0,0,0);
    if (!*only || !strcmp(only,"four")) bad_record("record_size_4",0x400d,4,0,0);
    puts("END");
    return 0;
}
