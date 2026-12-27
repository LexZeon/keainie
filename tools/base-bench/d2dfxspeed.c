// SPDX-License-Identifier: MIT
// Learn「Color matrix effect」「ID2D1Bitmap1::Map」。预热后每帧改最里面的矩阵，末尾读回等 GPU。
// gcc -O2 -static d2dfxspeed.c -o d2dfxspeed.exe -ld2d1 -ld3d11 -ldxguid -lole32
#include "../nt-answers/d2dprobe.h"

static HRESULT measure(UINT depth, UINT w, UINT h, UINT frames)
{
    D2D1_BITMAP_PROPERTIES1 p={{DXGI_FORMAT_B8G8R8A8_UNORM,D2D1_ALPHA_MODE_PREMULTIPLIED},96,96,0,NULL};
    D2D1_SIZE_U size={w,h};
    ID2D1Bitmap1 *src=NULL,*dst=NULL,*cpu=NULL;
    ID2D1Effect *first=NULL;
    ID2D1Image *image=NULL;
    ID2D1RenderTarget *rt=(ID2D1RenderTarget *)dc;
    LARGE_INTEGER freq,begin,end;
    UINT *data=malloc(w*h*4);
    HRESULT hr;
    if (!data) return E_OUTOFMEMORY;
    for (UINT i=0;i<w*h;i++) data[i]=0xff000000u | (i*257);
    hr=CALL(dc,CreateBitmap,size,data,w*4,&p,&src);
    free(data);
    if (FAILED(hr)) goto done;
    p.bitmapOptions=D2D1_BITMAP_OPTIONS_TARGET;
    if (FAILED(hr=CALL(dc,CreateBitmap,size,NULL,0,&p,&dst))) goto done;
    p.bitmapOptions=D2D1_BITMAP_OPTIONS_CPU_READ|D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
    if (FAILED(hr=CALL(dc,CreateBitmap,size,NULL,0,&p,&cpu))) goto done;
    image=(ID2D1Image *)src;
    IUnknown_AddRef((IUnknown *)src);
    for (UINT i=0;i<depth;i++) {
        ID2D1Effect *e=NULL;
        if (FAILED(hr=CALL(dc,CreateEffect,&CLSID_D2D1ColorMatrix,&e))) goto done;
        CALL(e,SetInput,0,image,TRUE);
        DROP(image);
        CALL(e,GetOutput,&image);
        if (!i) first=e; else DROP(e);
    }
    QueryPerformanceFrequency(&freq);
    for (UINT i=0;i<=frames;i++) {
        D2D1_MATRIX_5X4_F m={{{i%2?.75f:1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1, 0,0,0,0}}};
        if (FAILED(hr=CALL(first,SetValue,0,D2D1_PROPERTY_TYPE_MATRIX_5X4,(BYTE *)&m,sizeof m))) goto done;
        CALL(dc,SetTarget,(ID2D1Image *)dst);
        CALL(rt,BeginDraw);
        CALL(dc,DrawImage,image,NULL,NULL,D2D1_INTERPOLATION_MODE_LINEAR,D2D1_COMPOSITE_MODE_SOURCE_COPY);
        hr=CALL(rt,EndDraw,NULL,NULL);
        CALL(dc,SetTarget,NULL);
        if (FAILED(hr)) goto done;
        if (!i || i==frames) {
            D2D1_MAPPED_RECT map;
            if (FAILED(hr=ID2D1Bitmap_CopyFromBitmap((ID2D1Bitmap *)cpu,NULL,(ID2D1Bitmap *)dst,NULL))) goto done;
            if (FAILED(hr=CALL(cpu,Map,D2D1_MAP_OPTIONS_READ,&map))) goto done;
            QueryPerformanceCounter(&end);
            if (i) printf("matrix/%u/%ux%u/%u\t%.3f ms %08x\n",depth,w,h,frames,
                    1000.0*(end.QuadPart-begin.QuadPart)/freq.QuadPart,((UINT *)map.bits)[w/2]);
            if (FAILED(hr=CALL(cpu,Unmap))) goto done;
            QueryPerformanceCounter(&begin);
        }
    }
done:
    DROP(image); DROP(first); DROP(cpu); DROP(dst); DROP(src);
    return hr;
}

int main(void)
{
    HRESULT hr=E_FAIL;
    if (start()) {
        hr=measure(8,256,256,200);
        if (SUCCEEDED(hr)) hr=measure(25,256,256,200);
        if (SUCCEEDED(hr)) hr=measure(8,1920,1080,200);
    }
    printf("result\t%08lx\n",hr);
    finish();
    return FAILED(hr);
}
