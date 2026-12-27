// SPDX-License-Identifier: MIT
// Learn「Built-in Effects」「ID2D1Effect」「ID2D1DeviceContext::DrawImage」。
// gcc -O2 -static d2ddraw.c -o d2ddraw.exe -ld2d1 -ld3d11 -ldxguid -lole32
#include "d2dpixels.h"

// MinGW 的 C 声明里 ID2D1CommandList 是前置声明。Learn「ID2D1CommandList」。
struct Commands {
    ID2D1ImageVtbl base;
    HRESULT (WINAPI *Stream)(ID2D1CommandList *,ID2D1CommandSink *);
    HRESULT (WINAPI *Close)(ID2D1CommandList *);
};
struct ID2D1CommandList { const struct Commands *lpVtbl; };

static const char *format;
static char key[128];

static void bounds(ID2D1Image *image) {
    for (UINT world=0; world<2; world++) {
        D2D1_RECT_F r = {0};
        HRESULT hr = world ? CALL(dc,GetImageWorldBounds,image,&r)
                           : CALL(dc,GetImageLocalBounds,image,&r);
        UINT bits[4];
        memcpy(bits,&r,sizeof bits);
        printf("%s/%s\t%08lx %08x %08x %08x %08x\n",key,world?"world":"local",
               hr,bits[0],bits[1],bits[2],bits[3]);
    }
}

enum Variant { NORMAL, TWICE, REGION, MATRIX, DPI, MODE, LIST };

static void render(ID2D1Effect *e, enum Variant v, UINT mode) {
    ID2D1Image *image = NULL;
    CALL(e,GetOutput,&image);
    if (!image) { printf("%s/output\tnull\n",key); return; }
    D2D1_RECT_F rect = {4,3,24,29}, clip = {10,8,32,37};
    D2D1_MATRIX_3X2_F m = {.m11=1,.m22=0.75f,.m12=0.25f,.dx=6,.dy=3};
    D2D1_MATRIX_3X2_F identity = {.m11=1,.m22=1};
    ID2D1CommandList *list = NULL;
    HRESULT hr = S_OK;
    if (v==LIST) {
        hr = CALL(dc,CreateCommandList,&list);
        printf("%s/list\t%08lx\n",key,hr);
        if (SUCCEEDED(hr) && list) {
            CALL(dc,SetTarget,(ID2D1Image *)list);
            CALL(rt,BeginDraw);
            draw(image,3,1,NULL,0);
            hr = CALL(rt,EndDraw,NULL,NULL);
            CALL(dc,SetTarget,NULL);
            printf("%s/record\t%08lx\n",key,hr);
            if (SUCCEEDED(hr)) {
                hr = CALL(list,Close);
                printf("%s/close\t%08lx\n",key,hr);
            }
        }
        if (FAILED(hr) || !list) { DROP(list); DROP(image); return; }
    }
    CALL(rt,SetDpi,v==DPI ? 192 : 96,v==DPI ? 192 : 96);
    begin();
    if (v==MATRIX) {
        CALL(rt,SetTransform,&m);
        CALL(rt,PushAxisAlignedClip,&clip,D2D1_ANTIALIAS_MODE_ALIASED);
    }
    ID2D1Image *src = list ? (ID2D1Image *)list : image;
    bounds(src);
    if (v==MODE) draw((ID2D1Image *)input[1],8,8,NULL,0);
    if (v==REGION) draw(src,9.5f,12.25f,&rect,0);
    else if (v==TWICE || v==DPI) draw(src,0,0,NULL,0);
    else draw(src,16,16,NULL,mode);
    if (v==TWICE) draw(src,32,32,NULL,0);
    if (v==MATRIX) {
        CALL(rt,PopAxisAlignedClip);
        CALL(rt,SetTransform,&identity);
    }
    hr = end(key);
    CALL(rt,SetDpi,96,96);
    readback(key,hr);
    DROP(list);
    DROP(image);
}

static ID2D1Effect *create(const char *name, const CLSID *id, UINT n) {
    ID2D1Effect *e = NULL;
    HRESULT hr = CALL(dc,CreateEffect,id,&e);
    printf("%s/%s/create\t%08lx\n",key,name,hr);
    if (FAILED(hr) || !e) return NULL;
    if (CALL(e,GetInputCount)!=n) {
        hr = CALL(e,SetInputCount,n);
        printf("%s/%s/inputs\t%08lx\n",key,name,hr);
        if (FAILED(hr)) { DROP(e); return NULL; }
    }
    for (UINT j=0; j<n; j++) CALL(e,SetInput,j,(ID2D1Image *)input[j],TRUE);
    return e;
}

// 各效果页的属性表，序号按 D2D1_*_PROP。类型由属性声明决定，单独印设置结果。
static void set(ID2D1Effect *e, UINT i, const void *value, UINT size) {
    HRESULT hr = CALL(e,SetValue,i,D2D1_PROPERTY_TYPE_UNKNOWN,(const BYTE *)value,size);
    printf("%s/set%u\t%08lx\n",key,i,hr);
}
#define U(i,x) set(e,i,&(UINT){x},4)
#define F(i,...) set(e,i,(float[]){__VA_ARGS__},sizeof((float[]){__VA_ARGS__}))

// 「Histogram」：同时问画后 HistogramOutput 的桶，不能只看目标。
static void histogram(ID2D1Effect *e) {
    UINT bits[16] = {0};
    HRESULT hr = CALL(e,GetValue,2,D2D1_PROPERTY_TYPE_BLOB,(BYTE *)bits,sizeof bits);
    printf("%s/bins\t%08lx",key,hr);
    if (SUCCEEDED(hr)) for (UINT i=0; i<16; i++) printf(" %08x",bits[i]);
    puts("");
}

#define CASE(x,n,count) for (UINT k=0; k<(count); k++) { \
    snprintf(key,sizeof key,"%s/" #x "/%u",format,k); \
    ID2D1Effect *e = create(#x,&CLSID_D2D1##x,n); \
    if (!e) continue;
#define DONE render(e,NORMAL,0); DROP(e); }

static void builtin(void) {
    CASE(GaussianBlur,1,6) F(0,2.5f); U(1,k%3); U(2,k/3); DONE
    CASE(DirectionalBlur,1,2) F(0,3); F(1,35); U(3,k); DONE
    CASE(Shadow,1,1) F(0,2); F(1,0.25f,0,0.5f,0.75f); DONE
    CASE(ColorMatrix,1,1)
        F(0,0,1,0,0, 0,0,1,0, 1,0,0,0, 0,0,0,1, 0.125f,0,0,0);
    DONE
    CASE(Blend,2,D2D1_BLEND_MODE_DIVISION+1) U(0,k); DONE
    CASE(Composite,2,D2D1_COMPOSITE_MODE_MASK_INVERT+1) U(0,k); DONE
    CASE(ArithmeticComposite,2,2) F(0,0.5f,0.75f,0.25f,-0.125f); U(1,k); DONE
    CASE(Crop,1,2) F(0,3.25f,4,25.75f,22); U(1,k); DONE
    CASE(2DAffineTransform,1,D2D1_2DAFFINETRANSFORM_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC+1)
        U(0,k); F(2,0.75f,0.25f,-0.125f,1.125f,4.5f,1);
    DONE
    CASE(Scale,1,2) F(0,1.25f,0.625f); U(2,k ? 5 : 1); DONE
    CASE(Border,1,3) U(0,k); U(1,(k+1)%3); DONE
    CASE(Tile,1,1) F(0,2,3,15,21); DONE
    CASE(Saturation,1,2) F(0,k ? 1.75f : 0.25f); DONE
    CASE(HueRotation,1,1) F(0,65); DONE
    CASE(Brightness,1,1) F(0,0.875f,1); F(1,0.125f,0); DONE
    CASE(Grayscale,1,1) DONE
    CASE(Invert,1,1) DONE
    CASE(Exposure,1,2) F(0,k ? 1 : -1); DONE
    CASE(GammaTransfer,1,1) F(1,2); F(5,0.5f); F(10,0.125f); DONE
    CASE(TableTransfer,1,1) F(0,0,0.75f,0.5f,1); F(4,1,0); DONE
    CASE(DiscreteTransfer,1,1) F(0,0,0.75f,0.5f,1); F(4,1,0); DONE
    CASE(LinearTransfer,1,1) F(0,0.125f); F(1,0.75f); F(4,0.25f); DONE
    CASE(Morphology,1,2) U(0,k); U(1,5); U(2,3); DONE
    CASE(Flood,0,1) F(0,0.25f,0.75f,1,0.5f); DONE
    CASE(DisplacementMap,2,1) F(0,9); U(1,0); U(2,1); DONE
    CASE(Histogram,1,1)
        U(0,16); U(1,0); render(e,NORMAL,0); histogram(e); DROP(e);
    }
    CASE(Opacity,1,1) F(0,0.375f); DONE
    CASE(Premultiply,1,1) DONE
    CASE(UnPremultiply,1,1) DONE
    CASE(Turbulence,0,2) F(1,32,32); F(2,0.1f,0.2f); U(3,3); U(4,17); U(5,k); DONE
    CASE(ConvolveMatrix,1,2)
        U(2,3); U(3,3); F(4,0,-1,0,-1,5,-1,0,-1,0); U(9,k);
    DONE
    CASE(DistantDiffuse,1,1) F(0,35); F(1,50); F(3,4); DONE
    CASE(DistantSpecular,1,1) F(0,35); F(1,50); F(2,8); F(4,4); DONE
    CASE(PointDiffuse,1,1) F(0,8,12,20); F(2,4); DONE
    CASE(PointSpecular,1,1) F(0,8,12,20); F(1,8); F(3,4); DONE
}

static void link_effect(ID2D1Effect *to, ID2D1Effect *from) {
    ID2D1Image *image = NULL;
    CALL(from,GetOutput,&image);
    CALL(to,SetInput,0,image,TRUE);
    DROP(image);
}

static void graphs(void) {
    snprintf(key,sizeof key,"%s/graph",format);
    ID2D1Effect *e = create("saturation",&CLSID_D2D1Saturation,1);
    if (!e) return;
    F(0,0.375f);
    ID2D1Effect *b = create("blur",&CLSID_D2D1GaussianBlur,1);
    ID2D1Effect *c = create("shadow",&CLSID_D2D1Shadow,1);
    if (b && c) {
        link_effect(b,e);
        link_effect(c,b);
        render(c,NORMAL,0);
    }
    DROP(c);
    DROP(b);
    const char *labels[] = {"first","twice","region","matrix_clip","dpi192","mode","list"};
    for (UINT i=0; i<ARRAYSIZE(labels); i++) {
        UINT n = i==MODE ? D2D1_COMPOSITE_MODE_MASK_INVERT+1 : 1;
        for (UINT j=0; j<n; j++) {
            snprintf(key,sizeof key,"%s/%s/%u",format,labels[i],j);
            render(e,i,j);
        }
    }
    CALL(e,SetInput,0,(ID2D1Image *)input[1],TRUE);
    snprintf(key,sizeof key,"%s/replaced",format);
    render(e,NORMAL,0);
    DROP(e);
}

#ifdef D2D_MORE_BOUNDS
// d2ddraw 的软边有左右差一的情形。固定输入，逐个变标准差、优化和角度，
// 分别问单节点范围，避免把串联后的总扩边错算到某一个节点上。
static void more_bounds(void) {
    static const float sigma[]={0,0.5f,1,1.5f,2,2.5f,3,3.5f,4,5,6,8,10};
    static const float angle[]={0,30,35,45,60,90,135};
    const CLSID *ids[]={&CLSID_D2D1GaussianBlur,&CLSID_D2D1Shadow,&CLSID_D2D1DirectionalBlur};
    const char *names[]={"GaussianBlur","Shadow","DirectionalBlur"};
    CALL(dc,SetTarget,(ID2D1Image *)target);
    for (UINT m=0; m<3; ++m) for (UINT opt=0; opt<3; ++opt)
        for (UINT i=0; i<ARRAYSIZE(sigma); ++i)
            for (UINT j=0; j<(m==2 ? ARRAYSIZE(angle) : 1); ++j) {
                snprintf(key,sizeof key,"extent/%s/%u/%u/%u",names[m],opt,(UINT)(2*sigma[i]),(UINT)angle[j]);
                ID2D1Effect *e=create(names[m],ids[m],1);
                if (!e) continue;
                F(0,sigma[i]);
                if (m==2) F(1,angle[j]);
                U(m==0 ? 1 : 2,opt);
                ID2D1Image *image=NULL;
                CALL(e,GetOutput,&image);
                if (image) bounds(image);
                DROP(image);
                DROP(e);
            }
}
#endif

int main(void) {
#ifdef D2D_MORE_BOUNDS
    if (start()) {
        if (surfaces("extent",DXGI_FORMAT_B8G8R8A8_UNORM)) more_bounds();
        cleanup();
    }
    return finish();
#endif
    if (start()) for (UINT k=0; k<2; k++) {
        format = k ? "rgba16f" : "bgra8";
        if (surfaces(format,k ? DXGI_FORMAT_R16G16B16A16_FLOAT : DXGI_FORMAT_B8G8R8A8_UNORM)) {
            builtin();
            graphs();
        }
        cleanup();
    }
    return finish();
}
