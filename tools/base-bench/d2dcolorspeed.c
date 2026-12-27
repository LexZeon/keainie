// SPDX-License-Identifier: MIT
// Learn「Color management effect」「ID2D1Bitmap1::Map」。首帧和后续每帧都等读回。
// 每次换输入，防止只测到整张结果的缓存。对照组画同尺寸的颜色矩阵。
#include "../nt-answers/d2dprobe.h"
#include "../nt-answers/d2dicc.h"

static HRESULT measure(BOOL color)
{
    const D2D1_SIZE_U size={1920,1080};
    D2D1_BITMAP_PROPERTIES1 p={{DXGI_FORMAT_B8G8R8A8_UNORM,D2D1_ALPHA_MODE_PREMULTIPLIED},96,96,0,NULL};
    ID2D1Bitmap1 *src[2]={0},*out=NULL,*cpu=NULL;
    ID2D1Effect *e=NULL;
    ID2D1Image *im=NULL;
    ID2D1RenderTarget *rt=(ID2D1RenderTarget *)dc;
    ID2D1ColorContext *a=NULL,*b=NULL;
    struct specimen_data icc;
    LARGE_INTEGER freq,begin,end;
    UINT *data=malloc(size.width*size.height*4);
    HRESULT hr=S_OK;
    if (!data) return E_OUTOFMEMORY;
    for (UINT k=0;k<2 && SUCCEEDED(hr);k++) {
        for (UINT i=0;i<size.width*size.height;i++) data[i]=0xff000000u|(i*257+k*32768);
        hr=CALL(dc,CreateBitmap,size,data,size.width*4,&p,&src[k]);
    }
    free(data);
    if (FAILED(hr)) goto done;
    p.bitmapOptions=D2D1_BITMAP_OPTIONS_TARGET;
    if (FAILED(hr=CALL(dc,CreateBitmap,size,NULL,0,&p,&out))) goto done;
    p.bitmapOptions=D2D1_BITMAP_OPTIONS_CPU_READ|D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
    if (FAILED(hr=CALL(dc,CreateBitmap,size,NULL,0,&p,&cpu))) goto done;
    if (FAILED(hr=CALL(dc,CreateEffect,color?&CLSID_D2D1ColorManagement:&CLSID_D2D1ColorMatrix,&e))) goto done;
    if (color) {
        specimen(&icc,DISPLAY);
        if (FAILED(hr=CALL(dc,CreateColorContext,D2D1_COLOR_SPACE_SRGB,NULL,0,&a))) goto done;
        if (FAILED(hr=CALL(dc,CreateColorContext,D2D1_COLOR_SPACE_CUSTOM,icc.b,icc.n,&b))) goto done;
        if (FAILED(hr=CALL(e,SetValue,0,D2D1_PROPERTY_TYPE_COLOR_CONTEXT,(BYTE *)&a,sizeof a))) goto done;
        if (FAILED(hr=CALL(e,SetValue,2,D2D1_PROPERTY_TYPE_COLOR_CONTEXT,(BYTE *)&b,sizeof b))) goto done;
    }
    CALL(e,GetOutput,&im);
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&begin);
    for (unsigned i=0;i<=100;i++) {
        D2D1_MAPPED_RECT m;
        CALL(e,SetInput,0,(ID2D1Image *)src[i%2],TRUE);
        CALL(dc,SetTarget,(ID2D1Image *)out);
        CALL(rt,BeginDraw);
        CALL(dc,DrawImage,im,NULL,NULL,D2D1_INTERPOLATION_MODE_LINEAR,D2D1_COMPOSITE_MODE_SOURCE_COPY);
        hr=CALL(rt,EndDraw,NULL,NULL);
        CALL(dc,SetTarget,NULL);
        if (FAILED(hr)) goto done;
        if (FAILED(hr=ID2D1Bitmap_CopyFromBitmap((ID2D1Bitmap *)cpu,NULL,(ID2D1Bitmap *)out,NULL))) goto done;
        if (FAILED(hr=CALL(cpu,Map,D2D1_MAP_OPTIONS_READ,&m))) goto done;
        QueryPerformanceCounter(&end);
        if (!i || i==100)
            printf("%s/%s\t%.3f ms %08x\n",color?labels[DISPLAY]:"matrix",i?"warm":"cold",
                1000.0*(end.QuadPart-begin.QuadPart)/freq.QuadPart/(i?i:1),((UINT *)m.bits)[960]);
        if (FAILED(hr=CALL(cpu,Unmap))) goto done;
        if (!i) QueryPerformanceCounter(&begin);
    }
done:
    DROP(im); DROP(e); DROP(a); DROP(b); DROP(cpu); DROP(out); DROP(src[0]); DROP(src[1]);
    return hr;
}

int main(void)
{
    HRESULT hr=E_FAIL;
    if (start()) {
        hr=measure(FALSE);
        printf("matrix\t%08lx\n",hr);
        hr=measure(TRUE);
    }
    printf("result\t%08lx\n",hr);
    finish();
    return FAILED(hr);
}
