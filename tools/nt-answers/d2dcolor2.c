// SPDX-License-Identifier: MIT
// Learn「Color management effect」「Controlling precision and numerical clamping」。
// 不带参数问短题，带参数仍可问一段或一对。每行先印题名。
#include "d2dprobe.h"
#include <d2d1_3.h>
#include <wincodec.h>
#include "d2dicc.h"
#include "d2dcolor2-points.h"
#define SLOT(o,n,r,...) ((r (WINAPI *)(void *, ##__VA_ARGS__))(*(void ***)(o))[n])
#define SET(e,k,v) CALL(e,SetValue,k,D2D1_PROPERTY_TYPE_UNKNOWN,(const BYTE *)&(v),sizeof(v))
static ID2D1Bitmap1 *src[2],*out,*cpu;
static unsigned half;
static const char *const other[]={"srgb","scrgb","wic","exif1","exif2","dx0","dx1","dx2","dx3",
                                  "dx12","dx14","dx17","simple0","simple1","simple2","unset"};
#define COUNT (SPECIMENS+sizeof(other)/sizeof(*other))
static const char *label(unsigned i) { return i<SPECIMENS?labels[i]:other[i-SPECIMENS]; }

// d2dcolor1 和 d2dget 的公开方法次序。只取类型和长度，不读系统配置。
static ID2D1ColorContext *context(unsigned i)
{
    struct specimen_data s;
    ID2D1ColorContext *c=NULL;
    const char *name=label(i);
    HRESULT hr;
    if (!strcmp(name,"unset")) return NULL;
    printf("create/%s\t",name);
    if (i<SPECIMENS) {
        specimen(&s,i);
        hr=CALL(dc,CreateColorContext,D2D1_COLOR_SPACE_CUSTOM,s.b,s.n,&c);
    } else if (i<SPECIMENS+2)
        hr=CALL(dc,CreateColorContext,i==SPECIMENS?D2D1_COLOR_SPACE_SRGB:D2D1_COLOR_SPACE_SCRGB,NULL,0,&c);
    else if (i<SPECIMENS+5) {
        IWICImagingFactory *f=NULL;
        IWICColorContext *w=NULL;
        hr=CoCreateInstance(&CLSID_WICImagingFactory,NULL,CLSCTX_INPROC_SERVER,&IID_IWICImagingFactory,(void **)&f);
        if (SUCCEEDED(hr)) hr=CALL(f,CreateColorContext,&w);
        if (SUCCEEDED(hr)) {
            specimen(&s,DISPLAY);
            hr=i==SPECIMENS+2?CALL(w,InitializeFromMemory,s.b,s.n):CALL(w,InitializeFromExifColorSpace,i-SPECIMENS-2);
        }
        printf("wic=%08lx ",hr);
        if (SUCCEEDED(hr)) hr=SLOT(dc,61,HRESULT,void *,void *)(dc,w,&c);
        DROP(w); DROP(f);
    } else {
        ID2D1DeviceContext5 *d=NULL;
        ID2D1ColorContext1 *v=NULL;
        hr=IUnknown_QueryInterface((IUnknown *)dc,&IID_ID2D1DeviceContext5,(void **)&d);
        if (SUCCEEDED(hr)) {
            if (*name=='d')
                hr=SLOT(d,117,HRESULT,UINT,ID2D1ColorContext1 **)(d,atoi(name+2),&v);
            else {
                D2D1_SIMPLE_COLOR_PROFILE p={{.68f,.32f},{.265f,.69f},{.15f,.06f},{.95047f,1.08883f},atoi(name+6)};
                hr=SLOT(d,118,HRESULT,const D2D1_SIMPLE_COLOR_PROFILE *,ID2D1ColorContext1 **)(d,&p,&v);
            }
            c=(ID2D1ColorContext *)v;
        }
        DROP(d);
    }
    printf("%08lx",hr);
    if (SUCCEEDED(hr) && c) printf(" %u %u",SLOT(c,4,UINT)(c),SLOT(c,5,UINT)(c));
    puts("");
    return SUCCEEDED(hr)?c:NULL;
}

static HRESULT surfaces(void)
{
    D2D1_BITMAP_PROPERTIES1 p={{DXGI_FORMAT_R32G32B32A32_FLOAT,D2D1_ALPHA_MODE_PREMULTIPLIED},96,96,0,NULL};
    D2D1_SIZE_U size={16,1};
    HRESULT hr;
    for (unsigned a=0;a<2;a++) {
        float row[16][4];
        memcpy(row,colors,sizeof row);
        if (!a) for (unsigned i=0;i<16;i++) for (unsigned j=0;j<3;j++) row[i][j]*=row[i][3];
        if (FAILED(hr=CALL(dc,CreateBitmap,size,row,sizeof row,&p,&src[a]))) return hr;
    }
    p.pixelFormat.format=half?DXGI_FORMAT_R16G16B16A16_FLOAT:DXGI_FORMAT_B8G8R8A8_UNORM;
    p.bitmapOptions=D2D1_BITMAP_OPTIONS_TARGET;
    if (FAILED(hr=CALL(dc,CreateBitmap,size,NULL,0,&p,&out))) return hr;
    p.bitmapOptions=D2D1_BITMAP_OPTIONS_CPU_READ|D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
    return CALL(dc,CreateBitmap,size,NULL,0,&p,&cpu);
}

static void render(ID2D1Effect *e)
{
    ID2D1Image *image=NULL;
    ID2D1RenderTarget *rt=(ID2D1RenderTarget *)dc;
    D2D1_MAPPED_RECT m;
    HRESULT hr;
    CALL(e,GetOutput,&image);
    CALL(dc,SetTarget,(ID2D1Image *)out);
    CALL(rt,BeginDraw);
    CALL(rt,Clear,NULL);
    CALL(dc,DrawImage,image,NULL,NULL,D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,D2D1_COMPOSITE_MODE_SOURCE_COPY);
    hr=CALL(rt,EndDraw,NULL,NULL);
    CALL(dc,SetTarget,NULL);
    DROP(image);
    printf(" end=%08lx",hr);
    if (FAILED(hr)) return;
    hr=ID2D1Bitmap_CopyFromBitmap((ID2D1Bitmap *)cpu,NULL,(ID2D1Bitmap *)out,NULL);
    if (SUCCEEDED(hr)) hr=CALL(cpu,Map,D2D1_MAP_OPTIONS_READ,&m);
    printf(" map=%08lx",hr);
    if (FAILED(hr)) return;
    for (unsigned i=0;i<64;i++) {
        if (!(i%4)) putchar(' ');
        if (half) printf("%04x",m.bits[i*2]+256*m.bits[i*2+1]);
        else printf("%02x",m.bits[i]);
    }
    printf(" unmap=%08lx",CALL(cpu,Unmap));
}

static void pair(unsigned x, unsigned y, ID2D1ColorContext *a, ID2D1ColorContext *b, int intents)
{
    // d2dprops 的六个序号。两端的意图分别设，另问不同意图的黑点。
    for (UINT i=0;i<4;i++) for (UINT j=0;j<4;j++) for (UINT mode=1;mode<=2;mode++) for (UINT q=0;q<3;q++) {
        ID2D1Effect *e=NULL;
        if (intents>=0 ? (unsigned)intents!=4*i+j : i!=j && x!=BLACK && y!=BLACK && x!=LUT && y!=LUT && x!=AB && y!=AB) continue;
        printf("%s/%s/%u/%u/%u/%u/%u\t",label(x),label(y),half,i,j,mode,q);
        HRESULT hr=CALL(dc,CreateEffect,&CLSID_D2D1ColorManagement,&e);
        printf("%08lx",hr);
        if (SUCCEEDED(hr)) {
            CALL(e,SetInput,0,(ID2D1Image *)src[mode-1],TRUE);
            printf(" %08lx",SET(e,0,a)); printf(" %08lx",SET(e,1,i));
            printf(" %08lx",SET(e,2,b)); printf(" %08lx",SET(e,3,j));
            printf(" %08lx",SET(e,4,mode)); printf(" %08lx",SET(e,5,q));
            render(e);
        }
        puts(""); DROP(e);
    }
}

static void precision(void)
{
    // Color matrix effect。第二层把越界值搬回来，近中灰的一格变化另用放大镜看。
    for (UINT k=0;k<6;k++) {
        printf("support/%u/%u\t%d\n",half,k,SLOT(dc,69,BOOL,UINT)(dc,k));
        for (UINT n=0;n<3;n++) {
            ID2D1Image *im=NULL;
            ID2D1Effect *e=NULL,*f=NULL;
            float m[20]={1.25f,0,0,0, 0,1.25f,0,0, 0,0,1.25f,0, 0,0,0,1, -.12499f,-.125f,-.12501f,0};
            printf("precision/%u/%u/%u\t",half,k,n);
            HRESULT hr=CALL(dc,CreateEffect,&CLSID_D2D1ColorMatrix,&e);
            printf("%08lx",hr);
            if (SUCCEEDED(hr)) {
                CALL(e,SetInput,0,(ID2D1Image *)src[0],TRUE);
                printf(" %08lx",SET(e,0,m));
                printf(" %08lx",SET(e,D2D1_PROPERTY_PRECISION,k));
                if (!n) render(e);
                else {
                    hr=CALL(dc,CreateEffect,&CLSID_D2D1ColorMatrix,&f);
                    printf(" %08lx",hr);
                    if (SUCCEEDED(hr)) {
                        CALL(e,GetOutput,&im); CALL(f,SetInput,0,im,TRUE);
                        m[0]=m[5]=m[10]=n==1?.25f:8192;
                        m[16]=m[17]=m[18]=n==1?.25f:-4095.5f;
                        printf(" %08lx",SET(f,0,m));
                        render(f);
                    }
                }
            }
            puts(""); DROP(im); DROP(f); DROP(e);
        }
    }
}

// d2dcolor2 的长题按分支各留一对。意图先源后目标，每对仍问两格式、两种 alpha 和三种质量。
static const struct { const char *a,*b; unsigned i,j; } cases[]={
    {"srgb","display",0,0}, {"scrgb","display",0,0}, {"display","scrgb",1,1},
    {"srgb","scrgb",0,0}, {"scrgb","srgb",3,3}, {"srgb","srgb",1,1},
    {"unset","adobe",1,1}, {"display","unset",3,3}, {"wic","exif1",1,1},
    {"exif2","lut",3,3}, {"srgb","exif2",3,3}, {"exif2","simple2",1,1},
    // 长题中半浮点差约 .00403 或八位差 2的两类也留在回归里。
    {"g22","srgb",3,3}, {"p0","exif2",3,3},
    {"g18","g22",3,3}, {"g22","g18",1,1}, {"g22","g22",0,0},
    {"p1","p0",1,1}, {"p0","p1",2,2}, {"p2","p2",1,1},
    {"p3","p4",0,0}, {"p4","p3",3,3}, {"t256","t4096",1,1}, {"t4096","t256",0,0},
    {"gray","g22",0,0}, {"display","gray",2,2}, {"gray","lut",1,1},
    {"lut","display",1,0}, {"lut","display",0,1}, {"lut","lut",2,3}, {"ab","adobe",3,3},
    {"display","ab",0,1}, {"black","black",0,1}, {"black","black",1,0},
    {"black","srgb",3,2}, {"black","g22",0,0}, {"scrgb","black",0,3},
    {"srgb","dx0",0,0}, {"srgb","dx1",1,1}, {"g22","dx2",1,1}, {"scrgb","dx3",1,1},
    {"scrgb","dx12",1,1}, {"scrgb","dx14",0,0}, {"display","dx17",3,3},
    {"scrgb","simple0",1,1}, {"lut","simple1",1,1}, {"scrgb","simple2",1,1}
};

static unsigned find_label(const char *name)
{
    for (unsigned i=0;i<COUNT;i++) if (!strcmp(label(i),name)) return i;
    return COUNT;
}

static int ready(ID2D1ColorContext **c,unsigned i)
{
    return i<COUNT && (c[i] || i==COUNT-1);
}

int main(int argc,char **argv)
{
    unsigned x=COUNT,y=COUNT;
    setvbuf(stdout,NULL,_IONBF,0);
    int brief=argc==1;
    if (argc>3) return 2;
    if (!brief) x=find_label(argv[1]);
    if (argc==3) y=find_label(argv[2]);
    if ((!brief && x==COUNT && strcmp(argv[1],"precision")) || (argc==3 && y==COUNT)) return 2;
    if (!start()) return finish();
    ID2D1ColorContext *c[COUNT]={0};
    if (brief || x<COUNT) for (unsigned i=0;i<COUNT;i++)
        if (i==x || i==y || (y==COUNT && (i<SHORT_ICC || i>=SPECIMENS))) c[i]=context(i);
    for (half=0;half<2;half++) {
        HRESULT hr=surfaces();
        printf("bitmaps/%u\t%08lx\n",half,hr);
        if (SUCCEEDED(hr)) {
            if (brief) {
                precision();
                for (unsigned k=0;k<ARRAYSIZE(cases);k++) {
                    unsigned a=find_label(cases[k].a), b=find_label(cases[k].b);
                    if (ready(c,a) && ready(c,b)) pair(a,b,c[a],c[b],4*cases[k].i+cases[k].j);
                }
            }
            else if (x==COUNT) precision();
            else if (c[x] || x==COUNT-1) for (unsigned i=0;i<COUNT;i++)
                if ((c[i] || i==COUNT-1) && (i==y || y==COUNT)) pair(x,i,c[x],c[i],-1);
        }
        DROP(src[0]); DROP(src[1]); DROP(cpu); DROP(out);
        src[0]=src[1]=cpu=out=NULL;
    }
    for (unsigned i=0;i<COUNT;i++) DROP(c[i]);
    return finish();
}
