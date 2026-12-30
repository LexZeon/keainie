/* SPDX-License-Identifier: MIT
 * 据微软 Bitmap::ApplyEffect 两个重载、Graphics::DrawImage、ColorLUTParams 和 ColorMatrix。
 * 默认问真机，--check 核对整值变换，--edges 另问边界。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lole32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef struct { UINT w,h; INT stride,format; BYTE *data; ULONG_PTR flags; } Bits;
typedef struct { float x,y,w,h; } Area;
typedef int (WINAPI *Create)(GUID,void **);
typedef int (WINAPI *Set)(void *,void *,UINT);
typedef int (WINAPI *Delete)(void *);
typedef int (WINAPI *Apply)(void *,void *,RECT *,BOOL,void **,INT *);
typedef int (WINAPI *Copy)(void **,INT,void *,RECT *,RECT *,void **,BOOL,void **,INT *);
typedef int (WINAPI *Draw)(void *,void *,Area *,void *,void *,void *,int);
static Create create;
static Set set;
static Delete destroy;
static Apply apply;
static Copy copy;
static Draw draw;

#define API(name,...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(DisposeImage,void *);
API(SetImagePalette,void *,const void *);
API(GetImageWidth,void *,UINT *);
API(GetImageHeight,void *,UINT *);
API(GetImagePixelFormat,void *,int *);
API(BitmapLockBits,void *,const void *,UINT,int,Bits *);
API(BitmapUnlockBits,void *,Bits *);
API(BitmapGetPixel,void *,int,int,DWORD *);
API(GetImageGraphicsContext,void *,void **);
API(DeleteGraphics,void *);
API(CreateMatrix2,float,float,float,float,float,float,void **);
API(DeleteMatrix,void *);
API(CreateImageAttributes,void **);
API(SetImageAttributesRemapTable,void *,int,BOOL,UINT,const DWORD *);
API(DisposeImageAttributes,void *);
API(SetInterpolationMode,void *,int);

enum { BGR=0x21808,RGB=0x22009,ARGB=0x26200a,PARGB=0xe200b,W=257,H=7,MAX_PITCH=W*4+12 };
#define COUNT(a) ((int)(sizeof(a)/sizeof((a)[0])))
static const GUID ids[]={
    {0xa7ce72a9,0x0f7f,0x40d7,{0xb3,0xcc,0xd0,0xc0,0x2d,0x5c,0x32,0x12}},
    {0x718f2615,0x7933,0x40e3,{0xa5,0x11,0x5f,0x68,0xfe,0x14,0xdd,0x74}}
};
static int check,points,source_bad;
static struct { int cases,errors,wrong; } totals[3];

/* 查表四通道各有自己的置换。矩阵把红绿蓝轮换，并将蓝色取反。 */
static int configure(void *fx,int kind,int opacity)
{
    BYTE lut[4][256];
    float m[5][5]={{0,1,0,0,0},{0,0,1,0,0},{-1,0,0,0,0},{0,0,0,1,0},{1,0,0,0,1}};
    if (kind) return set(fx,m,sizeof(m));
    for (int i=0;i<256;++i) {
        lut[0][i]=(BYTE)(255-i);
        lut[1][i]=(BYTE)(i^0x5a);
        lut[2][i]=(BYTE)(3*i+11);
        lut[3][i]=(BYTE)(opacity ? 255-i : i);
    }
    return set(fx,lut,sizeof(lut));
}

static DWORD change(DWORD c,int kind,int opacity)
{
    DWORD b=c&255,g=c>>8&255,r=c>>16&255,a=c>>24;
    if (kind) return a<<24 | (255-b)<<16 | r<<8 | g;
    return (opacity ? 255-a : a)<<24 | ((3*r+11)&255)<<16 | (g^0x5a)<<8 | (255-b);
}

static DWORD sample(int x,int y,int alpha)
{
    DWORD i=(x+31*y)&255;
    return (alpha ? (i+83)&255 : 255)<<24 | i<<16 | ((i*5+13)&255)<<8 | (i^0x68);
}

/* 直接读整幅原始内存，检查负行距、行尾、选区外和新图不改来源。 */
static int bitmap(void *fx,int kind,int fmt,int reverse,int fresh,int which,int repeat)
{
    RECT areas[]={{0,0,W,H},{1,2,W-3,H-1},{W-1,H-1,W,H},{-2,1,5,H+6},{3,-1,W+7,4}};
    RECT roi=areas[which],used={-1,-1,-1,-1};
    int l=max(roi.left,0),t=max(roi.top,0),r=min(roi.right,W),b=min(roi.bottom,H);
    int step=fmt==BGR ? 3 : 4,pitch=((step*W+3)&~3)+12,stride=reverse ? -pitch : pitch;
    BYTE data[MAX_PITCH*H+16],expected[sizeof(data)];
    int start=8+(reverse ? pitch*(H-1) : 0),opacity=fmt==ARGB;
    void *src=NULL,*out=NULL;
    int status,bad=0;
    UINT width=0,height=0;
    memset(data,0xa5,sizeof(data));
    for (int y=0;y<H;++y) for (int x=0;x<W;++x) {
        DWORD c=sample(x,y,opacity);
        memcpy(data+start+y*stride+x*step,&c,step);
    }
    memcpy(expected,data,sizeof(data));
    if (configure(fx,kind,opacity) ||
        GdipCreateBitmapFromScan0(W,H,stride,fmt,data+start,&src)) return 1;
    ++totals[fresh].cases;
    if (fresh)
        status=copy(&src,1,fx,which ? &roi : NULL,repeat ? NULL : &used,&out,0,NULL,NULL);
    else {
        status=apply(src,fx,which ? &roi : NULL,0,NULL,NULL);
        if (!status && repeat) status=apply(src,fx,which ? &roi : NULL,0,NULL,NULL);
    }
    if (status) ++totals[fresh].errors;
    else if (fresh && (!out || out==src || GdipGetImageWidth(out,&width) || GdipGetImageHeight(out,&height)
            || width!=(UINT)(r-l) || height!=(UINT)(b-t)
            || (!repeat && (used.left!=l || used.top!=t || used.right!=r || used.bottom!=b)))) bad=1;
    else for (int y=t;y<b;++y) for (int x=l;x<r;++x) {
        DWORD want=change(sample(x,y,opacity),kind,opacity),got=0;
        ++points;
        if (fresh) {
            if (GdipBitmapGetPixel(out,x-l,y-t,&got) || got!=want) ++bad;
        } else {
            if (repeat) want=change(want,kind,opacity);
            memcpy(expected+start+y*stride+x*step,&want,step);
        }
    }
    if (out && out!=src) GdipDisposeImage(out);
    GdipDisposeImage(src);
    if (memcmp(expected,data,sizeof(data))) {
        ++bad;
        if (status || fresh) ++source_bad;
    }
    if (bad) ++totals[fresh].wrong;
    if (!check && !reverse && !repeat)
        printf("bitmap %d %x %d %d status=%d used=%ld,%ld,%ld,%ld size=%u,%u bad=%d\n",
               kind,fmt,fresh,which,status,used.left,used.top,used.right,used.bottom,width,height,bad);
    return 0;
}

/* 据 Graphics::DrawImage，效果在绘制前生效。对照图先逐点改色，再走普通绘制。
 * 颜色重映射特意挑改色后的值，验证两个操作的先后。 */
static int rendering(void *fx,int kind,int fmt,int transform,int mapped,int crop)
{
    enum { X=19,Y=9,DX=41,DY=22 };
    DWORD src[X*Y],before[X*Y],ref[X*Y],pixels[2][DX*DY],remap[2];
    void *matrix=NULL,*attr=NULL;
    Area area={2,1,15,7};
    int bad=0,status=0;
    for (int i=0;i<X*Y;++i) {
        DWORD c=sample(i%X,i/X,fmt==ARGB);
        if (fmt==PARGB && i%2) c=0x8100ff00;
        ref[i]=change(c,kind,fmt==ARGB);
        src[i]=c==0x8100ff00 ? 0x81008100 : c;
    }
    memcpy(before,src,sizeof(src));
    memset(pixels,0xff,sizeof(pixels));
    remap[0]=ref[3*X+4];
    remap[1]=0xffac01a7;
    if (configure(fx,kind,fmt==ARGB)) return 1;
    if (transform && GdipCreateMatrix2(transform==2 ? 2 : 1,0,0,transform==2 ? 2 : 1,
                                      transform==1 ? -4 : 1,2,&matrix)) return 1;
    if (mapped && (GdipCreateImageAttributes(&attr) ||
                   GdipSetImageAttributesRemapTable(attr,1,TRUE,1,remap))) bad=1;
    for (int i=0;i<2 && !bad;++i) {
        void *image=NULL,*target=NULL,*g=NULL;
        if (GdipCreateBitmapFromScan0(X,Y,X*4,i ? ARGB : fmt,(BYTE *)(i ? ref : src),&image) ||
            GdipCreateBitmapFromScan0(DX,DY,DX*4,ARGB,(BYTE *)pixels[i],&target) ||
            GdipGetImageGraphicsContext(target,&g) || GdipSetInterpolationMode(g,5)) bad=1;
        else {
            int rc=draw(g,image,crop ? &area : NULL,matrix,i ? NULL : fx,attr,2);
            if (i && rc) bad=1;
            if (!i) status=rc;
        }
        if (g) GdipDeleteGraphics(g);
        if (target) GdipDisposeImage(target);
        if (image) GdipDisposeImage(image);
    }
    if (attr) GdipDisposeImageAttributes(attr);
    if (matrix) GdipDeleteMatrix(matrix);
    if (bad) return 1;
    ++totals[2].cases;
    if (status) ++totals[2].errors;
    int changed=0;
    for (int i=0;i<DX*DY;++i) {
        if (pixels[1][i]!=0xffffffff) ++changed;
        if (pixels[0][i]!=pixels[1][i]) ++bad;
    }
    if (!changed) return 1;
    if (memcmp(src,before,sizeof(src))) { ++bad; ++source_bad; }
    if (bad) ++totals[2].wrong;
    if (!check) printf("draw %d %x %d %d %d status=%d diff=%d\n",kind,fmt,transform,mapped,crop,status,bad);
    return 0;
}

/* 每种合法的预乘色通道值都走一次。只改红色时，蓝和绿不能因为来回换算变暗。 */
static int preserve(void *fx,int kind)
{
    static BYTE pixels[256][256][4];
    BYTE lut[4][256];
    float m[5][5]={{0},{0,1},{0,0,1},{0,0,0,1},{0,0,0,0,1}};
    void *src=NULL;
    int bad=0;
    for (int a=0;a<256;++a) {
        lut[0][a]=lut[1][a]=lut[3][a]=(BYTE)a;
        lut[2][a]=0;
        for (int v=0;v<256;++v) {
            BYTE *p=pixels[a][v];
            p[0]=(BYTE)min(a,v);
            p[1]=(BYTE)(a-p[0]);
            p[2]=p[3]=(BYTE)a;
        }
    }
    if ((kind ? set(fx,m,sizeof(m)) : set(fx,lut,sizeof(lut))) ||
        GdipCreateBitmapFromScan0(256,256,1024,PARGB,(BYTE *)pixels,&src)) return 1;
    int rc=apply(src,fx,NULL,0,NULL,NULL);
    GdipDisposeImage(src);
    for (int a=0;a<256;++a) for (int v=0;v<=a;++v) {
        BYTE *p=pixels[a][v];
        if (p[0]!=v || p[1]!=a-v || p[2] || p[3]!=a) ++bad;
    }
    printf("preserve %d cases=32896 status=%d bad=%d\n",kind,rc,bad);
    return rc || bad;
}

/* 1、4、8 位图从非整字节边界起读，输出颜色来自来源调色板。 */
static int indexed(void *fx,int kind)
{
    struct { UINT flags,n; DWORD entries[256]; } pal={0};
    int fmts[]={0x30101,0x30402,0x30803},bad=0;
    RECT roi={3,1,16,4};
    if (configure(fx,kind,0)) return 1;
    for (int i=0;i<3;++i) {
        BYTE data[4][20],before[4][20];
        int depth=fmts[i]>>8&255;
        void *src=NULL,*out=NULL;
        pal.n=1u<<depth;
        for (UINT j=0;j<pal.n;++j) pal.entries[j]=sample(j,0,0);
        for (int y=0;y<4;++y) for (int x=0;x<20;++x) data[y][x]=(BYTE)(0xb5+13*x+79*y);
        memcpy(before,data,sizeof(data));
        if (GdipCreateBitmapFromScan0(17,4,20,fmts[i],(BYTE *)data,&src)) return 1;
        if (GdipSetImagePalette(src,&pal) || copy(&src,1,fx,&roi,NULL,&out,0,NULL,NULL) ||
            !out || src==out) ++bad;
        else for (int y=1;y<4;++y) for (int x=3;x<16;++x) {
            int pos=x*depth;
            UINT n=(before[y][pos/8]>>(8-depth-pos%8))&(pal.n-1);
            DWORD c=0;
            if (GdipBitmapGetPixel(out,x-3,y-1,&c) || c!=change(pal.entries[n],kind,0)) ++bad;
        }
        if (out && src!=out) GdipDisposeImage(out);
        GdipDisposeImage(src);
        if (memcmp(data,before,sizeof(data))) ++bad;
    }
    printf("indexed %d points=117 bad=%d\n",kind,bad);
    return bad;
}

/* 文档没有给默认参数和小数舍入规则，单独打印。 */
static int rounding(void *fx,int kind)
{
    DWORD input[]={0xff010305,0xff7f81fd,0xfffffefd,0x80412111};
    DWORD pixels[4];
    float m[5][5]={{0.5f},{0,0.3f},{0,0,0.75f},{0,0,0,1},{0,0,0,0,1}};
    void *src=NULL;
    for (int pass=0;pass<2;++pass) {
        memcpy(pixels,input,sizeof(pixels));
        if (pass && (kind ? set(fx,m,sizeof(m)) : configure(fx,kind,1))) return 1;
        if (GdipCreateBitmapFromScan0(4,1,16,ARGB,(BYTE *)pixels,&src)) return 1;
        int rc=apply(src,fx,NULL,0,NULL,NULL);
        printf("parameters %d %d rc=%d %08lx %08lx %08lx %08lx\n",kind,pass,rc,
               pixels[0],pixels[1],pixels[2],pixels[3]);
        GdipDisposeImage(src);
    }
    return 0;
}

/* 底座的保护条件。失败不得改原图，失败后同一个对象仍能使用。 */
static int rollback(void *fx,int kind)
{
    DWORD data[]={0xff102030,0xff345678},before[2];
    void *src=NULL,*out=NULL;
    RECT empty={3,0,4,1},all={LONG_MIN,LONG_MIN,LONG_MAX,LONG_MAX},used={0};
    int bad=0;
    memcpy(before,data,sizeof(data));
    if (GdipCreateBitmapFromScan0(2,1,8,ARGB,(BYTE *)data,&src)) return 1;
    if (!apply(src,fx,NULL,0,NULL,NULL) || memcmp(before,data,sizeof(data))) ++bad;
    if (configure(fx,kind,0)) { GdipDisposeImage(src); return 1; }
    if (!apply(src,fx,&empty,0,NULL,NULL) || memcmp(before,data,sizeof(data))) ++bad;
    if (!copy(&src,0,fx,NULL,NULL,&out,0,NULL,NULL) || out || memcmp(before,data,sizeof(data))) ++bad;
    if (out && out!=src) GdipDisposeImage(out);
    out=NULL;
    if (copy(&src,1,fx,&all,&used,&out,0,NULL,NULL) || !out || out==src ||
        used.left || used.top || used.right!=2 || used.bottom!=1 || memcmp(before,data,sizeof(data))) ++bad;
    if (out && out!=src) GdipDisposeImage(out);
    if (apply(src,fx,&all,0,NULL,NULL) || data[0]!=change(before[0],kind,0) ||
        data[1]!=change(before[1],kind,0)) ++bad;
    GdipDisposeImage(src);
    printf("rollback %d cases=5 bad=%d\n",kind,bad);
    return bad;
}

static int edges(void *fx,int kind)
{
    RECT regions[]={{0,0,0,1},{0,0,1,1},{-3,-2,-1,0},{2,0,1,1},{-1,0,1,2},{0,0,2,2}};
    int formats[]={BGR,RGB,ARGB,PARGB,0x30803,0x21006};
    for (int i=0;i<COUNT(formats);++i) for (int n=0;n<COUNT(regions);++n) {
        DWORD pixels[4]={0x80402010,0xffabcdef,0x01010101,0xff000000},c=0;
        void *src=NULL,*out=NULL;
        RECT used={-1,-1,-1,-1};
        int fmt=0;
        if (configure(fx,kind,1) ||
            GdipCreateBitmapFromScan0(2,2,8,formats[i],(BYTE *)pixels,&src)) return 1;
        int a=copy(&src,1,fx,&regions[n],&used,&out,0,NULL,NULL);
        if (out && out!=src) {
            GdipGetImagePixelFormat(out,&fmt);
            GdipBitmapGetPixel(out,0,0,&c);
            GdipDisposeImage(out);
        }
        int b=apply(src,fx,&regions[n],0,NULL,NULL);
        printf("edges %d %x %d copy=%d %x %08lx apply=%d %08lx\n",
            kind,formats[i],n,a,fmt,c,b,pixels[0]);
        GdipDisposeImage(src);
    }
    return 0;
}

static int locked(void *fx,int kind)
{
    DWORD data[]={0xff102030,0xff345678},before[2];
    void *src=NULL,*out=NULL;
    Bits bits={0};
    memcpy(before,data,sizeof(data));
    if (configure(fx,kind,0) || GdipCreateBitmapFromScan0(2,1,8,ARGB,(BYTE *)data,&src)) return 1;
    if (GdipBitmapLockBits(src,NULL,1,ARGB,&bits)) { GdipDisposeImage(src); return 1; }
    int a=apply(src,fx,NULL,0,NULL,NULL),b=copy(&src,1,fx,NULL,NULL,&out,0,NULL,NULL);
    if (out && out!=src) GdipDisposeImage(out);
    int bad=!a || !b || memcmp(before,data,sizeof(data));
    int u=GdipBitmapUnlockBits(src,&bits),c=apply(src,fx,NULL,0,NULL,NULL);
    GdipDisposeImage(src);
    printf("locked %d apply=%d copy=%d unlock=%d retry=%d\n",kind,a,b,u,c);
    return bad || u || c || data[0]!=change(before[0],kind,0) || data[1]!=change(before[1],kind,0);
}

static int run(int extra)
{
    int formats[]={BGR,RGB,ARGB,PARGB};
    int failures=0;
    for (int k=0;k<2;++k) {
        void *fx=NULL;
        if (create(ids[k],&fx) || !fx) return 2;
        if (extra) {
            failures+=rounding(fx,k);
            failures+=edges(fx,k);
        } else {
            if (check) failures+=rollback(fx,k);
            for (int i=0;i<COUNT(formats);++i) {
                for (int rev=0;rev<2;++rev) for (int new_image=0;new_image<2;++new_image)
                    for (int n=0;n<5;++n) for (int twice=0;twice<2;++twice)
                        failures+=bitmap(fx,k,formats[i],rev,new_image,n,twice);
                if (i) for (int t=0;t<3;++t) for (int m=0;m<2;++m) for (int crop=0;crop<2;++crop)
                    failures+=rendering(fx,k,formats[i],t,m,crop);
            }
            failures+=locked(fx,k);
            failures+=preserve(fx,k);
            failures+=indexed(fx,k);
        }
        destroy(fx);
    }
    if (!extra) {
        for (int i=0;i<3;++i) {
            printf("%s cases=%d errors=%d wrong=%d\n",i==0 ? "apply" : i==1 ? "copy" : "draw",
                   totals[i].cases,totals[i].errors,totals[i].wrong);
            if (totals[i].wrong || totals[i].errors) ++failures;
        }
        printf("points=%d source_bad=%d failures=%d\n",points,source_bad,failures);
    }
    return (check || extra) && failures;
}

int main(int argc,char **argv)
{
    struct { UINT version; void *hook; BOOL thread,codecs; } start={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    check=argc>1 && !strcmp(argv[1],"--check");
    if (FAILED(CoInitialize(NULL)) || GdiplusStartup(&token,&start,NULL)) return 2;
    HMODULE mod=GetModuleHandleW(L"gdiplus.dll");
    create=(Create)(void *)GetProcAddress(mod,"GdipCreateEffect");
    set=(Set)(void *)GetProcAddress(mod,"GdipSetEffectParameters");
    destroy=(Delete)(void *)GetProcAddress(mod,"GdipDeleteEffect");
    apply=(Apply)(void *)GetProcAddress(mod,"GdipBitmapApplyEffect");
    copy=(Copy)(void *)GetProcAddress(mod,"GdipBitmapCreateApplyEffect");
    draw=(Draw)(void *)GetProcAddress(mod,"GdipDrawImageFX");
    int result=2;
    if (create && set && destroy && apply && copy && draw)
        result=run(argc>1 && !strcmp(argv[1],"--edges"));
    else puts("missing GDI+ 1.1");
    GdiplusShutdown(token);
    CoUninitialize();
    return result;
}
