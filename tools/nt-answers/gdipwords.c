/* SPDX-License-Identifier: MIT
 * 据微软 Pixel Format Constants、Bitmap::SetPixel、GetPixel、LockBits 和 Clone。
 * 默认问真机。--check 对 wic2 的真机行和底座已支持的格式，另核低字节和保护区。
 * gcc -std=c11 -O1 -static gdipwords.c -lgdiplus -lwindowscodecs -lole32 -luuid -o gdipwords.exe */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>
#include <string.h>

typedef struct { UINT w,h; INT stride,format; BYTE *data; ULONG_PTR flags; } Bits;
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
int WINAPI GdipCreateBitmapFromScan0(int,int,int,int,BYTE *,void **);
int WINAPI GdipDisposeImage(void *);
int WINAPI GdipBitmapSetPixel(void *,int,int,DWORD);
int WINAPI GdipBitmapGetPixel(void *,int,int,DWORD *);
int WINAPI GdipBitmapLockBits(void *,const void *,UINT,int,Bits *);
int WINAPI GdipBitmapUnlockBits(void *,Bits *);
int WINAPI GdipCloneBitmapAreaI(int,int,int,int,int,void *,void **);
int WINAPI GdipSaveImageToStream(void *,IStream *,const CLSID *,const void *);

enum { A32=0x26200a, P32=0xe200b, R48=0x10300c, A64=0x34400d, P64=0x1c400e };
enum { W=257, H=7, CAP=H*(W*8+16)+16 };
static IWICImagingFactory *factory;
static int check,errors,wrong,guard,points,failed;
#define TRY(call) do { HRESULT hr_=(call); if (hr_) { \
    if (!check || errors<3) printf("line=%d status=%08lx\n",__LINE__,hr_); \
    ++errors; goto done; } } while (0)
#define DROP(x) do { if (x) IUnknown_Release((IUnknown *)(x)); } while (0)

static void compare(const void *got,const void *want,int n)
{
    ++points;
    wrong+=memcmp(got,want,n)!=0;
}

static void report(const char *name)
{
    printf("%s points=%d wrong=%d errors=%d guard=%d\n",name,points,wrong,errors,guard);
    failed+=errors+wrong+guard;
    errors=wrong=guard=points=0;
}

/* wic2/windows-2025.tsv 和 windows-2025-32.tsv 的两行原始结果，
 * 不用反向公式检查正向。第二行输入按 wic2.c 的 seed 填。 */
static void vectors(void)
{
    static const DWORD colors[]={0xff000000,0xffffffff,0xffff0000,0xff00ff00,
                                 0xff0000ff,0xff804020,0x80804020,0};
    static const WORD stored[][4]={{0,0,0,65535},{65535,65535,65535,65535},{0,0,65535,65535},
        {0,65535,0,65535},{65535,0,0,65535},{0x2020,0x4040,0x8080,65535},
        {0x1020,0x2040,0x4080,0x8080},{0,0,0,0}};
    static const DWORD readback[]={0x7ab87129,0x02ffffff,0x8ac08142,0x12ffffff,
                                    0x9ac78e56,0x2207ffff,0xaacc9966,0x3256ffff};
    WORD raw[8][4]={{0}};
    void *im=NULL;
    TRY(GdipCreateBitmapFromScan0(8,1,64,P64,(BYTE *)raw,&im));
    for (int i=0;i<8;++i) {
        DWORD p=0;
        TRY(GdipBitmapSetPixel(im,i,0,colors[i]));
        TRY(GdipBitmapGetPixel(im,i,0,&p));
        if (!check) printf("set=%08lx words=%04x,%04x,%04x,%04x got=%08lx\n",
                           colors[i],raw[i][0],raw[i][1],raw[i][2],raw[i][3],p);
        compare(raw[i],stored[i],8);
        compare(&p,&colors[i],4);
    }
    for (int i=0;i<64;++i) ((BYTE *)raw)[i]=(BYTE)(17*i+3);
    for (int i=0;i<8;++i) {
        DWORD p=0;
        TRY(GdipBitmapGetPixel(im,i,0,&p));
        if (!check) printf("seed=%d got=%08lx\n",i,p);
        compare(&p,&readback[i],4);
    }
done:
    if (im) GdipDisposeImage(im);
}

/* 独立算预乘分量，先扩成两个 16 位数，乘积放进 64 位。
 * 正负行距各走一遍全部 256×256 组合。 */
static void sweep(int dir)
{
    static WORD raw[256][1026];
    void *im=NULL;
    memset(raw,0xbd,sizeof(raw));
    TRY(GdipCreateBitmapFromScan0(256,256,dir*(int)sizeof(raw[0]),P64,
                                  (BYTE *)raw[dir<0?255:0],&im));
    for (UINT a=0;a<256;++a) {
        WORD *row=raw[dir<0?255-a:a];
        for (UINT c=0;c<256;++c) {
            DWORD src=(a<<24)|(c<<16)|((255-c)<<8)|((c*73)%256);
            WORD v[4]={0,0,0,(WORD)(a*257)};
            for (int k=0;k<3;++k) v[k]=((src>>(8*k))&255)*257ull*v[3]/65535;
            TRY(GdipBitmapSetPixel(im,c,a,src));
            compare(row+c*4,v,8);
        }
        guard+=row[1024]!=0xbdbd || row[1025]!=0xbdbd;
    }
done:
    if (im) GdipDisposeImage(im);
}

/* 同色的低字节、同为 0 的高字节都能不同。含不透明白和透明度仅为 1 的点。 */
static void sample(WORD *v,int x,int y,int fmt)
{
    static const WORD alpha[]={0,1,2,255,256,257,32767,32768,65534,65535};
    UINT n=13*x+37*y;
    v[3]=fmt==R48?65535:alpha[n%10];
    v[0]=n*79+0x3210;
    v[1]=n*277+0x4512;
    v[2]=n*559+0x9813;
    if (fmt==P64) {
        v[0]%=v[3]+1;
        v[1]=v[3]/2;
        v[2]=v[3];
    }
}

static int size_of(int fmt)
{
    return ((fmt>>8)&255)/8;
}

static void expect(const BYTE *got,const WORD *src,int from,int to)
{
    WORD v[4];
    BYTE small[4];
    memcpy(v,src,8);
    if (from==P64 && to!=P32 && to!=P64 && v[3])
        for (int k=0;k<3;++k) v[k]=(UINT)v[k]*65535/v[3];
    if (size_of(to)>4) compare(got,v,size_of(to));
    else {
        for (int k=0;k<4;++k) small[k]=v[k]>>8;
        compare(got,small,4);
    }
}

/* 锁原图选区、复制后再锁全图。逐字节验调用者的负行距输出缓冲区。 */
static void region(void *im,int w,int from,int to,int copy)
{
    int rect[]={1,1,w-2,H-2}, pitch=(w-2)*size_of(to);
    BYTE buf[CAP];
    Bits b={0};
    void *part=NULL;
    int st;
    pitch=(pitch+11)&~3;
    memset(buf,0xbd,sizeof(buf));
    if (copy) {
        st=GdipCloneBitmapAreaI(1,1,w-2,H-2,to,im,&part);
        if (!check && st) printf("from=%06x to=%06x clone-status=%d\n",from,to,st);
        TRY(st);
    }
    b.w=w-2; b.h=H-2; b.format=to;
    b.stride=-pitch; b.data=buf+4+(H-3)*pitch;
    st=GdipBitmapLockBits(copy?part:im,copy?NULL:rect,5,to,&b);
    if (!check) printf("from=%06x to=%06x clone=%d lock=%d\n",from,to,copy,st);
    TRY(st);
    if (!check && b.data) {
        printf("row=");
        for (int i=0;i<(w-2)*size_of(to);++i) printf("%02x",b.data[i]);
        puts("");
    }
    if (b.stride!=-pitch || b.data!=buf+4+(H-3)*pitch) ++errors;
    else for (int y=0;y<H-2;++y) {
        BYTE *row=b.data+y*b.stride;
        for (int x=0;x<w-2;++x) {
            WORD v[4];
            sample(v,x+1,y+1,from);
            if (check || from==P64 || (to!=P32 && to!=P64)) expect(row+x*size_of(to),v,from,to);
        }
        for (int i=(w-2)*size_of(to);i<pitch;++i) guard+=row[i]!=0xbd;
    }
    guard+=buf[3]!=0xbd || buf[4+(H-2)*pitch]!=0xbd;
    TRY(GdipBitmapUnlockBits(copy?part:im,&b));
done:
    if (part) GdipDisposeImage(part);
}

/* 微软 Bitmap::UnlockBits 把借出的矩形写回。用 48 位原图借 64 位，
 * 再只改中间一个点的低字节，检查其他点、行尾和选区外。 */
static void edit(int w,int dir)
{
    int rect[]={1,1,w-2,H-2},pitch=(w*6+11)&~3;
    BYTE buf[CAP],want[CAP];
    BYTE *row=buf+4+(dir<0?(H-1)*pitch:0);
    Bits b={0};
    void *im=NULL;
    int x=w/2,y=H/2;
    for (int i=0;i<CAP;++i) buf[i]=(BYTE)(i*17+23);
    memcpy(want,buf,sizeof(buf));
    want[(row-buf)+dir*pitch*y+x*6+2]^=0x5a;
    TRY(GdipCreateBitmapFromScan0(w,H,dir*pitch,R48,row,&im));
    TRY(GdipBitmapLockBits(im,rect,3,A64,&b));
    b.data[(y-1)*b.stride+(x-1)*8+2]^=0x5a;
    TRY(GdipBitmapUnlockBits(im,&b));
    compare(buf,want,sizeof(buf));
done:
    if (im) GdipDisposeImage(im);
}

static void matrix(int w,int dir,int from)
{
    int pitch=(w*size_of(from)+15)&~3;
    int formats[]={A32,P32,R48,A64,P64};
    BYTE raw[CAP],saved[CAP];
    BYTE *top=raw+4+(dir<0?(H-1)*pitch:0);
    void *im=NULL;
    memset(raw,0xbd,sizeof(raw));
    for (int y=0;y<H;++y) for (int x=0;x<w;++x) {
        WORD v[4];
        sample(v,x,y,from);
        memcpy(top+y*dir*pitch+x*size_of(from),v,size_of(from));
    }
    memcpy(saved,raw,sizeof(raw));
    TRY(GdipCreateBitmapFromScan0(w,H,dir*pitch,from,top,&im));
    for (int i=0;i<5;++i) {
        int to=formats[i];
        if (check && from!=P64 && (to==P64 || to==P32)) continue;
        for (int copy=0;copy<2;++copy) region(im,w,from,to,copy);
    }
done:
    if (im) GdipDisposeImage(im);
    guard+=memcmp(raw,saved,sizeof(raw))!=0;
}

/* 通过 WIC 解码文件验色，不从 GDI+ 读回同一张内存图。 */
static void save(int png,int dir)
{
    CLSID cls={0x557cf405,0x1a04,0x11d3,{0x9a,0x73,0,0,0xf8,0x1e,0xf3,0x2e}};
    IWICBitmapDecoder *dec=NULL;
    IWICBitmapFrameDecode *frame=NULL;
    IStream *s=NULL;
    LARGE_INTEGER zero={0};
    WORD raw[H][W*4+2];
    DWORD pixels[H][W],got[H][W];
    void *im=NULL;
    GUID id;
    if (png) cls.Data1++;
    TRY(GdipCreateBitmapFromScan0(W,H,dir*(int)sizeof(raw[0]),P64,(BYTE *)raw[dir<0?H-1:0],&im));
    for (int y=0;y<H;++y) for (int x=0;x<W;++x) {
        /* 透明度至少 128，色阶避开 0 和 1，量化后仍回到同一字节。 */
        pixels[y][x]=((128u+y*19)<<24)|((32u+x%224)<<16)|0x4080;
        TRY(GdipBitmapSetPixel(im,x,y,pixels[y][x]));
    }
    TRY(CreateStreamOnHGlobal(NULL,TRUE,&s));
    TRY(GdipSaveImageToStream(im,s,&cls,NULL));
    TRY(IStream_Seek(s,zero,STREAM_SEEK_SET,NULL));
    TRY(IWICImagingFactory_CreateDecoderFromStream(factory,s,NULL,WICDecodeMetadataCacheOnLoad,&dec));
    TRY(IWICBitmapDecoder_GetFrame(dec,0,&frame));
    TRY(IWICBitmapFrameDecode_GetPixelFormat(frame,&id));
    if (!check) printf("png=%d dir=%d bgra=%d\n",png,dir,!!IsEqualGUID(&id,&GUID_WICPixelFormat32bppBGRA));
    TRY(!IsEqualGUID(&id,&GUID_WICPixelFormat32bppBGRA));
    TRY(IWICBitmapFrameDecode_CopyPixels(frame,NULL,sizeof(got[0]),sizeof(got),(BYTE *)got));
    if (!check) printf("first=%08lx file=%08lx\n",pixels[0][0],got[0][0]);
    for (int y=0;y<H;++y) for (int x=0;x<W;++x) compare(&got[y][x],&pixels[y][x],4);
done:
    DROP(frame); DROP(dec); DROP(s);
    if (im) GdipDisposeImage(im);
}

int main(int argc,char **argv)
{
    struct { UINT version; void *hook; BOOL thread,codecs; } start={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    int widths[]={3,4,5,8,9,17,31,32,33,W};
    int formats[]={P64,A64,R48};
    check=argc>1 && !strcmp(argv[1],"--check");
    if (FAILED(CoInitialize(NULL)) || GdiplusStartup(&token,&start,NULL)) return 2;
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory,NULL,CLSCTX_INPROC_SERVER,
                                &IID_IWICImagingFactory,(void **)&factory))) return 2;
    vectors();
    report("wic2");
    if (check) {
        sweep(1); sweep(-1);
        report("set");
        for (UINT i=0;i<sizeof(widths)/sizeof(widths[0]);++i) {
            edit(widths[i],1); edit(widths[i],-1);
        }
        report("edit");
    }
    for (int f=0;f<3;++f) {
        if (!check) matrix(5,1,formats[f]);
        else for (UINT i=0;i<sizeof(widths)/sizeof(widths[0]);++i) {
            matrix(widths[i],1,formats[f]);
            matrix(widths[i],-1,formats[f]);
        }
        report(f==0?"pargb64":f==1?"argb64":"rgb48");
    }
    for (int png=0;png<2;++png) {
        save(png,1); save(png,-1);
        report(png?"png":"tiff");
    }
    DROP(factory);
    GdiplusShutdown(token);
    CoUninitialize();
    return check && failed;
}
