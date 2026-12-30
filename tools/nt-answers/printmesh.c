/* SPDX-License-Identifier: MIT
 * 据微软 GradientFill、[MS-EMF] EMR_GRADIENTFILL 和 PlayEnhMetaFileRecord。
 * 把自己录的渐变记录单独画到内存 DC，避开整幅回放时画框的缩放。无打印设备。
 * MinGW-w64 -std=c11 -O1 -static -lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum { W=32,H=24 };
struct visit { HDC dc; unsigned records,size,played; };

static int CALLBACK play(HDC unused,HANDLETABLE *table,const ENHMETARECORD *r,int handles,LPARAM data)
{
    struct visit *v=(struct visit *)data;
    (void)unused;
    if (r->iType==EMR_GRADIENTFILL) {
        v->records++;
        v->size=r->nSize;
        if (PlayEnhMetaFileRecord(v->dc,table,r,handles)) v->played++;
    }
    return 1;
}

static void report(const DWORD *pixels)
{
    unsigned ink=0;
    for (int i=0;i<W*H;i++) if ((pixels[i]&0xffffff)!=0xffffff) ink++;
    printf(" ink=%u edge=%08lx,%08lx,%08lx mid=%08lx,%08lx",ink,
           pixels[2*W+2],pixels[10*W+13],pixels[10*W+14],pixels[6*W+8],pixels[14*W+15]);
}

static int test(HDC dc,DWORD *pixels,int kind,int reverse)
{
    TRIVERTEX points[]={{2,2,0x1234,0x5678,0x9abc,0},{26,2,0xff00,0,0,0xff00},
                        {2,18,0,0xff00,0,0x8000},{26,18,0,0,0xff00,0x4000},
                        {2,2,0,0,0xff00,0},{26,2,0,0,0xff00,0},{2,18,0,0,0xff00,0}};
    GRADIENT_TRIANGLE faces[]={{0,1,2},{1,2,3}};
    if (kind==1) faces[1]=(GRADIENT_TRIANGLE){4,5,6};
    if (kind==2) faces[1]=(GRADIENT_TRIANGLE){1,1,2};
    if (kind==3) faces[1]=(GRADIENT_TRIANGLE){0,2,1};
    if (kind==4) points[0].x=-9;
    if (reverse) {
        GRADIENT_TRIANGLE t=faces[1];
        faces[1]=faces[0];faces[0]=t;
    }
    HDC rec=CreateEnhMetaFileW(dc,NULL,NULL,NULL);
    if (!rec) return 1;
    int saved=GdiGradientFill(rec,points,7,faces,2,GRADIENT_FILL_TRIANGLE);
    HENHMETAFILE emf=CloseEnhMetaFile(rec);
    if (!emf) return 1;
    DWORD before[W*H];
    memset(pixels,0xff,sizeof(before));
    int direct=GdiGradientFill(dc,points,7,faces,2,GRADIENT_FILL_TRIANGLE);
    GdiFlush();
    memcpy(before,pixels,sizeof(before));
    memset(pixels,0xff,sizeof(before));
    struct visit v={dc,0,0,0};
    int seen=EnumEnhMetaFile(NULL,emf,play,&v,NULL);
    GdiFlush();
    DeleteEnhMetaFile(emf);
    unsigned rgb=0,alpha=0;
    for (int i=0;i<W*H;i++) {
        DWORD delta=pixels[i]^before[i];
        if (delta&0xffffff) rgb++;
        if (delta>>24) alpha++;
    }
    printf("kind=%d reverse=%d saved=%d direct=%d enum=%d records=%u size=%u played=%u rgb=%u alpha=%u",
           kind,reverse,saved,direct,seen,v.records,v.size,v.played,rgb,alpha);
    report(before);report(pixels);puts("");
    return 0;
}

int main(void)
{
    BITMAPINFO info={0};
    info.bmiHeader=(BITMAPINFOHEADER){sizeof(BITMAPINFOHEADER),W,-H,1,32,BI_RGB,0,0,0,0,0};
    HDC dc=CreateCompatibleDC(NULL);
    if (!dc) return 1;
    void *pixels=NULL;
    HBITMAP bitmap=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&pixels,NULL,0);
    HGDIOBJ old=bitmap?SelectObject(dc,bitmap):NULL;
    int failed=!old || !pixels;
    if (!failed) for (int k=0;k<5;k++) for (int j=0;j<2;j++) failed|=test(dc,pixels,k,j);
    if (old) SelectObject(dc,old);
    if (bitmap) DeleteObject(bitmap);
    DeleteDC(dc);
    return failed;
}
