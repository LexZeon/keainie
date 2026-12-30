/* SPDX-License-Identifier: MIT
 * 大图倒着取、两条线程共用一个解码器、1 位分块 TIFF 从非整字节的列取、图标里嵌大 PNG。
 * 据微软 IWICBitmapSource::CopyPixels、IWICBitmapFlipRotator、IWICBitmapDecoder、
 * TIFF 6.0 第 15 节、ICO 目录。图都在内存里自造，每行一问，照样能问真机。
 * 参数 turn、share、tile、icon，不给就全跑。按 wic.c 的编法。 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <wincodec.h>
#include <wincodecsdk.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static IWICImagingFactory *factory;
#define DROP(x) do { if (x) IUnknown_Release((IUnknown *)(x)); } while (0)
#define MUST(expr) do { HRESULT must_=(expr); if (FAILED(must_)) { \
    printf("line=%d hr=%08lx\n",__LINE__,must_); goto end; } } while (0)

/* 只读流：数读了多少，超过上限就答失败；可在第一次读时停住，或从读里再调一次。 */
typedef struct
{
    IStream iface;
    const BYTE *data;
    ULONGLONG size,at,taken,limit;
    HANDLE inside,go;
    void (*again)(void *);
    void *arg;
} Source;

static HRESULT WINAPI source_query(IStream *s,REFIID id,void **out)
{
    *out=NULL;
    if (!IsEqualIID(id,&IID_IUnknown) && !IsEqualIID(id,&IID_IStream) &&
        !IsEqualIID(id,&IID_ISequentialStream)) return E_NOINTERFACE;
    *out=s;
    return S_OK;
}
static ULONG WINAPI source_ref(IStream *s) { return 2; }
static HRESULT WINAPI source_read(IStream *s,void *to,ULONG want,ULONG *got)
{
    Source *This=(Source *)s;
    ULONG n=(ULONG)min((ULONGLONG)want,This->size-min(This->size,This->at));
    if (This->again)
    {
        void (*again)(void *)=This->again;
        This->again=NULL;
        again(This->arg);
    }
    if (This->go)
    {
        HANDLE go=This->go;
        This->go=NULL;
        SetEvent(This->inside);
        WaitForSingleObject(go,20000);
    }
    if (This->limit && This->taken>This->limit) return STG_E_READFAULT;
    memcpy(to,This->data+This->at,n);
    This->at+=n;
    This->taken+=n;
    if (got) *got=n;
    return n==want ? S_OK : S_FALSE;
}
static HRESULT WINAPI source_seek(IStream *s,LARGE_INTEGER move,DWORD from,ULARGE_INTEGER *now)
{
    Source *This=(Source *)s;
    This->at=(from==STREAM_SEEK_CUR ? This->at : from==STREAM_SEEK_END ? This->size : 0)+move.QuadPart;
    if (now) now->QuadPart=This->at;
    return S_OK;
}
static HRESULT WINAPI source_stat(IStream *s,STATSTG *st,DWORD flags)
{
    memset(st,0,sizeof(*st));
    st->type=STGTY_STREAM;
    st->cbSize.QuadPart=((Source *)s)->size;
    return S_OK;
}
static HRESULT WINAPI no_write(IStream *s,const void *p,ULONG n,ULONG *w) { return STG_E_ACCESSDENIED; }
static HRESULT WINAPI no_size(IStream *s,ULARGE_INTEGER n) { return E_NOTIMPL; }
static HRESULT WINAPI no_copy(IStream *s,IStream *t,ULARGE_INTEGER n,ULARGE_INTEGER *r,ULARGE_INTEGER *w) { return E_NOTIMPL; }
static HRESULT WINAPI no_commit(IStream *s,DWORD f) { return E_NOTIMPL; }
static HRESULT WINAPI no_revert(IStream *s) { return E_NOTIMPL; }
static HRESULT WINAPI no_lock(IStream *s,ULARGE_INTEGER a,ULARGE_INTEGER b,DWORD t) { return E_NOTIMPL; }
static HRESULT WINAPI no_clone(IStream *s,IStream **t) { return E_NOTIMPL; }
static IStreamVtbl source_vtbl={source_query,source_ref,source_ref,source_read,no_write,source_seek,
    no_size,no_copy,no_commit,no_revert,no_lock,no_lock,source_stat,no_clone};

static void source_of(Source *s,IStream *file)
{
    HGLOBAL g;
    STATSTG st;
    memset(s,0,sizeof(*s));
    s->iface.lpVtbl=&source_vtbl;
    GetHGlobalFromStream(file,&g);
    IStream_Stat(file,&st,STATFLAG_NONAME);
    s->data=GlobalLock(g);
    s->size=st.cbSize.QuadPart;
}

/* 每点的颜色由坐标定，带一点乱，压不成很小 */
static DWORD dot(UINT x,UINT y) { DWORD v=(x*2654435761u)^(y*40503u); return (v&0x001f1f1f)+(x/16<<8)+(y/16)+0xff000000u; }

static IStream *picture(const GUID *format,UINT width,UINT height)
{
    IStream *s=NULL;
    IWICBitmapEncoder *e=NULL;
    IWICBitmapFrameEncode *f=NULL;
    BOOL png=IsEqualGUID(format,&GUID_ContainerFormatPng);
    WICPixelFormatGUID px=png ? GUID_WICPixelFormat32bppBGRA : GUID_WICPixelFormat24bppBGR;
    UINT x,y,n=png ? 4 : 3;
    BYTE *row=malloc(width*4);
    CreateStreamOnHGlobal(NULL,TRUE,&s);
    MUST(IWICImagingFactory_CreateEncoder(factory,format,NULL,&e));
    MUST(IWICBitmapEncoder_Initialize(e,s,WICBitmapEncoderNoCache));
    MUST(IWICBitmapEncoder_CreateNewFrame(e,&f,NULL));
    MUST(IWICBitmapFrameEncode_Initialize(f,NULL));
    MUST(IWICBitmapFrameEncode_SetSize(f,width,height));
    MUST(IWICBitmapFrameEncode_SetPixelFormat(f,&px));
    for (y=0; y<height; ++y)
    {
        for (x=0; x<width; ++x) { DWORD c=dot(x,y); memcpy(row+x*n,&c,n); }
        MUST(IWICBitmapFrameEncode_WritePixels(f,1,width*n,width*n,row));
    }
    MUST(IWICBitmapFrameEncode_Commit(f));
    MUST(IWICBitmapEncoder_Commit(e));
end:
    free(row);
    DROP(f); DROP(e);
    return s;
}

static HRESULT open(IStream *s,IWICBitmapDecoder **d,IWICBitmapFrameDecode **f)
{
    HRESULT hr=IWICImagingFactory_CreateDecoderFromStream(factory,s,NULL,WICDecodeMetadataCacheOnDemand,d);
    if (SUCCEEDED(hr)) hr=IWICBitmapDecoder_GetFrame(*d,0,f);
    return hr;
}

/* 每种取法报：答什么、和先整张取下来再翻的一不一样、读了文件的几倍 */
static void turned(const char *name,IStream *file,UINT width,UINT height,int options,int how)
{
    Source src;
    IWICBitmapDecoder *d=NULL;
    IWICBitmapFrameDecode *f=NULL;
    IWICBitmap *whole=NULL,*made=NULL;
    IWICBitmapFlipRotator *r=NULL,*plain=NULL;
    IWICPalette *pal=NULL;
    UINT w,h,pitch;
    BYTE *got=NULL,*want=NULL;
    HRESULT hr=S_OK;
    DWORD start;

    source_of(&src,file);
    MUST(open(&src.iface,&d,&f));
    MUST(IWICImagingFactory_CreateBitmapFromSource(factory,(IWICBitmapSource *)f,WICBitmapCacheOnLoad,&whole));
    MUST(IWICImagingFactory_CreateBitmapFlipRotator(factory,&plain));
    MUST(IWICBitmapFlipRotator_Initialize(plain,(IWICBitmapSource *)whole,options));
    DROP(f); f=NULL; DROP(d); d=NULL;
    IWICBitmapFlipRotator_GetSize(plain,&w,&h);
    pitch=w*4;
    got=calloc(pitch,h); want=calloc(pitch,h);
    MUST(IWICBitmapFlipRotator_CopyPixels(plain,NULL,pitch,pitch*h,want));

    src.taken=0; src.at=0; src.limit=src.size*8;
    MUST(open(&src.iface,&d,&f));
    MUST(IWICImagingFactory_CreateBitmapFlipRotator(factory,&r));
    MUST(IWICBitmapFlipRotator_Initialize(r,(IWICBitmapSource *)f,options));
    start=GetTickCount();
    if (how==0) hr=IWICBitmapFlipRotator_CopyPixels(r,NULL,pitch,pitch*h,got);
    else if (how==1)
    {
        hr=IWICImagingFactory_CreateBitmapFromSource(factory,(IWICBitmapSource *)r,WICBitmapCacheOnLoad,&made);
        if (SUCCEEDED(hr)) hr=IWICBitmap_CopyPixels(made,NULL,pitch,pitch*h,got);
    }
    else
    {
        IWICImagingFactory_CreatePalette(factory,&pal);
        hr=IWICPalette_InitializeFromBitmap(pal,(IWICBitmapSource *)r,16,FALSE);
        memcpy(got,want,(SIZE_T)pitch*h);
    }
    printf("Rough/%s\thr=%08lx same=%d times=%lu\n",name,hr,!memcmp(got,want,(SIZE_T)pitch*h),
           (ULONG)((src.taken+src.size/2)/src.size));
    fprintf(stderr,"%s %lu ms\n",name,GetTickCount()-start);
end:
    free(got); free(want);
    DROP(pal); DROP(made); DROP(r); DROP(plain); DROP(whole); DROP(f); DROP(d);
}

static void turn(void)
{
    static const struct { const char *name; int options,how; } way[]=
    {
        {"flip_copy",WICBitmapTransformFlipVertical,0},
        {"flip_bitmap",WICBitmapTransformFlipVertical,1},
        {"flip_palette",WICBitmapTransformFlipVertical,2},
        {"half_copy",WICBitmapTransformRotate180,0},
        {"half_bitmap",WICBitmapTransformRotate180,1},
        {"right_copy",WICBitmapTransformRotate90,0},
        {"right_bitmap",WICBitmapTransformRotate90,1},
        {"right_palette",WICBitmapTransformRotate90,2},
    };
    int i,k;
    for (k=0; k<2; ++k)
    {
        IStream *file=picture(k ? &GUID_ContainerFormatJpeg : &GUID_ContainerFormatPng,2560,2400);
        for (i=0; i<(int)ARRAYSIZE(way); ++i)
        {
            char name[64];
            sprintf(name,"%s_%s",k ? "jpeg" : "png",way[i].name);
            turned(name,file,2560,2400,way[i].options,way[i].how);
        }
        DROP(file);
    }
}

/* 甲在读流的半路停住，乙来要东西。乙该等到甲做完再照常答。 */
typedef struct { IWICBitmapDecoder *d; IWICBitmapFrameDecode *f; int what; HRESULT hr; } Ask;
static DWORD WINAPI ask(void *arg)
{
    Ask *a=arg;
    BYTE out[64];
    WICRect one={3,2,4,1};
    IWICBitmapFrameDecode *f=NULL;
    IWICMetadataBlockReader *m=NULL;
    UINT n;
    if (a->what==0) a->hr=IWICBitmapFrameDecode_CopyPixels(a->f,&one,64,64,out);
    else if (a->what==1) { a->hr=IWICBitmapDecoder_GetFrame(a->d,0,&f); DROP(f); }
    else
    {
        a->hr=IWICBitmapFrameDecode_QueryInterface(a->f,&IID_IWICMetadataBlockReader,(void **)&m);
        if (SUCCEEDED(a->hr)) a->hr=IWICMetadataBlockReader_GetCount(m,&n);
        DROP(m);
    }
    return 0;
}
static void again(void *arg) { ask(arg); }

static void shared(const char *kind,IStream *file,int first,int second)
{
    static const char *const names[]={"pixels","frame","metadata"};
    Source src;
    IWICBitmapDecoder *d=NULL;
    IWICBitmapFrameDecode *f=NULL;
    Ask a={0},b={0};
    HANDLE one,two;
    int late;
    source_of(&src,file);
    MUST(open(&src.iface,&d,&f));
    a.d=b.d=d; a.f=b.f=f; a.what=first; b.what=second; a.hr=b.hr=E_PENDING;
    src.inside=CreateEventW(NULL,TRUE,FALSE,NULL);
    src.go=two=CreateEventW(NULL,TRUE,FALSE,NULL);
    one=CreateThread(NULL,0,ask,&a,0,NULL);
    WaitForSingleObject(src.inside,10000);
    {
        HANDLE go=two;
        two=CreateThread(NULL,0,ask,&b,0,NULL);
        late=WaitForSingleObject(two,300)==WAIT_TIMEOUT;
        SetEvent(go);
        WaitForSingleObject(one,10000);
        if (WaitForSingleObject(two,10000)) b.hr=E_ABORT;
        CloseHandle(go);
    }
    printf("Rough/%s_%s_then_%s\tfirst=%08lx second=%08lx waited=%d\n",kind,names[first],names[second],a.hr,b.hr,late);
    CloseHandle(one); CloseHandle(two); CloseHandle(src.inside);

    /* 同一条线程从读流里再调：不能自己等自己 */
    a.hr=b.hr=E_PENDING;
    src.arg=&b;
    src.again=again;
    ask(&a);
    printf("Rough/%s_%s_inside_%s\tfirst=%08lx returned=%d\n",kind,names[second],names[first],a.hr,b.hr!=E_PENDING);
end:
    DROP(f); DROP(d);
}

static IStream *icon_of(UINT side)
{
    IStream *png=picture(&GUID_ContainerFormatPng,side,side),*ico=NULL;
    HGLOBAL g;
    STATSTG st;
    BYTE head[22]={0,0,1,0,1,0, 0,0,0,0, 1,0,32,0};
    DWORD at=22;
    IStream_Stat(png,&st,STATFLAG_NONAME);
    memcpy(head+14,&st.cbSize.LowPart,4);
    memcpy(head+18,&at,4);
    CreateStreamOnHGlobal(NULL,TRUE,&ico);
    IStream_Write(ico,head,22,NULL);
    GetHGlobalFromStream(png,&g);
    IStream_Write(ico,GlobalLock(g),st.cbSize.LowPart,NULL);
    DROP(png);
    return ico;
}

static void share(void)
{
    IStream *png=picture(&GUID_ContainerFormatPng,2560,2400),*jpeg=picture(&GUID_ContainerFormatJpeg,2560,2400);
    IStream *ico=icon_of(64);
    int k;
    for (k=0; k<3; ++k) { shared("png",png,0,k); shared("jpeg",jpeg,0,k); }
    shared("ico",ico,1,1);
    DROP(png); DROP(jpeg); DROP(ico);
}

static void word(BYTE **p,WORD v) { memcpy(*p,&v,2); *p+=2; }
static void dword(BYTE **p,DWORD v) { memcpy(*p,&v,4); *p+=4; }
static void entry(BYTE **p,WORD tag,WORD type,DWORD count,DWORD value)
{
    word(p,tag); word(p,type); dword(p,count); dword(p,value);
}

/* 48×32、每点 bits 位、块 16×16，位值从固定的乱数来。每个 X、Width 都取一行，和整图对。 */
static void tiled(UINT bits)
{
    enum { W=48,H=32 };
    BYTE file[4096]={0},tiles[2048],all[H*W],out[W+16],*p=file,*q;
    UINT row=16*bits/8,size=row*16,pitch=W*bits/8,x,w,y,i,bad=0,over=0,fail=0,asked=0,state=0x1234567;
    Source src={0};
    IWICBitmapDecoder *d=NULL;
    IWICBitmapFrameDecode *f=NULL;
    for (i=0; i<size*6; ++i) { state=state*1103515245+12345; tiles[i]=state>>16; }
    memcpy(p,"II*\0",4); p+=4; dword(&p,8);
    word(&p,10);
    entry(&p,256,4,1,W); entry(&p,257,4,1,H);
    entry(&p,258,3,1,bits); entry(&p,259,3,1,1); entry(&p,262,3,1,1); entry(&p,277,3,1,1);
    entry(&p,322,4,1,16); entry(&p,323,4,1,16);
    entry(&p,324,4,6,200); entry(&p,325,4,6,224);
    dword(&p,0);
    q=file+200;
    for (i=0; i<6; ++i) dword(&q,512+i*size);
    for (i=0; i<6; ++i) dword(&q,size);
    memcpy(file+512,tiles,size*6);
    src.iface.lpVtbl=&source_vtbl; src.data=file; src.size=512+size*6;
    MUST(open(&src.iface,&d,&f));
    for (y=0; y<H; ++y) for (i=0; i<3; ++i)
        memcpy(all+y*pitch+i*row,tiles+((y/16)*3+i)*size+(y%16)*row,row);
    for (y=0; y<H; y+=5) for (x=0; x<W; ++x) for (w=1; x+w<=W; ++w)
    {
        WICRect rect={x,y,w,1};
        UINT need=(w*bits+7)/8;
        HRESULT hr;
        memset(out,0xa5,sizeof(out));
        hr=IWICBitmapFrameDecode_CopyPixels(f,&rect,need,need,out);
        ++asked;
        if (hr!=S_OK) { ++fail; continue; }
        for (i=0; i<w*bits; ++i)
            if ((out[i/8]>>(7-i%8)&1)!=(all[y*pitch+(x*bits+i)/8]>>(7-(x*bits+i)%8)&1)) { ++bad; break; }
        if (memcmp(out+need,"\xa5\xa5\xa5",3)) ++over;
    }
    printf("Rough/tile_%ubit\tasked=%u fail=%u wrong=%u over=%u\n",bits,asked,fail,bad,over);
end:
    DROP(f); DROP(d);
}

static void icon(UINT side)
{
    IStream *file=icon_of(side);
    Source src;
    IWICBitmapDecoder *d=NULL;
    IWICBitmapFrameDecode *f=NULL;
    UINT w=0,h=0;
    DWORD got=0;
    WICRect last={side-1,side-1,1,1};
    HRESULT hr,copy=E_PENDING;
    source_of(&src,file);
    hr=open(&src.iface,&d,&f);
    if (SUCCEEDED(hr))
    {
        IWICBitmapFrameDecode_GetSize(f,&w,&h);
        copy=IWICBitmapFrameDecode_CopyPixels(f,&last,4,4,(BYTE *)&got);
    }
    printf("Rough/icon_%u\topen=%08lx size=%ux%u copy=%08lx same=%d\n",side,hr,w,h,copy,got==dot(side-1,side-1));
    DROP(f); DROP(d); DROP(file);
}

int main(int argc,char **argv)
{
    const char *only=argc>1 ? argv[1] : "";
#define RUN(name) (!*only || !strcmp(only,name))
    setvbuf(stdout,NULL,_IONBF,0);
    CoInitializeEx(NULL,COINIT_MULTITHREADED);
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory,NULL,CLSCTX_INPROC_SERVER,&IID_IWICImagingFactory,(void **)&factory)))
        return 1;
    if (RUN("tile")) { tiled(1); tiled(4); tiled(8); }
    if (RUN("icon")) { icon(256); icon(257); icon(512); }
    if (RUN("share")) share();
    if (RUN("turn")) turn();
    printf("END\n");
    return 0;
}
