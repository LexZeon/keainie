/* SPDX-License-Identifier: MIT
 * 据微软 Pixel Format Constants、Native Pixel Formats Overview、BitmapData、
 * Image::SelectActiveFrame 和 TIFF 6.0。wic2 的 48bppRGB、64bppRGBA 转 BGRA
 * 逐通道取高字节。默认问真机，--check 核底座现有格式和精度。
 * gcc -std=c11 -O1 -static gdipwide.c -lgdiplus -lwindowscodecs -lole32 -luuid -o gdipwide.exe */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>
#include <string.h>

typedef struct { UINT w,h; INT stride,format; BYTE *data; ULONG_PTR flags; } Bits;
#define API(name, ...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *, const void *, void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(LoadImageFromStream,IStream *,void **);
API(SaveImageToStream,void *,IStream *,const CLSID *,const void *);
API(ImageSelectActiveFrame,void *,const GUID *,UINT);
API(DisposeImage,void *);
API(GetImagePixelFormat,void *,int *);
API(BitmapGetPixel,void *,int,int,DWORD *);
API(BitmapSetPixel,void *,int,int,DWORD);
API(BitmapLockBits,void *,const void *,UINT,int,Bits *);
API(BitmapUnlockBits,void *,Bits *);
API(CloneImage,void *,void **);

enum { RGB48=0x10300c, ARGB=0x26200a, MAX_W=257, H=5, MAX_STRIDE=MAX_W*8+12 };
static IWICImagingFactory *factory;
static int check, cases, errors, wrong, points, changed, low, failures;
static const LARGE_INTEGER zero={0};
static const GUID page={0x7462dc86,0x6180,0x4c7e,{0x8e,0x3f,0xee,0x73,0x33,0xa7,0xa4,0x83}};
static const GUID *const fmt[]={&GUID_WICPixelFormat48bppRGB,&GUID_WICPixelFormat64bppRGBA,
                                &GUID_WICPixelFormat24bppBGR,&GUID_WICPixelFormat32bppBGRA};
#define DROP(p) do { if (p) IUnknown_Release((IUnknown *)(p)); } while (0)
#define TRY(expr) do { HRESULT hr_=(expr); if (hr_) { \
    if (!check || errors<5) printf("line=%d status=%08lx\n",__LINE__,hr_); \
    ++errors; goto end; } } while (0)

/* 分量顺序按 WIC RGB(A)。高低字节故意不同，红蓝相差半个色域。 */
static void sample(WORD *v, int x, int y, int k)
{
    v[0]=(x*257+y*4579+k*3011+0x1256)&65535;
    v[1]=(x*307+y*873+k*3721+0x78ff)&65535;
    v[2]=v[0]^0x80c3;
    v[3]=(k&1) ? (WORD)((x+17*y)*257) : 65535;
}

static DWORD color(const WORD *v)
{
    return (DWORD)(v[3]>>8)<<24 | (DWORD)(v[0]>>8)<<16 | (v[1]&0xff00) | (v[2]>>8);
}

static int seed(IStream *s,int png,int w,int first,int pages)
{
    IWICBitmapEncoder *e=NULL;
    IWICBitmapFrameEncode *f=NULL;
    int x,y,j,ok=0;
    TRY(IWICImagingFactory_CreateEncoder(factory,png ? &GUID_ContainerFormatPng :
            &GUID_ContainerFormatTiff,NULL,&e));
    TRY(IWICBitmapEncoder_Initialize(e,s,WICBitmapEncoderNoCache));
    for (j=0;j<pages;++j) {
        int k=first+j, n=3+(k&1);
        GUID id=*fmt[k&1];
        WORD row[MAX_W*4];
        TRY(IWICBitmapEncoder_CreateNewFrame(e,&f,NULL));
        TRY(IWICBitmapFrameEncode_Initialize(f,NULL));
        TRY(IWICBitmapFrameEncode_SetSize(f,w,H));
        TRY(IWICBitmapFrameEncode_SetPixelFormat(f,&id));
        TRY(!IsEqualGUID(&id,fmt[k&1]));
        for (y=0;y<H;++y) {
            for (x=0;x<w;++x) sample(row+x*n,x,y,k);
            TRY(IWICBitmapFrameEncode_WritePixels(f,1,w*n*2,w*n*2,(BYTE *)row));
        }
        TRY(IWICBitmapFrameEncode_Commit(f));
        DROP(f); f=NULL;
    }
    TRY(IWICBitmapEncoder_Commit(e));
    TRY(IStream_Seek(s,zero,STREAM_SEEK_SET,NULL));
    ok=1;
end:
    DROP(f); DROP(e);
    return ok;
}

static void pixels(void *im,int w,int k)
{
    Bits b={0};
    int x,y,format;
    DWORD p;
    TRY(GdipGetImagePixelFormat(im,&format));
    TRY(GdipBitmapGetPixel(im,0,0,&p));
    if (!check) printf("page=%d w=%d gdip=%x pixel=%08lx\n",k,w,format,p);
    for (y=0;y<H;++y) for (x=0;x<w;++x) {
        WORD v[4];
        sample(v,x,y,k);
        TRY(GdipBitmapGetPixel(im,x,y,&p));
        ++points;
        if (p!=color(v)) ++wrong;
    }
    TRY(GdipBitmapLockBits(im,NULL,1,ARGB,&b));
    for (y=0;y<H;++y) for (x=0;x<w;++x) {
        WORD v[4];
        sample(v,x,y,k);
        memcpy(&p,b.data+b.stride*y+4*x,4);
        ++points;
        if (p!=color(v)) ++wrong;
    }
    TRY(GdipBitmapUnlockBits(im,&b));
end:
    return;
}

/* 另用 WIC 看文件本身，避免写反一次、读反一次互相抵消。 */
static void saved(void *im,int png,int w,int k,int edit)
{
    CLSID cls={0x557cf405,0x1a04,0x11d3,{0x9a,0x73,0,0,0xf8,0x1e,0xf3,0x2e}};
    IWICBitmapDecoder *dec=NULL;
    IWICBitmapFrameDecode *f=NULL;
    IStream *s=NULL;
    GUID id;
    int t,x,y,n;
    UINT width,height;
    if (png) cls.Data1=0x557cf406;
    TRY(CreateStreamOnHGlobal(NULL,TRUE,&s));
    TRY(GdipSaveImageToStream(im,s,&cls,NULL));
    TRY(IStream_Seek(s,zero,STREAM_SEEK_SET,NULL));
    TRY(IWICImagingFactory_CreateDecoderFromStream(factory,s,NULL,WICDecodeMetadataCacheOnLoad,&dec));
    TRY(IWICBitmapDecoder_GetFrame(dec,0,&f));
    TRY(IWICBitmapFrameDecode_GetSize(f,&width,&height));
    TRY(width!=(UINT)w || height!=H);
    TRY(IWICBitmapFrameDecode_GetPixelFormat(f,&id));
    for (t=0;t<4;++t) if (IsEqualGUID(&id,fmt[t])) break;
    if (!check) printf("save=%s type=%d\n",png?"png":"tiff",t);
    TRY(t==4);
    n=3+(t&1);
    for (y=0;y<H;++y) {
        WICRect rc={0,y,w,1};
        BYTE row[MAX_W*8];
        TRY(IWICBitmapFrameDecode_CopyPixels(f,&rc,sizeof(row),sizeof(row),row));
        for (x=0;x<w;++x) {
            WORD v[4],got[4]={0,0,0,65535};
            sample(v,x,y,k);
            if (edit && x==w-1 && y==H-1) {
                v[0]=0xeeee; v[1]=0xcccc; v[2]=0x1111;
            }
            if (t<2) memcpy(got,row+x*n*2,n*2);
            else {
                got[0]=row[x*n+2]*257; got[1]=row[x*n+1]*257; got[2]=row[x*n]*257;
                if (n==4) got[3]=row[x*n+3]*257;
            }
            ++points;
            if (color(got)!=color(v)) ++wrong;
            else if (!(k&1) && (t!=0 || memcmp(got,v,6))) ++low;
            if (!check && !x && !y) printf("first=%04x,%04x,%04x,%04x\n",got[0],got[1],got[2],got[3]);
        }
    }
end:
    DROP(f); DROP(dec); DROP(s);
}

static void read_image(int png,int w,int first,int pages)
{
    IStream *s=NULL;
    void *im=NULL,*copy=NULL;
    int i,j;
    ++cases;
    TRY(CreateStreamOnHGlobal(NULL,TRUE,&s));
    if (!seed(s,png,w,first,pages)) goto end;
    TRY(GdipLoadImageFromStream(s,&im));
    for (i=0;i<2*pages-1;++i) {
        j=i<pages ? i : 2*pages-2-i;
        if (i) TRY(GdipImageSelectActiveFrame(im,&page,j));
        pixels(im,w,first+j);
        if (pages>1 || (first&1)) continue;
        TRY(GdipCloneImage(im,&copy));
        TRY(GdipBitmapSetPixel(copy,w-1,H-1,0xffeecc11));
        saved(copy,!png,w,first,1);
        pixels(im,w,first);
        GdipDisposeImage(copy); copy=NULL;
    }
end:
    if (copy) GdipDisposeImage(copy);
    if (im) GdipDisposeImage(im);
    DROP(s);
}

/* 据 IWICStream::InitializeFromIStreamRegion 限制输出。保存失败后
 * 还要能锁图、另存。锁住原图时的返回值留给真机对照。 */
static void retry(void *im,int png,int w)
{
    CLSID cls={0x557cf405,0x1a04,0x11d3,{0x9a,0x73,0,0,0xf8,0x1e,0xf3,0x2e}};
    ULARGE_INTEGER offset={0},limit={0};
    IStream *s=NULL,*other=NULL;
    IWICStream *part=NULL;
    Bits b={0};
    int full,busy;
    if (png) cls.Data1=0x557cf406;
    limit.QuadPart=w+16;
    TRY(CreateStreamOnHGlobal(NULL,TRUE,&s));
    TRY(IWICImagingFactory_CreateStream(factory,&part));
    TRY(IWICStream_InitializeFromIStreamRegion(part,s,offset,limit));
    full=GdipSaveImageToStream(im,(IStream *)part,&cls,NULL);
    TRY(CreateStreamOnHGlobal(NULL,TRUE,&other));
    TRY(GdipBitmapLockBits(im,NULL,1,RGB48,&b));
    busy=GdipSaveImageToStream(im,other,&cls,NULL);
    TRY(GdipBitmapUnlockBits(im,&b));
    if (!check) printf("png=%d w=%d short=%d locked=%d\n",png,w,full,busy);
    if (!full || !busy) ++errors;
end:
    DROP(other); DROP(part); DROP(s);
}

static void write_image(int png,int w,int reverse)
{
    BYTE raw[MAX_STRIDE*H],before[sizeof(raw)];
    int stride=((6*w+3)&~3)+8, x,y;
    BYTE *start=raw;
    void *im=NULL;
    ++cases;
    memset(raw,0x5a,sizeof(raw));
    if (reverse) { start+=(H-1)*stride; stride=-stride; }
    for (y=0;y<H;++y) for (x=0;x<w;++x) {
        WORD v[4],bgr[3];
        sample(v,x,y,0);
        bgr[0]=v[2]; bgr[1]=v[1]; bgr[2]=v[0];
        memcpy(start+y*stride+x*6,bgr,6);
    }
    memcpy(before,raw,sizeof(raw));
    TRY(GdipCreateBitmapFromScan0(w,H,stride,RGB48,start,&im));
    retry(im,png,w);
    if (memcmp(raw,before,sizeof(raw))) ++changed;
    saved(im,png,w,0,0);
    if (memcmp(raw,before,sizeof(raw))) ++changed;
end:
    if (im) GdipDisposeImage(im);
}

/* TIFF 6.0 的单条带小图。WIC 编码器不写浮点灰度和 64 位 CMYK。
 * 这里对照同一份 WIC 转换，不据此断言色彩配置或舍入与真机相同。 */
static void tag(BYTE *p,WORD key,WORD type,DWORD count,DWORD value)
{
    memcpy(p,&key,2); memcpy(p+2,&type,2);
    memcpy(p+4,&count,4); memcpy(p+8,&value,4);
}

static void special(int w,int gray)
{
    BYTE file[192+MAX_W*8*H]={'I','I',42,0,8,0,0,0,11};
    BYTE *p=file+10;
    int x,y,n=gray?4:8,format;
    DWORD ref[MAX_W*H],got;
    IStream *s=NULL;
    IWICBitmapDecoder *dec=NULL;
    IWICBitmapFrameDecode *f=NULL;
    IWICBitmapSource *src=NULL;
    void *im=NULL;
    GUID id;
    ++cases;
    tag(p,256,4,1,w);
    tag(p+12,257,4,1,H);
    tag(p+24,258,3,gray?1:4,gray?32:152);
    tag(p+36,259,3,1,1);
    tag(p+48,262,3,1,gray?1:5);
    tag(p+60,273,4,1,192);
    tag(p+72,277,3,1,gray?1:4);
    tag(p+84,278,4,1,H);
    tag(p+96,279,4,1,w*H*n);
    tag(p+108,284,3,1,1);
    tag(p+120,339,3,gray?1:4,gray?3:160);
    for (x=0;x<4;++x) { file[152+2*x]=16; file[160+2*x]=1; }
    for (y=0;y<H;++y) for (x=0;x<w;++x) {
        p=file+192+(y*w+x)*n;
        if (gray) {
            float level=((x+64*y)&255)/255.f;
            memcpy(p,&level,4);
        } else {
            WORD v[4];
            sample(v,x,y,1);
            memcpy(p,v,8);
        }
    }
    TRY(CreateStreamOnHGlobal(NULL,TRUE,&s));
    TRY(IStream_Write(s,file,192+w*H*n,NULL));
    TRY(IStream_Seek(s,zero,STREAM_SEEK_SET,NULL));
    TRY(IWICImagingFactory_CreateDecoderFromStream(factory,s,NULL,WICDecodeMetadataCacheOnLoad,&dec));
    TRY(IWICBitmapDecoder_GetFrame(dec,0,&f));
    TRY(IWICBitmapFrameDecode_GetPixelFormat(f,&id));
    TRY(!IsEqualGUID(&id,gray?&GUID_WICPixelFormat32bppGrayFloat:&GUID_WICPixelFormat64bppCMYK));
    TRY(WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA,(IWICBitmapSource *)f,&src));
    TRY(IWICBitmapSource_CopyPixels(src,NULL,w*4,sizeof(ref),(BYTE *)ref));
    DROP(src); src=NULL; DROP(f); f=NULL; DROP(dec); dec=NULL;
    TRY(IStream_Seek(s,zero,STREAM_SEEK_SET,NULL));
    TRY(GdipLoadImageFromStream(s,&im));
    TRY(GdipGetImagePixelFormat(im,&format));
    for (y=0;y<H;++y) for (x=0;x<w;++x) {
        TRY(GdipBitmapGetPixel(im,x,y,&got));
        if (!check && x==0) printf("gray=%d w=%d y=%d fmt=%x wic=%08lx gdip=%08lx\n",
                gray,w,y,format,ref[y*w],got);
        ++points;
        if (ref[y*w+x]!=got) ++wrong;
    }
end:
    if (im) GdipDisposeImage(im);
    DROP(src); DROP(f); DROP(dec); DROP(s);
}

static void summary(const char *name)
{
    printf("%s cases=%d errors=%d points=%d wrong=%d precision=%d changed=%d\n",
           name,cases,errors,points,wrong,low,changed);
    failures+=errors+wrong+low+changed;
    cases=errors=points=wrong=low=changed=0;
}

int main(int argc,char **argv)
{
    struct { UINT version; void *hook; BOOL thread,codecs; } start={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    int png,i,k;
    int widths[]={1,2,3,4,5,7,8,9,16,17,31,32,33,257};
    check=argc>1 && !strcmp(argv[1],"--check");
    int count=check ? (int)(sizeof(widths)/sizeof(widths[0])) : 3;
    if (FAILED(CoInitialize(NULL)) || GdiplusStartup(&token,&start,NULL)) return 2;
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory,NULL,CLSCTX_INPROC_SERVER,
                                &IID_IWICImagingFactory,(void **)&factory))) return 2;
    for (png=0;png<2;++png) {
        for (k=0;k<2;++k) {
            for (i=0;i<count;++i) read_image(png,widths[i],k,1);
            summary(png?(k?"png64":"png48"):(k?"tiff64":"tiff48"));
        }
        for (i=0;i<count;++i) for (k=0;k<2;++k) write_image(png,widths[i],k);
        summary(png?"save-png":"save-tiff");
    }
    for (i=0;i<count;++i) for (k=0;k<2;++k) read_image(0,widths[i],k,4);
    summary("pages");
    for (k=0;k<2;++k) {
        for (i=0;i<count;++i) special(widths[i],k);
        summary(k?"float":"cmyk64");
    }
    DROP(factory);
    GdiplusShutdown(token);
    CoUninitialize();
    return check && failures!=0;
}
