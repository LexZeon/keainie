/* SPDX-License-Identifier: MIT
 * 据微软 IWICBitmapClipper、IWICImagingFactory::CreateBitmapFromSourceRect 和
 * IWICBitmapSource::CopyPixels。默认问真机边界和定点色，--check 核对局部坐标、
 * 像素、来源重入及分批失败，--files 对照解码帧，--edges 只验新版，--bench 量内存位图复制。 */
#define COBJMACROS
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>
#include <string.h>

#define COUNT(a) (sizeof(a)/sizeof(*(a)))
#define LIMIT (1024u*1024)
static IWICImagingFactory *factory;
static const struct { UINT bits; const GUID *id; } formats[] = {
    {1,&GUID_WICPixelFormat1bppIndexed}, {2,&GUID_WICPixelFormat2bppIndexed},
    {4,&GUID_WICPixelFormat4bppIndexed}, {8,&GUID_WICPixelFormat8bppGray},
    {24,&GUID_WICPixelFormat24bppBGR}, {32,&GUID_WICPixelFormat32bppBGRA},
    {48,&GUID_WICPixelFormat48bppRGB}, {144,&GUID_WICPixelFormat144bpp8ChannelsAlpha}
};
struct source {
    IWICBitmapSource iface;
    ULONG refs;
    UINT w,h,f,calls,peak,stop,cap;
    IWICBitmap *bmp;
    IWICBitmapClipper *nested;
    IWICBitmapSource *other;
    HRESULT inner;
    WICRect last;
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
    if (s->nested) {
        WICRect r={2,1,7,3};
        s->inner=IWICBitmapClipper_Initialize(s->nested,s->other,&r);
    }
    *w=s->w;
    *h=s->h;
    return S_OK;
}
static HRESULT WINAPI format(IWICBitmapSource *p, GUID *id)
{
    struct source *s=(struct source *)p;
    *id=*formats[s->f].id;
    return S_OK;
}
static HRESULT WINAPI resolution(IWICBitmapSource *p, double *x, double *y)
{
    (void)p;
    *x=120; *y=144;
    return S_OK;
}
static HRESULT WINAPI palette(IWICBitmapSource *p, IWICPalette *pal)
{
    struct source *s=(struct source *)p;
    WICColor colors[16];
    UINT i;
    if (formats[s->f].bits>4) return WINCODEC_ERR_PALETTEUNAVAILABLE;
    for (i=0;i<16;i++) colors[i]=0xff123400+i;
    return IWICPalette_InitializeCustom(pal,colors,1u<<formats[s->f].bits);
}
static BYTE sample(UINT x, UINT y, UINT c)
{
    UINT v=x*1000003u+y*65537u+c*73u;
    return (BYTE)(v^(v>>9)^(v>>20));
}
static HRESULT WINAPI pixels(IWICBitmapSource *p, const WICRect *area, UINT stride, UINT size, BYTE *out)
{
    struct source *s=(struct source *)p;
    WICRect r=area?*area:(WICRect){0,0,s->w,s->h};
    UINT bits=formats[s->f].bits,c;
    ULONGLONG used=((ULONGLONG)r.Width*bits+7)/8;
    INT x,y;
    s->last=r;
    if (size>s->peak) s->peak=size;
    if (++s->calls==s->stop) return STG_E_READFAULT;
    if (s->cap && size>s->cap) return E_OUTOFMEMORY;
    if (!out || r.X<0 || r.Y<0 || r.Width<=0 || r.Height<=0 ||
        (UINT)r.X+r.Width>s->w || (UINT)r.Y+r.Height>s->h ||
        used>stride || (ULONGLONG)(r.Height-1)*stride+used>size) return E_INVALIDARG;
    if (s->bmp) return IWICBitmap_CopyPixels(s->bmp,area,stride,size,out);
    for (y=0;y<r.Height;y++) {
        BYTE *row=out+y*stride;
        if (bits<8) memset(row,0,used);
        for (x=0;x<r.Width;x++) {
            if (bits<8) row[x*bits/8]|=(sample((UINT)r.X+x,(UINT)r.Y+y,0)&((1u<<bits)-1))<<(8-bits-x*bits%8);
            else for (c=0;c<bits/8;c++) row[x*(bits/8)+c]=sample((UINT)r.X+x,(UINT)r.Y+y,c);
        }
    }
    return S_OK;
}
static IWICBitmapSourceVtbl methods={query,retain,drop,dimensions,format,resolution,palette,pixels};

static struct source image(UINT w, UINT h, UINT f)
{
    return (struct source){.iface={&methods},.refs=1,.w=w,.h=h,.f=f};
}
static HRESULT clip(IWICBitmapSource *s, const WICRect *r, IWICBitmapClipper **out)
{
    HRESULT hr=IWICImagingFactory_CreateBitmapClipper(factory,out);
    if (SUCCEEDED(hr)) hr=IWICBitmapClipper_Initialize(*out,s,r);
    return hr;
}
static HRESULT copy(IWICBitmapSource *s, const WICRect *r, IWICBitmap **out)
{
    if (!r) return IWICImagingFactory_CreateBitmapFromSource(factory,s,WICBitmapCacheOnLoad,out);
    return IWICImagingFactory_CreateBitmapFromSourceRect(factory,s,r->X,r->Y,r->Width,r->Height,out);
}

/* 两层裁剪。传给最底层的是原图坐标，传给上一层的只能是相对坐标。 */
static int bounds(int ask)
{
    static const WICRect tests[]={
        {0,0,1,1},{6,4,1,1},{0,0,7,5},{-1,0,2,1},{0,-1,1,2},{-3,-2,2,2},
        {7,0,1,1},{0,5,1,1},{6,4,2,1},{0,0,0,2},{1,1,2,0},{2,2,-1,2},{2,2,1,-1},
        {INT_MAX,0,1,1},{1,1,INT_MAX,2},{0,INT_MIN,1,1}
    };
    struct source s=image(17,11,3);
    WICRect outer={3,2,11,8},inner={3,2,7,5};
    IWICBitmapClipper *a=NULL,*b=NULL;
    UINT i,errors=0,leaks=0,forwarded=0,accepted=0;
    HRESULT hr=clip(&s.iface,&outer,&a);
    if (SUCCEEDED(hr)) hr=clip((IWICBitmapSource *)a,&inner,&b);
    if (SUCCEEDED(hr)) for (i=0;i<COUNT(tests);i++) {
        const WICRect *r=&tests[i];
        IWICBitmapClipper *c=NULL;
        IWICBitmap *bmp=NULL;
        BYTE buf[64];
        HRESULT init,read,create;
        memset(buf,0x55,sizeof(buf));
        s.calls=0;
        read=IWICBitmapClipper_CopyPixels(b,r,8,sizeof(buf),buf);
        if (i<3) errors+=FAILED(read) || buf[0]!=sample(6+r->X,4+r->Y,0);
        else {
            leaks+=SUCCEEDED(read) || buf[0]!=0x55;
            forwarded+=!!s.calls;
        }
        init=clip((IWICBitmapSource *)b,r,&c);
        if (i<3) errors+=FAILED(init);
        else accepted+=SUCCEEDED(init);
        if (c) IWICBitmapClipper_Release(c);
        if (!ask) continue;
        create=copy((IWICBitmapSource *)b,r,&bmp);
        printf("rect=%d,%d,%d,%d init=%08lx read=%08lx first=%02x create=%08lx\n",
               r->X,r->Y,r->Width,r->Height,init,read,buf[0],create);
        if (bmp) IWICBitmap_Release(bmp);
    }
    if (b) IWICBitmapClipper_Release(b);
    if (a) IWICBitmapClipper_Release(a);
    if (!ask) printf("bounds cases=%u errors=%u outside=%u forwarded=%u accepted=%u\n",
                     (UINT)COUNT(tests),errors,leaks,forwarded,accepted);
    return FAILED(hr) || errors || leaks || forwarded || accepted || s.refs!=1;
}

/* wic2 的 88982f8c 取决于末行是否给足行距。用直接转色做逐行对照。 */
static int fixed(int ask)
{
    static const GUID *const dst[]={&GUID_WICPixelFormat16bppGrayFixedPoint,
        &GUID_WICPixelFormat48bppRGBFixedPoint,&GUID_WICPixelFormat48bppBGRFixedPoint};
    struct source s=image(17,9,5);
    UINT i,w,n=0,errors=0,wrong=0;
    for (i=0;i<COUNT(dst);i++) {
        IWICFormatConverter *conv=NULL;
        HRESULT init=IWICImagingFactory_CreateFormatConverter(factory,&conv);
        if (SUCCEEDED(init)) init=IWICFormatConverter_Initialize(conv,&s.iface,dst[i],WICBitmapDitherTypeNone,
                                                                NULL,0,WICBitmapPaletteTypeCustom);
        if (FAILED(init)) {
            if (ask) printf("fixed=%u init=%08lx\n",i,init);
            if (conv) IWICFormatConverter_Release(conv);
            errors++;
            continue;
        }
        for (w=1;w<=17;w++) {
            IWICBitmap *bmp=NULL;
            BYTE ref[128*9],data[128*9];
            WICRect r={1,2,w,5};
            UINT row=w*(i?6:2),stride=(row+3)&~3u,y;
            HRESULT direct,hr;
            if (w==17) r=(WICRect){0,0,17,9};
            direct=IWICFormatConverter_CopyPixels(conv,&r,stride,stride*r.Height,ref);
            hr=copy((IWICBitmapSource *)conv,w==17?NULL:&r,&bmp);
            if (ask && (w<3 || w==17)) printf("fixed=%u width=%u direct=%08lx create=%08lx\n",i,w,direct,hr);
            if (SUCCEEDED(hr)) hr=IWICBitmap_CopyPixels(bmp,NULL,stride,stride*r.Height,data);
            if (FAILED(direct) || FAILED(hr)) errors++;
            else for (y=0;y<(UINT)r.Height;y++) wrong+=!!memcmp(ref+y*stride,data+y*stride,row);
            if (bmp) IWICBitmap_Release(bmp);
            n++;
        }
        IWICFormatConverter_Release(conv);
    }
    if (!ask) printf("fixed cases=%u errors=%u wrongrows=%u\n",n,errors,wrong);
    return errors || wrong || s.refs!=1;
}

struct totals { UINT cases,errors,wrong,points,guard; };
static void verify(struct source *s, IWICBitmap *bmp, WICRect r, struct totals *t)
{
    UINT bits=formats[s->f].bits,x,y,k,w=0,h=0;
    UINT row=(bits*r.Width+7)/8,stride=row+5,size=stride*(r.Height-1)+row;
    BYTE *data=malloc(size+8);
    GUID fmt;
    double dx=0,dy=0;
    HRESULT hr=IWICBitmap_GetSize(bmp,&w,&h);
    if (SUCCEEDED(hr)) hr=IWICBitmap_GetPixelFormat(bmp,&fmt);
    if (SUCCEEDED(hr)) hr=IWICBitmap_GetResolution(bmp,&dx,&dy);
    if (FAILED(hr) || !data || w!=(UINT)r.Width || h!=(UINT)r.Height || dx!=120 || dy!=144 ||
        !IsEqualGUID(&fmt,formats[s->f].id)) { t->errors++; free(data); return; }
    if (bits<8) {
        IWICPalette *pal=NULL;
        UINT n=0;
        WICColor table[16];
        hr=IWICImagingFactory_CreatePalette(factory,&pal);
        if (SUCCEEDED(hr)) hr=IWICBitmap_CopyPalette(bmp,pal);
        if (SUCCEEDED(hr)) hr=IWICPalette_GetColors(pal,16,table,&n);
        if (FAILED(hr) || n!=(1u<<bits)) t->errors++;
        else for (k=0;k<n;k++) t->errors+=table[k]!=0xff123400+k;
        if (pal) IWICPalette_Release(pal);
    }
    memset(data,0xa5,size+8);
    hr=IWICBitmap_CopyPixels(bmp,NULL,stride,size,data);
    if (FAILED(hr)) t->errors++;
    else for (y=0;y<h;y++) {
        BYTE *p=data+y*stride;
        for (x=0;x<w;x++) {
            if (bits<8) {
                UINT per=8/bits,mask=(1u<<bits)-1;
                UINT v=p[x/per]>>((per-1-x%per)*bits);
                t->wrong+=!!((v^sample(r.X+x,r.Y+y,0))&mask);
            } else {
                for (k=0;k<bits/8;k++) if (p[x*(bits/8)+k]!=sample(r.X+x,r.Y+y,k)) break;
                t->wrong+=k<bits/8;
            }
        }
        t->points+=w;
        for (k=row;k<stride;k++) t->guard+=p[k]!=0xa5;
    }
    for (k=size+5;k<size+8;k++) t->guard+=data[k]!=0xa5;
    free(data);
}
static int report(const char *label, struct totals t)
{
    printf("%s cases=%u errors=%u points=%u wrong=%u guard=%u\n",label,t.cases,t.errors,t.points,t.wrong,t.guard);
    return t.errors || t.wrong || t.guard;
}
static int matrix(void)
{
    struct totals t={0};
    UINT f,x,w;
    for (f=0;f<COUNT(formats);f++) {
        struct source s=image(61,23,f);
        WICRect a={7,3,41,19},b={6,2,31,15};
        IWICBitmapClipper *one=NULL,*two=NULL;
        HRESULT init=clip(&s.iface,&a,&one);
        if (SUCCEEDED(init)) init=clip((IWICBitmapSource *)one,&b,&two);
        if (SUCCEEDED(init)) for (x=0;x<8;x++) for (w=0;w<=31-x;w++) {
            WICRect r={x,x,w,15-x};
            IWICBitmap *bmp=NULL;
            HRESULT hr=copy((IWICBitmapSource *)two,w?&r:NULL,&bmp);
            t.cases++;
            if (!w) r=(WICRect){0,0,31,15};
            r.X+=13; r.Y+=5;
            if (FAILED(hr) || memcmp(&r,&s.last,sizeof(r))) t.errors++;
            else verify(&s,bmp,r,&t);
            if (bmp) IWICBitmap_Release(bmp);
        }
        if (two) IWICBitmapClipper_Release(two);
        if (one) IWICBitmapClipper_Release(one);
        t.errors+=FAILED(init) || s.refs!=1;
    }
    return report("nested",t);
}
static int large(void)
{
    static const UINT dims[][3]={{5001,2177,0},{4079,1100,1},{2551,875,2},{1811,907,3},
        {1395,781,4},{1025,533,5},{1007,391,6},{509,339,7},{360001,3,4},{8388621,2,0}};
    struct totals t={0};
    UINT i,peak=0;
    for (i=0;i<COUNT(dims);i++) {
        WICRect r={11,17,dims[i][0],dims[i][1]};
        struct source s=image(r.Width+13,r.Height+19,dims[i][2]);
        IWICBitmap *bmp=NULL;
        HRESULT hr;
        s.cap=LIMIT;
        hr=copy(&s.iface,&r,&bmp);
        t.cases++;
        if (FAILED(hr)) t.errors++;
        else verify(&s,bmp,r,&t);
        if (bmp) IWICBitmap_Release(bmp);
        t.errors+=s.refs!=1;
        if (s.peak>peak) peak=s.peak;
    }
    printf("peak=%u ",peak);
    return report("large",t);
}
static int state(void)
{
    struct source s=image(1200,991,5),other=image(17,11,3);
    WICRect r={1,1,1101,949};
    IWICBitmapClipper *c=NULL;
    IWICBitmap *bmp=NULL;
    HRESULT hr;
    UINT w=0,h=0,bad=0;
    struct totals t={0};
    s.stop=2;
    hr=copy(&s.iface,&r,&bmp);
    printf("fail=%08lx calls=%u returned=%d",hr,s.calls,!!bmp);
    bad+=hr!=STG_E_READFAULT || s.calls!=2 || !!bmp;
    if (bmp) IWICBitmap_Release(bmp);
    bmp=NULL;
    s.calls=s.stop=0;
    hr=copy(&s.iface,&r,&bmp);
    printf(" retry=%u\n",s.calls);
    t.cases++;
    if (FAILED(hr)) t.errors++;
    else verify(&s,bmp,r,&t);
    if (bmp) IWICBitmap_Release(bmp);
    bad+=report("retry",t);
    if (FAILED(IWICImagingFactory_CreateBitmapClipper(factory,&c))) return 1;
    s.nested=c; s.other=&other.iface;
    hr=IWICBitmapClipper_Initialize(c,&s.iface,&r);
    bad+=FAILED(IWICBitmapClipper_GetSize(c,&w,&h)) || w!=7 || h!=3;
    bad+=SUCCEEDED(hr) || FAILED(s.inner);
    IWICBitmapClipper_Release(c);
    printf("outer=%08lx inner=%08lx size=%ux%u refs=%lu,%lu\n",hr,s.inner,w,h,s.refs,other.refs);
    return bad || s.refs!=1 || other.refs!=1;
}
/* 不分配整张图。只读有符号坐标末端的小块。另验空参数后能否重新初始化。 */
static int edges(void)
{
    struct source s=image(INT_MAX,INT_MAX,4);
    WICRect r={INT_MAX-35,INT_MAX-28,35,28},last={32,27,3,1};
    IWICBitmapClipper *c=NULL;
    IWICBitmap *bmp=NULL,*alias=NULL;
    BYTE buf[9];
    struct totals t={0};
    HRESULT hr=IWICImagingFactory_CreateBitmapClipper(factory,&c);
    if (FAILED(hr)) return 1;
    t.errors+=SUCCEEDED(IWICBitmapClipper_Initialize(c,NULL,&r));
    t.errors+=SUCCEEDED(IWICBitmapClipper_Initialize(c,&s.iface,NULL));
    t.errors+=SUCCEEDED(IWICBitmapClipper_Initialize(c,&s.iface,(&(WICRect){0,INT_MAX-1,1,2})));
    t.errors+=SUCCEEDED(IWICBitmapClipper_CopyPixels(c,NULL,9,9,buf));
    hr=IWICBitmapClipper_Initialize(c,&s.iface,&r);
    if (SUCCEEDED(hr)) hr=IWICBitmapClipper_CopyPixels(c,&last,9,9,buf);
    t.errors+=FAILED(hr) || buf[8]!=sample(INT_MAX-1,INT_MAX-1,2);
    t.errors+=SUCCEEDED(IWICBitmapClipper_Initialize(c,&s.iface,&last));
    t.errors+=SUCCEEDED(IWICBitmapClipper_CopyPixels(c,&last,9,9,NULL));
    IWICBitmapClipper_Release(c);
    hr=IWICImagingFactory_CreateBitmapFromSourceRect(factory,&s.iface,r.X,r.Y,UINT_MAX,UINT_MAX,&bmp);
    t.cases++;
    if (FAILED(hr)) t.errors++;
    else {
        verify(&s,bmp,r,&t);
        hr=IWICImagingFactory_CreateBitmapFromSource(factory,(IWICBitmapSource *)bmp,WICBitmapNoCache,&alias);
        t.errors+=FAILED(hr) || alias!=bmp;
        if (alias) IWICBitmap_Release(alias);
        IWICBitmap_Release(bmp);
    }
    s.w=UINT_MAX;
    s.calls=0;
    bmp=NULL;
    hr=IWICImagingFactory_CreateBitmapFromSourceRect(factory,&s.iface,UINT_MAX-2,1,2,2,&bmp);
    t.errors+=SUCCEEDED(hr) || s.calls || s.refs!=1;
    if (bmp) IWICBitmap_Release(bmp);
    return report("edges",t);
}
/* 据微软 WriteSource、CreateDecoderFromStream 和 CopyPixels。用同一帧直接
 * 取出的整块对照工厂副本，JPEG 也只比解码后的值。 */
static int decoded(const char *name, const GUID *container)
{
    struct source s=image(1291,849,4);
    WICRect r={19,23,1247,801};
    const UINT stride=r.Width*3,size=stride*r.Height;
    IStream *stream=NULL;
    IWICBitmapEncoder *enc=NULL;
    IWICBitmapFrameEncode *writer=NULL;
    IWICBitmapDecoder *dec=NULL;
    IWICBitmapFrameDecode *frame=NULL;
    IWICBitmap *bmp=NULL;
    GUID fmt=*formats[s.f].id;
    LARGE_INTEGER start={0};
    BYTE *ref=malloc(size),*data=malloc(size);
    UINT y,wrong=0;
    HRESULT hr=ref && data?CreateStreamOnHGlobal(NULL,TRUE,&stream):E_OUTOFMEMORY;
    if (SUCCEEDED(hr)) hr=IWICImagingFactory_CreateEncoder(factory,container,NULL,&enc);
    if (SUCCEEDED(hr)) hr=IWICBitmapEncoder_Initialize(enc,stream,WICBitmapEncoderNoCache);
    if (SUCCEEDED(hr)) hr=IWICBitmapEncoder_CreateNewFrame(enc,&writer,NULL);
    if (SUCCEEDED(hr)) hr=IWICBitmapFrameEncode_Initialize(writer,NULL);
    if (SUCCEEDED(hr)) hr=IWICBitmapFrameEncode_SetSize(writer,s.w,s.h);
    if (SUCCEEDED(hr)) hr=IWICBitmapFrameEncode_SetPixelFormat(writer,&fmt);
    if (SUCCEEDED(hr)) hr=IWICBitmapFrameEncode_WriteSource(writer,&s.iface,NULL);
    if (SUCCEEDED(hr)) hr=IWICBitmapFrameEncode_Commit(writer);
    if (SUCCEEDED(hr)) hr=IWICBitmapEncoder_Commit(enc);
    if (writer) IWICBitmapFrameEncode_Release(writer);
    if (enc) IWICBitmapEncoder_Release(enc);
    if (SUCCEEDED(hr)) hr=IStream_Seek(stream,start,STREAM_SEEK_SET,NULL);
    if (SUCCEEDED(hr)) hr=IWICImagingFactory_CreateDecoderFromStream(factory,stream,NULL,WICDecodeMetadataCacheOnLoad,&dec);
    if (SUCCEEDED(hr)) hr=IWICBitmapDecoder_GetFrame(dec,0,&frame);
    if (SUCCEEDED(hr)) hr=IWICBitmapFrameDecode_GetPixelFormat(frame,&fmt);
    if (SUCCEEDED(hr) && !IsEqualGUID(&fmt,formats[s.f].id)) hr=WINCODEC_ERR_UNSUPPORTEDPIXELFORMAT;
    if (SUCCEEDED(hr)) hr=copy((IWICBitmapSource *)frame,&r,&bmp);
    if (SUCCEEDED(hr)) hr=IWICBitmapFrameDecode_CopyPixels(frame,&r,stride,size,ref);
    if (frame) IWICBitmapFrameDecode_Release(frame);
    if (dec) IWICBitmapDecoder_Release(dec);
    if (stream) IStream_Release(stream);
    if (SUCCEEDED(hr)) hr=IWICBitmap_CopyPixels(bmp,NULL,stride,size,data);
    if (SUCCEEDED(hr)) for (y=0;y<(UINT)r.Height;y++) wrong+=!!memcmp(ref+y*stride,data+y*stride,stride);
    if (bmp) IWICBitmap_Release(bmp);
    free(ref);
    free(data);
    printf("%s bytes=%u hr=%08lx wrongrows=%u\n",name,size,hr,wrong);
    return FAILED(hr) || wrong || s.refs!=1;
}
static int bench(void)
{
    struct source s=image(4096,3072,5);
    WICRect r={11,17,3841,2160};
    LARGE_INTEGER freq,a,z;
    double times[5];
    UINT i,j;
    HRESULT hr=IWICImagingFactory_CreateBitmap(factory,s.w,s.h,formats[s.f].id,WICBitmapCacheOnLoad,&s.bmp);
    QueryPerformanceFrequency(&freq);
    for (i=0;i<6 && SUCCEEDED(hr);i++) {
        IWICBitmap *bmp=NULL;
        double t;
        s.calls=0;
        QueryPerformanceCounter(&a);
        hr=copy(&s.iface,&r,&bmp);
        QueryPerformanceCounter(&z);
        if (bmp) IWICBitmap_Release(bmp);
        if (!i) continue;
        t=1000.0*(z.QuadPart-a.QuadPart)/freq.QuadPart;
        for (j=i-1;j && times[j-1]>t;j--) times[j]=times[j-1];
        times[j]=t;
    }
    if (SUCCEEDED(hr)) printf("3841x2160 calls=%u peak=%u ms=%.3f\n",s.calls,s.peak,times[2]);
    if (s.bmp) IWICBitmap_Release(s.bmp);
    return FAILED(hr);
}
int main(int argc, char **argv)
{
    int bad=0;
    if (FAILED(CoInitialize(NULL))) return 2;
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory,NULL,CLSCTX_INPROC_SERVER,
                                &IID_IWICImagingFactory,(void **)&factory))) { CoUninitialize(); return 2; }
    if (argc==1) { bounds(1); fixed(1); }
    else if (!strcmp(argv[1],"--check")) {
        bad=bounds(0);
        bad+=fixed(0);
        bad+=matrix();
        bad+=large();
        bad+=state();
    } else if (!strcmp(argv[1],"--files")) {
        bad=decoded("png",&GUID_ContainerFormatPng);
        bad+=decoded("jpeg",&GUID_ContainerFormatJpeg);
        bad+=decoded("tiff",&GUID_ContainerFormatTiff);
        bad+=decoded("bmp",&GUID_ContainerFormatBmp);
    } else if (!strcmp(argv[1],"--edges")) bad=edges();
    else if (!strcmp(argv[1],"--bench")) bad=bench();
    else bad=1;
    IWICImagingFactory_Release(factory);
    CoUninitialize();
    return !!bad;
}
