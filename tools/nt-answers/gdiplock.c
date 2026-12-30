/* SPDX-License-Identifier: MIT
 * 微软 Bitmap::LockBits、UnlockBits、ImageLockMode、BitmapData、Graphics::DrawImage
 * 和 [MS-WMF] BitmapBitCount。选区第一点放在 Scan0 行首，解锁只更新选区。
 * 默认逐组问真机，--check 自验，--draw 验绘图，--reuse 验连续修改。MinGW-w64 -lgdiplus */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { UINT w, h; INT stride, format; BYTE *data; ULONG_PTR flags; } Bits;
typedef struct { UINT flags, count; DWORD colors[256]; } Palette;
typedef struct { int x, y, w, h; } Area;
#define API(name, ...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *, const void *, void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(CreateBitmapFromScan0, int, int, int, int, BYTE *, void **);
API(DisposeImage, void *);
API(SetImagePalette, void *, const Palette *);
API(BitmapGetPixel, void *, int, int, DWORD *);
API(BitmapLockBits, void *, const Area *, UINT, int, Bits *);
API(BitmapUnlockBits, void *, Bits *);
API(GetImageGraphicsContext, void *, void **);
API(DeleteGraphics, void *);
API(DrawImageRectRectI, void *, void *, int, int, int, int, int, int, int, int, int,
    void *, void *, void *);

enum { MONO = 0x30101, FOUR = 0x30402, EIGHT = 0x30803, RGB = 0x21808, ARGB = 0x26200a };
enum { READ = 1, WRITE = 2, USERBUF = 4, WIDTH = 43, HEIGHT = 6, STEP = 56, PITCH = 184 };
static int cases, failed, errors, reads, writes, outside, guard, verbose;

static unsigned index_at(const BYTE *line, int x, int depth)
{
    int n = 8 / depth;
    return (line[x/n] >> ((n-1-x%n)*depth)) & ((1u<<depth)-1);
}

static DWORD sample(const BYTE *line, int x, int depth)
{
    DWORD pixel = 0;
    if (depth <= 8) return index_at(line,x,depth);
    memcpy(&pixel, line + x*(depth/8), depth/8);
    return pixel | 0xff000000u;
}

static unsigned replacement(int x, int y, int depth)
{
    return (3*x + 5*y + x/3 + 1) % (1u<<depth);
}

/* 像按行处理选区的程序一样，写完整个末字节，连同最后一点右边的零头。 */
static void fill(BYTE *line, int width, int y, int depth, int target, const Palette *pal)
{
    int x;
    memset(line, 0, (width*target+7)/8);
    for (x=0; x<width; ++x) {
        unsigned k = replacement(x,y,depth);
        if (target <= 8)
            line[x*target/8] |= k << (8-target-x*target%8);
        else
            memcpy(line+x*(target/8), &pal->colors[k], target/8);
    }
}

static int draw_part(void *src, Area a, const BYTE *first, int stride, int depth,
                     const Palette *pal, int *wrong)
{
    DWORD image[HEIGHT][WIDTH];
    void *dst = NULL, *g = NULL;
    int x, y, st;
    memset(image, 0x5a, sizeof(image));
    st = GdipCreateBitmapFromScan0(WIDTH,HEIGHT,sizeof(image[0]),ARGB,(BYTE *)image,&dst);
    if (!st) st = GdipGetImageGraphicsContext(dst, &g);
    if (!st) st = GdipDrawImageRectRectI(g,src,1,1,a.w,a.h,a.x,a.y,a.w,a.h,2,NULL,NULL,NULL);
    if (g) GdipDeleteGraphics(g);
    if (dst) GdipDisposeImage(dst);
    if (!st) for (y=0; y<HEIGHT; ++y) for (x=0; x<WIDTH; ++x) {
        DWORD expected = 0x5a5a5a5a;
        if (x>=1 && x<=a.w && y>=1 && y<=a.h)
            expected = pal->colors[index_at(first+(a.y+y-1)*stride, a.x+x-1, depth)];
        *wrong += image[y][x] != expected;
    }
    return st;
}

static void one(int format, Area a, int bottom, int target, int mode, int user, int draw)
{
    BYTE raw[STEP*(HEIGHT+2)], saved[sizeof(raw)], buf[PITCH*HEIGHT];
    BYTE *first = raw + (bottom ? HEIGHT : 1)*STEP;
    BYTE *input = buf + (user<0 ? a.h : 1)*PITCH;
    int stride = bottom ? -STEP : STEP, depth = format>>8 & 255, out = target>>8 & 255;
    int x, y, st, bad, r = 0, w = 0, lost = 0, touched = 0;
    Palette pal = {0};
    Bits bits = {0};
    void *src = NULL;
    unsigned i;

    ++cases;
    memset(buf, 0xcd, sizeof(buf));
    for (i=0; i<sizeof(raw); ++i) raw[i] = (BYTE)(83*i + 31*(i/STEP) + 173);
    memcpy(saved,raw,sizeof(raw));
    pal.count = 1u<<depth;
    for (i=0; i<pal.count; ++i) pal.colors[i] = 0xff000000u | i*0x010101u;
    /* 同格式搬索引，故意让两个索引同色。转色写回只用唯一的颜色。 */
    if (depth==4 && target==format) pal.colors[7] = pal.colors[1];
    st = GdipCreateBitmapFromScan0(WIDTH,HEIGHT,stride,format,first,&src);
    if (!st) st = GdipSetImagePalette(src,&pal);
    if (user) {
        bits.w = a.w;
        bits.h = a.h;
        bits.format = target;
        bits.data = input;
        bits.stride = user*PITCH;
    }
    if (!st && draw) st = draw_part(src,a,first,stride,depth,&pal,&r);
    if (!st && !draw) {
        st = GdipBitmapLockBits(src,&a,mode | (user ? USERBUF : 0),target,&bits);
        if (!st) {
            if (bits.w!=(UINT)a.w || bits.h!=(UINT)a.h || bits.format!=target ||
                !bits.data || (user && (bits.data!=input || bits.stride!=user*PITCH)))
                ++touched;
            else for (y=0; y<a.h; ++y) {
                BYTE *line = bits.data + bits.stride*y;
                if (mode & READ) for (x=0; x<a.w; ++x) {
                    unsigned k = index_at(saved+(first-raw)+(a.y+y)*stride,a.x+x,depth);
                    r += sample(line,x,out) != (out<=8 ? k : pal.colors[k]);
                }
                if (mode & WRITE) fill(line,a.w,y,depth,out,&pal);
            }
            st = GdipBitmapUnlockBits(src,&bits);
        }
    }
    if (src) GdipDisposeImage(src);
    /* 连同前后两行和每行的填充一起查，行尾未用的位单独留给真机。 */
    for (y=-1; y<=HEIGHT; ++y) {
        const BYTE *now = first+y*stride, *old = saved+(now-raw);
        for (x=0; x<STEP*8/depth; ++x) {
            unsigned val = index_at(now,x,depth);
            if (!draw && (mode & WRITE) && y>=a.y && y<a.y+a.h && x>=a.x && x<a.x+a.w)
                w += val != replacement(x-a.x,y-a.y,depth);
            else if (val != index_at(old,x,depth)) {
                if (y<0 || y>=HEIGHT || x*depth/8 >= (WIDTH*depth+7)/8) ++touched;
                else if (x<WIDTH) ++lost;
            }
        }
    }
    if (user) for (i=0; i<sizeof(buf); ++i)
        if ((i<PITCH || i>=(unsigned)(a.h+1)*PITCH || i%PITCH>=(unsigned)(a.w*out+7)/8)
            && buf[i]!=0xcd) ++touched;
    bad = st || r || w || lost || touched;
    if (verbose || (bad && failed<3))
        printf("bpp=%d x=%d y=%d w=%d h=%d pitch=%d out=%d mode=%d user=%d status=%d stride=%d read=%d write=%d outside=%d guard=%d\n",
               depth,a.x,a.y,a.w,a.h,stride,out,mode,user,st,bits.stride,r,w,lost,touched);
    failed += bad;
    errors += !!st;
    reads += !!r;
    writes += !!w;
    outside += !!lost;
    guard += !!touched;
}

/* Bitmap::UnlockBits 提交后用 GetPixel 查整张图，不经 LockBits 读回。
 * 连续改相邻和相交的选区，换用库内存、调用方内存、直接锁和转色锁。 */
static int reuse(int format)
{
    const Area steps[] = {{0,0,43,6},{1,1,7,3},{8,1,8,3},{16,1,1,3},{17,1,2,3},
                          {7,0,26,6},{33,0,10,6},{0,0,1,6},{42,5,1,1},{0,4,43,1}};
    DWORD expected[HEIGHT][WIDTH] = {{0}};
    BYTE buf[HEIGHT*PITCH];
    Palette pal = {0};
    int depth = format>>8 & 255, x, y, total = 0;
    void *src = NULL;
    unsigned i;
    int st = GdipCreateBitmapFromScan0(WIDTH,HEIGHT,0,format,NULL,&src);
    pal.count = 1u<<depth;
    for (i=0; i<pal.count; ++i) pal.colors[i] = 0xff000000u | i*0x010101u;
    if (!st) st = GdipSetImagePalette(src,&pal);
    for (i=0; !st && i<sizeof(steps)/sizeof(*steps); ++i) {
        Area a = steps[i];
        Bits bits = {0};
        int user = i%3==1, target = i%3==2 && i!=2 ? ARGB : format;
        int wrong = 0;
        if (user) {
            bits.w = a.w;
            bits.h = a.h;
            bits.format = target;
            bits.stride = -PITCH;
            bits.data = buf+(a.h-1)*PITCH;
        }
        st = GdipBitmapLockBits(src,&a,WRITE | (user ? USERBUF : 0),target,&bits);
        if (!st) {
            for (y=0; y<a.h; ++y) {
                fill(bits.data+y*bits.stride,a.w,y+i,depth,target>>8 & 255,&pal);
                for (x=0; x<a.w; ++x)
                    expected[a.y+y][a.x+x] = pal.colors[replacement(x,y+i,depth)];
            }
            st = GdipBitmapUnlockBits(src,&bits);
        }
        if (!st) for (y=0; y<HEIGHT; ++y) for (x=0; x<WIDTH; ++x) {
            DWORD pixel = 0;
            wrong += GdipBitmapGetPixel(src,x,y,&pixel) || pixel!=expected[y][x];
        }
        printf("reuse bpp=%d step=%u status=%d stride=%d wrong=%d\n",depth,i,st,bits.stride,wrong);
        total += wrong;
    }
    if (src) GdipDisposeImage(src);
    printf("reuse bpp=%d steps=%u status=%d wrong=%d\n",depth,i,st,total);
    return st || total;
}

int main(int argc, char **argv)
{
    const int formats[] = { MONO, FOUR, EIGHT };
    const int widths[] = { 1,2,3,7,8,9,16,17,31,32,33 };
    struct { UINT version; void *hook; BOOL thread, codecs; } start = {1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    int draw = argc>1 && !strcmp(argv[1],"--draw");
    int f, x, rev, m, u, t;
    unsigned j;
    verbose = argc == 1 || (draw && argc == 2);
    if (GdiplusStartup(&token,&start,NULL)) return 2;
    if (argc>1 && !strcmp(argv[1],"--reuse")) {
        for (f=0; f<3; ++f) failed += reuse(formats[f]);
        GdiplusShutdown(token);
        return argc>2 && failed;
    }
    for (f=0; f<3; ++f) for (t=0; t<(draw ? 1 : 3); ++t) {
        int before = cases, fail = failed, old = outside;
        int target = draw ? ARGB : t==0 ? formats[f] : t==1 ? RGB : ARGB;
        for (x=0; x<=10; ++x) for (j=0; j<sizeof(widths)/sizeof(*widths); ++j)
            for (rev=0; rev<2; ++rev) {
                Area a = {x,1,widths[j],j%2 ? 1 : 4};
                if (draw) one(formats[f],a,rev,target,READ,0,1);
                else for (m=1; m<=3; ++m) for (u=-1; u<=1; ++u)
                    one(formats[f],a,rev,target,m,u,0);
            }
        printf("%s %d->%d cases=%d failed=%d outside=%d\n",draw ? "draw" : "lock",
               formats[f]>>8 & 255,target>>8 & 255,cases-before,failed-fail,outside-old);
    }
    printf("cases=%d errors=%d read=%d write=%d outside=%d guard=%d failed=%d\n",
           cases,errors,reads,writes,outside,guard,failed);
    GdiplusShutdown(token);
    return !verbose && failed;
}
