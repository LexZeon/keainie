// SPDX-License-Identifier: MIT
// d2dblur、d2dtune 共用：浮点输入、半精度目标、逐点读回。
#pragma once
#include "d2dprobe.h"
static ID2D1Bitmap1 *target, *cpu;
static ID2D1RenderTarget *rt;
static UINT target_w, target_h;

static ID2D1Bitmap1 *image_new(DXGI_FORMAT format, UINT w, UINT h, UINT options, const void *data, UINT pitch) {
    D2D1_BITMAP_PROPERTIES1 props = {{format,D2D1_ALPHA_MODE_PREMULTIPLIED},96,96,options,NULL};
    ID2D1Bitmap1 *b = NULL;
    HRESULT hr = CALL(dc,CreateBitmap,((D2D1_SIZE_U){w,h}),data,pitch,&props,&b);
    if (FAILED(hr)) printf("bitmap/%ux%u\t%08lx\n",w,h,hr);
    return b;
}

static ID2D1Bitmap1 *field(UINT w, UINT h, const float *data) {
    return image_new(DXGI_FORMAT_R32G32B32A32_FLOAT,w,h,0,data,w*16);
}

static void canvas(UINT w, UINT h) {
    rt = (ID2D1RenderTarget *)dc;
    DROP(target);
    DROP(cpu);
    target = image_new(DXGI_FORMAT_R16G16B16A16_FLOAT,w,h,D2D1_BITMAP_OPTIONS_TARGET,NULL,0);
    cpu = image_new(DXGI_FORMAT_R16G16B16A16_FLOAT,w,h,D2D1_BITMAP_OPTIONS_CPU_READ|D2D1_BITMAP_OPTIONS_CANNOT_DRAW,NULL,0);
    target_w = w;
    target_h = h;
}

static ID2D1Effect *effect(const CLSID *id, ID2D1Image *in) {
    ID2D1Effect *e = NULL;
    HRESULT hr = CALL(dc,CreateEffect,id,&e);
    if (FAILED(hr)) { printf("effect\t%08lx\n",hr); return NULL; }
    if (in) CALL(e,SetInput,0,in,TRUE);
    return e;
}

static void put(ID2D1Effect *e, UINT i, const void *value, UINT size) {
    HRESULT hr = CALL(e,SetValue,i,D2D1_PROPERTY_TYPE_UNKNOWN,(const BYTE *)value,size);
    if (FAILED(hr)) printf("set%u\t%08lx\n",i,hr);
}
#define U(i,...) put(e,i,&(UINT){__VA_ARGS__},4)
#define F(i,...) put(e,i,(float[]){__VA_ARGS__},sizeof((float[]){__VA_ARGS__}))

static void extent(const char *key, ID2D1Effect *e) {
    ID2D1Image *out = NULL;
    D2D1_RECT_F r = {0};
    CALL(e,GetOutput,&out);
    HRESULT hr = CALL(dc,GetImageLocalBounds,out,&r);
    printf("%s/local\t%08lx %g %g %g %g\n",key,hr,r.left,r.top,r.right,r.bottom);
    DROP(out);
}

// 画到半精度目标，读回以后留着映射，用完要 unmap。
static BOOL shoot(const char *key, ID2D1Effect *e, float x, float y, D2D1_MAPPED_RECT *map) {
    ID2D1Image *out = NULL;
    D2D1_POINT_2F at = {x,y};
    CALL(e,GetOutput,&out);
    CALL(dc,SetTarget,(ID2D1Image *)target);
    CALL(rt,BeginDraw);
    CALL(rt,Clear,NULL);
    CALL(dc,DrawImage,out,&at,NULL,D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,D2D1_COMPOSITE_MODE_SOURCE_COPY);
    HRESULT hr = CALL(rt,EndDraw,NULL,NULL);
    CALL(dc,SetTarget,NULL);
    if (SUCCEEDED(hr)) hr = ID2D1Bitmap_CopyFromBitmap((ID2D1Bitmap *)cpu,NULL,(ID2D1Bitmap *)target,NULL);
    if (SUCCEEDED(hr)) hr = CALL(cpu,Map,D2D1_MAP_OPTIONS_READ,map);
    if (FAILED(hr)) printf("%s/draw\t%08lx\n",key,hr);
    DROP(out);
    return SUCCEEDED(hr);
}

// 每 step 个像素印一个，四个通道各是半精度的位。
static void dump(const char *key, ID2D1Effect *e, float x, float y, UINT step) {
    D2D1_MAPPED_RECT map;
    extent(key,e);
    if (!shoot(key,e,x,y,&map)) return;
    for (UINT j=step/2; j<target_h; j+=step) {
        const WORD *p = (const WORD *)(map.bits+j*map.pitch);
        printf("%s/row%u\t",key,j);
        for (UINT i=step/2; i<target_w; i+=step)
            printf("%04x%04x%04x%04x",p[4*i],p[4*i+1],p[4*i+2],p[4*i+3]);
        puts("");
    }
    CALL(cpu,Unmap);
}
