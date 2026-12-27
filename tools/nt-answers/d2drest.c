// SPDX-License-Identifier: MIT
// Microsoft Learn 的 ID2D1DeviceContext 到 5、ID2D1CommandList、ID2D1SvgDocument。
// 和 d2dcolor1 一样，MinGW 缺 C 声明的按公开方法顺序调。只画到 WIC。
// -ld2d1 -ldxguid -luuid -lole32 -lwindowscodecs -ldwrite
#define COBJMACROS
#include <stdio.h>
#include <initguid.h>
#include <d2d1_3.h>
#include <dwrite.h>
#include <d2d1effects.h>
#include <wincodec.h>
#define SLOT(o,n,r,...) ((r (WINAPI *)(void *, ##__VA_ARGS__))(*(void ***)(o))[n])
#define DROP(o) IUnknown_Release((IUnknown *)(o))
#define ASK(k,x) printf(k "\t%08lx\n",(HRESULT)(x))
// 每项由 d2drest.cmd 单独启动。按名字选择，避免前一项失败挡住后面的题。
static const char *section;
static BOOL ask(const char *name) { return !strcmp(section,name); }
static IWICImagingFactory *wic;
static IWICBitmap *page;
static ID2D1RenderTarget *rt;
static ID2D1DeviceContext *dc;
static ID2D1Bitmap *bmp;
static ID2D1SolidColorBrush *red;
static D2D1_MATRIX_3X2_F matrix = {{{1,.25f,-.5f,2,3,4}}}, identity = {{{1,0,0,1,0,0}}};
static D2D1_COLOR_F color = {1,.25f,0,.5f};

static void start(void)
{
    ID2D1RenderTarget_BeginDraw(rt);
    ID2D1RenderTarget_Clear(rt,NULL);
}
static void sample(const char *name)
{
    printf("%s\t%08lx",name,ID2D1RenderTarget_EndDraw(rt,NULL,NULL));
    for (int y=4;y<32;y+=8) for (int x=4;x<32;x+=8)
    {
        WICRect r={x,y,1,1};
        DWORD v=0;
        HRESULT hr=IWICBitmap_CopyPixels(page,&r,4,4,(BYTE *)&v);
        printf(" %08lx",FAILED(hr)?(DWORD)hr:v);
    }
    puts("");
}
// Learn IWICPixelFormatInfo::GetColorContext。单独问，不用 Direct2D 设备。
static void profile(const char *key, const GUID *id)
{
    IWICComponentInfo *info=NULL;
    IWICPixelFormatInfo *fmt=NULL;
    IWICColorContext *wc=NULL;
    WICColorContextType type=0;
    UINT size=0;
    HRESULT hr=IWICImagingFactory_CreateComponentInfo(wic,id,&info);
    if (SUCCEEDED(hr)) hr=IWICComponentInfo_QueryInterface(info,&IID_IWICPixelFormatInfo,(void **)&fmt);
    if (SUCCEEDED(hr)) hr=IWICPixelFormatInfo_GetColorContext(fmt,&wc);
    if (wc)
    {
        IWICColorContext_GetType(wc,&type);
        IWICColorContext_GetProfileBytes(wc,0,NULL,&size);
        DROP(wc);
    }
    printf("profile/%s\t%08lx %u %u\n",key,hr,type,size);
    if (fmt) DROP(fmt);
    if (info) DROP(info);
}
static void formats(ID2D1Factory *f)
{
#define F(n,b) {#n,&GUID_WICPixelFormat##n,b}
    static const struct {const char *key; const GUID *id; UINT bytes;} table[]={
        F(32bppPBGRA,4),F(32bppBGR,4),F(32bppPRGBA,4),F(8bppAlpha,1),F(8bppGray,1),
        F(64bppRGB,8),F(64bppRGBHalf,8),F(64bppPRGBA,8),F(64bppPRGBAHalf,8),F(64bppRGBA,8),F(64bppRGBAHalf,8),
        F(128bppPRGBAFloat,16),F(128bppRGBAFloat,16),F(128bppRGBFloat,16),F(32bppCMYK,4)};
    for (UINT i=0;i<ARRAYSIZE(table);i++)
    {
        if (ask("profile")) { profile(table[i].key,table[i].id); continue; }
        if (!ask(table[i].key)) continue;
        IWICBitmap *b=NULL;
        HRESULT hr=IWICImagingFactory_CreateBitmap(wic,33,32,table[i].id,WICBitmapCacheOnLoad,&b);
        printf("wic/%s\t%08lx\n",table[i].key,hr);
        if (FAILED(hr)) continue;
        for (int j=0;j<3;j++)
        {
            D2D1_RENDER_TARGET_PROPERTIES p={0};
            ID2D1RenderTarget *t=NULL;
            p.dpiX=p.dpiY=96;
            if (j==1) p.pixelFormat.alphaMode=D2D1_ALPHA_MODE_IGNORE;
            if (j==2) p.pixelFormat=(D2D1_PIXEL_FORMAT){DXGI_FORMAT_A8_UNORM,D2D1_ALPHA_MODE_PREMULTIPLIED};
            hr=ID2D1Factory_CreateWicBitmapRenderTarget(f,b,&p,&t);
            printf("target/%s/%d\t%08lx",table[i].key,j,hr);
            if (SUCCEEDED(hr))
            {
                BYTE v[16]={0};
                WICRect r={4,4,1,1};
                // Learn GetPixelFormat 返回结构。Windows C++ ABI 在 this 后传结果地址。
                D2D1_PIXEL_FORMAT fmt={0};
                SLOT(t,50,D2D1_PIXEL_FORMAT *,D2D1_PIXEL_FORMAT *)(t,&fmt);
                ID2D1RenderTarget_BeginDraw(t);
                ID2D1RenderTarget_Clear(t,&color);
                hr=ID2D1RenderTarget_EndDraw(t,NULL,NULL);
                printf(" %u %u %08lx %08lx ",fmt.format,fmt.alphaMode,hr,IWICBitmap_CopyPixels(b,&r,16,16,v));
                for (UINT k=0;k<table[i].bytes;k++) printf("%02x",v[k]);
                DROP(t);
            }
            puts("");
        }
        DROP(b);
    }
}
static void rect(const char *key,UINT i,HRESULT hr,D2D1_RECT_F *r)
{
    printf("%s/%u\t%08lx %g %g %g %g\n",key,i,hr,r->left,r->top,r->right,r->bottom);
}
static void bounds(const char *key,void *image)
{
    for (UINT i=0;i<4;i++)
    {
        D2D1_RECT_F r={0};
        ID2D1DeviceContext_SetUnitMode(dc,i/2);
        ID2D1RenderTarget_SetTransform(rt,&matrix);
        HRESULT hr=SLOT(dc,70+i%2,HRESULT,void *,void *)(dc,image,&r);
        rect(key,i,hr,&r);
    }
    ID2D1RenderTarget_SetTransform(rt,&identity);
    ID2D1DeviceContext_SetUnitMode(dc,0);
}
// Learn CreateGlyphRunAnalysis、GetAlphaTextureBounds。第一种字体因机器而异，
// 同时问字形度量、纹理边和世界边，区分字体、测量模式和变换带来的差别。
static void grid(IDWriteFactory *f,DWRITE_GLYPH_RUN run)
{
    D2D1_MATRIX_3X2_F transforms[]={identity,{{{2,0,0,2,0,0}}},{{{0,1,-1,0,0,0}}},matrix};
    DWRITE_RENDERING_MODE modes[]={DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC,
            DWRITE_RENDERING_MODE_GDI_CLASSIC,DWRITE_RENDERING_MODE_GDI_NATURAL};
    DWRITE_FONT_METRICS font;
    DWRITE_GLYPH_METRICS g[2]={0};
    IDWriteFontFace_GetMetrics(run.fontFace,&font);
    ASK("metrics",IDWriteFontFace_GetDesignGlyphMetrics(run.fontFace,run.glyphIndices,2,g,FALSE));
    for (UINT i=0;i<2;i++) printf("design/%u\t%u %u %d %u %d %d %u %d %d\n",i,font.designUnitsPerEm,
            run.glyphIndices[i],g[i].leftSideBearing,g[i].advanceWidth,g[i].rightSideBearing,
            g[i].topSideBearing,g[i].advanceHeight,g[i].bottomSideBearing,g[i].verticalOriginY);
    for (UINT t=0;t<ARRAYSIZE(transforms);t++)
    {
        ID2D1RenderTarget_SetTransform(rt,transforms+t);
        for (UINT i=0;i<9;i++)
        {
            IDWriteGlyphRunAnalysis *a=NULL;
            RECT pixels={0};
            D2D1_RECT_F r={0};
            run.bidiLevel=i/3==1; run.isSideways=i/3==2;
            HRESULT hr=SLOT(dc,72,HRESULT,D2D1_POINT_2F,void *,UINT,void *)(dc,(D2D1_POINT_2F){4,20},&run,i%3,&r);
            rect("world",9*t+i,hr,&r);
            hr=IDWriteFactory_CreateGlyphRunAnalysis(f,&run,1,(const DWRITE_MATRIX *)(transforms+t),
                    modes[i%3],i%3,4,20,&a);
            if (SUCCEEDED(hr)) hr=IDWriteGlyphRunAnalysis_GetAlphaTextureBounds(a,DWRITE_TEXTURE_CLEARTYPE_3x1,&pixels);
            printf("texture/%u\t%08lx %ld %ld %ld %ld\n",9*t+i,hr,pixels.left,pixels.top,pixels.right,pixels.bottom);
            if (a) DROP(a);
        }
    }
}
static void glyphs(void)
{
    IDWriteFactory *f=NULL;
    IDWriteFontCollection *fonts=NULL;
    IDWriteFontFamily *family=NULL;
    IDWriteFont *font=NULL;
    IDWriteFontFace *face=NULL;
    HRESULT hr=DWriteCreateFactory(0,&IID_IDWriteFactory,(IUnknown **)&f);
    if (SUCCEEDED(hr)) hr=IDWriteFactory_GetSystemFontCollection(f,&fonts,FALSE);
    if (SUCCEEDED(hr)) hr=IDWriteFontCollection_GetFontFamily(fonts,0,&family);
    if (SUCCEEDED(hr)) hr=IDWriteFontFamily_GetFirstMatchingFont(family,400,5,0,&font);
    if (SUCCEEDED(hr)) hr=IDWriteFont_CreateFontFace(font,&face);
    ASK("font",hr);
    if (face)
    {
        UINT32 chars[]={65,66}; UINT16 ids[2]={0};
        FLOAT adv[]={13,15}; DWRITE_GLYPH_OFFSET off[]={{1,2},{-1,3}};
        DWRITE_GLYPH_RUN run={face,18,2,ids,adv,off,FALSE,0};
        IDWriteFontFace_GetGlyphIndices(face,chars,2,ids);
        ID2D1RenderTarget_SetTransform(rt,&matrix);
        if (ask("glyphgrid")) grid(f,run);
        else for (UINT i=0;i<12;i++)
        {
            D2D1_RECT_F r={0};
            run.bidiLevel=i/3==1; run.isSideways=i/3==2; run.glyphCount=i/3==3?0:2;
            hr=SLOT(dc,72,HRESULT,D2D1_POINT_2F,void *,UINT,void *)(dc,(D2D1_POINT_2F){4,20},&run,i%3,&r);
            rect("glyph",i,hr,&r);
        }
        ID2D1RenderTarget_SetTransform(rt,&identity);
        DROP(face);
    }
    if (font) DROP(font);
    if (family) DROP(family);
    if (fonts) DROP(fonts);
    if (f) DROP(f);
}
static void draw(void *img)
{
    ID2D1DeviceContext_DrawImage(dc,(ID2D1Image *)img,NULL,NULL,1,0);
}
// d2dnest 的均衡软边模糊。单列问核的形状，半平面问核尾部从哪一列开始有覆盖。
static void blur(void)
{
    D2D1_BITMAP_PROPERTIES p={{DXGI_FORMAT_B8G8R8A8_UNORM,D2D1_ALPHA_MODE_PREMULTIPLIED},96,96};
    float sigma=2.5f;
    for (UINT i=0;i<2;i++)
    {
        ID2D1Effect *fx=NULL;
        ID2D1Bitmap *input=NULL;
        ID2D1Image *output=NULL;
        DWORD data[32][33]={0},row[33]={0};
        WICRect rect={0,16,33,1};
        for (UINT y=0;y<32;y++) for (UINT x=16;x<(i?33:17);x++) data[y][x]=0xffffffff;
        HRESULT hr=ID2D1RenderTarget_CreateBitmap(rt,((D2D1_SIZE_U){33,32}),data,sizeof(row),&p,&input);
        if (SUCCEEDED(hr)) hr=ID2D1DeviceContext_CreateEffect(dc,&CLSID_D2D1GaussianBlur,&fx);
        if (SUCCEEDED(hr)) hr=SLOT(fx,9,HRESULT,UINT,UINT,const BYTE *,UINT)(fx,0,D2D1_PROPERTY_TYPE_FLOAT,(BYTE *)&sigma,4);
        if (SUCCEEDED(hr))
        {
            SLOT(fx,14,void,UINT,void *,BOOL)(fx,0,input,TRUE);
            SLOT(fx,18,void,void **)(fx,(void **)&output);
            if (!output) hr=E_FAIL;
        }
        if (SUCCEEDED(hr))
        {
            start(); draw(output);
            hr=ID2D1RenderTarget_EndDraw(rt,NULL,NULL);
            if (SUCCEEDED(hr)) hr=IWICBitmap_CopyPixels(page,&rect,sizeof(row),sizeof(row),(BYTE *)row);
        }
        printf("blur/%u\t%08lx",i,hr);
        for (UINT x=0;x<33;x++) printf(" %lu",row[x]>>24);
        puts("");
        if (output) DROP(output);
        if (fx) DROP(fx);
        if (input) DROP(input);
    }
}
static void sources(IWICBitmap *b)
{
    for (UINT i=0;i<4;i++)
    {
        void *src=NULL,*tx=NULL;
        IWICBitmapSource *back=NULL;
        D2D1_TRANSFORMED_IMAGE_SOURCE_PROPERTIES p={8,2,1,1,0};
        HRESULT hr=SLOT(dc,98,HRESULT,void *,UINT,UINT,void **)(dc,b,i,1,&src);
        printf("source/%u\t%08lx",i,hr);
        if (src)
        {
            SLOT(src,8,void,void *)(src,&back);
            printf(" %u %08lx",!!back,SLOT(src,6,HRESULT,void *)(src,NULL));
            if (back) DROP(back);
        }
        puts("");
        if (!src) continue;
        if (!i)
        {
            bounds("wic",src);
            ID2D1RenderTarget_SetDpi(rt,192,144);
            bounds("wic/dpi",src);
            ID2D1RenderTarget_SetDpi(rt,96,96);
            ASK("rotate",SLOT(dc,105,HRESULT,void *,void *,void **)(dc,src,&p,&tx));
            if (tx) {bounds("rotated",tx);start();draw(tx);sample("image");DROP(tx);}
        }
        DROP(src);
    }
}
static void record(void *batch,void *ink,void *style,void *mesh);
static void shapes(void)
{
    void *ink=NULL,*style=NULL,*batch=NULL,*mesh=NULL;
    D2D1_RECT_F box={0,0,32,32},r={0};
    D2D1_INK_POINT a={2,4,3};
    D2D1_INK_BEZIER_SEGMENT seg={{8,30,2},{18,2,6},{30,28,4}};
    D2D1_GRADIENT_MESH_PATCH patch={0};
    D2D1_POINT_2F pts[16];
    HRESULT hr;
    if (ask("sprites") || ask("extended")) ASK("batch",SLOT(dc,106,HRESULT,void **)(dc,&batch));
    if (batch)
    {
        D2D1_RECT_U u={0};
        ASK("add",SLOT(batch,4,HRESULT,UINT,void *,void *,void *,void *,UINT,UINT,UINT,UINT)
            (batch,1,&box,NULL,NULL,NULL,16,16,16,24));
        if (ask("sprites"))
        {
            hr=SLOT(batch,6,HRESULT,UINT,UINT,void *,void *,void *,void *)(batch,0,1,&r,&u,NULL,NULL);
            printf("get\t%08lx %g %g %u %u\n",hr,r.right,r.bottom,u.right,u.bottom);
            ASK("range",SLOT(batch,6,HRESULT,UINT,UINT,void *,void *,void *,void *)(batch,1,1,&r,NULL,NULL,NULL));
            ID2D1RenderTarget_SetAntialiasMode(rt,1);
            start();
            SLOT(dc,107,void,void *,UINT,UINT,void *,UINT,UINT)(dc,batch,0,1,bmp,1,0);
            sample("sprites");
            ID2D1RenderTarget_SetAntialiasMode(rt,0);
        }
    }
    if (ask("ink") || ask("extended")) ASK("ink",SLOT(dc,95,HRESULT,void *,void **)(dc,&a,&ink));
    if (ink) ASK("style",SLOT(dc,96,HRESULT,void *,void **)(dc,NULL,&style));
    if (ink)
    {
        ASK("segments",SLOT(ink,6,HRESULT,void *,UINT)(ink,&seg,1));
        for (UINT i=0;i<2;i++)
        {
            if (style) SLOT(style,6,void,UINT)(style,i);
            if (!ask("ink")) continue;
            hr=SLOT(ink,13,HRESULT,void *,void *,void *)(ink,style,&matrix,&r);
            rect("ink",i,hr,&r);
            start(); SLOT(dc,102,void,void *,void *,void *)(dc,ink,red,style);
            sample(i?"square":"round");
        }

    }

    for (int i=0;i<16;i++) pts[i]=(D2D1_POINT_2F){10*(i%4),10*(i/4)};
    pts[1].y=-9;pts[10].x=30;
    memcpy(&patch,pts,sizeof(pts));
    patch.color00=(D2D1_COLOR_F){1,0,0,1};patch.color03=(D2D1_COLOR_F){0,1,0,1};
    patch.color30=(D2D1_COLOR_F){0,0,1,1};patch.color33=color;
    if (ask("mesh") || ask("extended")) ASK("mesh",SLOT(dc,97,HRESULT,void *,UINT,void **)(dc,&patch,1,&mesh));
    if (mesh && ask("mesh"))
    {
        hr=SLOT(dc,101,HRESULT,void *,void *)(dc,mesh,&r);
        rect("mesh",0,hr,&r);
        start();SLOT(dc,103,void,void *)(dc,mesh);sample("patch");
    }
    if (ask("extended")) record(batch,ink,style,mesh);
    if (batch) DROP(batch);
    if (ink) DROP(ink);
    if (style) DROP(style);
    if (mesh) DROP(mesh);
}
// 只录 FillRectangle 和 DrawImage，接收器把顺序和引用的图记下来。
static HRESULT WINAPI qi(void *obj,REFIID iid,void **p)
{
    *p=IsEqualGUID(iid,&IID_IUnknown)||IsEqualGUID(iid,&IID_ID2D1CommandSink)||
        IsEqualGUID(iid,&IID_ID2D1CommandSink1)||IsEqualGUID(iid,&IID_ID2D1CommandSink2)||
        IsEqualGUID(iid,&IID_ID2D1CommandSink3)?obj:NULL;
    return *p?S_OK:E_NOINTERFACE;
}
static ULONG WINAPI ref(void *o) { (void)o; return 2; }
static HRESULT WINAPI begin(void *o) { (void)o;printf(" begin");return S_OK; }
static HRESULT WINAPI end(void *o) { (void)o;printf(" end");return S_OK; }
static HRESULT WINAPI state(void *o,UINT n) { (void)o;(void)n;return S_OK; }
static HRESULT WINAPI ptr(void *o,void *p) { (void)o;(void)p;return S_OK; }
static HRESULT WINAPI tags(void *o,UINT64 x,UINT64 y) { (void)o;(void)x;(void)y;return S_OK; }
static HRESULT WINAPI fill(void *o,D2D1_RECT_F *r,void *b)
{
    (void)o;(void)b;printf(" rect=%g",r->right);return S_OK;
}
static HRESULT WINAPI image(void *o,void *img,D2D1_POINT_2F *p,void *r,UINT m,UINT c)
{
    (void)o;(void)r;(void)m;(void)c;printf(" image=%u,%g",!!img,p?p->x:0);return S_OK;
}
static HRESULT WINAPI sink_ink(void *o,void *i,void *b,void *s)
{
    (void)o;printf(" ink=%d",!!i+!!b+!!s);return S_OK;
}
static HRESULT WINAPI sink_mesh(void *o,void *m)
{
    (void)o;printf(" mesh=%d",!!m);return S_OK;
}
static HRESULT WINAPI sink_batch(void *o,void *b,UINT i,UINT n,void *bitmap,UINT mode,UINT flags)
{
    (void)o;(void)b;(void)bitmap;(void)mode;(void)flags;printf(" batch=%u,%u",i,n);return S_OK;
}
static void *methods[33]={qi,ref,ref,begin,end,state,tags,state,ptr,ptr,state,state,
    [18]=image,[23]=fill,[28]=state,[29]=sink_ink,[30]=sink_mesh,[32]=sink_batch};
static void record(void *batch,void *ink,void *style,void *mesh)
{
    ID2D1Image *save=NULL;
    ID2D1CommandList *list=NULL;
    void **sink=methods;
    HRESULT hr;
    ID2D1DeviceContext_GetTarget(dc,&save);
    if (!save) return;
    if (FAILED(ID2D1DeviceContext_CreateCommandList(dc,&list))) {DROP(save);return;}
    ID2D1DeviceContext_SetTarget(dc,(ID2D1Image *)list);
    ID2D1RenderTarget_BeginDraw(rt);
    if (ink) SLOT(dc,102,void,void *,void *,void *)(dc,ink,red,style);
    if (mesh) SLOT(dc,103,void,void *)(dc,mesh);
    ID2D1RenderTarget_SetAntialiasMode(rt,1);
    if (batch) SLOT(dc,107,void,void *,UINT,UINT,void *,UINT,UINT)(dc,batch,0,1,bmp,1,0);
    ID2D1RenderTarget_SetAntialiasMode(rt,0);
    hr=ID2D1RenderTarget_EndDraw(rt,NULL,NULL);
    ID2D1DeviceContext_SetTarget(dc,save);
    printf("stream/extended\t%08lx %08lx",hr,SLOT(list,5,HRESULT)(list));
    hr=SLOT(list,4,HRESULT,void *)(list,&sink);
    printf(" %08lx\n",hr);
    bounds("extended",list);
    DROP(list);DROP(save);
}
static void lists(void)
{
    void **sink=methods;
    ID2D1Image *save=NULL;
    ID2D1CommandList *prev=NULL;
    D2D1_RECT_F r={2,2,12,16};
    D2D1_POINT_2F p={8,0};
    ID2D1DeviceContext_GetTarget(dc,&save);
    if (!save) return;
    for (UINT i=0;i<2;i++)
    {
        ID2D1CommandList *list=NULL;
        if (FAILED(ID2D1DeviceContext_CreateCommandList(dc,&list))) break;
        ID2D1DeviceContext_SetTarget(dc,(ID2D1Image *)list);
        ID2D1RenderTarget_BeginDraw(rt);
        if (prev) ID2D1DeviceContext_DrawImage(dc,(ID2D1Image *)prev,&p,NULL,1,0);
        ID2D1RenderTarget_FillRectangle(rt,&r,(ID2D1Brush *)red);
        HRESULT hr=ID2D1RenderTarget_EndDraw(rt,NULL,NULL);
        ID2D1DeviceContext_SetTarget(dc,save);
        printf("stream/%u\t%08lx %08lx",i,hr,SLOT(list,5,HRESULT)(list));
        hr=SLOT(list,4,HRESULT,void *)(list,&sink);
        printf(" %08lx\n",hr);
        bounds(i?"nested":"list",list);
        if (prev) DROP(prev);
        prev=list;
    }
    if (prev) { start();draw(prev);sample("replay");DROP(prev); }
    DROP(save);
}
static void settings(void)
{
    ID2D1Device *d=NULL;
    D2D1_RENDERING_CONTROLS controls={0};
    ID2D1DeviceContext_GetDevice(dc,&d);
    if (!d) return;
    if (ask("settings"))
    {
        printf("memory\t%llu",SLOT(d,7,UINT64)(d));
        SLOT(d,6,void,UINT64)(d,12345678);
        SLOT(d,8,void,UINT)(d,0);
        printf(" %llu\n",SLOT(d,7,UINT64)(d));
        SLOT(dc,77,void,void *)(dc,&controls);
        printf("controls\t%u %u %u\n",controls.bufferPrecision,controls.tileSize.width,controls.tileSize.height);
        D2D1_RENDERING_CONTROLS changed={1,{128,64}};
        SLOT(dc,76,void,void *)(dc,&changed);
        SLOT(dc,77,void,void *)(dc,&changed);
        printf("controls/set\t%u %u %u\n",changed.bufferPrecision,changed.tileSize.width,changed.tileSize.height);
        SLOT(dc,76,void,void *)(dc,&controls);
        for (UINT i=0;i<5;i++)
        {
            static const UINT format[]={87,65,10,11,2};
            D2D1_RENDER_TARGET_PROPERTIES p={0};
            p.pixelFormat.format=format[i];
            p.pixelFormat.alphaMode=1;
            printf("supported/%u\t%u %u\n",format[i],SLOT(dc,68,BOOL,UINT)(dc,format[i]),ID2D1RenderTarget_IsSupported(rt,&p));
        }
        void *d4=NULL;
        if (SUCCEEDED(IUnknown_QueryInterface((IUnknown *)d,&IID_ID2D1Device4,&d4)))
        {
            UINT priority=SLOT(d4,9,UINT)(d4);
            SLOT(d4,10,void,UINT)(d4,1);
            printf("priority\t%u %u\n",priority,SLOT(d4,9,UINT)(d4));
            SLOT(d4,10,void,UINT)(d4,priority);
            SLOT(d4,17,void,UINT64)(d4,123456);
            printf("glyph/cache\t%llu\n",SLOT(d4,18,UINT64)(d4));
            DROP(d4);
        }
    }
    if (ask("exif")) for (UINT i=0;i<4;i++)
    {
        IWICColorContext *wc=NULL;
        ID2D1ColorContext *c=NULL;
        HRESULT hr=IWICImagingFactory_CreateColorContext(wic,&wc);
        if (FAILED(hr)) break;
        if (i) IWICColorContext_InitializeFromExifColorSpace(wc,i==3?65535:i);
        hr=SLOT(dc,61,HRESULT,void *,void *)(dc,wc,&c);
        printf("exif/%u\t%08lx",i,hr);
        if (c) {printf(" %u %u",SLOT(c,4,UINT)(c),SLOT(c,5,UINT)(c));DROP(c);}
        puts("");DROP(wc);
    }
    if (!ask("cmyk")) { DROP(d); return; }
    IWICComponentInfo *info=NULL;
    IWICPixelFormatInfo *fmt=NULL;
    IWICColorContext *wc=NULL;
    HRESULT hr=IWICImagingFactory_CreateComponentInfo(wic,&GUID_WICPixelFormat32bppCMYK,&info);
    if (SUCCEEDED(hr)) hr=IWICComponentInfo_QueryInterface(info,&IID_IWICPixelFormatInfo,(void **)&fmt);
    if (SUCCEEDED(hr)) hr=IWICPixelFormatInfo_GetColorContext(fmt,&wc);
    printf("cmyk\t%08lx",hr);
    if (wc)
    {
        ID2D1ColorContext *c=NULL;
        hr=SLOT(dc,61,HRESULT,void *,void *)(dc,wc,&c);
        printf(" %08lx",hr);
        if (c) {printf(" %u %u",SLOT(c,4,UINT)(c),SLOT(c,5,UINT)(c));DROP(c);}
        DROP(wc);
    }
    puts("");
    if (fmt) DROP(fmt);
    if (info) DROP(info);
    DROP(d);
}
static void svg(void)
{
    static const char xml[]="<svg xmlns='http://www.w3.org/2000/svg'><defs><linearGradient id='g'>"
        "<stop offset='0' stop-color='#f00'/><stop offset='1' stop-color='#00f'/></linearGradient></defs>"
        "<g transform='translate(1,2)'><rect id='r' width='30' height='14' fill='url(#g)'/>"
        "<path d='M0 16 L30 16 L15 30 Z' fill='green'/></g></svg>";
    void *doc=NULL,*el=NULL;
    IStream *s=NULL;
    LARGE_INTEGER zero={0};
    D2D_SIZE_F size={32,32};
    if (FAILED(CreateStreamOnHGlobal(NULL,TRUE,&s))) return;
    IStream_Write(s,xml,sizeof(xml)-1,NULL);
    IStream_Seek(s,zero,0,NULL);
    ASK("svg",SLOT(dc,115,HRESULT,void *,D2D_SIZE_F,void **)(dc,s,size,&doc));
    if (doc)
    {
        if (ask("svg")) {start();SLOT(dc,116,void,void *)(dc,doc);sample("gradient");}
        ASK("find",SLOT(doc,8,HRESULT,LPCWSTR,void **)(doc,L"r",&el));
        if (el)
        {
            WCHAR buf[32]={0};
            // Learn ID2D1SvgElement。Windows C++ ABI 的重载按名字成组，字符串是各组第三个。
            if (ask("set")) ASK("set",SLOT(el,29,HRESULT,LPCWSTR,UINT,LPCWSTR)(el,L"fill",0,L"#00ff00"));
            if (!ask("svg"))
            {
                ASK("read",SLOT(el,32,HRESULT,LPCWSTR,UINT,WCHAR *,UINT)(el,L"fill",0,buf,32));
                buf[31]=0; printf("value\t%ls\n",buf);
            }
            if (ask("set")) {start();SLOT(dc,116,void,void *)(dc,doc);sample("changed");}
            DROP(el);
        }
        DROP(doc);
    }
    IStream_Release(s);
}
// 不带参数：每段另起一个进程，崩一段不影响别段。
static int all(const char *me)
{
    static const char *names[]={"profile","32bppPBGRA","32bppBGR","32bppPRGBA","8bppAlpha","8bppGray","64bppRGB","64bppRGBHalf",
        "64bppPRGBA","64bppPRGBAHalf","64bppRGBA","64bppRGBAHalf","128bppPRGBAFloat","128bppRGBAFloat","128bppRGBFloat","32bppCMYK",
        "settings","exif","cmyk","glyph","glyphgrid","blur","source","bitmap","sprites","ink","mesh","extended","bgr","lists","svg","read","set"};
    for (unsigned i=0;i<ARRAYSIZE(names);++i)
    {
        char line[600];
        STARTUPINFOA si={sizeof si};
        PROCESS_INFORMATION pi;
        DWORD code=~0u;
        printf("[%s]\n",names[i]);
        fflush(stdout);
        snprintf(line,sizeof line,"\"%s\" %s",me,names[i]);
        if (CreateProcessA(me,line,NULL,NULL,TRUE,0,NULL,NULL,&si,&pi))
        {
            if (WaitForSingleObject(pi.hProcess,30000)) TerminateProcess(pi.hProcess,258);
            WaitForSingleObject(pi.hProcess,5000);
            GetExitCodeProcess(pi.hProcess,&code);
        }
        printf("exit/%s %lx\n",names[i],code);
    }
    return 0;
}

int main(int argc,char **argv)
{
    ID2D1Factory *f=NULL;
    IWICBitmap *b=NULL;
    if (argc==1) {char me[MAX_PATH]; GetModuleFileNameA(NULL,me,MAX_PATH); return all(me);}
    if (argc!=2) {fputs("d2drest.exe <section> (d2drest.cmd)\n",stderr);return 2;}
    section=argv[1];
    setbuf(stdout,NULL);
    SetErrorMode(SEM_FAILCRITICALERRORS|SEM_NOGPFAULTERRORBOX);
    CoInitializeEx(NULL,COINIT_MULTITHREADED);
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory,NULL,CLSCTX_INPROC_SERVER,&IID_IWICImagingFactory,(void **)&wic))) return 1;
    if (FAILED(D2D1CreateFactory(0,&IID_ID2D1Factory,NULL,(void **)&f))) return 1;
    if (ask("profile") || strchr("123456789",section[0])) formats(f);
    else
    {
        D2D1_RENDER_TARGET_PROPERTIES props={0};
        props.dpiX=props.dpiY=96;
        HRESULT hr=IWICImagingFactory_CreateBitmap(wic,33,32,&GUID_WICPixelFormat32bppPBGRA,WICBitmapCacheOnLoad,&page);
        if (SUCCEEDED(hr)) hr=ID2D1Factory_CreateWicBitmapRenderTarget(f,page,&props,&rt);
        if (FAILED(hr)) ASK("setup",hr);
    }
    if (rt)
    {
        ASK("context5",IUnknown_QueryInterface((IUnknown *)rt,&IID_ID2D1DeviceContext5,(void **)&dc));
        if (dc)
        {
            ID2D1RenderTarget_CreateSolidColorBrush(rt,&color,NULL,&red);
            if (ask("settings") || ask("exif") || ask("cmyk")) settings();
            if (ask("glyph") || ask("glyphgrid")) glyphs();
            if (ask("blur")) blur();
            if ((ask("source") || ask("bitmap") || ask("sprites") || ask("extended")) &&
                    SUCCEEDED(IWICImagingFactory_CreateBitmap(wic,16,12,&GUID_WICPixelFormat32bppPBGRA,2,&b)))
            {
                IWICBitmapLock *lock;
                if (SUCCEEDED(IWICBitmap_Lock(b,NULL,WICBitmapLockWrite,&lock)))
                {
                    UINT n; BYTE *v;
                    if (SUCCEEDED(IWICBitmapLock_GetDataPointer(lock,&n,&v))) memset(v,255,n);
                    IWICBitmapLock_Release(lock);
                }
                if (ask("source")) sources(b);
                D2D1_BITMAP_PROPERTIES bp={{87,1},192,96};
                if (!ask("source") && SUCCEEDED(ID2D1RenderTarget_CreateBitmapFromWicBitmap(rt,(IWICBitmapSource *)b,&bp,&bmp)))
                {
                    if (ask("bitmap")) bounds("bitmap",bmp);
                    if (red) shapes();
                    DROP(bmp);
                }
                DROP(b);
            }
            if (ask("ink") || ask("mesh")) shapes();
            IWICBitmap *rgb=NULL;
            if (ask("bgr") && SUCCEEDED(IWICImagingFactory_CreateBitmap(wic,8,8,&GUID_WICPixelFormat24bppBGR,2,&rgb)))
            {
                void *src=NULL;
                ASK("bgr/source",SLOT(dc,98,HRESULT,void *,UINT,UINT,void **)(dc,rgb,0,0,&src));
                if (src) {start();draw(src);sample("bgr");DROP(src);}
                DROP(rgb);
            }
            if (red && ask("lists")) lists();
            if (red) DROP(red);
            if (ask("svg") || ask("set") || ask("read")) svg();
            // 空打印目标单独跑，避免异常丢掉其他答案。不接打印机。
            if (ask("print"))
            {
                ID2D1Device *d=NULL;
                void *pc=NULL;
                ID2D1DeviceContext_GetDevice(dc,&d);
                ASK("print",SLOT(d,5,HRESULT,void *,void *,void *,void **)(d,wic,NULL,NULL,&pc));
                if (pc) DROP(pc);
                DROP(d);
            }
            DROP(dc);
        }
        DROP(rt);
    }
    if (page) DROP(page);
    DROP(f);DROP(wic);CoUninitialize();puts("END");return 0;
}
