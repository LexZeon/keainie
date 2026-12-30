/* SPDX-License-Identifier: MIT
 * 据微软 PathGradientBrush::SetInterpolationColors、SetBlend、SetBlendTriangularShape、
 * SetBlendBellShape。默认打印真机题，--check 对照矩形内的距离和画刷读回的混合表。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lole32 */
#include <windows.h>
#include <stdio.h>
#include <math.h>
#include <string.h>

typedef struct { float x,y; } Point;
int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
int WINAPI GdipCreateBitmapFromScan0(int,int,int,int,BYTE *,void **);
int WINAPI GdipGetImageGraphicsContext(void *,void **);
int WINAPI GdipFillRectangleI(void *,void *,int,int,int,int);
int WINAPI GdipSetClipRectI(void *,int,int,int,int,int);
int WINAPI GdipDeleteGraphics(void *);
int WINAPI GdipDisposeImage(void *);
int WINAPI GdipCreatePath2(const Point *,const BYTE *,int,int,void **);
int WINAPI GdipCreatePathGradientFromPath(void *,void **);
int WINAPI GdipDeletePath(void *);
int WINAPI GdipRotatePathGradientTransform(void *,float,int);
int WINAPI GdipCreatePathGradient(const Point *,int,int,void **);
int WINAPI GdipSetPathGradientCenterPoint(void *,const Point *);
int WINAPI GdipSetPathGradientCenterColor(void *,DWORD);
int WINAPI GdipSetPathGradientSurroundColorsWithCount(void *,const DWORD *,int *);
int WINAPI GdipSetPathGradientPresetBlend(void *,const DWORD *,const float *,int);
int WINAPI GdipGetPathGradientPresetBlendCount(void *,int *);
int WINAPI GdipGetPathGradientPresetBlend(void *,DWORD *,float *,int);
int WINAPI GdipSetPathGradientBlend(void *,const float *,const float *,int);
int WINAPI GdipGetPathGradientBlendCount(void *,int *);
int WINAPI GdipGetPathGradientBlend(void *,float *,float *,int);
int WINAPI GdipSetPathGradientLinearBlend(void *,float,float);
int WINAPI GdipSetPathGradientSigmaBlend(void *,float,float);
int WINAPI GdipTranslatePathGradientTransform(void *,float,float,int);
int WINAPI GdipCloneBrush(void *,void **);
int WINAPI GdipDeleteBrush(void *);

enum { W=80, H=80, PITCH=W+5, MAX_STOPS=257, ARGB=0x26200a };
enum { PLAIN, COLORS, FACTORS, TRIANGLE, BELL, ALPHA, MANY, EDGES, BOTH, REVERSE, REPEAT };
static const char *names[]={"plain","colors","factors","triangle","bell","alpha","many","edges","both","reverse","repeat"};
static const DWORD colors[]={0xff0000ff,0xff00ff00,0xffffff00,0xffff0000};
static const DWORD alpha[]={0x2000ff00,0xc000ff00,0x4000ff00,0xff00ff00};
static const float pos[]={0,.25f,.75f,1}, fac[]={.75f,0,1,.25f};
static const Point box[]={{8,8},{72,8},{72,72},{8,72}};
static const DWORD edges[]={0xffff0000,0xffff0000,0xff0000ff,0xff0000ff};
static DWORD canvas[H+2][PITCH];
static int checking,errors,guard,wrong,points,cases,bad,total,failed;
typedef struct {
    int n;
    float position[MAX_STOPS],factor[MAX_STOPS];
    DWORD color[MAX_STOPS];
} Table;

static int setup(void *b,int kind,float focus,Table *t)
{
    int s=0,n=kind==EDGES?4:1;
    DWORD black=0xff000000;
    if ((s=GdipSetPathGradientCenterColor(b,0xffffffff))) return s;
    if ((s=GdipSetPathGradientSurroundColorsWithCount(b,kind==EDGES?edges:&black,&n))) return s;
    if (kind==PLAIN) return 0;
    if (kind==BOTH && (s=GdipSetPathGradientBlend(b,fac,pos,4))) return s;
    if (kind==REVERSE && (s=GdipSetPathGradientPresetBlend(b,colors,pos,4))) return s;
    if (kind==COLORS || kind==ALPHA || kind==BOTH || kind==MANY || kind==REPEAT) {
        float p[MAX_STOPS];
        DWORD c[MAX_STOPS];
        n=kind==MANY?MAX_STOPS:4;
        for (int i=0;i<n;i++) {
            p[i]=kind==MANY?i/256.f:pos[i];
            c[i]=kind==MANY?0xff000000|((i*0x357e29u)&0xffffff):(kind==ALPHA?alpha[i]:colors[i]);
        }
        if (kind==REPEAT) p[2]=p[1];
        s=GdipSetPathGradientPresetBlend(b,c,p,n);
        if (!s) s=GdipGetPathGradientPresetBlendCount(b,&t->n);
        if (!s && t->n!=n) return checking?-1:0;
        if (!s) s=GdipGetPathGradientPresetBlend(b,t->color,t->position,n);
        if (checking && !s && (memcmp(c,t->color,n*sizeof(*c)) || memcmp(p,t->position,n*sizeof(*p)))) return -2;
    } else {
        if (kind==TRIANGLE) s=GdipSetPathGradientLinearBlend(b,focus,.75f);
        else if (kind==BELL) s=GdipSetPathGradientSigmaBlend(b,focus,.75f);
        else s=GdipSetPathGradientBlend(b,fac,pos,4);
        if (!s) s=GdipGetPathGradientBlendCount(b,&t->n);
        if (!s && (t->n<2 || t->n>MAX_STOPS)) return checking?-3:0;
        if (!s) s=GdipGetPathGradientBlend(b,t->factor,t->position,t->n);
        if (checking && !s && (kind==FACTORS || kind==EDGES) && (t->n!=4 ||
            memcmp(fac,t->factor,sizeof(fac)) || memcmp(pos,t->position,sizeof(pos)))) return -4;
    }
    return s;
}

static int paint(void *b,int clip,int split)
{
    void *image=NULL,*g=NULL;
    memset(canvas,0xa5,sizeof(canvas));
    for (int y=1;y<=H;y++) memset(canvas[y],0,W*sizeof(DWORD));
    int s=GdipCreateBitmapFromScan0(W,H,PITCH*4,ARGB,(BYTE *)canvas[1],&image);
    if (!s) s=GdipGetImageGraphicsContext(image,&g);
    if (!s && clip) s=GdipSetClipRectI(g,14,17,50,47,0);
    int step=split?17:W;
    for (int y=0;y<H && !s;y+=step) for (int x=0;x<W && !s;x+=step)
        s=GdipFillRectangleI(g,b,x,y,step,step);
    if (g) GdipDeleteGraphics(g);
    if (image) GdipDisposeImage(image);
    for (int y=0;y<H+2;y++) for (int x=0;x<PITCH;x++) {
        if (!y || y>H || x>=W) guard+=canvas[y][x]!=0xa5a5a5a5;
        else if (clip && (x<14 || x>=64 || y<=17 || y>64)) guard+=canvas[y][x]!=0;
    }
    return s;
}

/* 矩形内的点离四条边的相对距离取最小值。用双精度，逐段找区间。
 * 只验不透明色和同色变透明度。容许各分量末位相差 1。 */
static DWORD expected(const Table *t,int kind,double d,int top)
{
    if (kind==PLAIN) return 0xff000000+0x10101*(int)(255*d+.5);
    int j=1;
    while (j<t->n-1 && t->position[j]<d) j++;
    double u=(d-t->position[j-1])/(t->position[j]-t->position[j-1]);
    if (kind==COLORS || kind==MANY || kind==ALPHA) {
        DWORD result=0;
        for (int shift=0;shift<=24;shift+=8) {
            int a=(t->color[j-1]>>shift)&255,b=(t->color[j]>>shift)&255;
            result|=(DWORD)(a+(b-a)*u+.5)<<shift;
        }
        return result;
    }
    int level=(int)(255*((1-u)*t->factor[j-1]+u*t->factor[j])+.5);
    if (kind==EDGES) return top?0xffff0000+0x101*level:0xff0000ff+0x10100*level;
    return 0xff000000+0x10101*level;
}

static int differs(DWORD a,DWORD b)
{
    for (int i=0;i<4;i++,a>>=8,b>>=8)
        if (abs((int)(a&255)-(int)(b&255))>1) return 1;
    return 0;
}

static void sample(int kind,float focus,int flags)
{
    Point center={flags&1?24:40,flags&1?56:40};
    int dx=flags&2?5:0,dy=flags&2?-3:0,clip=flags&4;
    Table t={0};
    void *b=NULL,*copy=NULL;
    int s=GdipCreatePathGradient(box,4,4,&b);
    if (!s) s=GdipSetPathGradientCenterPoint(b,&center);
    if (!s) s=setup(b,kind,focus,&t);
    if (!s && dx) s=GdipTranslatePathGradientTransform(b,dx,dy,0);
    if (!s && (flags&8)) {
        s=GdipCloneBrush(b,&copy);
        GdipDeleteBrush(b);
        b=copy;
    }
    if (!s) s=paint(b,clip,flags&16);
    if (b) GdipDeleteBrush(b);
    if (!checking) {
        printf("%s focus=%.2f status=%d n=%d",names[kind],focus,s,t.n);
        if (!s) for (int i=8;i<=40;i+=4) printf(" %08lx",canvas[41][i]);
        putchar('\n');
        return;
    }
    cases++;
    if (s) { errors++; bad++; return; }
    int before=wrong;
    for (int y=9;y<72;y++) for (int x=9;x<72;x++) {
        if (clip && (x+dx<14 || x+dx>=64 || y+dy<17 || y+dy>=64)) continue;
        double a=(x-8)/(center.x-8.),b1=(72-x)/(72.-center.x);
        double c=(y-8)/(center.y-8.),e=(72-y)/(72.-center.y);
        double d=fmin(fmin(a,b1),fmin(c,e));
        /* 上下边各自同色，左右两边颜色随交点变，单独留给真机题。 */
        if (kind==EDGES && (fmin(a,b1)<=d || d==1)) continue;
        DWORD want=expected(&t,kind,d,c<e),got=canvas[y+dy+1][x+dx];
        if (differs(want,got)) {
            if (!wrong) printf("first %s flags=%d xy=%d,%d want=%08lx got=%08lx\n",
                               names[kind],flags,x,y,want,got);
            wrong++;
        }
        points++;
    }
    bad+=before!=wrong;
}

/* 用默认黑白渐变作距离尺。再把比例或预设颜色反过来，同一点两次的灰度应互补。
 * 复制后把原画刷换成常量表，先画原件，再释放、画副本。 */
static void shapes(void)
{
    static const Point p[][5]={
        {{6,8},{73,17},{41,71}},
        {{6,63},{6,-8},{74,-8},{74,63},{40,74}}
    };
    static const BYTE types[][5]={{0,1,129},{0,3,3,3,129}};
    static const float ends[]={0,1},reverse[]={1,0},constant[]={.25f,.25f};
    static const DWORD ramp[]={0xffffffff,0xff000000},green[]={0xff00ff00,0xff00ff00};
    static DWORD scale[H][W];
    Point center={40,36};
    for (int shape=0;shape<2;shape++) for (int preset=0;preset<2;preset++)
    for (int angle=0;angle<360;angle+=45) for (int clip=0;clip<2;clip++) {
        void *path=NULL,*b=NULL,*copy=NULL;
        Table t={0};
        int s=GdipCreatePath2(p[shape],types[shape],shape?5:3,0,&path);
        if (!s) s=GdipCreatePathGradientFromPath(path,&b);
        if (path) GdipDeletePath(path);
        if (!s) s=GdipSetPathGradientCenterPoint(b,&center);
        if (!s) s=setup(b,PLAIN,0,&t);
        if (!s) s=GdipTranslatePathGradientTransform(b,-40,-36,1);
        if (!s) s=GdipRotatePathGradientTransform(b,angle,1);
        if (!s) s=GdipTranslatePathGradientTransform(b,40,36,1);
        if (!s) s=paint(b,clip,0);
        if (!s) for (int y=0;y<H;y++) memcpy(scale[y],canvas[y+1],sizeof(scale[y]));
        if (!s) s=preset?GdipSetPathGradientPresetBlend(b,ramp,ends,2):GdipSetPathGradientBlend(b,reverse,ends,2);
        if (!s) s=GdipCloneBrush(b,&copy);
        if (!s) s=preset?GdipSetPathGradientPresetBlend(b,green,ends,2):GdipSetPathGradientBlend(b,constant,ends,2);
        int before=wrong,visible=0;
        if (!s) s=paint(b,clip,1);
        if (b) GdipDeleteBrush(b);
        if (!s) for (int y=0;y<H;y++) for (int x=0;x<W;x++) {
            DWORD value=scale[y][x]?(preset?green[0]:0xff404040):0;
            wrong+=canvas[y+1][x]!=value;
            visible+=scale[y][x]!=0;
            points++;
        }
        if (!s) s=paint(copy,clip,1);
        if (copy) GdipDeleteBrush(copy);
        if (!s) for (int y=0;y<H;y++) for (int x=0;x<W;x++) {
            DWORD value=scale[y][x]?(scale[y][x]^0xffffff):0;
            wrong+=differs(value,canvas[y+1][x]);
            points++;
        }
        errors+=!!s;
        bad+=s || visible<100 || wrong!=before;
        cases++;
    }
    printf("shapes cases=%d failed=%d points=%d wrong=%d\n",cases,bad,points,wrong);
    total+=cases; failed+=bad;
}

int main(int argc,char **argv)
{
    struct { UINT version; void *hook; BOOL thread,codecs; } start={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    if (argc>2 || (argc==2 && strcmp(argv[1],"--check"))) return 2;
    checking=argc==2;
    if (FAILED(CoInitialize(NULL)) || GdiplusStartup(&token,&start,NULL)) return 2;
    for (int k=PLAIN;k<=(checking?EDGES:REPEAT);k++) {
        for (int f=0;f<(checking?32:1);f++)
            if (k==TRIANGLE || k==BELL) {
                for (int i=0;i<=4;i++) sample(k,i*.25f,f);
            } else sample(k,.5f,f);
        if (checking) printf("%s cases=%d failed=%d points=%d wrong=%d\n",names[k],cases,bad,points,wrong);
        total+=cases; failed+=bad;
        cases=bad=points=wrong=0;
    }
    if (checking) shapes();
    if (checking) printf("total cases=%d failed=%d errors=%d guard=%d\n",total,failed,errors,guard);
    GdiplusShutdown(token);
    CoUninitialize();
    return guard || (checking && (failed || errors));
}
