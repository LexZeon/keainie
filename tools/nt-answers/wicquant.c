/* SPDX-License-Identifier: MIT
 * 据微软 IWICPalette::InitializeFromBitmap、WICBitmapPaletteType、GdipInitializePalette
 * 和 BitmapData。默认问真机表项，--check 核对重复相同样本、行距和中途失败，--files 回读文件，--bench 计时。 */
#define COBJMACROS
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>
#include <string.h>

static IWICImagingFactory *factory;
typedef struct { UINT flags,count; WICColor colors[256]; } Table;
typedef int (WINAPI *Optimal)(Table *,int,int,BOOL,void *);
static Optimal optimal;
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
int WINAPI GdipCreateBitmapFromScan0(int,int,int,int,BYTE *,void **);
int WINAPI GdipDisposeImage(void *);

struct source {
    IWICBitmapSource iface;
    ULONG refs;
    UINT w,h,bytes,pattern,calls,peak,cap,stop;
    ULONGLONG points;
    IWICPalette *watch;
    UINT changed;
};
static ULONG WINAPI retain(IWICBitmapSource *p) { return ++((struct source *)p)->refs; }
static ULONG WINAPI drop(IWICBitmapSource *p) { return --((struct source *)p)->refs; }
static HRESULT WINAPI query(IWICBitmapSource *p, REFIID id, void **out)
{
    *out=NULL;
    if (!IsEqualGUID(id,&IID_IUnknown) && !IsEqualGUID(id,&IID_IWICBitmapSource)) return E_NOINTERFACE;
    *out=p;
    retain(p);
    return S_OK;
}
static HRESULT WINAPI dimensions(IWICBitmapSource *p, UINT *w, UINT *h)
{
    struct source *s=(struct source *)p;
    *w=s->w;
    *h=s->h;
    return S_OK;
}
static HRESULT WINAPI format(IWICBitmapSource *p, GUID *id)
{
    UINT b=((struct source *)p)->bytes;
    *id=b==3?GUID_WICPixelFormat24bppBGR:b==4?GUID_WICPixelFormat32bppBGRA:GUID_WICPixelFormat8bppGray;
    return S_OK;
}
static HRESULT WINAPI resolution(IWICBitmapSource *p, double *x, double *y)
{
    (void)p;
    *x=*y=96;
    return S_OK;
}
static HRESULT WINAPI palette(IWICBitmapSource *p, IWICPalette *pal)
{
    (void)p; (void)pal;
    return WINCODEC_ERR_PALETTEUNAVAILABLE;
}
static int intact(IWICPalette *pal)
{
    WICColor colors[2];
    UINT n=0;
    return IWICPalette_GetColors(pal,2,colors,&n)==S_OK && n==2 &&
           colors[0]==0xffabcd12 && colors[1]==0xff123456;
}
/* 反复铺同一个 8×8 方块。第二组按 7:1 混合黑白，第三组分量各不相同。 */
static HRESULT WINAPI pixels(IWICBitmapSource *p,const WICRect *area,UINT stride,UINT size,BYTE *out)
{
    struct source *s=(struct source *)p;
    WICRect r=area?*area:(WICRect){0,0,s->w,s->h};
    UINT b=s->bytes;
    if (s->watch && !intact(s->watch)) s->changed++;
    if (size>s->peak) s->peak=size;
    if (++s->calls==s->stop) return STG_E_READFAULT;
    if (s->cap && size>s->cap) return E_OUTOFMEMORY;
    if (!out || r.X<0 || r.Y<0 || r.Width<=0 || r.Height<=0 ||
        (UINT)r.X+r.Width>s->w || (UINT)r.Y+r.Height>s->h ||
        (ULONGLONG)r.Width*b>stride || (ULONGLONG)(r.Height-1)*stride+(UINT)r.Width*b>size)
        return E_INVALIDARG;
    for (int y=0;y<r.Height;y++) {
        BYTE *row=out+y*stride;
        UINT v=(r.Y+y)%8;
        if (s->pattern<2 && b==3) memset(row,s->pattern && !v?0:255,r.Width*b);
        else for (int x=0;x<r.Width;x++) {
            UINT u=(r.X+x)%8;
            BYTE *q=row+x*b;
            q[0]=(BYTE)(v*23+u*31);
            if (b>=3) { q[1]=(BYTE)(u*33); q[2]=(BYTE)(v*35); }
            if (b==4) q[3]=255;
        }
    }
    s->points+=(ULONGLONG)r.Width*r.Height;
    return S_OK;
}
static IWICBitmapSourceVtbl methods={query,retain,drop,dimensions,format,resolution,palette,pixels};
static struct source image(UINT w,UINT h,UINT b,UINT pattern)
{
    return (struct source){.iface={&methods},.refs=1,.w=w,.h=h,.bytes=b,.pattern=pattern};
}
static int same(const Table *a,const Table *b)
{
    return a->count && a->count<=256 && a->count==b->count &&
        !memcmp(a->colors,b->colors,a->count*sizeof(WICColor));
}
static HRESULT collect(struct source *s,UINT n,BOOL transparent,int indexed,Table *t)
{
    IWICPalette *pal=NULL;
    IWICFormatConverter *conv=NULL;
    HRESULT hr=IWICImagingFactory_CreatePalette(factory,&pal);
    if (FAILED(hr)) return hr;
    if (indexed) {
        hr=IWICImagingFactory_CreateFormatConverter(factory,&conv);
        if (SUCCEEDED(hr)) hr=IWICFormatConverter_Initialize(conv,&s->iface,&GUID_WICPixelFormat8bppIndexed,
                    WICBitmapDitherTypeNone,NULL,0,WICBitmapPaletteTypeMedianCut);
        if (SUCCEEDED(hr)) hr=IWICFormatConverter_CopyPalette(conv,pal);
    } else hr=IWICPalette_InitializeFromBitmap(pal,&s->iface,n,transparent);
    if (SUCCEEDED(hr)) hr=IWICPalette_GetColors(pal,256,t->colors,&t->count);
    if (SUCCEEDED(hr) && indexed) {
        WICRect r={s->w-1,s->h-1,1,1};
        BYTE index=255;
        hr=IWICFormatConverter_CopyPixels(conv,&r,1,1,&index);
        if (SUCCEEDED(hr) && index>=t->count) hr=E_FAIL;
    }
    if (conv) IWICFormatConverter_Release(conv);
    IWICPalette_Release(pal);
    return hr;
}
static int repeat(int ask)
{
    static const struct { UINT w,h,b,pattern,n; BOOL alpha; int index; } tests[]={
        {4096,4096,3,0,2,0,0},{4096,4136,3,0,2,0,0},{4096,4168,3,0,2,1,0},
        {4096,4320,3,0,2,0,0},{5120,4096,3,1,2,1,0},{5120,4096,3,1,4,0,0},
        {4096,4320,3,0,256,0,1},{5120,4096,3,1,256,0,1},
        {400008,8,3,2,17,0,0},{704,888,4,2,16,1,0},{648,1016,1,2,32,0,0}
    };
    int errors=0;
    for (UINT i=0;i<sizeof(tests)/sizeof(*tests);i++) {
        struct source src=image(tests[i].w,tests[i].h,tests[i].b,tests[i].pattern);
        struct source tile=image(8,8,src.bytes,src.pattern);
        Table a={0},b={0};
        HRESULT first=collect(&tile,tests[i].n,tests[i].alpha,tests[i].index,&a);
        HRESULT hr=collect(&src,tests[i].n,tests[i].alpha,tests[i].index,&b);
        int bad=FAILED(first) || FAILED(hr) || !same(&a,&b) || tile.refs!=1 || src.refs!=1 ||
            src.points!=(ULONGLONG)src.w*src.h+tests[i].index;
        if (ask || bad) printf("case=%u hr=%08lx,%08lx n=%u,%u small=%08x,%08x large=%08x,%08x\n",
            i,first,hr,a.count,b.count,a.colors[0],a.colors[1],b.colors[0],b.colors[1]);
        errors+=bad;
    }
    printf("repeat cases=%u errors=%d\n",(UINT)(sizeof(tests)/sizeof(*tests)),errors);
    return errors;
}

/* 所有测试图都恰好由完整方块组成，负行距只改变方向，不改变颜色的频数。 */
static int plus(int ask)
{
    static const int dims[][2]={{8,8},{8,24},{24,8},{16,112},{120,40},{80,104},{88,88}};
    static const int counts[]={2,3,16,63,256};
    int cases=0,errors=0,failed=0;
    if (!optimal) { puts("missing GdipInitializePalette"); return 1; }
    for (int alpha=0;alpha<=1;alpha++)
    for (UINT k=0;k<sizeof(counts)/sizeof(*counts);k++) {
        Table ref={0};
        for (UINT j=0;j<sizeof(dims)/sizeof(*dims);j++)
        for (int b=3;b<=4;b++)
        for (int neg=0;neg<=1;neg++) {
            int w=dims[j][0],h=dims[j][1],pitch=w*b+12,n=counts[k];
            BYTE *buf=malloc(pitch*h);
            struct source src=image(w,h,b,2);
            void *bmp=NULL;
            Table t={.count=256};
            int status;
            if (!buf) return 1;
            memset(buf,0xcc,pitch*h);
            if (FAILED(pixels(&src.iface,NULL,pitch,pitch*h,buf))) { free(buf); return 1; }
            status=GdipCreateBitmapFromScan0(w,h,neg?-pitch:pitch,b==3?0x21808:0x26200a,
                neg?buf+pitch*(h-1):buf,&bmp);
            if (!status) status=optimal(&t,1,n,alpha,bmp);
            if (bmp) GdipDisposeImage(bmp);
            free(buf);
            if (!j && b==3 && !neg) ref=t;
            if (ask && k==2) printf("plus=%dx%d b=%d neg=%d a=%d status=%d count=%u first=%08x\n",
                w,h,b,neg,alpha,status,t.count,t.colors[0]);
            cases++;
            failed+=!!status;
            errors+=status || t.count>(UINT)n || !same(&ref,&t);
        }
    }
    printf("plus cases=%d failed=%d errors=%d\n",cases,failed,errors);
    return errors;
}
static int fault(int ask)
{
    WICColor seed[]={0xffabcd12,0xff123456};
    int errors=0,cases=0;
    for (UINT b=3;b<=4;b++)
    for (int wide=0;wide<2;wide++) {
        struct source s=image(wide?400008:792,wide?8:1136,b,2);
        IWICPalette *pal=NULL;
        Table got={0},ref={0};
        struct source tile=image(8,8,b,2);
        HRESULT hr=IWICImagingFactory_CreatePalette(factory,&pal),retry;
        if (FAILED(hr)) return 1;
        hr=IWICPalette_InitializeCustom(pal,seed,2);
        if (FAILED(hr)) { IWICPalette_Release(pal); return 1; }
        s.watch=pal;
        s.stop=2;
        hr=IWICPalette_InitializeFromBitmap(pal,&s.iface,32,TRUE);
        int preserved=intact(pal);
        UINT failed_calls=s.calls;
        s.stop=s.calls=s.peak=0;
        s.points=0;
        s.cap=1024*1024;
        retry=IWICPalette_InitializeFromBitmap(pal,&s.iface,32,TRUE);
        if (SUCCEEDED(retry)) retry=IWICPalette_GetColors(pal,256,got.colors,&got.count);
        IWICPalette_Release(pal);
        int bad=hr!=STG_E_READFAULT || !preserved || failed_calls!=2 || s.changed ||
            FAILED(retry) || s.refs!=1 || s.points!=(ULONGLONG)s.w*s.h ||
            FAILED(collect(&tile,32,TRUE,0,&ref)) || !same(&ref,&got);
        if (ask || bad) printf("fault b=%u wide=%d hr=%08lx preserved=%d calls=%u retry=%08lx peak=%u changed=%u\n",
            b,wide,hr,preserved,failed_calls,retry,s.peak,s.changed);
        errors+=bad;
        cases++;
    }
    printf("fault cases=%d errors=%d\n",cases,errors);
    return errors;
}
/* 据微软 IWICBitmapFrameEncode::WriteSource 和 IWICBitmapDecoder::GetFrame。
 * 从大图末尾截下完整方块，经文件回读成 BGRA，与小图取色后直接展开对照。 */
static HRESULT expand(IWICBitmapSource *src,BYTE *bytes)
{
    IWICBitmapSource *bgra=NULL;
    HRESULT hr=WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA,src,&bgra);
    if (SUCCEEDED(hr)) {
        hr=IWICBitmapSource_CopyPixels(bgra,NULL,32,256,bytes);
        IWICBitmapSource_Release(bgra);
    }
    return hr;
}
static HRESULT roundtrip(IWICFormatConverter *src,WICRect *r,const GUID *id,BYTE *out)
{
    LARGE_INTEGER zero={0};
    IStream *stream=NULL;
    IWICBitmapEncoder *enc=NULL;
    IWICBitmapFrameEncode *frame=NULL;
    IWICBitmapDecoder *dec=NULL;
    IWICBitmapFrameDecode *read=NULL;
    HRESULT hr=CreateStreamOnHGlobal(NULL,TRUE,&stream);
    if (SUCCEEDED(hr)) hr=IWICImagingFactory_CreateEncoder(factory,id,NULL,&enc);
    if (SUCCEEDED(hr)) hr=IWICBitmapEncoder_Initialize(enc,stream,WICBitmapEncoderNoCache);
    if (SUCCEEDED(hr)) hr=IWICBitmapEncoder_CreateNewFrame(enc,&frame,NULL);
    if (SUCCEEDED(hr)) hr=IWICBitmapFrameEncode_Initialize(frame,NULL);
    if (SUCCEEDED(hr)) hr=IWICBitmapFrameEncode_WriteSource(frame,(IWICBitmapSource *)src,r);
    if (SUCCEEDED(hr)) hr=IWICBitmapFrameEncode_Commit(frame);
    if (SUCCEEDED(hr)) hr=IWICBitmapEncoder_Commit(enc);
    if (frame) IWICBitmapFrameEncode_Release(frame);
    if (enc) IWICBitmapEncoder_Release(enc);
    if (SUCCEEDED(hr)) hr=IStream_Seek(stream,zero,STREAM_SEEK_SET,NULL);
    if (SUCCEEDED(hr)) hr=IWICImagingFactory_CreateDecoderFromStream(factory,stream,NULL,
            WICDecodeMetadataCacheOnLoad,&dec);
    if (SUCCEEDED(hr)) hr=IWICBitmapDecoder_GetFrame(dec,0,&read);
    if (SUCCEEDED(hr)) hr=expand((IWICBitmapSource *)read,out);
    if (read) IWICBitmapFrameDecode_Release(read);
    if (dec) IWICBitmapDecoder_Release(dec);
    if (stream) IStream_Release(stream);
    return hr;
}
static int files(void)
{
    static const GUID *ids[]={&GUID_ContainerFormatGif,&GUID_ContainerFormatPng,&GUID_ContainerFormatBmp};
    static const char *names[]={"gif","png","bmp"};
    int errors=0;
    for (UINT i=0;i<3;i++) {
        struct source sources[]={image(8,8,3,i),image(5120,4096,3,i)};
        IWICFormatConverter *c[2]={NULL,NULL};
        WICRect r={5112,4088,8,8};
        BYTE ref[256]={0},out[256];
        HRESULT hr=S_OK;
        for (UINT j=0;j<2 && SUCCEEDED(hr);j++) {
            hr=IWICImagingFactory_CreateFormatConverter(factory,&c[j]);
            if (SUCCEEDED(hr)) hr=IWICFormatConverter_Initialize(c[j],&sources[j].iface,
                &GUID_WICPixelFormat8bppIndexed,WICBitmapDitherTypeNone,NULL,0,WICBitmapPaletteTypeMedianCut);
        }
        if (SUCCEEDED(hr)) hr=expand((IWICBitmapSource *)c[0],ref);
        for (UINT j=0;j<3;j++) {
            UINT wrong=0;
            memset(out,0xcd,sizeof(out));
            HRESULT read=FAILED(hr)?hr:roundtrip(c[1],&r,ids[j],out);
            if (SUCCEEDED(read)) for (UINT k=0;k<256;k+=4) wrong+=!!memcmp(ref+k,out+k,4);
            printf("file=%s pattern=%u hr=%08lx wrong=%u\n",names[j],i,read,wrong);
            errors+=FAILED(read) || wrong;
        }
        for (UINT j=0;j<2;j++) {
            if (c[j]) IWICFormatConverter_Release(c[j]);
            errors+=sources[j].refs!=1;
        }
    }
    return errors!=0;
}

static int bench(void)
{
    LARGE_INTEGER hz,start,end;
    QueryPerformanceFrequency(&hz);
    for (UINT pattern=0;pattern<=2;pattern+=2) {
        double ms[5];
        struct source s=image(4096,4320,3,pattern);
        Table t={0};
        for (int i=-1;i<5;i++) {
            s.calls=s.peak=0;
            QueryPerformanceCounter(&start);
            HRESULT hr=collect(&s,256,0,0,&t);
            QueryPerformanceCounter(&end);
            if (FAILED(hr)) return 1;
            if (i>=0) {
                double time=(end.QuadPart-start.QuadPart)*1000.0/hz.QuadPart;
                int j=i;
                while (j && ms[j-1]>time) { ms[j]=ms[j-1]; j--; }
                ms[j]=time;
            }
        }
        printf("pattern=%u count=%u first=%08x calls=%u peak=%u ms=%.3f\n",
            pattern,t.count,t.colors[0],s.calls,s.peak,ms[2]);
    }
    return 0;
}
int main(int argc,char **argv)
{
    struct { UINT version; void *hook; BOOL thread,codecs; } start={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    int result=2;
    if (FAILED(CoInitialize(NULL)) || GdiplusStartup(&token,&start,NULL)) return 2;
    optimal=(Optimal)(void *)GetProcAddress(GetModuleHandleW(L"gdiplus.dll"),"GdipInitializePalette");
    if (SUCCEEDED(CoCreateInstance(&CLSID_WICImagingFactory,NULL,CLSCTX_INPROC_SERVER,
            &IID_IWICImagingFactory,(void **)&factory))) {
        if (argc==2 && !strcmp(argv[1],"--bench")) result=bench();
        else if (argc==2 && !strcmp(argv[1],"--files")) result=files();
        else if (argc==1 || (argc==2 && !strcmp(argv[1],"--check"))) {
            int errors=repeat(argc==1);
            errors+=plus(argc==1);
            errors+=fault(argc==1);
            result=argc>1 && errors;
        }
        IWICImagingFactory_Release(factory);
    }
    GdiplusShutdown(token);
    CoUninitialize();
    return result;
}
