/* SPDX-License-Identifier: MIT
 * 微软 Bitmap::Clone、Image::RotateFlip、RotateFlipType、BitmapData、ColorPalette。
 * 从每个源点正向算落点，分别核索引、调色板和颜色。默认问真机，--check 验底座，
 * --busy 另问锁着图时的行为。--stream 验底座释放流的回调。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lole32 -luuid */
#define COBJMACROS
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { UINT w, h; INT stride, format; BYTE *data; ULONG_PTR flags; } Bits;
typedef struct { UINT flags, count; DWORD colors[256]; } Palette;
#define API(name, ...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *, const void *, void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(CreateBitmapFromScan0, int, int, int, int, BYTE *, void **);
API(LoadImageFromStream, IStream *, void **);
API(DisposeImage, void *);
API(CloneBitmapAreaI, int, int, int, int, int, void *, void **);
API(CloneImage, void *, void **);
API(ImageRotateFlip, void *, int);
API(BitmapLockBits, void *, const void *, UINT, int, Bits *);
API(BitmapUnlockBits, void *, Bits *);
API(BitmapGetPixel, void *, int, int, DWORD *);
API(GetImageWidth, void *, UINT *);
API(GetImageHeight, void *, UINT *);
API(GetImagePixelFormat, void *, int *);
API(GetImagePalette, void *, Palette *, int);
API(SetImagePalette, void *, const Palette *);
API(BitmapSetResolution, void *, float, float);
API(GetImageHorizontalResolution, void *, float *);
API(GetImageVerticalResolution, void *, float *);

enum { MONO = 0x30101, FOUR = 0x30402, ARGB = 0x26200a };
enum { TURN, CLONE, CROP, EXPAND, CHAIN };
static const char *const names[] = {"turn","clone","crop","expand","chain"};
static int cases, failures, unsupported, mismatches, points, verbose;

static unsigned long long sample(const BYTE *row, int x, int bpp)
{
    unsigned long long v = 0;
    if (bpp < 8)
        return (row[x*bpp/8] >> (8-bpp-x*bpp%8)) & ((1<<bpp)-1);
    memcpy(&v, row + x*(bpp/8), bpp/8);
    return v;
}

/* RotateFlipType 的前四项顺时针转，后四项再左右翻。 */
static void project(int x, int y, int w, int h, int turn, int *u, int *v)
{
    switch (turn & 3) {
    case 0: *u = x; *v = y; break;
    case 1: *u = h-1-y; *v = x; break;
    case 2: *u = w-1-x; *v = h-1-y; break;
    default: *u = y; *v = w-1-x; break;
    }
    if (turn & 4) *u = ((turn & 1) ? h : w) - 1 - *u;
}

static void one(int mode, int format, int w, int h, int left, int reverse, int turn)
{
    BYTE raw[4096], saved[4096];
    void *src = NULL, *dst = NULL;
    Bits bits = {0};
    Palette pal = {0}, got = {0};
    int cut = mode >= CROP, top = cut ? 1 : 0, sw = cut ? left+w+1 : w, sh = h+2*top;
    int bpp = format>>8 & 255, stride = ((sw*bpp+31)/32+1)*4;
    int target = mode == EXPAND ? ARGB : format, actual = 0;
    BYTE *first = raw+8+(reverse ? (sh-1)*stride : 0);
    UINT width = 0, height = 0, i;
    int x, y, u, v, status, wrong = 0, color = 0, table = 0, changed, bad;
    float dx = 0, dy = 0;

    ++cases;
    if (stride*sh+16 > (int)sizeof(raw)) { ++failures; return; }
    memset(raw, 0xa5, sizeof(raw));
    if (reverse) stride = -stride;
    for (y=0; y<sh; ++y) for (x=0; x<(sw*bpp+7)/8; ++x)
        first[y*stride+x] = (BYTE)(0xdb+73*x+51*y+11*x*y);
    memcpy(saved, raw, sizeof(raw));
    status = GdipCreateBitmapFromScan0(sw, sh, stride, format, first, &src);
    if (!status && bpp <= 8) {
        pal.count = 1u<<bpp;
        for (i=0; i<pal.count; ++i) pal.colors[i] = 0xff000000u | ((0x341205u + i*0x30407u) & 0xffffffu);
        if (bpp == 4) pal.colors[7] = pal.colors[1];
        status = GdipSetImagePalette(src, &pal);
    }
    if (!status) status = GdipBitmapSetResolution(src, 120, 144);
    if (!status) {
        if (mode == TURN) dst = src;
        else if (mode == CLONE) status = GdipCloneImage(src, &dst);
        else status = GdipCloneBitmapAreaI(left, top, w, h, target, src, &dst);
    }
    if (!status && (mode == TURN || mode == CHAIN)) status = GdipImageRotateFlip(dst, turn);
    if (!status) status = GdipGetImageWidth(dst, &width);
    if (!status) status = GdipGetImageHeight(dst, &height);
    if (!status) status = GdipGetImagePixelFormat(dst, &actual);
    if (!status) {
        GdipGetImageHorizontalResolution(dst, &dx);
        GdipGetImageVerticalResolution(dst, &dy);
        if (target == format && bpp <= 8)
            table = GdipGetImagePalette(dst, &got, sizeof(got)) || pal.count != got.count ||
                    memcmp(pal.colors, got.colors, pal.count*sizeof(DWORD));
        if (width != (UINT)((turn&1) ? h : w) || height != (UINT)((turn&1) ? w : h) ||
            target != actual) wrong = -1;
        else status = GdipBitmapLockBits(dst, NULL, 1, target, &bits);
    }
    if (!status && !wrong) {
        for (y=0; y<h; ++y) for (x=0; x<w; ++x) {
            unsigned long long expected = sample(saved+(first-raw)+(top+y)*stride, left+x, bpp);
            if (mode == EXPAND) expected = pal.colors[expected];
            project(x,y,w,h,turn,&u,&v);
            wrong += expected != sample(bits.data+v*bits.stride, u, target>>8 & 255);
            ++points;
        }
        status = GdipBitmapUnlockBits(dst, &bits);
        if (!status && bpp <= 8) for (y=0; y<h; ++y) for (x=0; x<w; ++x) {
            DWORD pixel = 0;
            unsigned idx = (unsigned)sample(saved+(first-raw)+(top+y)*stride, left+x, bpp);
            project(x,y,w,h,turn,&u,&v);
            color += GdipBitmapGetPixel(dst,u,v,&pixel) || pixel != pal.colors[idx];
        }
    }
    if (dst && dst != src) GdipDisposeImage(dst);
    if (src) GdipDisposeImage(src);
    changed = !!memcmp(raw,saved,sizeof(raw));
    bad = status || wrong || color || table || changed;
    if (verbose || (bad && failures < 3))
        printf("%s bpp=%d %dx%d x=%d stride=%d op=%d status=%d out=%ux%u/%x dpi=%.0f,%.0f raw=%d rgb=%d pal=%d changed=%d\n",
               names[mode],bpp,w,h,left,stride,turn,status,width,height,actual,dx,dy,wrong,color,table,changed);
    failures += bad;
    unsupported += status == 6;
    mismatches += !!(wrong || table || changed || color);
}

static int busy(int check)
{
    int f, mode, failures = 0;
    for (f=0; f<3; ++f) for (mode=1; mode<=3; ++mode) {
        void *bmp = NULL;
        Bits bits = {0};
        UINT w = 0;
        int format = f==0 ? MONO : f==1 ? FOUR : ARGB;
        int lock = GdipCreateBitmapFromScan0(13,5,0,format,NULL,&bmp);
        int turn = -1, unlock = -1, retry = -1;
        if (!lock) lock = GdipBitmapLockBits(bmp,NULL,mode,format,&bits);
        if (!lock) {
            turn = GdipImageRotateFlip(bmp,1);
            GdipGetImageWidth(bmp,&w);
            unlock = GdipBitmapUnlockBits(bmp,&bits);
            retry = GdipImageRotateFlip(bmp,1);
        }
        if (bmp) GdipDisposeImage(bmp);
        printf("busy %x mode=%d lock=%d rotate=%d width=%u unlock=%d retry=%d\n",format,mode,lock,turn,w,unlock,retry);
        failures += lock || !turn || w != 13 || unlock || retry;
    }
    return check && failures;
}

/* 据 IUnknown::Release、Bitmap::FromStream。只在底座验释放解码器的时机：
 * 如果流在旋转中被释放，回调应能锁住已经换好的图。 */
typedef struct {
    IStream iface;
    IStream *mem;
    LONG refs;
    void *image;
    int calls, bad;
} Source;

static ULONG WINAPI add(IStream *s) { return InterlockedIncrement(&((Source *)s)->refs); }
static ULONG WINAPI release(IStream *s)
{
    Source *src = (Source *)s;
    if (src->image) {
        Bits b = {0};
        ++src->calls;
        if (GdipBitmapLockBits(src->image,NULL,1,MONO,&b)) ++src->bad;
        else {
            src->bad += b.w != 2 || b.h != 3 || !sample(b.data,0,1) || sample(b.data,1,1);
            src->bad += !!GdipBitmapUnlockBits(src->image,&b);
        }
    }
    return InterlockedDecrement(&src->refs);
}
static HRESULT WINAPI query(IStream *s, REFIID id, void **out)
{
    *out = NULL;
    if (!IsEqualIID(id,&IID_IUnknown) && !IsEqualIID(id,&IID_IStream) &&
        !IsEqualIID(id,&IID_ISequentialStream)) return E_NOINTERFACE;
    add(s);
    *out = s;
    return S_OK;
}
#define MEM(s) (((Source *)(s))->mem)
static HRESULT WINAPI get(IStream *s, void *p, ULONG n, ULONG *r) { return IStream_Read(MEM(s),p,n,r); }
static HRESULT WINAPI put(IStream *s, const void *p, ULONG n, ULONG *r) { return IStream_Write(MEM(s),p,n,r); }
static HRESULT WINAPI seek(IStream *s, LARGE_INTEGER n, DWORD whence, ULARGE_INTEGER *pos)
{ return IStream_Seek(MEM(s),n,whence,pos); }
static HRESULT WINAPI resize(IStream *s, ULARGE_INTEGER n) { return IStream_SetSize(MEM(s),n); }
static HRESULT WINAPI copy(IStream *s, IStream *d, ULARGE_INTEGER n, ULARGE_INTEGER *r, ULARGE_INTEGER *w)
{ return IStream_CopyTo(MEM(s),d,n,r,w); }
static HRESULT WINAPI commit(IStream *s, DWORD flags) { return IStream_Commit(MEM(s),flags); }
static HRESULT WINAPI revert(IStream *s) { return IStream_Revert(MEM(s)); }
static HRESULT WINAPI lock(IStream *s, ULARGE_INTEGER a, ULARGE_INTEGER b, DWORD f)
{ return IStream_LockRegion(MEM(s),a,b,f); }
static HRESULT WINAPI unlock(IStream *s, ULARGE_INTEGER a, ULARGE_INTEGER b, DWORD f)
{ return IStream_UnlockRegion(MEM(s),a,b,f); }
static HRESULT WINAPI info(IStream *s, STATSTG *st, DWORD flags) { return IStream_Stat(MEM(s),st,flags); }
static HRESULT WINAPI clone(IStream *s, IStream **out) { return IStream_Clone(MEM(s),out); }

static int stream(void)
{
    static IStreamVtbl vt = {query,add,release,get,put,seek,resize,copy,commit,revert,lock,unlock,info,clone};
    /* BITMAPINFOHEADER 正高度，下面一行 101 在文件里排在上面一行 010 之前。 */
    static const BYTE bmp[70] = {
        'B','M',70,0,0,0,0,0,0,0,62,0,0,0,40,0,0,0,3,0,0,0,2,0,0,0,1,0,1,0,
        [34]=8, [46]=2, [58]=255,255,255,0, [62]=0xa0, [66]=0x40
    };
    Source src = {{&vt},NULL,1,NULL,0,0};
    LARGE_INTEGER zero = {0};
    void *image = NULL;
    int status = -1;
    ULONG written;
    if (FAILED(CreateStreamOnHGlobal(NULL,TRUE,&src.mem))) return 2;
    if (IStream_Write(src.mem,bmp,sizeof(bmp),&written)==S_OK && written==sizeof(bmp) &&
        IStream_Seek(src.mem,zero,STREAM_SEEK_SET,NULL)==S_OK)
        status = GdipLoadImageFromStream(&src.iface,&image);
    if (!status) {
        src.image = image;
        status = GdipImageRotateFlip(image,1);
        src.image = NULL;
        GdipDisposeImage(image);
    }
    IStream_Release(src.mem);
    printf("stream status=%d nested=%d bad=%d refs=%ld\n",status,src.calls,src.bad,src.refs);
    return status || !src.calls || src.bad || src.refs != 1;
}

int main(int argc, char **argv)
{
    static const int formats[] = {MONO,FOUR,0x30803,0x21006,0x21808,ARGB,0xe200b,0x10300c,0x34400d};
    static const int sizes[][2] = {{1,1},{1,9},{8,1},{3,5},{7,4},{9,13},{16,8},{17,7},{31,6},{33,11}};
    struct { UINT version; void *hook; BOOL thread, codecs; } start = {1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    unsigned f, s;
    int rev,t,x,m,ret;
    verbose = argc < 2;
    if (GdiplusStartup(&token,&start,NULL)) return 2;
    if (argc > 1 && !strcmp(argv[1],"--busy")) ret = busy(argc > 2);
    else if (argc > 1 && !strcmp(argv[1],"--stream")) ret = stream();
    else {
        for (m=TURN; m<=CHAIN; ++m) {
            int count = cases, failed = failures;
            for (f=0; f<(m==TURN ? sizeof(formats)/sizeof(*formats) : 2); ++f)
                for (s=0; s<sizeof(sizes)/sizeof(*sizes); ++s)
                    for (rev=0; rev<2; ++rev)
                        for (x=0; x<(m>=CROP ? 8 : 1); ++x)
                            for (t=0; t<(m==TURN || m==CHAIN ? 8 : 1); ++t)
                                one(m,formats[f],sizes[s][0],sizes[s][1],x,rev,t);
            printf("%s cases=%d failed=%d\n",names[m],cases-count,failures-failed);
        }
        printf("cases=%d unsupported=%d mismatch=%d points=%d failures=%d\n",cases,unsupported,mismatches,points,failures);
        ret = !verbose && failures;
    }
    GdiplusShutdown(token);
    return ret;
}
