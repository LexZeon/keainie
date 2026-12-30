// SPDX-License-Identifier: MIT
// Learn「Built-in effects」里 d2dround2 只问了一两组参数、或者页上没写公式的那些，一次多问几组参数。
// 输入是写死的浮点图，输出是半精度的逐点值，拿来拟合公式、也拿来核对。
// 不带参数全问；带一个组名只问那一组：point near shape light tone。
#include "d2dfield.h"

static UINT seed;
static float rnd(void) {
    seed = seed*1664525u+1013904223u;
    return (seed>>8)/16777216.0f;
}

// 32×8 的颜色表：灰阶、暗灰阶、红阶、两行随机、两行半透明随机、一行越界。都预乘过。
static ID2D1Bitmap1 *palette(void) {
    static float p[8][32][4];
    seed = 7;
    for (UINT y=0; y<8; ++y) for (UINT x=0; x<32; ++x) {
        float *q = p[y][x], v = x/31.0f, a = y==5 || y==6 ? (y==6 ? .5f : .1f+.9f*rnd()) : 1;
        for (UINT c=0; c<3; ++c) q[c] = a*(y==0 ? v : y==1 ? v*.25f : y==2 ? (float[]){v,.5f,.25f}[c]
                                        : y==7 ? (x<16 ? (x-4)/8.0f : 2.5f*rnd()-.5f) : rnd());
        q[3] = a;
    }
    return field(32,8,&p[0][0][0]);
}

// 32×16：左半平滑起伏加噪声，右半纯噪声；第二张另带随机透明度。
static ID2D1Bitmap1 *texture(BOOL alpha) {
    static float p[16][32][4];
    seed = 99;
    for (UINT y=0; y<16; ++y) for (UINT x=0; x<32; ++x) {
        float *q = p[y][x], a = alpha ? .2f+.8f*rnd() : 1;
        for (UINT c=0; c<3; ++c) q[c] = a*(x<16 ? ((x/4+y/4)&1 ? .7f : .2f)+.1f*rnd()+.05f*c : rnd());
        q[3] = a;
    }
    return field(32,16,&p[0][0][0]);
}

// 每个点的颜色就是它自己的坐标，变换以后直接读得出从哪儿取的。
static ID2D1Bitmap1 *ruler(UINT w, UINT h) {
    float *p = malloc(w*h*16);
    for (UINT y=0; y<h; ++y) for (UINT x=0; x<w; ++x) {
        float *q = p+4*(y*w+x);
        q[0] = (x+.5f)/w; q[1] = (y+.5f)/h; q[2] = ((x/3+y/3)&1); q[3] = 1;
    }
    ID2D1Bitmap1 *b = field(w,h,p);
    free(p);
    return b;
}

static ID2D1Bitmap1 *plain(UINT w, UINT h, float v) {
    float *p = malloc(w*h*16);
    for (UINT i=0; i<w*h; ++i) { p[4*i] = v; p[4*i+1] = v/2; p[4*i+2] = v/4; p[4*i+3] = 1; }
    ID2D1Bitmap1 *b = field(w,h,p);
    free(p);
    return b;
}

static ID2D1Image *in;
static char key[96];
#define ASK(x,k,X,Y,step,...) do { ID2D1Effect *e = effect(&CLSID_D2D1##x,in); \
    if (!e) break; \
    __VA_ARGS__ \
    snprintf(key,sizeof key,#x "/%s%u",tag,(UINT)(k)); dump(key,e,X,Y,step); DROP(e); } while (0)
static const char *tag = "";

static void point(void) {
    ID2D1Bitmap1 *b = palette();
    in = (ID2D1Image *)b;
    canvas(32,8);
    static const float curve[][4] = {{.875f,1,0,0},{.75f,1,0,0},{.5f,1,0,0},{1,.75f,0,0},{.75f,.5f,0,0},{1,1,.125f,0},
                                     {1,1,0,.25f},{1,1,.25f,.1f},{.875f,1,.125f,0},{.8f,.9f,.1f,.2f},{.3f,.9f,.2f,.6f},{.1f,.95f,0,0}};
    for (UINT k=0; k<ARRAYSIZE(curve); ++k) ASK(Brightness,k,0,0,1,F(0,curve[k][0],curve[k][1]); F(1,curve[k][2],curve[k][3]););
    for (UINT k=0; k<10; ++k) ASK(Contrast,k,0,0,1,F(0,(float[]){-1,-.5f,.25f,.5f,1}[k%5]); U(1,k/5););
    for (UINT k=0; k<3; ++k) ASK(Posterize,k,0,0,1,if (k) { U(0,k==1?2:5); U(1,k==1?3:16); U(2,k==1?7:4); });
    for (UINT k=0; k<7; ++k) ASK(Sepia,k,0,0,1,F(0,(float[]){0,.25f,.5f,1,1,1,.5f}[k]); U(1,(UINT[]){1,1,1,1,2,3,2}[k]););
    for (UINT k=0; k<14; ++k) ASK(TemperatureTint,k,0,0,1,
        F(0,(float[]){-1,-.5f,-.25f,.25f,.5f,1,0,0,0,0,0,0,.5f,-.7f}[k]);
        F(1,(float[]){0,0,0,0,0,0,-1,-.5f,-.25f,.25f,.5f,1,.5f,.3f}[k]););
    for (UINT k=0; k<10; ++k) ASK(ChromaKey,k,0,0,1,
        if (k<6) F(0,.5f,.5f,.5f); else F(0,.2f,.6f,.3f);
        F(1,(float[]){.1f,.25f,.5f,.25f,.25f,.25f,.3f,.3f,.6f,1}[k]); U(2,k==3||k==5); U(3,k==4||k==5||k==7););
    ASK(LuminanceToAlpha,0,0,0,1,);
    // 模糊半径给 0，先看逐点那一半
    for (UINT k=0; k<14; ++k) ASK(HighlightsShadows,k,0,0,1,
        F(0,(float[]){-1,-.5f,.5f,1,0,0,0,0,0,0,.5f,-1,0,.5f}[k]);
        F(1,(float[]){0,0,0,0,-1,-.5f,.5f,1,0,0,.5f,1,1,-.5f}[k]);
        F(2,(float[]){0,0,0,0,0,0,0,0,-1,1,0,0,0,.5f}[k]);
        U(3,k!=11&&k!=12); F(4,0););
    DROP(b);
}

static void near_by(void) {
    for (UINT alpha=0; alpha<2; ++alpha) {
        ID2D1Bitmap1 *b = texture(alpha);
        in = (ID2D1Image *)b;
        tag = alpha ? "a" : "";
        canvas(32,16);
        for (UINT k=0; k<(alpha?3:8); ++k) ASK(Sharpen,k,0,0,1,F(0,(float[]){1,3,10,1,3,10,.3f,3}[k]); F(1,(float[]){0,0,0,.1f,.1f,.5f,0,.02f}[k]););
        for (UINT k=0; k<(alpha?3:8); ++k) ASK(Emboss,k,0,0,1,F(0,(float[]){1,3,10,1,1,1,.25f,2}[k]); F(1,(float[]){0,0,0,45,90,200,0,30}[k]););
        for (UINT k=0; k<(alpha?14:11); ++k) ASK(EdgeDetection,k,0,0,1,
            F(0,(float[]){0,.25f,.5f,.75f,1,.5f,.5f,0,.5f,.5f,.5f,.5f,.5f,.5f}[k]);
            F(1,(float[]){0,0,0,0,0,0,0,0,1,4,0,0,0,0}[k]);
            U(2,(UINT[]){0,0,0,0,0,1,1,1,0,0,0,0,0,0}[k]); U(3,k==6||k==10||k==11); U(4,k<11?1:(UINT[]){2,2,3}[k-11]););
        for (UINT k=0; k<(alpha?4:10); ++k) ASK(HighlightsShadows,k+20,0,0,1,
            F(0,(float[]){1,0,0,.5f,1,0,0,1,0,0}[k]); F(1,(float[]){0,1,0,.5f,0,1,0,0,1,0}[k]); F(2,(float[]){0,0,1,.5f,0,0,-1,0,0,1}[k]);
            if (k>3) F(4,k<7?5:0););
        DROP(b);
    }
    tag = "";
}

static void shape(void) {
    // 渐晕看的是离中心多远，长方形和奇数边都问
    for (UINT k=0; k<14; ++k) {
        ID2D1Bitmap1 *b = plain(k==12?33:64,k==13?64:48,.8f);
        in = (ID2D1Image *)b;
        canvas(64,k==13?64:48);
        ASK(Vignette,k,0,0,4,
            F(0,.1f,.2f,.9f,k==11?.5f:1);
            F(1,(float[]){.1f,.25f,.5f,.75f,1,.5f,.5f,.5f,.5f,0,1,.5f,.5f,.5f}[k]);
            F(2,(float[]){.5f,.5f,.5f,.5f,.5f,0,.25f,.75f,1,.5f,1,.5f,.5f,.5f}[k]););
        DROP(b);
    }
    ID2D1Bitmap1 *b = ruler(40,24);
    in = (ID2D1Image *)b;
    canvas(72,64);
    for (UINT k=0; k<12; ++k) ASK(Straighten,k,16,20,4,
        F(0,(float[]){15,15,-30,-30,45,45,15,15,15,15,0,5}[k]); U(1,k%2); U(2,k>5&&k<10?(UINT[]){0,2,3,4}[k-6]:1););
    for (UINT k=0; k<14; ++k) ASK(3DPerspectiveTransform,k,16,20,4,
        F(2,(float[]){1000,1000,1000,100,100,100,100,100,100,100,100,100,60,60}[k]);
        if (k>5) F(3,20,12);
        if (k==7||k==13) F(4,3,5,-7);
        if (k==8||k==13) F(5,3,5,-7);
        F(6,20,12,k==9?10:0);
        F(7,(float[]){30,0,0,30,0,0,20,20,20,20,30,0,25,25}[k],(float[]){0,30,0,0,30,0,35,35,35,35,30,30,-20,-20}[k],
            (float[]){0,0,30,0,0,30,50,50,50,50,0,30,15,15}[k]););
    for (UINT k=0; k<3; ++k) ASK(3DTransform,k,16,20,4,U(0,1+k); U(1,k==2); F(2,1,.1f,0,.004f, 0,1,0,.002f, 0,0,1,0, 3,2,0,1););
    DROP(b);
    // 高质量三次插值：缩到不同大小，看核有多宽
    b = texture(FALSE);
    in = (ID2D1Image *)b;
    canvas(48,24);
    for (UINT k=0; k<12; ++k) ASK(2DAffineTransform,k,6,4,1,
        U(0,k<10?5:4); if (k>7&&k<10) F(3,k==8?.5f:1); U(1,k==7);
        F(2,(float[]){1,.9f,.7f,.5f,.3f,1.5f,.75f,.5f,1,.5f,.7f,.4f}[k],k==6?.25f:0,k==6?-.125f:0,
          (float[]){1,.9f,.7f,.5f,.3f,1.5f,1.125f,.5f,1,.5f,.7f,.4f}[k],.25f,0););
    DROP(b);
}

static void light(void) {
    // 平面上看光锥，另一张中间有个坡
    for (UINT bump=0; bump<2; ++bump) {
        static float p[16][32][4];
        for (UINT y=0; y<16; ++y) for (UINT x=0; x<32; ++x)
            for (UINT c=0; c<4; ++c) p[y][x][c] = bump ? min(1,(x+y/2)/40.0f) : 1;
        ID2D1Bitmap1 *b = field(32,16,&p[0][0][0]);
        in = (ID2D1Image *)b;
        canvas(32,16);
        tag = bump ? "b" : "";
#define SPOT F(0,10,6,(float[]){20,20,20,20,20,8,20,20}[k]); F(1,(float[]){10,10,16,16,20,16,16,16}[k],(float[]){6,6,8,8,10,8,8,8}[k],k==6?5:0); \
        F(2,(float[]){1,4,1,8,2,1,1,40}[k]); F(3,(float[]){90,90,30,30,10,45,60,90}[k])
        for (UINT k=0; k<8; ++k) ASK(SpotDiffuse,k,0,0,1,SPOT; F(4,.8f); F(5,4); F(6,1,.5f,.25f););
        for (UINT k=0; k<8; ++k) ASK(SpotSpecular,k,0,0,1,SPOT; F(4,k&1?8:2); F(5,.8f); F(6,4); F(7,1,.5f,.25f););
        DROP(b);
    }
    tag = "";
}

static void tone(void) {
    static float p[8][32][4];
    // scRGB：1.0 是 80 尼特。灰阶到四千尼特，另有有色的
    seed = 5;
    for (UINT y=0; y<8; ++y) for (UINT x=0; x<32; ++x) {
        float *q = p[y][x], v = y<4 ? (y*32+x)*(y*32+x)/320.0f : 0, a = y==7 ? .5f : 1;
        for (UINT c=0; c<3; ++c) q[c] = a*(y<4 ? v : y==4 ? (x<16?x*.8f:x*3)*(c==0) : y==5 ? (x*2)*(c==1) : rnd()*(x+1));
        q[3] = a;
    }
    ID2D1Bitmap1 *b = field(32,8,&p[0][0][0]);
    in = (ID2D1Image *)b;
    canvas(32,8);
    for (UINT k=0; k<14; ++k) ASK(HdrToneMap,k,0,0,1,
        F(0,(float[]){4000,4000,1000,1000,400,4000,10000,300,200,4000}[k%7]);
        F(1,(float[]){300,1000,300,600,200,80,1499,300,300,200}[k%7]); U(2,k/7););
    DROP(b);
}

int main(int argc, char **argv) {
    static const struct { const char *name; void (*run)(void); } groups[] =
        {{"point",point},{"near",near_by},{"shape",shape},{"light",light},{"tone",tone}};
    if (start()) for (UINT i=0; i<ARRAYSIZE(groups); ++i)
        if (argc<2 || !strcmp(argv[1],groups[i].name)) groups[i].run();
    DROP(target);
    DROP(cpu);
    return finish();
}
