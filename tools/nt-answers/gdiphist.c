/* SPDX-License-Identifier: MIT
 * 据微软 Bitmap::GetHistogram、HistogramFormat、Pixel Format Constants 和 BitmapData。
 * 默认问真机。--check 另核底座原有的降位、灰度和取整规则，不当成真机答案。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lole32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

int WINAPI GdiplusStartup(ULONG_PTR *, const void *, void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
int WINAPI GdipCreateBitmapFromScan0(int, int, int, int, BYTE *, void **);
int WINAPI GdipDisposeImage(void *);
int WINAPI GdipSetImagePalette(void *, const void *);
int WINAPI GdipBitmapGetPixel(void *, int, int, DWORD *);
int WINAPI GdipBitmapSetPixel(void *, int, int, DWORD);
typedef int (WINAPI *GetSize)(int, UINT *);
typedef int (WINAPI *GetHist)(void *, int, UINT, UINT *, UINT *, UINT *, UINT *);
static GetSize get_size;
static GetHist get_hist;

enum { I1=0x30101, I4=0x30402, I8=0x30803, GREY=0x101004, RGB555=0x21005,
       RGB565=0x21006, A1555=0x61007, BGR=0x21808, RGB=0x22009, ARGB=0x26200a,
       PARGB=0xe200b, RGB48=0x10300c, ARGB64=0x34400d, PARGB64=0x1c400e };
enum { HA, HP, HRGB, HGRAY, HB, HG, HR, HALPHA };
#define COUNT(a) ((int)(sizeof(a)/sizeof((a)[0])))
static const int channels[]={4,4,3,1,1,1,1,1};
struct bins { UINT left, v[256], right; };
static struct bins actual[4];
static UINT expect[8][4][256];
static int cases, errors, wrong, guard, changed;
static struct { UINT flags, count; DWORD entries[256]; } palette;

static int read_hist(void *image, int mode)
{
    int n=channels[mode];
    return get_hist(image,mode,256,actual[0].v,n>1?actual[1].v:NULL,
                    n>2?actual[2].v:NULL,n>3?actual[3].v:NULL);
}

static int verify(void *image, int mode)
{
    UINT size=0;
    int bad=0;
    ++cases;
    memset(actual,0xa5,sizeof(actual));
    if (get_size(mode,&size) || size!=256 || read_hist(image,mode)) {
        ++errors;
        return 1;
    }
    for (int c=0;c<channels[mode];++c) {
        guard+=actual[c].left!=0xa5a5a5a5 || actual[c].right!=0xa5a5a5a5;
        for (int i=0;i<256;++i) bad+=actual[c].v[i]!=expect[mode][c][i];
    }
    wrong+=bad;
    return bad!=0;
}

/* 按造图时的颜色独立累计。预乘原图按原字节入桶，不能先舍去小数再乘回去。 */
static void point(int fmt, UINT a, UINT r, UINT g, UINT b)
{
    int native=fmt==PARGB;
    UINT v[]={a,r,g,b};
    expect[HP][0][a]++;
    for (int c=1;c<4;++c) {
        if (native) expect[HP][c][v[c]]++;
        /* wic2 真机 64bppPBGRA → BGRA 先在原位深反算。这里造图把
         * 两个字节填成一样，分子分母的 257 抵消。 */
        if (fmt==PARGB64 && a) v[c]=(v[c]*65535/a)>>8;
        else if (native && a) v[c]=v[c]*255/a;
        if (!native) expect[HP][c][v[c]*a/255]++;
        expect[HRGB][c-1][v[c]]++;
    }
    for (int c=0;c<4;++c) {
        expect[HA][c][v[c]]++;
        expect[HALPHA-c][0][v[c]]++;
    }
    expect[HGRAY][0][(76*v[1]+150*v[2]+29*v[3])/255]++;
}

static void sample(int fmt, BYTE *row, int x, UINT seed)
{
    UINT a=seed%256, r=(seed*71+11)%256, g=(seed*109+43)%256, b=(seed*53+29)%256;
    int bits=(fmt>>8)&255;
    BYTE *p=row+x*bits/8;
    if (bits<=8) {
        UINT i=seed%palette.count, shift=8-bits-x*bits%8;
        DWORD color=palette.entries[i];
        *p=(*p & ~((palette.count-1)<<shift)) | (i<<shift);
        point(fmt,color>>24,(color>>16)&255,(color>>8)&255,color&255);
        return;
    }
    if (fmt==GREY) {
        p[0]=a; p[1]=r;
        point(fmt,255,r,r,r);
        return;
    }
    if (bits==16) {
        UINT gb=fmt==RGB565?6:5;
        r>>=3; g>>=8-gb; b>>=3;
        WORD packed=(r<<(5+gb))|(g<<5)|b;
        if (fmt==A1555 && a>=128) packed|=0x8000;
        memcpy(p,&packed,2);
        point(fmt,fmt==A1555 && a<128?0:255,r*8+r/4,
              gb==6?g*4+g/16:g*8+g/4,b*8+b/4);
        return;
    }
    if (fmt==BGR || fmt==RGB || fmt==RGB48) a=255;
    if (fmt==PARGB || fmt==PARGB64) { r%=a+1; g%=a+1; b%=a+1; }
    BYTE colors[]={b,g,r,a};
    for (int i=0;i<bits/(bits>32?16:8);++i) {
        if (bits>32) *p++=colors[i];
        *p++=fmt==RGB && i==3?23:colors[i];
    }
    point(fmt,a,r,g,b);
}

static void matrix(void)
{
    const int formats[]={I1,I4,I8,GREY,RGB555,RGB565,A1555,BGR,RGB,ARGB,PARGB,RGB48,ARGB64,PARGB64};
    const int widths[]={1,2,3,7,8,9,15,16,17,255,257};
    enum { H=9, CAP=H*(257*8+16)+16 };
    BYTE buf[CAP], save[CAP];
    for (int f=0;f<COUNT(formats);++f) {
        int fmt=formats[f], bits=(fmt>>8)&255, misses=0;
        if (bits<=8) {
            palette.flags=1; palette.count=1u<<bits;
            for (UINT i=0;i<palette.count;++i) palette.entries[i]=(i%13)*0x35671ba9u+0x81030605u;
        }
        for (int w=0;w<COUNT(widths);++w) for (int dir=-1;dir<=1;dir+=2) {
            int width=widths[w], pitch=((width*bits+31)/32+2)*4;
            BYTE *top=buf+4+(dir<0?(H-1)*pitch:0);
            void *image=NULL;
            memset(buf,0xbd,sizeof(buf));
            memset(expect,0,sizeof(expect));
            for (int y=0;y<H;++y) for (int x=0;x<width;++x)
                sample(fmt,top+y*dir*pitch,x,37*x+y*13+1);
            memcpy(save,buf,sizeof(buf));
            if (GdipCreateBitmapFromScan0(width,H,dir*pitch,fmt,top,&image)) { ++errors; continue; }
            if (bits<=8 && GdipSetImagePalette(image,&palette)) ++errors;
            for (int m=0;m<8;++m) misses+=verify(image,m);
            GdipDisposeImage(image);
            changed+=memcmp(save,buf,sizeof(buf))!=0;
        }
        if (misses) printf("format=%06x failed=%d\n",fmt,misses);
    }
    printf("matrix cases=%d errors=%d bins=%d guard=%d changed=%d\n",cases,errors,wrong,guard,changed);
}

static void sweep(void)
{
    BYTE buf[256*4];
    int failed=0, pixels=0, start=wrong;
    for (int a=0;a<256;++a) {
        void *image=NULL;
        memset(expect,0,sizeof(expect));
        for (int x=0;x<=a;++x) {
            BYTE *p=buf+x*4;
            p[0]=x; p[1]=a-x; p[2]=x/2; p[3]=a;
            point(PARGB,a,p[2],p[1],p[0]);
            ++pixels;
        }
        if (GdipCreateBitmapFromScan0(a+1,1,sizeof(buf),PARGB,buf,&image)) { ++errors; continue; }
        failed+=verify(image,HP);
        GdipDisposeImage(image);
    }
    printf("sweep pixels=%d failed=%d bins=%d\n",pixels,failed,wrong-start);
}

static void probe(void)
{
    const int formats[]={ARGB,PARGB,PARGB64};
    for (int f=0;f<COUNT(formats);++f) {
        BYTE data[]={3,6,9,10, 1,2,3,128, 0,0,0,0, 17,63,127,255};
        BYTE wide[32];
        for (int i=0;i<32;++i) wide[i]=data[i/2];
        void *image=NULL;
        int fmt=formats[f], hi=fmt==PARGB64;
        int st=GdipCreateBitmapFromScan0(4,1,hi?32:16,fmt,hi?wide:data,&image);
        printf("fmt=%06x create=%d\n",fmt,st);
        if (st) continue;
        for (int m=0;m<8;++m) {
            UINT size=0;
            st=get_size(m,&size);
            if (!st && size==256) st=read_hist(image,m);
            printf("mode=%d size=%u status=%d",m,size,st);
            if (!st && size==256) for (int c=0;c<channels[m];++c) {
                printf(" ch%d",c);
                for (int i=0;i<256;++i) if (actual[c].v[i]) printf(" %d=%u",i,actual[c].v[i]);
            }
            puts("");
        }
        GdipDisposeImage(image);
    }
}

static void painted(void)
{
    enum { W=257,H=41,P=W*4+4 };
    BYTE buf[H*P];
    void *image=NULL;
    if (GdipCreateBitmapFromScan0(W,H,P,PARGB,buf,&image)) { ++errors; return; }
    memset(expect,0,sizeof(expect));
    for (int y=0;y<H;++y) for (int x=0;x<W;++x) {
        BYTE *p=buf+y*P+x*4;
        if (GdipBitmapSetPixel(image,x,y,(y*W+x)*0x558933d3u)) {
            ++errors;
            GdipDisposeImage(image);
            return;
        }
        point(PARGB,p[3],p[2],p[1],p[0]);
    }
    printf("painted pixels=%d failed=%d\n",W*H,verify(image,HP));
    GdipDisposeImage(image);
}

/* 据微软 Bitmap::GetHistogram，每种格式只传需要的通道。
 * 另问真机短调色板、补全后重试和重设颜色。错误码只记录。 */
static int edges(void)
{
    BYTE data[]={0,1,2,1};
    void *image=NULL;
    UINT *v[]={actual[0].v,actual[1].v,actual[2].v,actual[3].v};
    int bad=0, attempts=0;
    if (GdipCreateBitmapFromScan0(4,1,4,I8,data,&image)) return 1;
    for (int m=0;m<8;++m) for (int mask=0;mask<16;++mask) {
        int st=get_hist(image,m,256,mask&1?v[0]:NULL,mask&2?v[1]:NULL,
                        mask&4?v[2]:NULL,mask&8?v[3]:NULL);
        ++attempts;
        bad+=(!st)!=(mask==(1<<channels[m])-1);
    }
    printf("channels cases=%d bad=%d\n",attempts,bad);
    palette.flags=0;
    palette.count=2;
    palette.entries[0]=0xff405060;
    palette.entries[1]=0xff302010;
    int set=GdipSetImagePalette(image,&palette);
    DWORD color=0;
    int pixel=GdipBitmapGetPixel(image,2,0,&color);
    int hist=read_hist(image,HA);
    printf("short set=%d pixel=%d hist=%d\n",set,pixel,hist);
    bad+=set || !hist || !pixel;
    palette.count=3;
    for (int i=0;i<2;++i) {
        palette.entries[2]=palette.entries[i];
        set=GdipSetImagePalette(image,&palette);
        pixel=GdipBitmapGetPixel(image,2,0,&color);
        hist=read_hist(image,HA);
        printf("retry=%d set=%d pixel=%d hist=%d red48=%u red64=%u\n",
               i,set,pixel,hist,v[1][48],v[1][64]);
        bad+=set || pixel || color!=palette.entries[i] || hist ||
             v[1][48]!=(UINT)(2+i) || v[1][64]!=(UINT)(2-i);
    }
    GdipDisposeImage(image);
    printf("edges bad=%d\n",bad);
    return bad;
}

static void bench(void)
{
    const int formats[]={PARGB,ARGB,BGR,I8,PARGB};
    const int modes[]={HP,HA,HRGB,HA,HA};
    enum { W=1920,H=1080,N=7 };
    LARGE_INTEGER freq,t,u;
    BYTE *data=malloc(W*H*4);
    if (!data || !QueryPerformanceFrequency(&freq)) { free(data); ++errors; return; }
    for (int i=0;i<W*H;++i) {
        UINT a=i%256;
        data[4*i]=(i/13)%(a+1); data[4*i+1]=(i/7)%(a+1); data[4*i+2]=a/2; data[4*i+3]=a;
    }
    for (int f=0;f<COUNT(formats);++f) {
        void *image=NULL;
        int fmt=formats[f], mode=modes[f], pitch=W*((fmt>>8)&255)/8;
        LONGLONG ticks[N];
        if (GdipCreateBitmapFromScan0(W,H,pitch,fmt,data,&image)) { ++errors; continue; }
        if (read_hist(image,mode)) ++errors;
        for (int i=0;i<N;++i) {
            QueryPerformanceCounter(&t);
            int st=read_hist(image,mode);
            QueryPerformanceCounter(&u);
            if (st) ++errors;
            int j=i;
            LONGLONG d=u.QuadPart-t.QuadPart;
            while (j && ticks[j-1]>d) { ticks[j]=ticks[j-1]; --j; }
            ticks[j]=d;
        }
        UINT sum=0;
        for (int c=0;c<channels[mode];++c) for (int i=0;i<256;++i) sum+=actual[c].v[i]*(i+1);
        printf("fmt=%06x mode=%d ms=%.3f sum=%u\n",fmt,mode,ticks[N/2]*1000.0/freq.QuadPart,sum);
        GdipDisposeImage(image);
    }
    free(data);
}

int main(int argc, char **argv)
{
    struct { UINT version; void *hook; BOOL thread,codecs; } start={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    if (FAILED(CoInitialize(NULL)) || GdiplusStartup(&token,&start,NULL)) return 2;
    HMODULE mod=GetModuleHandleW(L"gdiplus.dll");
    get_size=(GetSize)(void *)GetProcAddress(mod,"GdipBitmapGetHistogramSize");
    get_hist=(GetHist)(void *)GetProcAddress(mod,"GdipBitmapGetHistogram");
    if (!get_size || !get_hist) { puts("missing histogram"); ++errors; }
    else if (argc==1) probe();
    else if (!strcmp(argv[1],"--check")) {
        matrix(); sweep(); painted();
        printf("total cases=%d errors=%d bins=%d guard=%d changed=%d\n",cases,errors,wrong,guard,changed);
    }
    else if (!strcmp(argv[1],"--edges")) errors+=edges();
    else if (!strcmp(argv[1],"--bench")) bench();
    else ++errors;
    GdiplusShutdown(token);
    CoUninitialize();
    return errors || wrong || guard || changed;
}
