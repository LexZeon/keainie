// SPDX-License-Identifier: MIT
// Learn「Gaussian blur effect」「Shadow effect」「Directional blur effect」。
// 外框随标准差、优化方式、起点奇偶怎么变；一列亮线模糊以后整条是什么样；硬边怎么补；DPI 管不管标准差。
#include "d2dfield.h"

static const char *names[] = {"GaussianBlur","Shadow"};
static const CLSID *ids[] = {&CLSID_D2D1GaussianBlur,&CLSID_D2D1Shadow};

static void bounds(void) {
    static const float sigma[] = {0,.1f,.25f,.5f,.75f,1,1.25f,1.5f,1.75f,2,2.25f,2.5f,2.75f,3,3.5f,4,4.5f,5,5.5f,6,7,8,9,10,
                                  11,12,13,14,15,16,18,20,22,25,30,32,40,50,60,64,80,100,128,200,250};
    static const float angle[] = {0,30,35,45,60,90,135,200};
    float data[32*32*4];
    for (UINT i=0; i<ARRAYSIZE(data); ++i) data[i] = 1;
    ID2D1Bitmap1 *b = field(32,32,data);
    char key[96];
    for (UINT f=0; f<2; ++f) for (UINT mode=0; mode<3; ++mode) for (UINT odd=0; odd<2; ++odd)
        for (UINT i=0; i<ARRAYSIZE(sigma); ++i) {
            ID2D1Effect *crop = NULL, *e;
            ID2D1Image *in = (ID2D1Image *)b;
            if (odd) {
                e = crop = effect(&CLSID_D2D1Crop,(ID2D1Image *)b);
                F(0,1,2,30,29);
                CALL(crop,GetOutput,&in);
            }
            if ((e = effect(ids[f],in))) {
                F(0,sigma[i]);
                U(f ? 2 : 1,mode);
                snprintf(key,sizeof key,"bounds/%s/%u/%u/%g",names[f],mode,odd,sigma[i]);
                extent(key,e);
                DROP(e);
            }
            if (odd) { DROP(in); DROP(crop); }
        }
    for (UINT mode=0; mode<3; ++mode) for (UINT i=0; i<4; ++i) for (UINT j=0; j<ARRAYSIZE(angle); ++j) {
        ID2D1Effect *e = effect(&CLSID_D2D1DirectionalBlur,(ID2D1Image *)b);
        if (!e) continue;
        F(0,(float[]){1,3,10,24}[i]);
        F(1,angle[j]);
        U(2,mode);
        snprintf(key,sizeof key,"bounds/DirectionalBlur/%u/%u/%g",mode,i,angle[j]);
        extent(key,e);
        DROP(e);
    }
    DROP(b);
}

// 印中间一行：头一个不为零的横坐标，往后每个像素的半精度位。
static void line(const char *key, ID2D1Effect *e, float x, float y) {
    D2D1_MAPPED_RECT map;
    if (!shoot(key,e,x,y,&map)) return;
    const WORD *p = (const WORD *)(map.bits+map.pitch);
    UINT lo = 0, hi = target_w;
    while (lo<hi && !p[4*lo]) ++lo;
    while (hi>lo && !p[4*hi-4]) --hi;
    printf("%s\t%d ",key,(int)(lo-x));
    for (UINT i=lo; i<hi; ++i) printf("%04x",p[4*i]);
    puts("");
    CALL(cpu,Unmap);
}

static void spread(void) {
    static const float sigma[] = {.5f,1,1.5f,2,2.5f,3,4,5,6,8,10,12,16,20,25,30,40,60,100};
    char key[96];
    canvas(1024,2);
    for (UINT i=0; i<ARRAYSIZE(sigma); ++i) {
        UINT h = ((UINT)(4*sigma[i])+4)*2, phases = sigma[i]==3||sigma[i]==8||sigma[i]==20 ? 4 : 2;
        for (UINT phase=0; phase<phases; ++phase) {
            float *data = calloc(64*h,16);
            for (UINT y=0; y<h; ++y) for (UINT c=0; c<4; ++c) data[(y*64+32+phase)*4+c] = 1;
            ID2D1Bitmap1 *b = field(64,h,data);
            free(data);
            for (UINT mode=0; mode<3; ++mode) {
                ID2D1Effect *e = effect(&CLSID_D2D1GaussianBlur,(ID2D1Image *)b);
                if (!e) continue;
                F(0,sigma[i]);
                U(1,mode);
                snprintf(key,sizeof key,"line/%g/%u/%u",sigma[i],mode,phase);
                line(key,e,480,-(float)(h/2));
                DROP(e);
            }
            DROP(b);
        }
    }
}

// 硬边：线放在离左边 0、1、5 处。上下是同一个值，竖着怎么补都一样。
static void hard(void) {
    char key[96];
    canvas(64,2);
    for (UINT at=0; at<3; ++at) {
        float data[64*8*4] = {0};
        for (UINT y=0; y<8; ++y) for (UINT c=0; c<4; ++c) data[(y*64+(UINT[]){0,1,5}[at])*4+c] = 1;
        ID2D1Bitmap1 *b = field(64,8,data);
        for (UINT i=0; i<5; ++i) for (UINT mode=0; mode<3; ++mode) {
            float sigma = (float[]){1,2.5f,4,20,40}[i];
            ID2D1Effect *e = effect(&CLSID_D2D1GaussianBlur,(ID2D1Image *)b);
            if (!e) continue;
            F(0,sigma);
            U(1,mode);
            U(2,1);
            snprintf(key,sizeof key,"hard/%u/%g/%u",at,sigma,mode);
            line(key,e,0,-3);
            DROP(e);
        }
        DROP(b);
    }
}

// Learn 各页说「in DIPs」的那几样，192 DPI 时像素数翻不翻倍。
static void dpi(void) {
    float data[32*32*4];
    for (UINT i=0; i<ARRAYSIZE(data); ++i) data[i] = 1;
    ID2D1Bitmap1 *b = field(32,32,data);
    ID2D1Image *in = (ID2D1Image *)b;
    char key[96];
    rt = (ID2D1RenderTarget *)dc;
    for (UINT late=0; late<2; ++late) {
        // late：先建好特效再改 DPI
        ID2D1Effect *e;
#define SIZED(x,...) if (!late) CALL(rt,SetDpi,192,192); \
        if ((e = effect(&CLSID_D2D1##x,in))) { __VA_ARGS__ CALL(rt,SetDpi,192,192); \
            snprintf(key,sizeof key,"dpi/%u/" #x,late); extent(key,e); DROP(e); } CALL(rt,SetDpi,96,96);
        SIZED(GaussianBlur,F(0,3); U(1,2);)
        SIZED(Shadow,F(0,3); U(2,2);)
        SIZED(DirectionalBlur,F(0,3); U(2,2);)
        SIZED(Crop,F(0,2,3,12,14);)
        SIZED(2DAffineTransform,F(2,1,0,0,1,10,5);)
        SIZED(Scale,F(0,2,1); F(1,8,8);)
        SIZED(3DTransform,F(2,1,0,0,0, 0,1,0,0, 0,0,1,0, 10,5,0,1);)
        SIZED(3DPerspectiveTransform,F(5,10,5,0);)
        SIZED(Morphology,U(0,1); U(1,5); U(2,3);)
        SIZED(DisplacementMap,CALL(e,SetInput,1,in,TRUE); F(0,8);)
        SIZED(ConvolveMatrix,U(2,3); U(3,3); F(4,1,1,1,1,1,1,1,1,1); F(5,9);)
        SIZED(Turbulence,F(0,2,3); F(1,16,12);)
        SIZED(Atlas,F(0,2,3,12,14);)
#undef SIZED
    }
    // 192 DPI 时标准差 5 的线该和 96 DPI 时标准差 10 的一样
    DROP(b);
    float *tall = calloc(64*88,16);
    for (UINT y=0; y<88; ++y) for (UINT c=0; c<4; ++c) tall[(y*64+32)*4+c] = 1;
    b = field(64,88,tall);
    free(tall);
    canvas(256,2);
    ID2D1Effect *e = effect(&CLSID_D2D1GaussianBlur,(ID2D1Image *)b);
    F(0,5);
    U(1,2);
    CALL(rt,SetDpi,192,192);
    D2D1_MAPPED_RECT map;
    if (shoot("dpi/line",e,48,-22,&map)) {
        const WORD *p = (const WORD *)(map.bits+map.pitch);
        printf("dpi/line\t");
        for (UINT i=0; i<target_w; ++i) printf("%04x",p[4*i]);
        puts("");
        CALL(cpu,Unmap);
    }
    CALL(rt,SetDpi,96,96);
    DROP(e);
    DROP(b);
}

int main(void) {
    if (start()) {
        bounds();
        spread();
        hard();
        dpi();
        DROP(target);
        DROP(cpu);
    }
    return finish();
}
