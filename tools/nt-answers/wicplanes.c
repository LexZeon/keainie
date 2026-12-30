/* SPDX-License-Identifier: MIT
 * 据 TIFF 6.0 的 PlanarConfiguration、RowsPerStrip、Tiles、PackBits，
 * 微软 IWICBitmapSource::CopyPixels、Native Pixel Formats Overview 和 wic2 真机答卷。
 * 默认问真机支持哪些布局，--check 核对底座已登记的输出格式和每个像素。
 * gcc -std=c11 -O1 -static wicplanes.c -lgdiplus -lwindowscodecs -lole32 -luuid -o wicplanes.exe */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>
#include <string.h>

int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
int WINAPI GdipLoadImageFromStream(IStream *,void **);
int WINAPI GdipBitmapGetPixel(void *,int,int,DWORD *);
int WINAPI GdipDisposeImage(void *);

enum { H=19, MAX_W=33, TILE=16, DATA=1024, OFF=320, LEN=576 };
struct layout {
    int bits,n,photo,alpha;
    const GUID *format;
};
#define LAYOUT_RGB(b,f) {b,3,2,0,&GUID_WICPixelFormat##f}
#define LAYOUT_RGBA(b,f) {b,4,2,2,&GUID_WICPixelFormat##f}
static const struct layout layouts[]={
    LAYOUT_RGB(8,24bppBGR), LAYOUT_RGBA(8,32bppBGRA), LAYOUT_RGB(16,48bppRGB), LAYOUT_RGBA(16,64bppRGBA),
    LAYOUT_RGB(32,96bppRGBFloat), LAYOUT_RGBA(32,128bppRGBAFloat),
    {8,2,1,2,&GUID_WICPixelFormat32bppBGRA},
    {8,4,5,0,&GUID_WICPixelFormat32bppCMYK}, {16,4,5,0,&GUID_WICPixelFormat64bppCMYK},
    {8,4,2,1,&GUID_WICPixelFormat32bppPBGRA}, {16,4,2,1,&GUID_WICPixelFormat64bppPRGBA},
    LAYOUT_RGB(1,24bppBGR), LAYOUT_RGBA(1,32bppBGRA), LAYOUT_RGB(4,24bppBGR), LAYOUT_RGBA(4,32bppBGRA)
};
static IWICImagingFactory *factory;
static int check,cases,errors,wrong,points,guards,failures;
static BYTE file[65536];
static unsigned tags;

static void put16(int pos,UINT v) { file[pos]=(BYTE)v; file[pos+1]=(BYTE)(v>>8); }
static void put32(int pos,UINT v) { put16(pos,v); put16(pos+2,v>>16); }

static void tag(int id,int type,int count,UINT v)
{
    int p=10+12*tags++;
    put16(p,id); put16(p+2,type); put32(p+4,count); put32(p+8,v);
}

static UINT sample(const struct layout *l,int x,int y,int c)
{
    UINT v=29*x+71*y+53*c+7*x*y+9*c*y+17;
    if (l->alpha==1 && c==3) return l->bits==16 ? 65535 : 255;
    if (l->bits==32) {
        float f=(float)(v%256)/256;
        memcpy(&v,&f,sizeof(v));
        return v;
    }
    if (l->bits==16) v=v*317+13;
    return v & ((1u<<l->bits)-1);
}

/* 只造小图。每行至多 528 字节，分块最多 3×2，四平面各最多 4 个条带。
 * 目录、位深、样本格式和两张偏移表在前 1024 字节。每个 PackBits 包只写原文。 */
static UINT make_file(const struct layout *l,int w,int rows,int separate,int packed,int cut)
{
    int tw=rows?w:TILE, th=rows?rows:TILE, nx=(w+tw-1)/tw, ny=(H+th-1)/th;
    int planes=separate?l->n:1, n=separate?1:l->n, blocks=nx*ny*planes;
    int b=l->bits, pitch=(tw*n*b+7)/8, i,k,top,left,s,y,x,c,p=DATA;
    memset(file,0,sizeof(file));
    tags=0;
    file[0]=file[1]='I'; put16(2,42); put32(4,8);
    tag(256,4,1,w); tag(257,4,1,H);
    tag(258,3,l->n,l->n==2?b*65537:256);
    tag(259,3,1,packed?32773:1); tag(262,3,1,l->photo);
    if (rows) tag(273,4,blocks,OFF);
    tag(277,3,1,l->n);
    if (rows) {
        tag(278,4,1,rows);
        tag(279,4,blocks,LEN);
    }
    tag(284,3,1,separate?2:1);
    if (!rows) {
        tag(322,4,1,tw); tag(323,4,1,th);
        tag(324,4,blocks,OFF); tag(325,4,blocks,LEN);
    }
    if (l->alpha) tag(338,3,1,l->alpha);
    if (b==32) tag(339,3,l->n,272);
    for (i=0;i<l->n;i++) { put16(256+2*i,b); put16(272+2*i,3); }
    put16(8,tags);
    i=0;
    for (s=0;s<planes;s++) for (top=0;top<H;top+=th) for (left=0;left<w;left+=tw) {
        int start=p;
        for (y=0;y<th && (!rows || top+y<H);y++) {
            BYTE line[MAX_W*16]={0};
            for (x=0;x<tw;x++) for (c=0;c<n;c++) {
                UINT v=sample(l,left+x,top+y,s+c);
                int bit=(x*n+c)*b;
                if (b<8) line[bit/8]|=v<<(8-b-bit%8);
                else memcpy(line+bit/8,&v,b/8);
            }
            for (k=0;k<pitch;k+=128) {
                int len=pitch-k>128?128:pitch-k;
                if (packed) file[p++]=len-1;
                memcpy(file+p,line+k,len); p+=len;
            }
        }
        put32(OFF+4*i,start); put32(LEN+4*i,p-start);
        if (!check && cut && i==blocks-1) printf("cut=%d ",p-start);
        i++;
    }
    return cut?p-1:p;
}

static int expected(const struct layout *l,int x,int y,BYTE *dst)
{
    int bytes=l->bits<8?1:l->bits/8, n=l->n==2?4:l->n,c;
    for (c=0;c<n;c++) {
        int src=c;
        if (l->n==2) src=c==3;
        else if (l->photo==2 && bytes==1 && c<3) src=2-c;
        UINT v=sample(l,x,y,src);
        if (l->bits==1) v*=255;
        if (l->bits==4) v*=17;
        memcpy(dst+c*bytes,&v,bytes);
    }
    return n*bytes;
}

static void plus(IStream *stream,const struct layout *l,int w)
{
    LARGE_INTEGER zero={0};
    int x,y,st;
    void *im=NULL;
    ++cases;
    if (FAILED(IStream_Seek(stream,zero,STREAM_SEEK_SET,NULL))) { ++errors; return; }
    st=GdipLoadImageFromStream(stream,&im);
    for (y=0;!st && y<H;y++) for (x=0;!st && x<w;x++) {
        BYTE buf[4]={0,0,0,255};
        DWORD want,got=0;
        expected(l,x,y,buf); memcpy(&want,buf,4);
        st=GdipBitmapGetPixel(im,x,y,&got);
        if (!st) { ++points; wrong+=want!=got; }
    }
    if (!check) printf("plus=%d ",st);
    if (st) ++errors;
    if (im) GdipDisposeImage(im);
}

static void probe(const struct layout *l,int w,int rows,int separate,int packed,int cut,int gdip)
{
    IWICBitmapDecoder *dec=NULL;
    IWICBitmapFrameDecode *frame=NULL;
    IStream *stream=NULL;
    GUID fmt={0};
    BYTE buf[(MAX_W*16+9)*H+2],want[16];
    int x,y,i,bytes=expected(l,0,0,want),prev=wrong;
    WICRect areas[]={{0,0,w,1},{0,H-1,w,1},{0,0,w,1},{0,0,w,H},
                     {w>2?1:0,3,w>2?w-2:w,H-4},{w-1,H-1,1,1}};
    UINT len=make_file(l,w,rows,separate,packed,cut);
    HRESULT hr=CreateStreamOnHGlobal(NULL,TRUE,&stream);
    if (!check) printf("b=%d n=%d photo=%d alpha=%d w=%d rows=%d planes=%d pack=%d ",
                       l->bits,l->n,l->photo,l->alpha,w,rows,separate,packed);
    if (SUCCEEDED(hr)) hr=IStream_Write(stream,file,len,NULL);
    if (gdip && SUCCEEDED(hr)) {
        plus(stream,l,w);
        goto end;
    }
    ++cases;
    if (SUCCEEDED(hr)) hr=IStream_Seek(stream,(LARGE_INTEGER){0},STREAM_SEEK_SET,NULL);
    if (SUCCEEDED(hr)) hr=IWICImagingFactory_CreateDecoderFromStream(factory,stream,NULL,WICDecodeMetadataCacheOnDemand,&dec);
    if (SUCCEEDED(hr)) hr=IWICBitmapDecoder_GetFrame(dec,0,&frame);
    if (SUCCEEDED(hr)) hr=IWICBitmapFrameDecode_GetPixelFormat(frame,&fmt);
    if (!check) printf("fmt=%08lx-%02x ",fmt.Data1,fmt.Data4[7]);
    if (SUCCEEDED(hr) && !IsEqualGUID(&fmt,l->format)) { ++errors; goto end; }
    for (i=0;SUCCEEDED(hr) && i<(cut?3:6);i++) {
        WICRect *r=&areas[i];
        int row=r->Width*bytes,stride=row+9,size=(r->Height-1)*stride+row;
        memset(buf,0xa5,sizeof(buf));
        hr=IWICBitmapFrameDecode_CopyPixels(frame,r,stride,size,buf+1);
        if (!check) printf("%08lx ",hr);
        if (cut && i==1) {
            /* 末平面缺一个字节，再取首行，不能读到半块新数据。 */
            if (SUCCEEDED(hr)) ++errors;
            for (x=0;x<size+2;x++) guards+=buf[x]!=0xa5;
            hr=S_OK;
            continue;
        }
        if (FAILED(hr)) break;
        guards+=buf[0]!=0xa5 || buf[1+size]!=0xa5;
        for (y=0;y<r->Height;y++) {
            BYTE *p=buf+1+y*stride;
            for (x=0;x<r->Width;x++) {
                expected(l,x+r->X,y+r->Y,want);
                ++points;
                if (memcmp(p+x*bytes,want,bytes)) ++wrong;
            }
            for (x=row;x<stride;x++) guards+=p[x]!=0xa5;
        }
    }
    if (FAILED(hr)) ++errors;
end:
    if (!check) printf("hr=%08lx wrong=%d\n",hr,wrong-prev);
    if (frame) IWICBitmapFrameDecode_Release(frame);
    if (dec) IWICBitmapDecoder_Release(dec);
    if (stream) IStream_Release(stream);
}

static void report(const char *name)
{
    printf("%s cases=%d errors=%d points=%d wrong=%d guards=%d\n",name,cases,errors,points,wrong,guards);
    failures+=errors+wrong+guards;
    cases=errors=wrong=points=guards=0;
}

/* TIFF 6.0 第 9 节。每条每个平面都是不同的常量，连续 128 个相同字节
 * 只写两个字节。交替读两条，强制换缓存。计时不含造图、建帧和核对。 */
static int large(int rows)
{
    enum { W=4096, ROW=W*4 };
    const int size=rows*W/64;
    const LARGE_INTEGER zero={0};
    IWICBitmapDecoder *dec=NULL;
    IWICBitmapFrameDecode *frame=NULL;
    IStream *stream=NULL;
    LARGE_INTEGER freq,t0,t1;
    double ms[7]={0};
    int i,j,x,c,bad=0;
    BYTE *plane=malloc(size), out[ROW];
    HRESULT hr;
    if (!plane) return 1;
    memset(file,0,DATA);
    tags=0;
    file[0]=file[1]='I'; put16(2,42); put32(4,8);
    tag(256,4,1,W); tag(257,4,1,rows*2); tag(258,3,4,256);
    tag(259,3,1,32773); tag(262,3,1,2); tag(273,4,8,OFF); tag(277,3,1,4);
    tag(278,4,1,rows); tag(279,4,8,LEN); tag(284,3,1,2); tag(338,3,1,2);
    put16(8,tags);
    for (i=0;i<4;i++) put16(256+2*i,8);
    for (i=0;i<8;i++) { put32(OFF+4*i,DATA+i*size); put32(LEN+4*i,size); }
    hr=CreateStreamOnHGlobal(NULL,TRUE,&stream);
    if (SUCCEEDED(hr)) hr=IStream_Write(stream,file,DATA,NULL);
    for (i=0;i<8 && SUCCEEDED(hr);i++) {
        for (j=0;j<size;j+=2) { plane[j]=129; plane[j+1]=17+i*29; }
        hr=IStream_Write(stream,plane,size,NULL);
    }
    free(plane);
    if (SUCCEEDED(hr)) hr=IStream_Seek(stream,zero,STREAM_SEEK_SET,NULL);
    if (SUCCEEDED(hr)) hr=IWICImagingFactory_CreateDecoderFromStream(factory,stream,NULL,WICDecodeMetadataCacheOnDemand,&dec);
    if (SUCCEEDED(hr)) hr=IWICBitmapDecoder_GetFrame(dec,0,&frame);
    QueryPerformanceFrequency(&freq);
    for (i=0;i<8 && SUCCEEDED(hr);i++) {
        WICRect rect={0,(i%2+1)*rows-1,W,1};
        QueryPerformanceCounter(&t0);
        hr=IWICBitmapFrameDecode_CopyPixels(frame,&rect,ROW,ROW,out);
        QueryPerformanceCounter(&t1);
        if (FAILED(hr)) break;
        for (x=0;x<W;x++) for (c=0;c<4;c++) {
            int s=(c==3?3:2-c)*2+i%2;
            bad+=out[x*4+c]!=17+s*29;
        }
        if (i) {
            double t=(t1.QuadPart-t0.QuadPart)*1000.0/freq.QuadPart;
            for (j=i-1;j && ms[j-1]>t;j--) ms[j]=ms[j-1];
            ms[j]=t;
        }
    }
    printf("large rows=%d hr=%08lx reads=%d bad=%d median=%.3f ms\n",rows,hr,i,bad,ms[3]);
    if (frame) IWICBitmapFrameDecode_Release(frame);
    if (dec) IWICBitmapDecoder_Release(dec);
    if (stream) IStream_Release(stream);
    return FAILED(hr) || bad;
}

int main(int argc,char **argv)
{
    struct { UINT version; void *hook; BOOL thread,codecs; } start={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    int widths[]={17,1,2,3,7,8,9,15,16,31,32,33};
    int i,j,k,count=(int)(sizeof(layouts)/sizeof(layouts[0]));
    check=argc>1 && !strcmp(argv[1],"--check");
    if (FAILED(CoInitialize(NULL)) || GdiplusStartup(&token,&start,NULL)) return 2;
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory,NULL,CLSCTX_INPROC_SERVER,
                                &IID_IWICImagingFactory,(void **)&factory))) return 2;
    if (argc>1 && !strcmp(argv[1],"--large")) {
        check=1;
        failures+=large(768);
        failures+=large(2304);
    }
    else for (k=0;k<7;k++) {
        const char *names[]={"strips","packed-bits","tiles","whole","chunky","plus","cut"};
        for (i=0;i<count;i++) {
            if ((k==0 && layouts[i].bits<8) || (k==1 && layouts[i].bits>=8)) continue;
            if (k==5 && i>1) continue;
            if (k==6 && i>3) continue;
            for (j=0;j<(check?12:1);j++) {
                int w=widths[j];
                probe(&layouts[i],w,k==2?0:k==3?H:6,k!=4,0,k==6,k==5);
                if (k!=3 && k!=6) probe(&layouts[i],w,k==2?0:5,k!=4,1,0,k==5);
            }
        }
        report(names[k]);
    }
    IUnknown_Release((IUnknown *)factory);
    GdiplusShutdown(token);
    CoUninitialize();
    return check && failures!=0;
}
