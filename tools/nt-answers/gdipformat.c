/* SPDX-License-Identifier: MIT
 * 据微软 Bitmap::ConvertFormat、Pixel Format Constants、BitmapData 和 ColorPalette。
 * 默认问真机，--check 验底座。--edges 另问锁图、选色和舍入。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lole32 */
#define COBJMACROS
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { UINT w,h; INT stride,format; BYTE *data; ULONG_PTR flags; } Bits;
typedef struct { UINT flags,count; DWORD colors[256]; } Palette;
typedef int (WINAPI *Convert)(void *,int,int,int,Palette *,float);
static Convert convert;
#define API(name,...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *, const void *, void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(DisposeImage,void *);
API(GetImagePixelFormat,void *,int *);
API(GetImageFlags,void *,UINT *);
API(GetImagePalette,void *,Palette *,int);
API(SetImagePalette,void *,const Palette *);
API(BitmapSetResolution,void *,float,float);
API(GetImageHorizontalResolution,void *,float *);
API(GetImageVerticalResolution,void *,float *);
API(BitmapLockBits,void *,const void *,UINT,int,Bits *);
API(BitmapUnlockBits,void *,Bits *);
API(BitmapGetPixel,void *,int,int,DWORD *);
API(BitmapSetPixel,void *,int,int,DWORD);
API(CloneImage,void *,void **);
API(SaveImageToStream,void *,IStream *,const CLSID *,const void *);
API(LoadImageFromStream,IStream *,void **);

enum { MONO=0x30101, FOUR=0x30402, EIGHT=0x30803, RGB555=0x21005, RGB565=0x21006,
       BGR=0x21808, RGB=0x22009, ARGB=0x26200a, PARGB=0xe200b };
static const int formats[]={MONO,FOUR,EIGHT,RGB555,RGB565,BGR,RGB,ARGB,PARGB};
static int check,cases,failed,unsupported,points,changed;
#define LENGTH(a) ((int)(sizeof(a)/sizeof((a)[0])))

/* 预乘的样本只用能整除的通道，避免用舍入误差判对错。 */
static DWORD color(int n)
{
    static const DWORD colors[]={0x8000ff00,0xffff0000,0xff0000ff,0x00000000,
        0x0100ffff,0x7fff00ff,0xfeffff00,0xffffffff,0xff3973c6,0xff212e63};
    return colors[n%LENGTH(colors)];
}

static DWORD premul(DWORD c)
{
    DWORD a=c>>24, out=c&0xff000000;
    for (int i=0;i<24;i+=8) out|=((((c>>i)&255)*a+127)/255)<<i;
    return out;
}

static WORD packed(DWORD c,int fmt)
{
    DWORD r=c>>19&31,b=c>>3&31;
    return (WORD)((fmt==RGB555 ? r*1024+(c>>11&31)*32 : r*2048+(c>>10&63)*32)+b);
}

static DWORD put(BYTE *row,int x,int fmt,int n)
{
    DWORD c=color(n),v;
    if (fmt&0x10000) {
        int depth=fmt>>8&255, shift=8-depth-x*depth%8;
        int mask=(1<<depth)-1, i=x*depth/8;
        row[i]=(BYTE)((row[i]&~(mask<<shift))|((n&mask)<<shift));
        return color(n&mask);
    }
    if (fmt==RGB555 || fmt==RGB565) {
        WORD p=packed(c,fmt);
        UINT r,g,b=p&31;
        memcpy(row+2*x,&p,2);
        r=p>>(fmt==RGB555?10:11);
        g=p>>5&(fmt==RGB555?31:63);
        g=fmt==RGB555?g*8+g/4:g*4+g/16;
        return 0xff000000u|((r*8+r/4)<<16)|(g<<8)|(b*8+b/4);
    }
    v=fmt==PARGB?premul(c):c;
    if (fmt==BGR) memcpy(row+3*x,&v,3);
    else memcpy(row+4*x,&v,4);
    return fmt==RGB || fmt==BGR ? c|0xff000000 : c;
}

static int same(const BYTE *row,int x,int fmt,DWORD c)
{
    DWORD v=fmt==PARGB?premul(c):c;
    if (fmt==RGB555 || fmt==RGB565) {
        WORD w=packed(c,fmt);
        return !memcmp(row+2*x,&w,2);
    }
    return !memcmp(row+x*(fmt==BGR?3:4),&v,fmt==BGR || fmt==RGB?3:4);
}

static void one(int src,int dst,int w,int rev,int dither)
{
    enum { H=7, MAXW=37 };
    BYTE buf[H*160], saved[sizeof(buf)];
    DWORD want[H][MAXW];
    Palette pal={1,0,{0}},after={0};
    Bits lock={0};
    void *image=NULL;
    int x,y,fmt=0,rc=-1,bad=0,pitch=((w*(src>>8&255)+31)/32+2)*4;
    BYTE *top=buf+(rev?(H-1)*pitch:0);
    int stride=rev?-pitch:pitch;
    UINT flags=0;
    float dx=0,dy=0;
    memset(buf,0xad,sizeof(buf));
    for (y=0;y<H;++y)
        for (x=0;x<w;++x) want[y][x]=put(top+y*stride,x,src,23*y+7*x);
    memcpy(saved,buf,sizeof(buf));
    ++cases;
    if (GdipCreateBitmapFromScan0(w,H,stride,src,top,&image)) goto end;
    if (src&0x10000) {
        pal.count=1u<<(src>>8&255);
        for (UINT i=0;i<pal.count;++i) pal.colors[i]=color(i);
        if (GdipSetImagePalette(image,&pal)) goto end;
    }
    if (GdipBitmapSetResolution(image,120,144)) goto end;
    rc=convert(image,dst,dither,0,NULL,0);
    if (rc==6) ++unsupported;
    if (GdipGetImagePixelFormat(image,&fmt) || GdipGetImageFlags(image,&flags) ||
        GdipGetImageHorizontalResolution(image,&dx) || GdipGetImageVerticalResolution(image,&dy) ||
        GdipGetImagePalette(image,&after,sizeof(after))) ++bad;
    if (rc || fmt!=dst || dx!=120 || dy!=144 || after.count ||
        !!(flags&2)!=(dst==ARGB || dst==PARGB)) ++bad;
    if (!rc && fmt==dst) {
        if (GdipBitmapLockBits(image,NULL,1,dst,&lock)) ++bad;
        else {
            if (lock.w!=(UINT)w || lock.h!=H || lock.format!=dst || !lock.data) ++bad;
            else for (y=0;y<H;++y)
                for (x=0;x<w;++x) {
                    ++points;
                    if (!same(lock.data+y*lock.stride,x,dst,want[y][x])) ++bad;
                }
            if (GdipBitmapUnlockBits(image,&lock)) ++bad;
        }
        if (src!=dst && GdipBitmapSetPixel(image,0,0,0xff3561ab)) ++bad;
    }
end:
    if (image && GdipDisposeImage(image)) ++bad;
    if (memcmp(buf,saved,sizeof(buf))) { ++changed; ++bad; }
    if (!check || ((bad || rc) && failed<3))
        printf("src=%x dst=%x w=%d rev=%d d=%d rc=%d fmt=%x flags=%x colors=%u dpi=%.0f,%.0f bad=%d\n",
               src,dst,w,rev,dither,rc,fmt,flags,after.count,dx,dy,bad);
    if (bad || rc) ++failed;
}

/* 借出的扫描线既可能是原行，也可能是解锁时才写回的临时行。 */
static int busy(int mode,int fmt)
{
    void *im=NULL;
    Bits data={0};
    int rc=-1,after=0,unlock=-1,retry=-1;
    DWORD c=0;
    if (GdipCreateBitmapFromScan0(3,2,0,ARGB,NULL,&im)) return 1;
    if (!GdipBitmapSetPixel(im,0,0,0xffabcdef) && !GdipBitmapLockBits(im,NULL,mode,fmt,&data)) {
        if (mode&2) memcpy(data.data,"\xef\xcd\xab",3);
        rc=convert(im,RGB,0,0,NULL,0);
        GdipGetImagePixelFormat(im,&after);
        unlock=GdipBitmapUnlockBits(im,&data);
        retry=convert(im,RGB,0,0,NULL,0);
        GdipBitmapGetPixel(im,0,0,&c);
    }
    GdipDisposeImage(im);
    if (!check) printf("lock=%d/%x rc=%d after=%x unlock=%d retry=%d pixel=%08lx\n",
                       mode,fmt,rc,after,unlock,retry,c);
    return rc<=0 || after!=ARGB || unlock || retry || c!=0xffabcdef;
}

/* 同一张图先换格式，再复制、换回、写 PNG、读回。 */
static int roundtrip(void)
{
    const CLSID png={0x557cf406,0x1a04,0x11d3,{0x9a,0x73,0,0,0xf8,0x1e,0xf3,0x2e}};
    LARGE_INTEGER zero={0};
    IStream *s=NULL;
    void *im=NULL,*copy=NULL,*loaded=NULL;
    int bad=1;
    DWORD c;
    if (GdipCreateBitmapFromScan0(17,11,0,ARGB,NULL,&im)) goto end;
    for (int y=0;y<11;++y) for (int x=0;x<17;++x)
        if (GdipBitmapSetPixel(im,x,y,color(x+y))) goto end;
    if (convert(im,PARGB,0,0,NULL,0) || GdipCloneImage(im,&copy) ||
        convert(copy,ARGB,0,0,NULL,0) || convert(im,BGR,0,0,NULL,0) ||
        FAILED(CreateStreamOnHGlobal(NULL,TRUE,&s)) || GdipSaveImageToStream(copy,s,&png,NULL) ||
        FAILED(IStream_Seek(s,zero,STREAM_SEEK_SET,NULL)) || GdipLoadImageFromStream(s,&loaded) ||
        convert(loaded,PARGB,0,0,NULL,0) || convert(loaded,ARGB,0,0,NULL,0)) goto end;
    for (int y=0;y<11;++y) for (int x=0;x<17;++x) {
        if (GdipBitmapGetPixel(loaded,x,y,&c) || c!=color(x+y)) goto end;
        if (GdipBitmapGetPixel(im,x,y,&c) || c!=(color(x+y)|0xff000000)) goto end;
    }
    bad=0;
end:
    if (loaded) GdipDisposeImage(loaded);
    if (copy) GdipDisposeImage(copy);
    if (im) GdipDisposeImage(im);
    if (s) IStream_Release(s);
    return bad;
}

/* 真机 wic2.c 的 BGR555、BGRA5551、PBGRA 转 BGRA 只取一行。
 * 在 GDI+ 上把两种 555 的位型走完，预乘图走全部合法的通道与透明度组合。
 * 分开计数整除与非整除，后一种只报差异，请真机定舍入。 */
static int sweep(int src,int dst,int permanent)
{
    static DWORD raw[65536];
    Bits data={0};
    void *im=NULL;
    BYTE *bytes=(BYTE *)raw;
    int rc=0,exact=0,wrong=0,rounded=0,other=0;
    for (UINT i=0;i<65536;++i) {
        if (src==PARGB) {
            UINT a=i>>8,c=i&255;
            if (c>a) c=0;
            raw[i]=(a<<24)|(c<<16)|((a-c)<<8)|a;
        } else {
            WORD v=(WORD)i;
            memcpy(bytes+2*i,&v,2);
        }
    }
    rc=GdipCreateBitmapFromScan0(256,256,src==PARGB?1024:512,src,bytes,&im);
    if (!rc && permanent) rc=convert(im,dst,0,0,NULL,0);
    if (!rc) rc=GdipBitmapLockBits(im,NULL,1,dst,&data);
    if (!rc) {
        for (UINT i=0;i<65536;++i) {
            DWORD c,v,mask=dst==RGB?0xffffff:0xffffffff;
            int fraction=0;
            BYTE *p=data.data+(int)(i>>8)*data.stride+(i&255)*4;
            memcpy(&v,p,4);
            if (src==PARGB) {
                UINT a=i>>8,r=i&255;
                if (!a || r>a) continue;
                fraction=(r*255%a)!=0;
                c=(a<<24)|((r*255/a)<<16)|(((a-r)*255/a)<<8)|255;
            } else {
                UINT r=i>>10&31,g=i>>5&31,b=i&31;
                c=(src==RGB555 || (i&32768)?0xff000000u:0) |
                    ((r*8+r/4)<<16)|((g*8+g/4)<<8)|(b*8+b/4);
            }
            if (fraction) { ++rounded; other+=!!((c^v)&mask); }
            else { ++exact; wrong+=!!((c^v)&mask); }
        }
        rc=GdipBitmapUnlockBits(im,&data);
    }
    if (im) GdipDisposeImage(im);
    printf("sweep src=%x dst=%x convert=%d rc=%d exact=%d wrong=%d fractional=%d diff_floor=%d\n",
           src,dst,permanent,rc,exact,wrong,rounded,other);
    return rc || wrong;
}

/* 只在底座跑。行距太短或目标仍未实现时，检查失败后图和外部缓冲区不变。 */
static int rollback(void)
{
    int bad=0;
    for (int i=0;i<4;++i) {
        void *im=NULL;
        DWORD buf[]={0xff123456,0xff345678,0xff56789a,0xffabcdef},saved[4],pixel=0;
        int stride=i==0?4:i==1?-4:8,fmt=0;
        DWORD *top=buf+(stride<0?2:0);
        memcpy(saved,buf,sizeof(buf));
        if (GdipCreateBitmapFromScan0(2,2,stride,ARGB,(BYTE *)top,&im)) return 1;
        if (!convert(im,i==2?MONO:BGR,i==3?9:0,0,NULL,0) ||
            GdipGetImagePixelFormat(im,&fmt) || fmt!=ARGB ||
            GdipBitmapGetPixel(im,0,0,&pixel) || pixel!=*top) ++bad;
        if (i>=2 && convert(im,PARGB,0,0,NULL,0)) ++bad;
        if (GdipDisposeImage(im) || memcmp(buf,saved,sizeof(buf))) ++bad;
    }
    printf("rollback cases=4 bad=%d\n",bad);
    return bad;
}

static void edges(void)
{
    static const int dest[]={MONO,FOUR,EIGHT,0x61007,BGR,ARGB};
    static const int dithers[]={0,1,2,9};
    for (int t=0;t<LENGTH(dest);++t) for (int d=0;d<LENGTH(dithers);++d) {
        Palette pal={1,2,{0,0xffffffff}},got={0};
        void *im=NULL;
        DWORD pixels[]={0,0x7ffefefe,0x80fefefe,0xff888888,0xffffffff};
        int fmt=0,rc=GdipCreateBitmapFromScan0(5,1,20,ARGB,(BYTE *)pixels,&im);
        if (!rc) rc=convert(im,dest[t],dithers[d],0,&pal,50);
        if (im) {
            GdipGetImagePixelFormat(im,&fmt);
            GdipGetImagePalette(im,&got,sizeof(got));
        }
        printf("edge dst=%x d=%d rc=%d fmt=%x colors=%u",dest[t],dithers[d],rc,fmt,got.count);
        for (int x=0;im && x<5;++x) {
            DWORD c=0;
            int st=GdipBitmapGetPixel(im,x,0,&c);
            printf(" %d/%08lx",st,c);
        }
        puts("");
        if (im) GdipDisposeImage(im);
    }
}

int main(int argc,char **argv)
{
    struct { UINT version; void *hook; BOOL thread,codecs; } start={1,NULL,FALSE,FALSE};
    static const int widths[]={1,2,3,7,8,9,16,17,37};
    ULONG_PTR token;
    int locks=0,stream,sweeps=0,errors=0;
    check=argc>1 && !strcmp(argv[1],"--check");
    if (FAILED(CoInitialize(NULL)) || GdiplusStartup(&token,&start,NULL)) return 2;
    convert=(Convert)(void *)GetProcAddress(GetModuleHandleW(L"gdiplus.dll"),"GdipBitmapConvertFormat");
    if (!convert) {
        puts("missing GdipBitmapConvertFormat");
        GdiplusShutdown(token);
        CoUninitialize();
        return 2;
    }
    if (argc>1 && !strcmp(argv[1],"--edges")) {
        edges();
        GdiplusShutdown(token);
        CoUninitialize();
        return 0;
    }
    for (int k=0;k<2;++k) {
        sweeps+=sweep(RGB555,ARGB,k);
        sweeps+=sweep(0x61007,ARGB,k);
        sweeps+=sweep(PARGB,ARGB,k);
        sweeps+=sweep(PARGB,RGB,k);
    }
    for (int s=0;s<LENGTH(formats);++s) for (int t=3;t<LENGTH(formats);++t)
        for (int w=0;w<LENGTH(widths);++w) for (int rev=0;rev<2;++rev)
            for (int d=0;d<2;++d) one(formats[s],formats[t],widths[w],rev,d);
    for (int mode=1;mode<=3;++mode) {
        locks+=busy(mode,ARGB);
        locks+=busy(mode,BGR);
    }
    stream=roundtrip();
    if (check) errors=rollback();
    printf("cases=%d unsupported=%d points=%d changed=%d failed=%d locks_bad=%d png_bad=%d sweep_bad=%d\n",
           cases,unsupported,points,changed,failed,locks,stream,sweeps);
    GdiplusShutdown(token);
    CoUninitialize();
    return check && (failed || locks || stream || sweeps || errors);
}
