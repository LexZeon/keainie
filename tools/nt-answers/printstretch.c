/* SPDX-License-Identifier: MIT
 * 微软 StretchBlt、StretchDIBits、SetStretchBltMode、EnumEnhMetaFile 和 PlayEnhMetaFileRecord。
 * 接 Window/stretch_mirror、stretch_halftone。内存 DC 直接画和按记录回放，量负长度、越界和非整倍缩小。
 * MinGW-w64 -std=c11 -O1 -static -lgdi32 */
#include <windows.h>
#include <stdio.h>

static int CALLBACK visit(HDC dc,HANDLETABLE *table,const ENHMETARECORD *r,int count,LPARAM data)
{
    (void)dc;
    if(r->iType==EMR_STRETCHDIBITS && r->nSize>=80){
        const EMRSTRETCHDIBITS *b=(const EMRSTRETCHDIBITS *)r;
        printf(" dib=%ld,%ld,%ld,%ld>%ld,%ld,%ld,%ld",b->xSrc,b->ySrc,b->cxSrc,b->cySrc,
               b->xDest,b->yDest,b->cxDest,b->cyDest);
    }else if(r->iType==EMR_STRETCHBLT && r->nSize>=108){
        const EMRSTRETCHBLT *b=(const EMRSTRETCHBLT *)r;
        printf(" blt=%ld,%ld,%ld,%ld>%ld,%ld,%ld,%ld",b->xSrc,b->ySrc,b->cxSrc,b->cySrc,
               b->xDest,b->yDest,b->cxDest,b->cyDest);
    }else if(r->iType!=EMR_SETSTRETCHBLTMODE && r->iType!=EMR_SETBRUSHORGEX && r->iType!=EMR_BITBLT)return 1;
    return PlayEnhMetaFileRecord((HDC)data,table,r,count);
}

static void sample(HDC dc)
{
    for(int y=0;y<5;y++){
        putchar('/');
        for(int x=0;x<9;x++){
            COLORREF c=GetPixel(dc,x,y);
            if(c==RGB(255,255,255))putchar('.');
            else printf("%06lx,",c);
        }
    }
}

int main(void)
{
    static const int rects[][8]={
        {1,1,6,3,0,0,8,4},{1,1,3,2,0,0,4,3},{1,1,6,3,7,3,-8,-4},
        {6,3,-6,-3,0,0,8,4},{7,4,-6,-3,8,4,-8,-4},{0,0,8,4,8,4,-8,-4},
        {1,1,6,3,-1,-1,8,4},{1,1,6,3,2,1,8,4}
    };
    HDC dst=CreateCompatibleDC(NULL),src=CreateCompatibleDC(NULL);
    BITMAPINFO bi={0};
    bi.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth=8;bi.bmiHeader.biHeight=-4;
    bi.bmiHeader.biPlanes=1;bi.bmiHeader.biBitCount=32;
    void *raw=NULL;
    HBITMAP in=CreateDIBSection(src,&bi,DIB_RGB_COLORS,&raw,NULL,0),out=CreateBitmap(9,5,1,32,NULL);
    if(!dst || !src || !in || !raw || !out)return 1;
    HGDIOBJ a=SelectObject(src,in),b=SelectObject(dst,out);
    if(!a || !b)return 1;
    for(unsigned i=0;i<32;i++)((DWORD *)raw)[i]=(0x137ac5u*(i+1))&0xffffff;
    int failed=0;
    for(int dib=0;dib<2;dib++)for(int mode=1;mode<=4;mode++)for(unsigned i=0;i<sizeof(rects)/sizeof(*rects);i++){
        const int *p=rects[i];
        HDC rec=CreateEnhMetaFileW(dst,NULL,NULL,NULL);
        if(!rec || !PatBlt(dst,0,0,9,5,WHITENESS))return 1;
        printf("Stretch/%d_%d_%u",dib,mode,i);
        for(int j=0;j<2;j++){
            HDC dc=j?rec:dst;
            if(!SetStretchBltMode(dc,mode) || !SetBrushOrgEx(dc,0,0,NULL))failed=1;
            int ok=dib?StretchDIBits(dc,p[0],p[1],p[2],p[3],p[4],p[5],p[6],p[7],raw,&bi,DIB_RGB_COLORS,SRCCOPY):
                       StretchBlt(dc,p[0],p[1],p[2],p[3],src,p[4],p[5],p[6],p[7],SRCCOPY);
            printf(" %s=%d",j?"record":"direct",ok);
            if(!j)sample(dst);
        }
        HENHMETAFILE emf=CloseEnhMetaFile(rec);
        if(!emf || !PatBlt(dst,0,0,9,5,WHITENESS))return 1;
        if(!SetStretchBltMode(dst,COLORONCOLOR))return 1;
        int ok=EnumEnhMetaFile(NULL,emf,visit,dst,NULL);
        printf(" play=%d",ok);sample(dst);puts("");
        if(!ok)failed=1;
        DeleteEnhMetaFile(emf);
    }
    SelectObject(src,a);SelectObject(dst,b);DeleteObject(in);DeleteObject(out);
    DeleteDC(src);DeleteDC(dst);
    return failed;
}
