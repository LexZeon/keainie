/* SPDX-License-Identifier: MIT
 * 据微软 IWICBitmapScaler、WICBitmapInterpolationMode、IWICBitmapSource::CopyPixels。
 * 默认问真机的采样位置。--check 照真 Windows 的取点（wicshrink 的 nearest：目标点右边界往里一丁点）逐点核对，
 * 只用缩放后格式不变、数也不变的四种；--large 只跑新版。
 * --bench 用真实内存位图，另记交给来源的最大缓冲，不把它当进程内存。 */
#define COBJMACROS
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>
#include <string.h>

#define COUNT(a) (sizeof(a)/sizeof(*(a)))
#define LIMIT (1024u*1024)
static IWICImagingFactory *factory;
static const struct { UINT bytes; const GUID *id; } formats[] = {
    {1,&GUID_WICPixelFormat8bppGray}, {2,&GUID_WICPixelFormat16bppCbCr},
    {3,&GUID_WICPixelFormat24bppBGR}, {4,&GUID_WICPixelFormat32bppPBGRA}
};

struct source {
    IWICBitmapSource iface;
    ULONG refs;
    UINT w,h,f,calls,peak,stop,cap;
    IWICBitmap *bmp;
    IWICBitmapScaler *nested;
    IWICBitmapSource *other;
    HRESULT inner;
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
    struct source *s=(struct source *)p;
    if (s->nested) s->inner=IWICBitmapScaler_Initialize(s->nested,s->other,7,3,0);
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
    (void)p; (void)pal;
    return WINCODEC_ERR_PALETTEUNAVAILABLE;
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
    UINT b=formats[s->f].bytes,c;
    INT x,y;
    if (size>s->peak) s->peak=size;
    if (++s->calls==s->stop) return STG_E_READFAULT;
    if (s->cap && size>s->cap) return E_OUTOFMEMORY;
    if (!out || r.X<0 || r.Y<0 || r.Width<=0 || r.Height<=0 ||
        (UINT)r.X+r.Width>s->w || (UINT)r.Y+r.Height>s->h ||
        (ULONGLONG)r.Width*b>stride ||
        (ULONGLONG)(r.Height-1)*stride+(ULONGLONG)r.Width*b>size) return E_INVALIDARG;
    if (s->bmp) return IWICBitmap_CopyPixels(s->bmp,area,stride,size,out);
    for (y=0;y<r.Height;y++) for (x=0;x<r.Width;x++) for (c=0;c<b;c++)
        out[y*stride+x*b+c]=sample(r.X+x,r.Y+y,c);
    return S_OK;
}
static IWICBitmapSourceVtbl methods={query,retain,drop,dimensions,format,resolution,palette,pixels};

static struct source image(UINT w, UINT h, UINT f)
{
    return (struct source){.iface={&methods},.refs=1,.w=w,.h=h,.f=f};
}
static HRESULT scale(struct source *s, UINT w, UINT h, IWICBitmapScaler **out)
{
    HRESULT hr=IWICImagingFactory_CreateBitmapScaler(factory,out);
    if (SUCCEEDED(hr)) hr=IWICBitmapScaler_Initialize(*out,&s->iface,w,h,0);
    return hr;
}

/* 让真机直接给出灰阶图每个点的值，不从局部放大结果推整图原点。 */
static int questions(void)
{
    static const UINT dims[][4]={{5,3,8,4},{8,4,5,3},{9,5,3,2},{4,2,8,4},{7,3,1,1}};
    UINT i,m,j;
    for (i=0;i<COUNT(dims);i++) for (m=0;m<=4;m++) {
        const UINT *d=dims[i];
        struct source s=image(d[0],d[1],0);
        IWICBitmapScaler *sc=NULL;
        GUID fmt={0};
        HRESULT hr=IWICImagingFactory_CreateBitmapScaler(factory,&sc);
        if (SUCCEEDED(hr)) hr=IWICBitmapScaler_Initialize(sc,&s.iface,d[2],d[3],m);
        printf("%ux%u->%ux%u mode=%u init=%08lx",s.w,s.h,d[2],d[3],m,hr);
        if (SUCCEEDED(hr)) hr=IWICBitmapScaler_GetPixelFormat(sc,&fmt);
        printf(" gray=%d",IsEqualGUID(&fmt,formats[0].id));
        if (SUCCEEDED(hr) && IsEqualGUID(&fmt,formats[0].id)) for (j=0;j<3;j++) {
            WICRect r={1,1,d[2]-1,d[3]-1};
            BYTE data[128];
            UINT pitch=d[2]+3,n=pitch*(d[3]-1)+d[2],k;
            if (j==1 && (!r.Width || !r.Height)) continue;
            memset(data,0xcd,sizeof(data));
            hr=IWICBitmapScaler_CopyPixels(sc,j==1?&r:NULL,pitch,n-(j==2),data);
            printf(" %u=%08lx/",j,hr);
            for (k=0;k<n;k++) printf("%02x",data[k]);
        }
        puts("");
        if (sc) IWICBitmapScaler_Release(sc);
    }
    return 0;
}

static UINT near_point(UINT pos, UINT src, UINT dst) { return (((ULONGLONG)pos+1)*src-1)/dst; }

struct totals { UINT cases,errors,points,wrong,guard; };
static int report(const char *name, struct totals t)
{
    printf("%s cases=%u errors=%u points=%u wrong=%u guard=%u\n",name,t.cases,t.errors,t.points,t.wrong,t.guard);
    return t.errors || t.wrong || t.guard;
}
static HRESULT check_rect(struct source *s, IWICBitmapScaler *sc, UINT w, UINT h,
                          const WICRect *area, struct totals *t)
{
    WICRect r=area?*area:(WICRect){0,0,w,h};
    UINT b=formats[s->f].bytes, used=r.Width*b, pitch=used+7,size=(r.Height-1)*pitch+used;
    BYTE *data=malloc(size+16);
    UINT k,c;
    INT x,y;
    HRESULT hr;
    t->cases++;
    if (!data) { t->errors++; return E_OUTOFMEMORY; }
    memset(data,0xb7,size+16);
    hr=IWICBitmapScaler_CopyPixels(sc,area,pitch,size,data+8);
    if (FAILED(hr)) t->errors++;
    else for (y=0;y<r.Height;y++) for (x=0;x<r.Width;x++) {
        UINT sx=near_point(x+r.X,s->w,w), sy=near_point(y+r.Y,s->h,h);
        for (c=0;c<b;c++) if (data[8+y*pitch+x*b+c]!=sample(sx,sy,c)) break;
        t->points++;
        if (c<b) t->wrong++;
    }
    for (k=0;k<size+16;k++)
        if ((k<8 || k>=size+8 || (k-8)%pitch>=used) && data[k]!=0xb7) t->guard++;
    free(data);
    return hr;
}
static int matrix(void)
{
    static const UINT sizes[]={1,2,3,5,8,11,16,31,37,64,73};
    UINT i,j,f;
    struct totals t={0},invalid={0};
    for (f=0;f<COUNT(formats);f++) for (i=0;i<COUNT(sizes);i++) for (j=0;j<COUNT(sizes);j++) {
        UINT w=sizes[j],h=sizes[(i+j+1)%COUNT(sizes)],rw,rh;
        struct source s=image(sizes[i],sizes[(2*j+i)%COUNT(sizes)],f);
        IWICBitmapScaler *sc=NULL;
        GUID id;
        WICRect end={w-1,h-1,1,1},part={w/3,h/3,w-w/3,h-h/3};
        HRESULT hr=scale(&s,w,h,&sc);
        if (SUCCEEDED(hr)) hr=IWICBitmapScaler_GetSize(sc,&rw,&rh);
        if (SUCCEEDED(hr)) hr=IWICBitmapScaler_GetPixelFormat(sc,&id);
        if (FAILED(hr) || rw!=w || rh!=h || !IsEqualGUID(&id,formats[f].id)) t.errors++;
        else {
            UINT k,used=w*formats[f].bytes;
            BYTE data[100000];
            check_rect(&s,sc,w,h,NULL,&t);
            check_rect(&s,sc,w,h,&part,&t);
            check_rect(&s,sc,w,h,&end,&t);
            for (k=0;k<4;k++) {
                UINT n=used*h-(k==0),a;
                WICRect r={k==2?-1:k==3,0,w,h};
                memset(data,0x55,n+1);
                s.calls=0;
                hr=IWICBitmapScaler_CopyPixels(sc,&r,used-(k==1),n,data);
                invalid.cases++;
                if (SUCCEEDED(hr) || s.calls) invalid.errors++;
                for (a=0;a<=n;a++) if (data[a]!=0x55) { invalid.guard++; break; }
            }
        }
        if (sc) IWICBitmapScaler_Release(sc);
        if (s.refs!=1) t.errors++;
    }
    return report("normal",t)+report("invalid",invalid);
}

/* 真实内存位图先裁剪，低位深的灰阶交出来是八位灰。用整幅转换后逐点取样作对照。 */
static int chain(void)
{
    static const struct { UINT bits; const GUID *id; UINT out; } src[]={
        {1,&GUID_WICPixelFormatBlackWhite,0},{2,&GUID_WICPixelFormat2bppGray,0},
        {4,&GUID_WICPixelFormat4bppGray,0},{32,&GUID_WICPixelFormat32bppPBGRA,3}
    };
    static const UINT dims[][2]={{1,1},{11,19},{25,61},{64,32},{1001,331},{1997,7}};
    UINT i,j,k;
    BYTE input[128*37*4], ref[128*37*4];
    struct totals t={0};
    for (k=0;k<sizeof(input);k++) input[k]=sample(k,1,0);
    for (i=0;i<COUNT(src);i++) {
        IWICBitmap *bmp=NULL;
        IWICBitmapClipper *clip=NULL;
        IWICBitmapSource *color=NULL;
        WICRect crop={3,2,119,33};
        UINT b=formats[src[i].out].bytes;
        HRESULT hr=IWICImagingFactory_CreateBitmapFromMemory(factory,128,37,src[i].id,
                    src[i].bits*16,sizeof(input),input,&bmp);
        if (SUCCEEDED(hr)) hr=IWICImagingFactory_CreateBitmapClipper(factory,&clip);
        if (SUCCEEDED(hr)) hr=IWICBitmapClipper_Initialize(clip,(IWICBitmapSource *)bmp,&crop);
        if (SUCCEEDED(hr)) hr=WICConvertBitmapSource(formats[src[i].out].id,(IWICBitmapSource *)bmp,&color);
        if (SUCCEEDED(hr)) hr=IWICBitmapSource_CopyPixels(color,NULL,512,sizeof(ref),ref);
        if (FAILED(hr)) t.errors++;
        for (j=0;j<COUNT(dims) && SUCCEEDED(hr);j++) {
            UINT w=dims[j][0],h=dims[j][1],x,y;
            IWICBitmapScaler *sc=NULL;
            GUID id;
            BYTE *buf=malloc(w*h*b);
            if (!buf) { t.errors++; break; }
            t.cases++;
            hr=IWICImagingFactory_CreateBitmapScaler(factory,&sc);
            if (SUCCEEDED(hr)) hr=IWICBitmapScaler_Initialize(sc,(IWICBitmapSource *)clip,w,h,0);
            if (SUCCEEDED(hr)) hr=IWICBitmapScaler_GetPixelFormat(sc,&id);
            if (SUCCEEDED(hr) && !IsEqualGUID(&id,formats[src[i].out].id)) hr=E_FAIL;
            for (y=0;y<h && SUCCEEDED(hr);y++) {
                WICRect row={0,y,w,1};
                hr=IWICBitmapScaler_CopyPixels(sc,&row,w*b,w*b,buf+y*w*b);
            }
            if (FAILED(hr)) t.errors++;
            else for (y=0;y<h;y++) for (x=0;x<w;x++) {
                UINT sx=3+near_point(x,119,w),sy=2+near_point(y,33,h);
                t.points++;
                if (memcmp(buf+(y*w+x)*b,ref+sy*512+sx*b,b)) t.wrong++;
            }
            if (sc) IWICBitmapScaler_Release(sc);
            free(buf);
        }
        if (color) IWICBitmapSource_Release(color);
        if (clip) IWICBitmapClipper_Release(clip);
        if (bmp) IWICBitmap_Release(bmp);
    }
    return report("chain",t);
}

static int edges(BOOL large)
{
    /* 旧库只测乘积回绕后仍在同一段内的小框，不要求它分配超大缓冲。 */
    static const struct { UINT sw,sh,w,h,f; WICRect area; } cases[]={
        {131072,1,65536,1,3,{65530,0,6,1}},
        {1,131072,1,65536,3,{0,65530,1,6}},
        {70001,65539,70001,65539,2,{69990,65537,11,2}},
        {65537,65537,131074,131074,3,{131060,131060,9,9}},
        {3073,2017,1511,993,3,{11,9,1499,980}},
        {300111,5,9999,7,3,{2,1,9990,6}},
        {60101,7,4911,9,3,{2,1,4908,8}},
        {4000,1500,500,150,2,{0,0,500,150}},
        {65536,13,65536,13,1,{65530,0,6,13}},
        {65537,5,65537,5,3,{65530,0,7,5}},
        {100000003,100000007,17,19,3,{0,0,17,19}},
        {2147483647,2147483647,2147483646,2147483645,0,{2147483641,2147483640,5,5}},
        {131072,65536,131072,65536,3,{32762,65530,20,6}},
        {524337,3,1048674,5,2,{1,0,1048672,5}},
        {65537,65537,131074,131074,3,{131065,131065,9,9}},
        {300111,5,199999,7,3,{2,1,199990,6}}
    };
    struct totals t={0};
    UINT i;
    for (i=large?9:0;i<(large?COUNT(cases):9);i++) {
        struct source s=image(cases[i].sw,cases[i].sh,cases[i].f);
        UINT w=cases[i].w,h=cases[i].h,old=t.wrong;
        IWICBitmapScaler *sc=NULL;
        HRESULT hr=scale(&s,w,h,&sc);
        s.cap=LIMIT;
        if (SUCCEEDED(hr)) hr=check_rect(&s,sc,w,h,&cases[i].area,&t);
        else t.errors++;
        printf("edge=%u hr=%08lx calls=%u peak=%u wrong=%u\n",i,hr,s.calls,s.peak,t.wrong-old);
        if (sc) IWICBitmapScaler_Release(sc);
        if (s.refs!=1) t.errors++;
    }
    return report(large?"large":"edges",t);
}
static int state(void)
{
    struct source s=image(2751,1539,3),other=image(11,13,2);
    IWICBitmapScaler *sc=NULL;
    struct totals t={0};
    UINT w=0,h=0;
    BYTE data[32];
    WICRect r={0,0,1,3};
    HRESULT hr=scale(&s,1234,987,&sc);
    int bad=0;
    if (FAILED(hr)) return 1;
    /* 来源第一问就失败，不让旧库拿着不合法行距往下写。 */
    s.stop=1;
    hr=IWICBitmapScaler_CopyPixels(sc,&r,0x80000000u,sizeof(data),data);
    printf("stride hr=%08lx calls=%u\n",hr,s.calls);
    bad+=SUCCEEDED(hr) || s.calls;
    s.calls=0; s.stop=2;
    {
        BYTE *buf=malloc(1234*987*4);
        if (!buf) { IWICBitmapScaler_Release(sc); return 1; }
        hr=IWICBitmapScaler_CopyPixels(sc,NULL,1234*4,1234*987*4,buf);
        free(buf);
    }
    bad+=hr!=STG_E_READFAULT || s.calls!=2;
    printf("fail=%08lx calls=%u",hr,s.calls);
    s.calls=s.stop=0;
    check_rect(&s,sc,1234,987,NULL,&t);
    printf(" retry=%u peak=%u\n",s.calls,s.peak);
    bad+=report("retry",t);
    IWICBitmapScaler_Release(sc);
    sc=NULL;
    hr=IWICImagingFactory_CreateBitmapScaler(factory,&sc);
    if (FAILED(hr)) return 1;
    s.nested=sc; s.other=&other.iface;
    hr=IWICBitmapScaler_Initialize(sc,&s.iface,13,5,0);
    bad+=FAILED(IWICBitmapScaler_GetSize(sc,&w,&h)) || w!=7 || h!=3;
    bad+=SUCCEEDED(hr) || FAILED(s.inner);
    IWICBitmapScaler_Release(sc);
    printf("outer=%08lx inner=%08lx size=%ux%u refs=%lu,%lu\n",hr,s.inner,w,h,s.refs,other.refs);
    return bad || s.refs!=1 || other.refs!=1;
}
static int bench(UINT w, UINT h)
{
    struct source s=image(4096,3072,3);
    IWICBitmapScaler *sc=NULL;
    BYTE *buf=malloc(w*h*4);
    LARGE_INTEGER freq,a,z;
    double times[5];
    UINT i,j;
    HRESULT hr;
    if (!buf) return 1;
    hr=IWICImagingFactory_CreateBitmap(factory,s.w,s.h,formats[3].id,WICBitmapCacheOnLoad,&s.bmp);
    if (SUCCEEDED(hr)) hr=scale(&s,w,h,&sc);
    QueryPerformanceFrequency(&freq);
    for (i=0;i<6 && SUCCEEDED(hr);i++) {
        double t;
        s.calls=0;
        QueryPerformanceCounter(&a);
        hr=IWICBitmapScaler_CopyPixels(sc,NULL,w*4,w*h*4,buf);
        QueryPerformanceCounter(&z);
        if (!i) continue;
        t=1000.0*(z.QuadPart-a.QuadPart)/freq.QuadPart;
        for (j=i-1;j && times[j-1]>t;j--) times[j]=times[j-1];
        times[j]=t;
    }
    if (SUCCEEDED(hr)) printf("4096x3072->%ux%u calls=%u peak=%u ms=%.3f\n",w,h,s.calls,s.peak,times[2]);
    else printf("bench hr=%08lx\n",hr);
    if (sc) IWICBitmapScaler_Release(sc);
    if (s.bmp) IWICBitmap_Release(s.bmp);
    free(buf);
    return FAILED(hr);
}
int main(int argc, char **argv)
{
    int bad=0;
    if (FAILED(CoInitialize(NULL))) return 2;
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory,NULL,CLSCTX_INPROC_SERVER,
                                &IID_IWICImagingFactory,(void **)&factory))) { CoUninitialize(); return 2; }
    if (argc==1) bad=questions();
    else if (!strcmp(argv[1],"--check")) {
        bad=matrix();
        bad+=chain();
        bad+=edges(FALSE);
        bad+=state();
    } else if (!strcmp(argv[1],"--large")) bad=edges(TRUE);
    else if (!strcmp(argv[1],"--bench")) {
        bad=bench(256,192);
        bad+=bench(1920,1080);
    } else bad=1;
    IWICImagingFactory_Release(factory);
    CoUninitialize();
    return !!bad;
}
