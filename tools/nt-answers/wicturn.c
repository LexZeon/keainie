/* SPDX-License-Identifier: MIT
 * 据微软 IWICBitmapFlipRotator、WICBitmapTransformOptions、IWICBitmapSource::CopyPixels
 * 和 WIC 原生像素格式。从来源坐标正向排答案，按有效位核对，行尾留空的位只打印。
 * 默认向真机问组合顺序和短缓冲。--check 另查底座的分批与失败保护，--bench 计时。 */
#define COBJMACROS
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>
#include <string.h>

static IWICImagingFactory *factory;
static const struct { UINT bits; const GUID *format; } formats[] = {
    {1, &GUID_WICPixelFormat1bppIndexed}, {2, &GUID_WICPixelFormat2bppIndexed},
    {4, &GUID_WICPixelFormat4bppIndexed}, {1, &GUID_WICPixelFormatBlackWhite},
    {2, &GUID_WICPixelFormat2bppGray}, {4, &GUID_WICPixelFormat4bppGray},
    {8, &GUID_WICPixelFormat8bppGray}, {16, &GUID_WICPixelFormat16bppGray},
    {24, &GUID_WICPixelFormat24bppBGR}, {32, &GUID_WICPixelFormat32bppBGRA},
    {48, &GUID_WICPixelFormat48bppRGB}, {64, &GUID_WICPixelFormat64bppRGBA},
    {96, &GUID_WICPixelFormat96bppRGBFloat}, {128, &GUID_WICPixelFormat128bppRGBAFloat},
    {144, &GUID_WICPixelFormat144bpp8ChannelsAlpha}
};
#define COUNT(a) (sizeof(a) / sizeof(*(a)))

static UINT sample(UINT x, UINT y, UINT c)
{
    return (x * 73 + y * 37 + c * 59 + (x*y >> 2) + (x ^ (y*3)) / 5) & 255;
}

static HRESULT bitmap(UINT f, UINT w, UINT h, IWICBitmap **out)
{
    UINT b = formats[f].bits, stride = (w*b+7)/8+3, x, y, c;
    BYTE *data = malloc(stride*h);
    HRESULT hr;
    if (!data) return E_OUTOFMEMORY;
    memset(data, 0xad, stride*h);
    for (y = 0; y < h; y++) {
        BYTE *row = data+y*stride;
        for (x = 0; x < w; x++) {
            if (b < 8) {
                UINT shift = 8-b-x*b%8, mask = (1u<<b)-1;
                row[x*b/8] = (row[x*b/8] & ~(mask<<shift)) | ((sample(x,y,0)&mask)<<shift);
            } else for (c = 0; c < b/8; c++) row[x*(b/8)+c] = sample(x,y,c);
        }
    }
    hr = IWICImagingFactory_CreateBitmapFromMemory(factory,w,h,formats[f].format,stride,stride*h,data,out);
    free(data);
    return hr;
}

static HRESULT turn(IWICBitmapSource *src, UINT op, IWICBitmapFlipRotator **rot)
{
    HRESULT hr = IWICImagingFactory_CreateBitmapFlipRotator(factory,rot);
    if (SUCCEEDED(hr)) hr = IWICBitmapFlipRotator_Initialize(*rot,src,op);
    return hr;
}

struct totals { UINT calls, errors, points, wrong, guard; };
static struct totals packed, clipped, plain, combined, chain, shortbuf;

/* 组合沿用旧库的次序，只作回归对照。默认输出逐个记小图，方便分辨先后。 */
static void check_rect(IWICBitmapFlipRotator *rot, UINT op, UINT b, UINT w, UINT h,
                       UINT inset, WICRect *area, struct totals *t, BOOL trace)
{
    WICRect r = area ? *area : (WICRect){0,0,op&1?h:w,op&1?w:h};
    UINT used = (r.Width*b+7)/8, stride = used+5, size = stride*(r.Height-1)+used;
    BYTE *buf = malloc(size+16), *out;
    UINT x,y,c,i;
    HRESULT hr;
    t->calls++;
    if (!buf) { t->errors++; return; }
    memset(buf,0xbd,size+16);
    out = buf+8;
    hr = IWICBitmapFlipRotator_CopyPixels(rot,area,stride,size,out);
    if (trace) {
        printf("bits=%u op=%02x offset=%u,%u hr=%08lx data=",b,op,r.X,r.Y,hr);
        for (i=0; i<size; i++) if (i%stride<used) printf("%02x",out[i]);
        puts("");
    }
    if (FAILED(hr)) t->errors++;
    else for (y=0; y<h; y++) for (x=0; x<w; x++) {
        UINT a = op&WICBitmapTransformFlipHorizontal ? w-1-x : x;
        UINT d = op&WICBitmapTransformFlipVertical ? h-1-y : y;
        UINT u=a,v=d, bad=0;
        BYTE *row;
        switch (op&3) {
        case 1: u=h-1-d; v=a; break;
        case 2: u=w-1-a; v=h-1-d; break;
        case 3: u=d; v=w-1-a; break;
        }
        u -= r.X; v -= r.Y;
        if (u >= (UINT)r.Width || v >= (UINT)r.Height) continue;
        row = out+v*stride;
        t->points++;
        if (b < 8) {
            UINT per = 8/b, mask = (1u<<b)-1;
            UINT value = row[u/per] >> (b*(per-1-u%per));
            bad = (value ^ sample(x+inset,y+inset,0)) & mask;
        } else for (c=0; c<b/8; c++) bad |= row[u*(b/8)+c] ^ sample(x+inset,y+inset,c);
        if (bad) t->wrong++;
    }
    for (i=0; i<size+16; i++)
        if ((i<8 || i>=size+8 || (i-8)%stride>=used) && buf[i]!=0xbd) t->guard++;
    free(buf);
}

/* 实际多留空间，避免旧版忽略声明长度时碰到分配区外。 */
static void invalid(IWICBitmapFlipRotator *rot, UINT op, UINT bits, BOOL trace)
{
    BYTE data[512];
    WICRect r = {1,1,3,2};
    UINT used=(3*bits+7)/8, i,j;
    for (i=0; i<4; i++) {
        UINT stride = i==1 ? used-1 : used+5;
        UINT size = i==0 ? stride+used-1 : sizeof(data);
        HRESULT hr;
        if (i==2) r.X=-1;
        if (i==3) r.X=(op&1?5:9)-2;
        memset(data,0xbe,sizeof(data));
        hr=IWICBitmapFlipRotator_CopyPixels(rot,&r,stride,size,data);
        shortbuf.calls++;
        if (SUCCEEDED(hr)) shortbuf.errors++;
        for (j=0; j<sizeof(data); j++) if (data[j]!=0xbe) break;
        if (j<sizeof(data)) shortbuf.guard++;
        if (trace) printf("invalid=%u bits=%u op=%02x hr=%08lx touched=%d\n",i,bits,op,hr,j<sizeof(data));
    }
}

static int matrix(UINT f, UINT w, UINT h, UINT inset, BOOL trace)
{
    IWICBitmap *bmp=NULL;
    IWICBitmapClipper *clip=NULL;
    WICRect crop={inset,inset,w,h};
    HRESULT hr=bitmap(f,w+2*inset,h+2*inset,&bmp);
    UINT b=formats[f].bits, i;
    if (SUCCEEDED(hr) && inset) {
        hr=IWICImagingFactory_CreateBitmapClipper(factory,&clip);
        if (SUCCEEDED(hr)) hr=IWICBitmapClipper_Initialize(clip,(IWICBitmapSource *)bmp,&crop);
    }
    for (i=0; i<16 && SUCCEEDED(hr); i++) {
        IWICBitmapFlipRotator *rot=NULL, *back=NULL;
        UINT op=(i&3)|((i>>2)<<3), width=0,height=0;
        UINT dw=op&1?h:w, dh=op&1?w:h;
        GUID fmt;
        struct totals *t = (op&3) && op>=8 ? &combined : inset ? &clipped : b<8 ? &packed : &plain;
        WICRect end={dw-1,dh-1,1,1}, part={1,1,dw-2,dh-2};
        hr=turn(clip?(IWICBitmapSource *)clip:(IWICBitmapSource *)bmp,op,&rot);
        if (SUCCEEDED(hr)) hr=IWICBitmapFlipRotator_GetSize(rot,&width,&height);
        if (SUCCEEDED(hr)) hr=IWICBitmapFlipRotator_GetPixelFormat(rot,&fmt);
        if (SUCCEEDED(hr) && (width!=dw || height!=dh || !IsEqualGUID(&fmt,formats[f].format))) hr=E_FAIL;
        if (SUCCEEDED(hr)) {
            check_rect(rot,op,b,w,h,inset,NULL,t,trace);
            check_rect(rot,op,b,w,h,inset,&end,t,FALSE);
            if (dw>=3 && dh>=3) check_rect(rot,op,b,w,h,inset,&part,t,trace);
            if (w==9 && h==5 && !inset) invalid(rot,op,b,trace);
            if (op==1 && !trace) {
                hr=turn((IWICBitmapSource *)rot,3,&back);
                if (SUCCEEDED(hr)) check_rect(back,0,b,w,h,inset,NULL,&chain,FALSE);
            }
        }
        if (back) IWICBitmapFlipRotator_Release(back);
        if (rot) IWICBitmapFlipRotator_Release(rot);
    }
    if (clip) IWICBitmapClipper_Release(clip);
    if (bmp) IWICBitmap_Release(bmp);
    if (FAILED(hr)) printf("setup f=%u w=%u h=%u inset=%u hr=%08lx\n",f,w,h,inset,hr);
    return FAILED(hr);
}

/* 转交给真实内存位图，记每次取图的大小。在第二次取图时可以故意答错。 */
struct probe {
    IWICBitmapSource iface;
    ULONG refs;
    IWICBitmap *bmp;
    UINT calls, peak, stop;
    IWICBitmapFlipRotator *rot;
    IWICBitmap *other;
    HRESULT inner;
};
static ULONG WINAPI retain(IWICBitmapSource *p) { return ++((struct probe *)p)->refs; }
static ULONG WINAPI drop(IWICBitmapSource *p) { return --((struct probe *)p)->refs; }
static HRESULT WINAPI query(IWICBitmapSource *p, REFIID id, void **dest)
{
    *dest=NULL;
    if (!IsEqualGUID(id,&IID_IUnknown) && !IsEqualGUID(id,&IID_IWICBitmapSource)) return E_NOINTERFACE;
    *dest=p;
    retain(p);
    return S_OK;
}
static HRESULT WINAPI dimensions(IWICBitmapSource *p, UINT *w, UINT *h)
{
    return IWICBitmap_GetSize(((struct probe *)p)->bmp,w,h);
}
static HRESULT WINAPI format(IWICBitmapSource *p, GUID *id)
{
    struct probe *s=(struct probe *)p;
    if (s->rot) s->inner=IWICBitmapFlipRotator_Initialize(s->rot,(IWICBitmapSource *)s->other,0);
    return IWICBitmap_GetPixelFormat(s->bmp,id);
}
static HRESULT WINAPI resolution(IWICBitmapSource *p, double *x, double *y)
{
    return IWICBitmap_GetResolution(((struct probe *)p)->bmp,x,y);
}
static HRESULT WINAPI palette(IWICBitmapSource *p, IWICPalette *pal)
{
    return IWICBitmap_CopyPalette(((struct probe *)p)->bmp,pal);
}
static HRESULT WINAPI copy(IWICBitmapSource *p, const WICRect *r, UINT stride, UINT size, BYTE *buf)
{
    struct probe *s=(struct probe *)p;
    if (size>s->peak) s->peak=size;
    if (++s->calls==s->stop) return STG_E_READFAULT;
    return IWICBitmap_CopyPixels(s->bmp,r,stride,size,buf);
}
static IWICBitmapSourceVtbl methods={query,retain,drop,dimensions,format,resolution,palette,copy};

static int bench(UINT op, BOOL measure)
{
    struct probe s={.iface={&methods}, .refs=1};
    IWICBitmapFlipRotator *rot=NULL;
    UINT w=1537,h=1025,stride=(op&1?h:w)*4,size=stride*(op&1?w:h),i,j;
    BYTE *buf=malloc(size);
    LARGE_INTEGER rate,start,end;
    LONGLONG times[5]={0};
    HRESULT hr;
    struct totals check={0};
    if (!buf) return 1;
    hr=bitmap(9,w,h,&s.bmp);
    if (SUCCEEDED(hr)) hr=turn(&s.iface,op,&rot);
    QueryPerformanceFrequency(&rate);
    if (measure) {
        for (i=0; i<=COUNT(times) && SUCCEEDED(hr); i++) {
            s.calls=0;
            QueryPerformanceCounter(&start);
            hr=IWICBitmapFlipRotator_CopyPixels(rot,NULL,stride,size,buf);
            QueryPerformanceCounter(&end);
            if (i) {
                LONGLONG elapsed=end.QuadPart-start.QuadPart;
                for (j=i-1; j && times[j-1]>elapsed; j--) times[j]=times[j-1];
                times[j]=elapsed;
            }
        }
        printf("op=%02x hr=%08lx calls=%u peak=%u ms=%.3f\n",op,hr,s.calls,s.peak,
               1000.0*times[2]/rate.QuadPart);
    } else if (SUCCEEDED(hr)) {
        s.stop=2;
        hr=IWICBitmapFlipRotator_CopyPixels(rot,NULL,stride,size,buf);
        printf("op=%02x fail=%08lx calls=%u ",op,hr,s.calls);
        hr=hr==STG_E_READFAULT && s.calls==2 ? S_OK : E_FAIL;
        s.calls=s.stop=0;
        check_rect(rot,op,32,w,h,0,NULL,&check,FALSE);
        printf("retry=%u peak=%u points=%u wrong=%u guard=%u\n",s.calls,s.peak,check.points,check.wrong,check.guard);
        if (s.calls>64 || s.peak>1024*1024 || check.errors || check.wrong || check.guard) hr=E_FAIL;
    }
    if (rot) IWICBitmapFlipRotator_Release(rot);
    if (s.bmp) IWICBitmap_Release(s.bmp);
    free(buf);
    return FAILED(hr) || s.refs!=1;
}

static int report(const char *label, struct totals t)
{
    printf("%s cases=%u errors=%u points=%u wrong=%u guard=%u\n",label,t.calls,t.errors,t.points,t.wrong,t.guard);
    return t.errors || t.wrong || t.guard;
}

/* 4 位图一批 511 行，旋转后第 511、512 个点在同一字节。32 位图单行超过一批。 */
static int boundaries(void)
{
    static const struct { UINT f,w,h; } cases[]={{2,4099,525},{9,262151,3}};
    static const UINT ops[]={1,3,8};
    struct totals large={0};
    UINT i,j;
    for (i=0; i<COUNT(cases); i++) {
        IWICBitmap *bmp=NULL;
        UINT f=cases[i].f,w=cases[i].w,h=cases[i].h;
        if (FAILED(bitmap(f,w,h,&bmp))) return 1;
        for (j=0; j<COUNT(ops); j++) {
            IWICBitmapFlipRotator *rot=NULL;
            if (FAILED(turn((IWICBitmapSource *)bmp,ops[j],&rot))) large.errors++;
            else check_rect(rot,ops[j],formats[f].bits,w,h,0,NULL,&large,FALSE);
            if (rot) IWICBitmapFlipRotator_Release(rot);
        }
        IWICBitmap_Release(bmp);
    }
    return report("boundary",large);
}

/* 让来源在答格式时重入。内层交付另一张位图，核对最终尺寸、引用和大行距。
 * 只在底座 --check 跑，默认真机题不在初始化里回调。 */
static int nested(void)
{
    struct probe s={.iface={&methods}, .refs=1};
    IWICBitmapFlipRotator *rot=NULL;
    IWICBitmap *other=NULL;
    UINT width=0,height=0;
    BYTE data[64]={0};
    WICRect r={0,0,1,3};
    int bad=1;
    HRESULT hr;
    if (FAILED(bitmap(9,9,5,&s.bmp)) || FAILED(bitmap(6,11,7,&other))) goto done;
    if (FAILED(IWICImagingFactory_CreateBitmapFlipRotator(factory,&rot))) goto done;
    s.rot=rot;
    s.other=other;
    hr=IWICBitmapFlipRotator_Initialize(rot,&s.iface,WICBitmapTransformRotate90);
    if (FAILED(IWICBitmapFlipRotator_GetSize(rot,&width,&height))) goto done;
    printf("outer=%08lx inner=%08lx size=%ux%u refs=%lu\n",hr,s.inner,width,height,s.refs);
    if (SUCCEEDED(hr) || FAILED(s.inner) || width!=11 || height!=7 || s.refs!=1) goto done;
    IWICBitmapFlipRotator_Release(rot);
    rot=NULL;
    s.rot=NULL;
    s.stop=1;
    if (FAILED(turn(&s.iface,1,&rot))) goto done;
    hr=IWICBitmapFlipRotator_CopyPixels(rot,&r,0x80000000u,sizeof(data),data);
    printf("stride=%08lx calls=%u\n",hr,s.calls);
    bad=SUCCEEDED(hr) || s.calls;
done:
    if (rot) IWICBitmapFlipRotator_Release(rot);
    if (other) IWICBitmap_Release(other);
    if (s.bmp) IWICBitmap_Release(s.bmp);
    return bad || s.refs!=1;
}

int main(int argc, char **argv)
{
    static const UINT widths[]={1,2,3,5,7,8,9,13,16,17,31,65};
    UINT i,j;
    int fail=0;
    if (FAILED(CoInitialize(NULL))) return 2;
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory,NULL,CLSCTX_INPROC_SERVER,
                                &IID_IWICImagingFactory,(void **)&factory))) return 2;
    if (argc==1) {
        for (i=0; i<3; i++) fail+=matrix(i,9,5,0,TRUE);
        fail+=matrix(6,9,5,0,TRUE);
    } else if (argc==2 && !strcmp(argv[1],"--check")) {
        for (i=0; i<COUNT(formats); i++) {
            for (j=0; j<COUNT(widths); j++) {
                fail+=matrix(i,widths[j],j==6?5:11,0,FALSE);
                if (formats[i].bits<8) fail+=matrix(i,widths[j],11,1+j%7,FALSE);
            }
        }
        fail+=report("packed",packed);
        fail+=report("clipped",clipped);
        fail+=report("plain",plain);
        fail+=report("combined",combined);
        fail+=report("chain",chain);
        fail+=report("invalid",shortbuf);
        fail+=bench(1,FALSE);
        fail+=bench(8,FALSE);
        fail+=boundaries();
        fail+=nested();
    } else if (argc==2 && !strcmp(argv[1],"--bench")) {
        fail+=bench(1,TRUE);
        fail+=bench(8,TRUE);
    } else fail=2;
    IWICImagingFactory_Release(factory);
    CoUninitialize();
    return fail ? 1 : 0;
}
