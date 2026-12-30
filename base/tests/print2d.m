// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 [MS-EMF]、ID2D1PrintControl::AddPage，Apple PDFKit。传入两份 PDF 时验外部实物。
// 没有设备时从列表记录开始，用独立手写的 GDI 记录作对照，另给一块已画好的透明图。
#import <PDFKit/PDFKit.h>
#import <ImageIO/ImageIO.h>
#include <sys/resource.h>
#include "../crates/host/src/cocoa/pdf.m"

typedef uint32_t DWORD,UINT;
typedef unsigned char BYTE;
typedef int HRESULT;
typedef uint64_t D2D1_TAG;
typedef struct {float width,height;} D2D_SIZE_F;
typedef struct {float x,y;} D2D1_POINT_2F;
typedef struct {float left,top,right,bottom;} D2D1_RECT_F;
typedef struct {float _11,_12,_21,_22,_31,_32;} D2D1_MATRIX_3X2_F;
typedef struct {float r,g,b,a;} D2D1_COLOR_F;
typedef struct {const float *glyphAdvances; UINT glyphCount; float fontEmSize; int isSideways;} DWRITE_GLYPH_RUN;
typedef struct {const uint16_t *string; UINT stringLength;} DWRITE_GLYPH_RUN_DESCRIPTION;
typedef void ID2D1Device6,ID2D1Brush,ID2D1StrokeStyle,IDWriteRenderingParams,ID2D1Geometry;
typedef void ID2D1Layer,ID2D1Mesh,ID2D1Bitmap,ID2D1Image,D2D1_MATRIX_4X4_F;
typedef int D2D1_ANTIALIAS_MODE,D2D1_TEXT_ANTIALIAS_MODE,D2D1_PRIMITIVE_BLEND,D2D1_UNIT_MODE;
typedef int D2D1_LAYER_PARAMETERS1,DWRITE_MEASURING_MODE,D2D1_INTERPOLATION_MODE,D2D1_COMPOSITE_MODE;
struct rest_draw {int unused;};
struct d2d_command_list {void *data;size_t size;};
#include "print_types.h"
#define CoTaskMemRealloc realloc
#define CoTaskMemFree free
#define S_OK 0
#define S_FALSE 1
#define E_FAIL -1
#define E_OUTOFMEMORY -2
#define E_NOTIMPL -3
#define D2DERR_PUSH_POP_UNBALANCED -4
#define TRUE 1
#define FALSE 0
#define FAILED(x) ((x)<0)
#define rgb print_rgb
#define paint print_paint
static BOOL solid_color(void *p,DWORD *color){if(!p)return NO;*color=*(DWORD *)p;return YES;}
static void print_font(const struct d2d_command_draw_glyph_run *c,BYTE *p){}
static D2D1_RECT_F d2d_graph_transform(D2D1_RECT_F r,const D2D1_MATRIX_3X2_F *m){return r;}
#include "print_emf.h"
static HRESULT print_geometry(struct emf *e,const struct d2d_command *c){return E_NOTIMPL;}
static HRESULT print_tile(struct print_page_data *p,struct emf *e,const struct d2d_command *c,size_t n){
    if(c->op!=D2D_COMMAND_DRAW_IMAGE)return E_NOTIMPL;
    DWORD pixels[40*20];
    for(int i=0;i<800;i++)pixels[i]=0x80000080;
    return tile_record(e,(D2D1_RECT_F){64,128,84,138},40,20,(BYTE *)pixels,160)?S_OK:E_FAIL;
}
static const uint16_t phrase[]=u"Print 123";
static NSData *commands(BOOL tile){
    DWORD red=255,black=0;
    DWRITE_GLYPH_RUN_DESCRIPTION desc={phrase,9};
    struct {
        struct d2d_command_set_transform transform;
        struct d2d_command_fill_rectangle rect;
        struct d2d_command_draw_glyph_run glyph;
        struct d2d_command_draw_image image;
    } list={0};
    list.transform.c=(struct d2d_command){D2D_COMMAND_SET_TRANSFORM,sizeof(list.transform)};
    list.transform.transform=(D2D1_MATRIX_3X2_F){1,0,0,1,16,16};
    list.rect.c=(struct d2d_command){D2D_COMMAND_FILL_RECTANGLE,sizeof(list.rect)};
    list.rect.rect=(D2D1_RECT_F){48,112,144,160};
    list.rect.brush=&red;
    list.glyph.c=(struct d2d_command){D2D_COMMAND_DRAW_GLYPH_RUN,sizeof(list.glyph)};
    list.glyph.origin=(D2D1_POINT_2F){48,80};
    list.glyph.run.fontEmSize=16;
    list.glyph.run_desc=&desc;
    list.glyph.brush=&black;
    list.image.c=(struct d2d_command){D2D_COMMAND_DRAW_IMAGE,sizeof(list.image)};
    struct d2d_command_list src={&list,tile?sizeof(list):offsetof(typeof(list),image)};
    struct print_page_data page={NULL,&src,{816,1056},192};
    BYTE *bytes=NULL;
    DWORD len=0;
    if(render_page(&page,600,&bytes,&len)!=S_OK)return nil;
    NSData *result=[NSData dataWithBytesNoCopy:bytes length:len freeWhenDone:YES];
    if(tile){
        src.size--;
        if(render_page(&page,600,&bytes,&len)==S_OK){free(bytes);return nil;}
    }
    return result;
}
// [MS-EMF] 600 DPI，下列左上角、基线、字号和宽高直接用设备单位。
static NSData *reference(void){
    DWORD words[256]={12,0},*p=words+2,count=0;
#define REC(op,len) do{p[0]=op;p[1]=(len)*4;count++;}while(0)
    REC(1,22);p[10]=0x464d4520;p[11]=0x10000;p[14]=3;p+=22;
    REC(39,6);p[2]=1;p[4]=255;p+=6;
    REC(37,3);p[2]=1;p+=3;
    REC(37,3);p[2]=0x80000008;p+=3;
    REC(43,6);p[2]=400;p[3]=800;p[4]=1000;p[5]=1100;p+=6;
    REC(82,83);p[2]=2;p[3]=-100;p+=83;
    REC(37,3);p[2]=2;p+=3;
    REC(18,3);p[2]=1;p+=3;
    REC(22,3);p[2]=24;p+=3;
    REC(84,24);p[6]=2;p[9]=400;p[10]=600;p[11]=9;p[12]=76;memcpy(p+19,phrase,18);p+=24;
    REC(14,5);p[4]=20;p+=5;
    words[1]=words[14]=(p-words-2)*4;words[15]=count;
    p[0]=13;p[1]=8;p[2]=(p-words)*4;p+=4;
    return [NSData dataWithBytes:words length:(p-words)*4];
}
static NSData *job(int pages,int kind){
    DWORD header[]={65536,16,0,0};
    struct page sheets[20]={0};
    NSMutableData *data=[NSMutableData dataWithBytes:header length:16];
    for(int j=0;j<pages;j++)@autoreleasepool{
        NSData *part=kind?commands(kind==2):reference();
        if(!part)return nil;
        [data appendData:part];
        sheets[j]=(struct page){{21590,27940},600,true};
    }
    BYTE *out=NULL;
    size_t n=keainie_pdf(data.bytes,data.length,sheets,pages,&out);
    return n?[NSData dataWithBytesNoCopy:out length:n freeWhenDone:YES]:nil;
}
// Apple CGPDFPage。每点取四个样本，量左上角红色实心矩形的四边。
static CGRect red_box(PDFPage *page){
    CGColorSpaceRef space=CGColorSpaceCreateDeviceRGB();
    CGContextRef c=CGBitmapContextCreate(NULL,640,640,8,2560,space,(CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGColorSpaceRelease(space);
    if(!c)return CGRectNull;
    CGContextScaleCTM(c,4,4);
    CGContextTranslateCTM(c,0,160-792);
    CGContextDrawPDFPage(c,page.pageRef);
    const BYTE *bits=CGBitmapContextGetData(c);
    int l=640,t=640,r=-1,b=-1;
    for(int y=0;y<640;y++)for(int x=0;x<640;x++){
        const BYTE *v=bits+y*2560+x*4;
        if(v[0]>180 && v[1]<60 && v[2]<60){
            l=MIN(l,x);t=MIN(t,y);r=MAX(r,x);b=MAX(b,y);
        }
    }
    CGContextRelease(c);
    return r<0?CGRectNull:CGRectMake(l*.25,t*.25,(r-l+1)*.25,(b-t+1)*.25);
}
static int compare(PDFDocument *a,PDFDocument *b,NSUInteger count){
    if(!a || !b || a.pageCount!=count || b.pageCount!=count)return 1;
    CGFloat maxDelta=0;
    for(NSUInteger j=0;j<count;j++){
        PDFPage *x=[a pageAtIndex:j],*y=[b pageAtIndex:j];
        CGRect u=[x boundsForBox:kPDFDisplayBoxMediaBox],v=[y boundsForBox:kPDFDisplayBoxMediaBox];
        if(!CGRectEqualToRect(u,v) || fabs(u.size.width-612)>0.1 || fabs(u.size.height-792)>0.1)return 2;
        CGRect aBox=red_box(x), bBox=red_box(y);
        if(CGRectIsNull(aBox)||CGRectIsNull(bBox))return 10;
        maxDelta=fmax(maxDelta,fabs(CGRectGetMinX(aBox)-CGRectGetMinX(bBox)));
        maxDelta=fmax(maxDelta,fabs(CGRectGetMinY(aBox)-CGRectGetMinY(bBox)));
        maxDelta=fmax(maxDelta,fabs(CGRectGetMaxX(aBox)-CGRectGetMaxX(bBox)));
        maxDelta=fmax(maxDelta,fabs(CGRectGetMaxY(aBox)-CGRectGetMaxY(bBox)));
        if(!j)printf("red=%.2f,%.2f %.2fx%.2f\n",bBox.origin.x,bBox.origin.y,bBox.size.width,bBox.size.height);
        NSRange r=[x.string rangeOfString:@"Print 123"],s=[y.string rangeOfString:@"Print 123"];
        if(!x.string || !y.string || r.location==NSNotFound || s.location==NSNotFound)return 3;
        for(int i=0;i<9;i++){
            CGRect p=[x characterBoundsAtIndex:r.location+i],q=[y characterBoundsAtIndex:s.location+i];
            if(CGRectIsNull(p)||CGRectIsNull(q))return 4;
            maxDelta=fmax(maxDelta,hypot(p.origin.x-q.origin.x,p.origin.y-q.origin.y));
        }
    }
    printf("pages=%lu size=612x792 selectable=1 max_delta=%.3f pt\n",(unsigned long)count,maxDelta);
    return maxDelta>1;
}
static void image_size(const char *key,CGPDFObjectRef obj,void *arg){
    CGPDFStreamRef s;
    CGPDFInteger w=0,h=0;
    if(!CGPDFObjectGetValue(obj,kCGPDFObjectTypeStream,&s))return;
    CGPDFDictionaryRef d=CGPDFStreamGetDictionary(s);
    if(CGPDFDictionaryGetInteger(d,"Width",&w)&&CGPDFDictionaryGetInteger(d,"Height",&h)){
        printf("image=%ldx%ld\n",(long)w,(long)h);
        *(int *)arg+=w==40 && h==20?1:100;
    }
}
int main(int argc,char **argv){@autoreleasepool{
    if(argc==3){
        PDFDocument *docs[2];
        for(int j=0;j<2;j++)docs[j]=[[PDFDocument alloc] initWithURL:[NSURL fileURLWithPath:@(argv[j+1])]];
        return compare(docs[0],docs[1],20);
    }
    struct rusage before,after;
    getrusage(RUSAGE_SELF,&before);
    double start=NSProcessInfo.processInfo.systemUptime;
    NSData *d=job(20,1);
    double ms=1000*(NSProcessInfo.processInfo.systemUptime-start);
    getrusage(RUSAGE_SELF,&after);
    if(!d)return 5;
    printf("20 pages ms=%.2f peak_before=%ld peak_after=%ld pdf_bytes=%lu\n",ms,before.ru_maxrss,after.ru_maxrss,(unsigned long)d.length);
    NSData *g=job(20,0),*t=job(1,2);
    if(!g||!t)return 6;
    if(![d writeToFile:@"commands.pdf" atomically:YES]||![g writeToFile:@"reference.pdf" atomically:YES])return 7;
    PDFDocument *tile=[[PDFDocument alloc] initWithData:t];
    PDFPage *page=[tile pageAtIndex:0];
    if(![page.string containsString:@"Print 123"])return 8;
    CGPDFDictionaryRef resources=NULL,objects=NULL;
    int images=0;
    if(CGPDFDictionaryGetDictionary(CGPDFPageGetDictionary(page.pageRef),"Resources",&resources) &&
       CGPDFDictionaryGetDictionary(resources,"XObject",&objects))CGPDFDictionaryApplyFunction(objects,image_size,&images);
    if(images!=1)return 9;
    return compare([[PDFDocument alloc] initWithData:g],[[PDFDocument alloc] initWithData:d],20);
}}
