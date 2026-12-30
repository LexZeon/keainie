// SPDX-License-Identifier: MIT
// d2dtune 没问清的几样：白点网格、渐晕的密样点、缩小时的三次插值核、方向模糊、192 DPI 的画面、越界值。
// 不带参数全问；带一个组名只问那一组。
#include "d2dfield.h"
#include <math.h>

static char key[96];

// 只印一个通道，每 step 个像素一个。
static void plane(const char *name, ID2D1Effect *e, float x, float y, UINT step, UINT w, UINT h) {
    D2D1_MAPPED_RECT map;
    extent(name,e);
    if (!shoot(name,e,x,y,&map)) return;
    for (UINT j=0; j<h; j+=step) {
        const WORD *p = (const WORD *)(map.bits+j*map.pitch);
        printf("%s/row%u\t",name,j);
        for (UINT i=0; i<w; i+=step) printf("%04x",p[4*i]);
        puts("");
    }
    CALL(cpu,Unmap);
}

static ID2D1Bitmap1 *solid(UINT w, UINT h, float r, float g, float b, float a) {
    float *p = malloc(w*h*16);
    for (UINT i=0; i<w*h; ++i) memcpy(p+4*i,(float[]){r,g,b,a},16);
    ID2D1Bitmap1 *out = field(w,h,p);
    free(p);
    return out;
}

// 灰 1 过色温，印出三个增益
static void white(void) {
    ID2D1Bitmap1 *b = solid(4,1,1,1,1,1);
    canvas(4,1);
    for (int j=-4; j<=4; ++j) for (int i=-20; i<=20; ++i) {
        ID2D1Effect *e = effect(&CLSID_D2D1TemperatureTint,(ID2D1Image *)b);
        D2D1_MAPPED_RECT map;
        if (!e) return;
        F(0,i/20.0f);
        F(1,j/4.0f);
        snprintf(key,sizeof key,"white/%d/%d",j,i);
        if (shoot(key,e,0,0,&map)) {
            const WORD *p = (const WORD *)map.bits;
            printf("%s/row0\t%04x%04x%04x\n",key,p[0],p[1],p[2]);
            CALL(cpu,Unmap);
        }
        DROP(e);
    }
    DROP(b);
}

// 白上叠黑：红通道就是一减渐晕
static void vignette(void) {
    static const struct { UINT w, h, step; float size, strength; } ask[] =
        {{64,48,1,.5f,.5f},{64,48,1,.5f,0},{64,48,1,.5f,1},{64,48,1,1,.5f},{64,48,1,.25f,.5f},{128,40,2,.5f,.5f},{40,128,2,.5f,.5f},
         {256,256,4,.5f,.5f},{256,256,4,.1f,.5f},{256,256,4,1,0},{256,256,4,1,1},{256,256,4,.3f,.25f},{300,200,4,.7f,.75f}};
    for (UINT k=0; k<ARRAYSIZE(ask); ++k) {
        ID2D1Bitmap1 *b = solid(ask[k].w,ask[k].h,1,1,1,1);
        canvas(ask[k].w,ask[k].h);
        ID2D1Effect *e = effect(&CLSID_D2D1Vignette,(ID2D1Image *)b);
        if (e) {
            F(0,0,0,0,1);
            F(1,ask[k].size);
            F(2,ask[k].strength);
            snprintf(key,sizeof key,"vignette/%u",k);
            plane(key,e,0,0,ask[k].step,ask[k].w/2+1,ask[k].h/2+1);
            DROP(e);
        }
        DROP(b);
    }
}

// 一列亮线横着缩，印整条响应
static void shrink(void) {
    static const float scale[] = {.95f,.9f,.8f,.75f,.7f,.6f,.5f,.45f,.4f,.3f,.25f,.2f,.12f};
    canvas(96,2);
    for (UINT phase=0; phase<4; ++phase) {
        float *data = calloc(64*8,16);
        for (UINT y=0; y<8; ++y) for (UINT c=0; c<4; ++c) data[(y*64+32+phase)*4+c] = 1;
        ID2D1Bitmap1 *b = field(64,8,data);
        free(data);
        for (UINT i=0; i<ARRAYSIZE(scale); ++i) for (UINT f=0; f<4; ++f) {
            if (f && i%3) continue;
            ID2D1Effect *e = effect(f==3 ? &CLSID_D2D1Scale : &CLSID_D2D12DAffineTransform,(ID2D1Image *)b);
            D2D1_MAPPED_RECT map;
            if (!e) continue;
            if (f==3) { F(0,scale[i],1); U(2,5); }
            else { U(0,5); F(2,scale[i],0,0,1,0,0); if (f) F(3,f*.5f); }
            snprintf(key,sizeof key,"shrink/%u/%g/%u",f,scale[i],phase);
            extent(key,e);
            if (shoot(key,e,16,-3,&map)) {
                const WORD *p = (const WORD *)(map.bits+map.pitch);
                printf("%s/row0\t",key);
                for (UINT x=0; x<96; ++x) printf("%04x",p[4*x]);
                puts("");
                CALL(cpu,Unmap);
            }
            DROP(e);
        }
        DROP(b);
    }
}

// 一个亮点按方向抹开；角度 0 时另看整条线
static void direction(void) {
    static const struct { float sigma, angle; UINT mode, border; } ask[] =
        {{3,0,1,0},{3,0,2,0},{3,0,0,0},{10,0,1,0},{10,0,2,0},{3,30,1,0},{3,30,2,0},{10,30,1,0},{10,30,2,0},{3,90,1,0},{10,90,1,0},{1,45,1,0},{10,30,1,1}};
    float *data = calloc(32*32,16);
    for (UINT c=0; c<4; ++c) data[(16*32+16)*4+c] = 1;
    ID2D1Bitmap1 *b = field(32,32,data);
    free(data);
    canvas(80,80);
    for (UINT k=0; k<ARRAYSIZE(ask); ++k) {
        ID2D1Effect *e = effect(&CLSID_D2D1DirectionalBlur,(ID2D1Image *)b);
        if (!e) continue;
        F(0,ask[k].sigma);
        F(1,ask[k].angle);
        U(2,ask[k].mode);
        U(3,ask[k].border);
        snprintf(key,sizeof key,"direction/%u",k);
        plane(key,e,24,24,1,80,80);
        DROP(e);
    }
    DROP(b);
}

// 带长度的属性在 192 DPI 时画出来的样子
static void dpi(void) {
    static float p[32][32][4];
    for (UINT y=0; y<32; ++y) for (UINT x=0; x<32; ++x) {
        float v = ((x*7+y*13)%17)/16.0f*.5f+(x>14&&y>11 ? .5f : 0);
        for (UINT c=0; c<4; ++c) p[y][x][c] = v;
    }
    ID2D1Bitmap1 *b = field(32,32,&p[0][0][0]);
    ID2D1Image *in = (ID2D1Image *)b;
    canvas(48,48);
#define AT(x,...) { ID2D1Effect *e = effect(&CLSID_D2D1##x,in); if (e) { __VA_ARGS__ \
        CALL(rt,SetDpi,192,192); plane("scaled/" #x,e,4,4,1,48,48); CALL(rt,SetDpi,96,96); DROP(e); } }
    AT(Sharpen,F(0,3);)
    AT(Emboss,F(0,1);)
    AT(EdgeDetection,F(1,1);)
    AT(ChromaKey,F(0,1,1,1); F(1,.4f); U(3,1);)
    AT(HighlightsShadows,F(0,1); F(4,2);)
    AT(Vignette,F(0,0,0,0,1); F(1,.5f);)
    AT(Morphology,U(0,1); U(1,3); U(2,5);)
    AT(DisplacementMap,CALL(e,SetInput,1,in,TRUE); F(0,8);)
    AT(ConvolveMatrix,)
    AT(PointDiffuse,F(0,5,5,10); F(3,4);)
    AT(DistantSpecular,F(4,4);)
    AT(SpotDiffuse,F(0,5,5,12); F(1,8,8,0); F(3,40); F(5,4);)
    AT(Straighten,F(0,20);)
    AT(3DPerspectiveTransform,F(2,40); F(3,8,8); F(6,8,8,0); F(7,30,20,0);)
    DROP(b);
}

// 越界的枚举和数字，设的时候就答错还是画的时候才错
static void range(void) {
    static const struct { const char *name; const CLSID *id; UINT i; UINT bits; } ask[] = {
#define ENUM(x,i,v) {#x,&CLSID_D2D1##x,i,v}
        ENUM(GaussianBlur,1,3), ENUM(GaussianBlur,2,2), ENUM(GaussianBlur,0,0xbf800000), ENUM(GaussianBlur,0,0x437b0000),
        ENUM(Shadow,2,3), ENUM(DirectionalBlur,2,3), ENUM(DirectionalBlur,0,0xbf800000), ENUM(2DAffineTransform,0,6),
        ENUM(2DAffineTransform,1,2), ENUM(2DAffineTransform,3,0x40000000), ENUM(Scale,2,6), ENUM(Blend,0,26), ENUM(Composite,0,13),
        ENUM(Border,0,3), ENUM(Contrast,0,0x40000000), ENUM(Sepia,0,0x40000000), ENUM(Sepia,1,0), ENUM(Sharpen,0,0x41300000),
        ENUM(Sharpen,1,0x40000000), ENUM(Emboss,0,0x41300000), ENUM(Emboss,1,0x43c80000), ENUM(EdgeDetection,0,0x40000000),
        ENUM(EdgeDetection,1,0x41300000), ENUM(EdgeDetection,2,2), ENUM(Posterize,0,1), ENUM(Posterize,0,17), ENUM(Vignette,1,0x40000000),
        ENUM(TemperatureTint,0,0x40000000), ENUM(HighlightsShadows,0,0x40000000), ENUM(HighlightsShadows,3,2), ENUM(HighlightsShadows,4,0x41300000),
        ENUM(Straighten,0,0x42480000), ENUM(Straighten,2,5), ENUM(HdrToneMap,0,0x3f000000), ENUM(HdrToneMap,2,2), ENUM(Exposure,0,0x40800000),
        ENUM(Saturation,0,0x40800000), ENUM(Opacity,0,0x40000000), ENUM(Morphology,1,101), ENUM(Morphology,1,0), ENUM(ChromaKey,1,0x40000000),
        ENUM(3DPerspectiveTransform,2,0), ENUM(Turbulence,3,99), ENUM(RgbToHue,0,2), ENUM(CrossFade,0,0x40000000)};
    for (UINT k=0; k<ARRAYSIZE(ask); ++k) {
        ID2D1Effect *e = effect(ask[k].id,NULL);
        UINT back = 0;
        if (!e) continue;
        HRESULT hr = CALL(e,SetValue,ask[k].i,D2D1_PROPERTY_TYPE_UNKNOWN,(const BYTE *)&ask[k].bits,4);
        CALL(e,GetValue,ask[k].i,D2D1_PROPERTY_TYPE_UNKNOWN,(BYTE *)&back,4);
        printf("range/%s/%u/%x\t%08lx %x\n",ask[k].name,ask[k].i,ask[k].bits,hr,back);
        DROP(e);
    }
}

int main(int argc, char **argv) {
    static const struct { const char *name; void (*run)(void); } groups[] =
        {{"white",white},{"vignette",vignette},{"shrink",shrink},{"direction",direction},{"dpi",dpi},{"range",range}};
    if (start()) for (UINT i=0; i<ARRAYSIZE(groups); ++i)
        if (argc<2 || !strcmp(argv[1],groups[i].name)) groups[i].run();
    DROP(target);
    DROP(cpu);
    return finish();
}
