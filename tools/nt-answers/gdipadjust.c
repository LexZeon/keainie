/* SPDX-License-Identifier: MIT
 * 据微软 ImageAttributes::Reset、ClearColorMatrix、SetToIdentity、SetNoOp。
 * 默认卷问真机调色类别和阈值边界。--check 比较单独设置与有默认项时的结果。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lole32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

#define API(name,...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(CreateImageAttributes,void **);
API(CloneImageAttributes,void *,void **);
API(DisposeImageAttributes,void *);
API(ResetImageAttributes,void *,int);
API(SetImageAttributesToIdentity,void *,int);
API(SetImageAttributesColorMatrix,void *,int,BOOL,const void *,const void *,int);
API(SetImageAttributesGamma,void *,int,BOOL,float);
API(SetImageAttributesColorKeys,void *,int,BOOL,DWORD,DWORD);
API(SetImageAttributesRemapTable,void *,int,BOOL,UINT,const DWORD *);
API(SetImageAttributesNoOp,void *,int,BOOL);
API(SetImageAttributesThreshold,void *,int,BOOL,float);
API(GetImageAttributesAdjustedPalette,void *,void *,int);
API(CreateBitmapFromScan0,int,int,int,int,BYTE *,void **);
API(GetImageGraphicsContext,void *,void **);
API(SetInterpolationMode,void *,int);
API(DrawImageRectRectI,void *,void *,int,int,int,int,int,int,int,int,int,void *,void *,void *);
API(DeleteGraphics,void *);
API(DisposeImage,void *);

enum { ADJ_DEFAULT, ADJ_BITMAP, ADJ_BRUSH, ADJ_PEN, ADJ_TEXT, CATEGORIES };
enum { NONE, KEY, MAP, MATRIX, GRAY, GAMMA, EFFECTS };
enum { W=17, H=9, N=W*H, PITCH=W+3, ARGB=0x26200a, PARGB=0xe200b, RGB=0x22009 };
static const DWORD sample[]={0xff204080,0xff808080,0xff7f80ff,0xff000000,
    0xffffffff,0xff336699,0x80804020,0x00123456};
static const DWORD map[]={0xff204080,0xff991133,0xff808080,0xff0022cc};
static const float swap[5][5]={{0,1,0,0,0},{0,0,1,0,0},{1,0,0,0,0},{0,0,0,1,0},{0,0,0,0,1}};
static const float red[5][5]={{0},{0},{0},{0,0,0,1,0},{1,0,0,0,1}};
typedef struct { DWORD flags,count,colors[N],tail; } Palette;
static int errors,guard,total,failed;
static struct { int cases,bad,points,wrong; } stats[4];

static int adjust(void *a,int type,int kind,BOOL on)
{
    switch (kind) {
    case KEY: return GdipSetImageAttributesColorKeys(a,type,on,0xff204080,0xff204080);
    case MAP: return GdipSetImageAttributesRemapTable(a,type,on,on?2:0,on?map:NULL);
    case MATRIX: case GRAY:
        return GdipSetImageAttributesColorMatrix(a,type,on,on?swap:NULL,
                on && kind==GRAY?red:NULL,on && kind==GRAY?2:0);
    case GAMMA: return GdipSetImageAttributesGamma(a,type,on,2.f);
    default: return 0;
    }
}

/* 真机卷同时记录设置和读取的返回值，不把阈值恰好相等或调色顺序当作已知答案。 */
static void show(const char *name,void *a,int type,int status)
{
    Palette p={0,8,{0},0};
    memcpy(p.colors,sample,sizeof(sample));
    int read=GdipGetImageAttributesAdjustedPalette(a,&p,type);
    printf("%s type=%d set=%d read=%d",name,type,status,read);
    if (!read) for (int i=0;i<8;i++) printf(" %08lx",p.colors[i]);
    puts("");
}

static void questions(void)
{
    void *a=NULL;
    if (GdipCreateImageAttributes(&a)) { errors++; return; }
    show("base",a,ADJ_BITMAP,adjust(a,ADJ_DEFAULT,MAP,TRUE));
    show("bitmap",a,ADJ_BITMAP,adjust(a,ADJ_BITMAP,MATRIX,TRUE));
    show("pen",a,ADJ_PEN,0);
    show("clear",a,ADJ_BITMAP,adjust(a,ADJ_BITMAP,MATRIX,FALSE));
    show("reset",a,ADJ_BITMAP,GdipResetImageAttributes(a,ADJ_BITMAP));
    show("identity",a,ADJ_BITMAP,GdipSetImageAttributesToIdentity(a,ADJ_BITMAP));
    show("local",a,ADJ_BITMAP,adjust(a,ADJ_BITMAP,MAP,TRUE));
    show("gray",a,ADJ_BITMAP,adjust(a,ADJ_BITMAP,GRAY,TRUE));
    show("identity2",a,ADJ_BITMAP,GdipSetImageAttributesToIdentity(a,ADJ_BITMAP));
    show("inhibit",a,ADJ_BITMAP,GdipSetImageAttributesNoOp(a,ADJ_DEFAULT,TRUE));
    show("resume",a,ADJ_BITMAP,GdipSetImageAttributesNoOp(a,ADJ_DEFAULT,FALSE));
    show("clear-first",a,ADJ_TEXT,adjust(a,ADJ_TEXT,GAMMA,FALSE));
    show("invalid",a,ADJ_BRUSH,GdipSetImageAttributesToIdentity(a,CATEGORIES));
    GdipDisposeImageAttributes(a);

    for (int k=NONE;k<EFFECTS;k++) for (int reverse=0;reverse<2;reverse++) {
        if (GdipCreateImageAttributes(&a)) { errors++; return; }
        printf("kind=%d reverse=%d\n",k,reverse);
        if (reverse) show("before",a,ADJ_BITMAP,adjust(a,ADJ_BITMAP,k,TRUE));
        show("half",a,ADJ_BITMAP,GdipSetImageAttributesThreshold(a,ADJ_BITMAP,TRUE,.5f));
        if (!reverse) show("after",a,ADJ_BITMAP,adjust(a,ADJ_BITMAP,k,TRUE));
        show("equal",a,ADJ_BITMAP,GdipSetImageAttributesThreshold(a,ADJ_BITMAP,TRUE,128.f/255));
        show("zero",a,ADJ_BITMAP,GdipSetImageAttributesThreshold(a,ADJ_BITMAP,TRUE,0));
        show("one",a,ADJ_BITMAP,GdipSetImageAttributesThreshold(a,ADJ_BITMAP,TRUE,1));
        GdipDisposeImageAttributes(a);
    }
}

static DWORD source(int i)
{
    if (i<8) return sample[i];
    if (!(i%5)) return sample[i%8];
    return 0xff000000 | (i%3 ? i*0x13579u & 0xffffff : i*0x10101u);
}

/* 选区外留一圈保护色，来源也有行尾。预乘图在写进 Scan0 前先按透明度降色。 */
static int render(void *a,int mode,DWORD *result)
{
    static const int formats[]={0,ARGB,PARGB,RGB};
    DWORD in[H][PITCH],copy[H][PITCH],out[H+2][PITCH];
    void *src=NULL,*dst=NULL,*g=NULL;
    memset(in,0xba,sizeof(in));
    memset(out,0x5a,sizeof(out));
    for (int i=0;i<N;i++) {
        DWORD c=source(i),alpha=c>>24;
        if (formats[mode]==PARGB) {
            DWORD v=c&0xff000000;
            for (int j=0;j<24;j+=8) v|=((((c>>j)&255)*alpha+127)/255)<<j;
            c=v;
        }
        in[i/W][i%W]=c;
    }
    memcpy(copy,in,sizeof(in));
    int err=GdipCreateBitmapFromScan0(W,H,PITCH*4,formats[mode],(BYTE *)in,&src) ||
        GdipCreateBitmapFromScan0(PITCH,H+2,PITCH*4,ARGB,(BYTE *)out,&dst) ||
        GdipGetImageGraphicsContext(dst,&g) || GdipSetInterpolationMode(g,5) ||
        GdipDrawImageRectRectI(g,src,1,1,W,H,0,0,W,H,2,a,NULL,NULL);
    if (g) GdipDeleteGraphics(g);
    if (dst) GdipDisposeImage(dst);
    if (src) GdipDisposeImage(src);
    guard+=memcmp(copy,in,sizeof(in))!=0;
    for (int y=0;y<H+2;y++) for (int x=0;x<PITCH;x++) {
        if (!y || y>H || !x || x>W) guard+=out[y][x]!=0x5a5a5a5a;
        else result[(y-1)*W+x-1]=out[y][x];
    }
    return err;
}

static int read_colors(void *a,int type,int mode,DWORD *result)
{
    if (mode) return render(a,mode,result);
    Palette p={0,N,{0},0x12345678};
    for (int i=0;i<N;i++) p.colors[i]=source(i);
    if (GdipGetImageAttributesAdjustedPalette(a,&p,type)) return 1;
    guard+=p.count!=N || p.tail!=0x12345678;
    memcpy(result,p.colors,sizeof(p.colors));
    return 0;
}

static DWORD refs[EFFECTS][4][N];

static int references(void)
{
    /* 分别只设一项，另验透明色、映射、换通道及灰色矩阵确实生效。 */
    for (int k=NONE;k<EFFECTS;k++) {
        void *a=NULL;
        if (GdipCreateImageAttributes(&a)) return 1;
        int bad=adjust(a,ADJ_BITMAP,k,TRUE);
        for (int mode=0;!bad && mode<4;mode++) {
            bad=read_colors(a,ADJ_BITMAP,mode,refs[k][mode]);
            if (k && !memcmp(refs[k][mode],refs[NONE][mode],sizeof(refs[k][mode]))) bad=1;
        }
        GdipDisposeImageAttributes(a);
        if (bad) return 1;
    }
    return refs[NONE][0][0]!=sample[0] || refs[KEY][0][0]>>24 ||
        refs[MAP][0][0]!=map[1] || refs[MATRIX][0][0]!=0xff802040 ||
        refs[GRAY][0][1]!=0xffff0000 || refs[MATRIX][1][0]!=0xff802040;
}

static void verify(void *a,int type,int expected,int status)
{
    DWORD got[N];
    for (int m=0;m<(type==ADJ_BITMAP?4:1);m++) {
        int wrong=0,err=status || read_colors(a,type,m,got);
        if (!err) {
            for (int i=0;i<N;i++) wrong+=got[i]!=refs[expected][m][i];
            stats[m].points+=N;
        }
        stats[m].wrong+=wrong;
        stats[m].cases++;
        stats[m].bad+=err || wrong;
        total++;
        failed+=err || wrong;
        errors+=err;
    }
}

/* 同一对象上变更默认项，再清除局部设置。原件复位并释放后再用副本。 */
static void exercise(int type,int def,int own,int reverse)
{
    void *a=NULL,*clone=NULL;
    int other=type==ADJ_TEXT?ADJ_BITMAP:type+1;
    if (GdipCreateImageAttributes(&a)) { errors++; return; }
    if (reverse) verify(a,type,own,adjust(a,type,own,TRUE));
    verify(a,type,reverse?own:def,adjust(a,ADJ_DEFAULT,def,TRUE));
    if (!reverse) verify(a,type,own,adjust(a,type,own,TRUE));
    verify(a,other,def,0);
    verify(a,type,NONE,GdipSetImageAttributesNoOp(a,type,TRUE));
    verify(a,type,own,GdipSetImageAttributesNoOp(a,type,FALSE));
    if (GdipCloneImageAttributes(a,&clone)) { errors++; goto done; }
    verify(a,type,NONE,adjust(a,type,own,FALSE));
    verify(a,other,def,0);
    verify(a,type,def,GdipResetImageAttributes(a,type));
    verify(a,type,NONE,GdipSetImageAttributesToIdentity(a,type));
    verify(a,type,def,GdipResetImageAttributes(a,type));
    GdipDisposeImageAttributes(a);
    a=clone;
    verify(a,type,own,0);
    verify(a,type,own,GdipResetImageAttributes(a,ADJ_DEFAULT));
    verify(a,type,own,adjust(a,ADJ_DEFAULT,MAP,TRUE));
    if (own==MATRIX || own==GRAY)
        verify(a,type,NONE,GdipSetImageAttributesToIdentity(a,type));
    else
        verify(a,type,NONE,adjust(a,type,own,FALSE));
    verify(a,type,MAP,GdipResetImageAttributes(a,type));
    verify(a,type,NONE,GdipResetImageAttributes(a,ADJ_DEFAULT));
    verify(a,type,GRAY,adjust(a,ADJ_DEFAULT,GRAY,TRUE));
    verify(a,type,NONE,GdipSetImageAttributesToIdentity(a,ADJ_DEFAULT));
    /* 单位矩阵不清掉同类别的颜色映射。 */
    verify(a,type,MAP,adjust(a,type,MAP,TRUE));
    verify(a,type,MAP,GdipSetImageAttributesToIdentity(a,type));
done:
    GdipDisposeImageAttributes(a);
}

/* 默认和本类同时有多项。逐个清空本类，再复制空设置，核对副本一直到 Reset。 */
static void layered(int type)
{
    void *a=NULL,*clone=NULL;
    int other=type==ADJ_TEXT?ADJ_BITMAP:type+1;
    if (GdipCreateImageAttributes(&a)) { errors++; return; }
    if (adjust(a,ADJ_DEFAULT,GAMMA,TRUE) || adjust(a,ADJ_DEFAULT,KEY,TRUE))
        { errors++; goto done; }
    verify(a,type,MAP,adjust(a,type,MAP,TRUE));
    verify(a,type,MAP,GdipSetImageAttributesNoOp(a,ADJ_DEFAULT,TRUE));
    verify(a,other,NONE,0);
    verify(a,type,MAP,GdipSetImageAttributesNoOp(a,ADJ_DEFAULT,FALSE));
    if (adjust(a,type,GRAY,TRUE)) { errors++; goto done; }
    verify(a,type,GRAY,adjust(a,type,MAP,FALSE));
    verify(a,type,NONE,adjust(a,type,GRAY,FALSE));
    if (GdipCloneImageAttributes(a,&clone)) { errors++; goto done; }
    verify(a,type,NONE,adjust(a,ADJ_DEFAULT,GAMMA,FALSE));
    verify(a,type,KEY,GdipResetImageAttributes(a,type));
    GdipDisposeImageAttributes(a);
    a=clone;
    verify(a,type,NONE,0);
    verify(a,type,NONE,adjust(a,ADJ_DEFAULT,KEY,FALSE));
    verify(a,other,GAMMA,0);
    verify(a,type,GAMMA,GdipResetImageAttributes(a,type));
    verify(a,type,NONE,GdipSetImageAttributesNoOp(a,type,TRUE));
    verify(a,type,GAMMA,GdipSetImageAttributesNoOp(a,type,FALSE));
done:
    GdipDisposeImageAttributes(a);
}

int main(int argc,char **argv)
{
    struct { UINT version; void *hook; BOOL thread,codecs; } start={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    if (argc>2 || (argc==2 && strcmp(argv[1],"--check"))) return 2;
    if (FAILED(CoInitialize(NULL)) || GdiplusStartup(&token,&start,NULL)) return 2;
    if (argc==1) questions();
    else if (references()) { puts("reference failed"); errors++; }
    else {
        for (int type=ADJ_BITMAP;type<=ADJ_TEXT;type++) {
            layered(type);
            for (int def=KEY;def<EFFECTS;def++)
                for (int own=KEY;own<EFFECTS;own++)
                    for (int rev=0;rev<2;rev++) exercise(type,def,own,rev);
        }
        for (int m=0;m<4;m++)
            printf("mode=%d cases=%d failed=%d points=%d wrong=%d\n",m,
                stats[m].cases,stats[m].bad,stats[m].points,stats[m].wrong);
        printf("total cases=%d failed=%d errors=%d guard=%d\n",total,failed,errors,guard);
    }
    GdiplusShutdown(token);
    CoUninitialize();
    return errors || failed || guard;
}
