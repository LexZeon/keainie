// SPDX-License-Identifier: MIT
// Learn「ID2D1Bitmap1::Map」「D2D1_BITMAP_OPTIONS」：目标和 CPU 读回要分开建。
#pragma once
#include "d2dprobe.h"
static ID2D1Bitmap1 *input[2], *target, *cpu;
static ID2D1RenderTarget *rt;
static UINT bytes;

static HRESULT bitmap(ID2D1Bitmap1 **out, DXGI_FORMAT format, UINT options, const BYTE *data) {
    D2D1_BITMAP_PROPERTIES1 props = {{format,D2D1_ALPHA_MODE_PREMULTIPLIED},96,96,options,NULL};
    UINT n = data ? 32 : 64;
    return CALL(dc,CreateBitmap,((D2D1_SIZE_U){n,n}),data,data ? n*4 : 0,&props,out);
}

static BOOL surfaces(const char *name, DXGI_FORMAT format) {
    rt = (ID2D1RenderTarget *)dc;
    bytes = format==DXGI_FORMAT_B8G8R8A8_UNORM ? 4 : 8;
    HRESULT hr = bitmap(&target,format,D2D1_BITMAP_OPTIONS_TARGET,NULL);
    if (SUCCEEDED(hr)) hr = bitmap(&cpu,format,D2D1_BITMAP_OPTIONS_CPU_READ |
                                   D2D1_BITMAP_OPTIONS_CANNOT_DRAW,NULL);
    for (UINT k=0; k<2 && SUCCEEDED(hr); k++) {
        BYTE data[32][32][4];
        for (UINT y=0; y<32; y++) for (UINT x=0; x<32; x++) {
            UINT a = k ? (y<12 ? 255 : x*8) : (x<7 ? 0 : x<19 ? 144 : 255-y*4);
            BYTE *p = data[y][x];
            p[0] = a*(k ? y : 31-x)/31;
            p[1] = a*(k ? 31-x : y)/31;
            p[2] = a*(k ? x : 31-y)/31;
            p[3] = a;
        }
        hr = bitmap(&input[k],DXGI_FORMAT_B8G8R8A8_UNORM,0,&data[0][0][0]);
    }
    printf("%s/bitmaps\t%08lx\n",name,hr);
    return SUCCEEDED(hr);
}

static void cleanup(void) {
    CALL(dc,SetTarget,NULL);
    DROP(input[0]);
    DROP(input[1]);
    DROP(cpu);
    DROP(target);
    input[0] = input[1] = cpu = target = NULL;
}

static void begin(void) {
    CALL(dc,SetTarget,(ID2D1Image *)target);
    CALL(rt,BeginDraw);
    CALL(rt,Clear,NULL);
}

// FNV-1a 只算有效字节。校验和不等再看样点，跨显卡先放宽到 UNORM 每通道 1 格、
// 有限半精度 2 ULP；模糊、光照和噪声的容差待真机对照，不能放宽 HRESULT。
static void readback(const char *name, HRESULT hr) {
    CALL(dc,SetTarget,NULL);
    if (SUCCEEDED(hr)) hr = ID2D1Bitmap_CopyFromBitmap((ID2D1Bitmap *)cpu,NULL,(ID2D1Bitmap *)target,NULL);
    D2D1_MAPPED_RECT map = {0};
    if (SUCCEEDED(hr)) hr = CALL(cpu,Map,D2D1_MAP_OPTIONS_READ,&map);
    printf("%s/map\t%08lx\n",name,hr);
    if (FAILED(hr)) return;
    UINT hash = 2166136261u;
#ifdef D2D_COUNT_COVERAGE
    UINT covered=0, first_x=64, first_y=64;
#endif
    char samples[64*17+1], *s = samples;
    for (UINT y=0; y<64; y++) {
        const BYTE *row = map.bits+y*map.pitch;
        for (UINT i=0; i<64*bytes; i++) hash = (hash ^ row[i])*16777619u;
#ifdef D2D_COUNT_COVERAGE
        // Map 读回整张 BGRA8 图，防止稀疏样点漏掉全部非透明像素。
        for (UINT x=0; x<64; x++) if (row[4*x+3]) {
            if (!covered) { first_x=x; first_y=y; }
            covered++;
        }
#endif
        if (y%8!=4) continue;
        for (UINT x=4; x<64; x+=8) {
            const BYTE *p = row+x*bytes;
            if (s!=samples) *s++=' ';
            for (UINT c=0; c<4; c++) {
                if (bytes==4) s+=sprintf(s,"%02x",p[c]);
                else s+=sprintf(s,"%04x",p[2*c]+256*p[2*c+1]);
            }
        }
    }
#ifdef D2D_COUNT_COVERAGE
    printf("%s/coverage\t%u %u %u\n",name,covered,first_x,first_y);
#endif
    hr = CALL(cpu,Unmap);
    printf("%s/pixels\t%s\n%s/fnv\t%08x\n%s/unmap\t%08lx\n",name,samples,name,hash,name,hr);
}

static HRESULT end(const char *name) {
    HRESULT hr = CALL(rt,EndDraw,NULL,NULL);
    printf("%s/end\t%08lx\n",name,hr);
    return hr;
}

static void draw(ID2D1Image *image, float x, float y, const D2D1_RECT_F *rect, D2D1_COMPOSITE_MODE mode) {
    D2D1_POINT_2F point = {x,y};
    CALL(dc,DrawImage,image,&point,rect,D2D1_INTERPOLATION_MODE_LINEAR,mode);
}
