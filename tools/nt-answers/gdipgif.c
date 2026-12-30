/* SPDX-License-Identifier: MIT
 * 据 GIF89a 第 18、20、21、23 节及附录 F，微软 Image::SelectActiveFrame、
 * Bitmap::GetPixel、LockBits。默认记真机答案，--check 在底座逐点对照。
 * gcc -std=c11 -O1 -static gdipgif.c -lgdiplus -lole32 -o gdipgif.exe */
#define COBJMACROS
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { UINT w,h; INT stride,format; BYTE *data; ULONG_PTR flags; } Bits;
#define API(name, ...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(LoadImageFromStream,IStream *,void **);
API(DisposeImage,void *);
API(GetImageWidth,void *,UINT *);
API(GetImageHeight,void *,UINT *);
API(GetImagePixelFormat,void *,int *);
API(ImageGetFrameCount,void *,const GUID *,UINT *);
API(ImageSelectActiveFrame,void *,const GUID *,UINT);
API(BitmapGetPixel,void *,int,int,DWORD *);
API(BitmapLockBits,void *,const void *,UINT,int,Bits *);
API(BitmapUnlockBits,void *,Bits *);
static const GUID time_id={0x6aedbd6d,0x3fb5,0x418a,{0x83,0xa6,0x7f,0x45,0x22,0x9d,0xc8,0x72}};
enum { W=7,H=5,N=5,ARGB=0x26200a };
typedef struct { unsigned x,y,w,h,dispose,local,transparent; } Frame;
static const DWORD table[2][4]={
    {0xff182430,0xffab3020,0xff20be51,0xff3465d7},
    {0xff112233,0xfffcbb01,0xffe44abe,0xff33bdda}
};
static int check,images,errors,sizes,frames,points,wrong,failures;
static BYTE bytes[1024*1024];
static unsigned used;

static void put(unsigned n) { bytes[used++]=(BYTE)n; }
static void word(unsigned n) { put(n); put(n>>8); }
static void palette(unsigned local)
{
    for (int i=0;i<4;++i) {
        DWORD c=table[local][i];
        put(c>>16); put(c>>8); put(c);
    }
}
static unsigned index_at(int k,unsigned x,unsigned y)
{
    return (x+2*y+k+1)%4;
}

/* 每个色号前清一次字典，所有码恒为三位。附录 F 的数据子块最长 255 字节。 */
static void data_byte(unsigned v,unsigned *block)
{
    if (used-*block==256) { *block=used; put(0); }
    put(v);
    ++bytes[*block];
}

static IStream *make_gif(const Frame *f,int n,unsigned w,unsigned h)
{
    IStream *s=NULL;
    LARGE_INTEGER zero={0};
    memcpy(bytes,"GIF89a",6); used=6;
    word(w); word(h); put(0xf1); put(3); put(0); palette(0);
    for (int k=0;k<n;++k,++f) {
        if (!f->w || f->w>1024 || !f->h || f->h>768 || used+64+f->w*f->h>sizeof(bytes)) return NULL;
        if (f->dispose || f->transparent) {
            put(0x21); put(0xf9); put(4); put(f->dispose*4+f->transparent);
            word(300+k); put(0); put(0);
        }
        put(0x2c); word(f->x); word(f->y); word(f->w); word(f->h);
        put(f->local ? 0x81 : 0);
        if (f->local) palette(1);
        put(2);
        unsigned block=used; put(0);
        unsigned bits=0,len=0;
        for (unsigned y=0;y<f->h;++y) for (unsigned x=0;x<f->w;++x) {
            bits|=(4+8*index_at(k,x,y))<<len;
            len+=6;
            if (len>=8) { data_byte(bits,&block); bits>>=8; len-=8; }
        }
        bits|=5<<len; len+=3;
        while (len) { data_byte(bits,&block); bits>>=8; len=len>8 ? len-8 : 0; }
        put(0);
    }
    put(0x3b);
    if (FAILED(CreateStreamOnHGlobal(NULL,TRUE,&s))) return NULL;
    if (IStream_Write(s,bytes,used,NULL)!=S_OK || IStream_Seek(s,zero,STREAM_SEEK_SET,NULL)!=S_OK) {
        IStream_Release(s);
        return NULL;
    }
    return s;
}

/* 按时间顺序画，每帧先存旧画面，显示完才按处置方式恢复。
 * 背景用全局表第 3 色。首帧声明透明时另记真机答案。 */
static DWORD expected(const Frame *f,int target,unsigned x,unsigned y)
{
    DWORD bg=f->transparent ? 0 : table[0][3], c=bg;
    for (int k=0;k<=target;++k,++f) {
        if (x-f->x>=f->w || y-f->y>=f->h) continue;
        DWORD old=c;
        unsigned index=index_at(k,x-f->x,y-f->y);
        if (index || !f->transparent) c=table[f->local][index];
        if (k!=target) {
            if (f->dispose==2) c=bg;
            if (f->dispose==3) c=old;
        }
    }
    return c;
}
static void sample(void *im,const Frame *f,int k,unsigned x,unsigned y)
{
    DWORD pixel=0, want=expected(f,k,x,y);
    int rc=GdipBitmapGetPixel(im,x,y,&pixel);
    ++points;
    if (rc || (want!=pixel && ((want|pixel)>>24))) {
        if (check && wrong<2) printf("case=%d frame=%d %u,%u rc=%d got=%08lx want=%08lx\n",
                                    images,k,x,y,rc,pixel,want);
        ++wrong;
    }
    if (!check) printf(" %08lx",pixel);
}
static void run(Frame *f,unsigned w,unsigned h,int probe)
{
    static const int order[]={0,1,2,3,4,0,4,1,3,2,1,0,3,4,2,2,0};
    IStream *s=make_gif(f,N,w,h);
    void *im=NULL;
    UINT width=0,height=0,count=0;
    int rc=s ? GdipLoadImageFromStream(s,&im) : -1;
    ++images;
    if (!check) printf("image=%d load=%d",images,rc);
    if (rc || GdipGetImageWidth(im,&width) || GdipGetImageHeight(im,&height) ||
        GdipImageGetFrameCount(im,&time_id,&count) || count!=N) {
        ++errors;
        goto done;
    }
    if (!check) printf(" size=%ux%u frames=%u\n",width,height,count);
    if (width!=w || height!=h) ++sizes;
    for (unsigned i=0;i<sizeof(order)/sizeof(order[0]);++i) {
        int k=order[i];
        rc=GdipImageSelectActiveFrame(im,&time_id,k);
        ++frames;
        if (!check) printf("frame=%d rc=%d",k,rc);
        if (rc) ++errors;
        else if (w==W && h==H) {
            for (unsigned y=0;y<h;++y)
                for (unsigned x=0;x<w;++x) sample(im,f,k,x,y);
        } else {
            sample(im,f,k,0,0);
            sample(im,f,k,w-1,h-1);
            sample(im,f,k,f[1].x,f[1].y);
        }
        if (!check) puts("");
    }
    if (probe) {
        rc=GdipImageSelectActiveFrame(im,&time_id,N);
        if (!check) printf("past=%d\n",rc);
        if (!rc) ++errors;
        for (unsigned y=0;y<h;++y)
            for (unsigned x=0;x<w;++x) sample(im,f,0,x,y);
        if (!check) puts("");
        Bits bits={0};
        int lock=GdipBitmapLockBits(im,NULL,1,ARGB,&bits);
        if (!lock) {
            DWORD old=0,after=0;
            memcpy(&old,bits.data,4);
            rc=GdipImageSelectActiveFrame(im,&time_id,1);
            /* 只在拒绝换帧后重读借出的地址。 */
            if (rc) memcpy(&after,bits.data,4);
            if (!check) printf("locked=%d held=%08lx,%08lx\n",rc,old,after);
            if (!rc || old!=after) ++errors;
            if (GdipBitmapUnlockBits(im,&bits)) ++errors;
        } else ++errors;
        if (GdipImageSelectActiveFrame(im,&time_id,4)) ++errors;
        sample(im,f,4,w-1,h-1);
        if (!check) puts("");
    }
done:
    if (im) GdipDisposeImage(im);
    if (s) IStream_Release(s);
}
static void report(const char *name)
{
    printf("%s images=%d errors=%d size=%d frames=%d points=%d wrong=%d\n",
           name,images,errors,sizes,frames,points,wrong);
    failures+=errors+sizes+wrong;
    images=errors=sizes=frames=points=wrong=0;
}
/* 在大画布上循环播放小帧。只计选帧，不计解码首帧和逐点核对。 */
static int timing(int full)
{
    Frame f[N]={{0,0,2,2,1,0,0},{1,0,3,3,1,1,1},{1,2,4,3,2,0,1},
                {3,0,4,4,1,1,0},{5,3,2,2,0,0,1}};
    if (full) { f[0].w=1024; f[0].h=768; }
    IStream *s=make_gif(f,N,1024,768);
    void *im=NULL;
    UINT w=0,h=0;
    LARGE_INTEGER freq,a,b;
    if (!s || GdipLoadImageFromStream(s,&im)) return 2;
    GdipGetImageWidth(im,&w); GdipGetImageHeight(im,&h);
    QueryPerformanceFrequency(&freq);
    printf("first=%ux%u canvas=%ux%u us/step",f[0].w,f[0].h,w,h);
    for (int r=0;r<5;++r) {
        LONGLONG ticks=0;
        for (int i=0;i<5;++i) {
            if (GdipImageSelectActiveFrame(im,&time_id,0)) return 2;
            QueryPerformanceCounter(&a);
            for (int j=1;j<N;++j)
                if (GdipImageSelectActiveFrame(im,&time_id,j)) return 2;
            QueryPerformanceCounter(&b);
            ticks+=b.QuadPart-a.QuadPart;
        }
        printf(" %.2f",ticks*1e6/freq.QuadPart/(5*(N-1)));
    }
    puts("");
    GdipDisposeImage(im);
    IStream_Release(s);
    return 0;
}

/* 单帧仍可按原索引色读。改过像素格式的动画借原解码器切帧，
 * 不能把 32 位行写进原先的窄行。只在支持 ConvertFormat 时问。 */
static void formats(Frame *f)
{
    typedef int (WINAPI *Convert)(void *,int,int,int,void *,float);
    Convert convert=(Convert)(void *)GetProcAddress(GetModuleHandleW(L"gdiplus.dll"),"GdipBitmapConvertFormat");
    const int formats[]={0,0x21005,0x21006,0x21808,0x22009,0xe200b};
    for (int i=0;i<6;++i) {
        IStream *s=make_gif(f,i ? N : 1,W,H);
        void *im=NULL;
        int fmt=0,rc=s ? GdipLoadImageFromStream(s,&im) : -1;
        ++images;
        if (!rc && i) rc=convert ? convert(im,formats[i],0,0,NULL,0) : -1;
        if (!check) printf("convert=%x rc=%d",formats[i],rc);
        if (!rc && i) rc=GdipImageSelectActiveFrame(im,&time_id,1);
        if (!rc) rc=GdipGetImagePixelFormat(im,&fmt);
        if (!check) printf(" select=%d fmt=%x",rc,fmt);
        if (rc) ++errors;
        else {
            ++frames;
            for (unsigned y=0;y<H;++y)
                for (unsigned x=0;x<W;++x) sample(im,f,i!=0,x,y);
        }
        if (!check) puts("");
        if (im) GdipDisposeImage(im);
        if (s) IStream_Release(s);
    }
    report("formats");
}

int main(int argc,char **argv)
{
    struct { UINT version; void *hook; BOOL thread,codecs; } start={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    check=argc>1 && !strcmp(argv[1],"--check");
    if (FAILED(CoInitialize(NULL)) || GdiplusStartup(&token,&start,NULL)) return 2;
    if (argc>1 && !strcmp(argv[1],"--time")) {
        int rc=timing(1);
        if (!rc) rc=timing(0);
        GdiplusShutdown(token);
        CoUninitialize();
        return rc;
    }
    Frame f[N]={{0,0,W,H,1,0,0},{0,0,4,3,2,1,1},{1,2,5,3,3,0,1},
                {3,0,4,4,1,1,0},{5,3,2,2,0,0,1}};
    for (int mode=0;mode<3;++mode) {
        f[0]=(Frame){mode ? 2 : 0,mode ? 1 : 0,mode ? 3 : W,mode ? 2 : H,1,mode!=0,mode==2};
        for (int i=0;i<(check ? 64 : 1);++i) {
            unsigned code=check ? (unsigned)i : 57;
            for (int j=0;j<3;++j) { f[j].dispose=code%4; code/=4; }
            run(f,W,H,0);
        }
        report(mode==0 ? "full" : mode==1 ? "offset" : "transparent");
    }
    f[0]=(Frame){0,0,W,H,1,0,0};
    run(f,W,H,1);
    report("locked");
    if (argc<3 || strcmp(argv[2],"--original")) formats(f);
    for (int i=0;i<2;++i) {
        f[0]=(Frame){0,0,2,2,1,0,0};
        f[1]=(Frame){i ? 0 : 40000,i ? 40000 : 0,2,2,1,1,0};
        run(f,i ? W : 40002,i ? 40002 : H,0);
    }
    report("large");
    GdiplusShutdown(token);
    CoUninitialize();
    return check && failures!=0;
}
