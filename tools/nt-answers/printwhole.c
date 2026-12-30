/* SPDX-License-Identifier: MIT
 * 微软 BitBlt、StretchBlt、StretchDIBits、EnumEnhMetaFile 和 PlayEnhMetaFileRecord。
 * 接 Window/stretch_pick、stretch_mirror。只用内存 DC，问大图取小块会录多少，翻转缩小时挑哪一点。
 * 微软 Ternary Raster Operations。--rop 另问黑白底相交时异或、与、或及来源反色。
 * Window/stretch_tall 的 4→7。--zoom 问两轴放大、翻转，逐点比较直画和回放。
 * MinGW-w64 -std=c11 -O1 -static -lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <fcntl.h>
#include <io.h>

static FILE *logfile;

static int CALLBACK visit(HDC dc,HANDLETABLE *table,const ENHMETARECORD *r,int count,LPARAM data)
{
    (void)dc;
    if(r->iType==EMR_STRETCHDIBITS && r->nSize>=80){
        const EMRSTRETCHDIBITS *b=(const EMRSTRETCHDIBITS *)r;
        fprintf(logfile," dib=%ld,%ld,%ld,%ld>%ld,%ld,%ld,%ld bytes=%lu",b->xSrc,b->ySrc,b->cxSrc,b->cySrc,
               b->xDest,b->yDest,b->cxDest,b->cyDest,b->cbBitsSrc);
    }else if(r->iType==EMR_STRETCHBLT && r->nSize>=108){
        const EMRSTRETCHBLT *b=(const EMRSTRETCHBLT *)r;
        fprintf(logfile," stretch=%ld,%ld,%ld,%ld>%ld,%ld,%ld,%ld bytes=%lu",b->xSrc,b->ySrc,b->cxSrc,b->cySrc,
               b->xDest,b->yDest,b->cxDest,b->cyDest,b->cbBitsSrc);
    }else if(r->iType==EMR_BITBLT && r->nSize>=100){
        const EMRBITBLT *b=(const EMRBITBLT *)r;
        fprintf(logfile," copy=%ld,%ld>%ld,%ld,%ld,%ld bytes=%lu",b->xSrc,b->ySrc,
               b->xDest,b->yDest,b->cxDest,b->cyDest,b->cbBitsSrc);
    }else if(r->iType!=EMR_SETSTRETCHBLTMODE && r->iType!=EMR_SETBRUSHORGEX)return 1;
    return PlayEnhMetaFileRecord((HDC)data,table,r,count);
}

static void sample(HDC dc)
{
    for(int y=1;y<=8;y++){
        fputc('/',logfile);
        for(int x=1;x<=8;x++){
            COLORREF v=GetPixel(dc,x,y);
            fputc(v==RGB(255,255,255)?'.':v==RGB(255,0,0)?'r':v==RGB(0,0,255)?'b':
                  v==0?'k':v==RGB(0,255,255)?'c':v==RGB(255,255,0)?'y':'?',logfile);
        }
    }
}

int main(int argc,char **argv)
{
    int rop=argc==2 && (!strcmp(argv[1],"--rop") || !strcmp(argv[1],"--emit-rop"));
    int emit=argc==2 && (!strcmp(argv[1],"--emit") || !strcmp(argv[1],"--emit-rop"));
    int zoom=argc==2 && (!strcmp(argv[1],"--zoom") || !strcmp(argv[1],"--emit-zoom"));
    if(zoom && !strcmp(argv[1],"--emit-zoom"))emit=1;
    logfile=emit?stderr:stdout;
    if(emit && _setmode(_fileno(stdout),_O_BINARY)<0)return 1;
    HDC dst=CreateCompatibleDC(NULL),src=CreateCompatibleDC(NULL);
    struct { BITMAPINFOHEADER h; RGBQUAD rgb[2]; } info={0};
    BITMAPINFO *bi=(BITMAPINFO *)&info;
    info.h.biSize=sizeof(info.h);info.h.biWidth=5100;info.h.biHeight=-6600;
    info.h.biPlanes=1;info.h.biBitCount=1;
    info.rgb[0].rgbRed=255;info.rgb[1].rgbBlue=255;
    BYTE *bits=NULL;
    HBITMAP in=CreateDIBSection(src,bi,DIB_RGB_COLORS,(void **)&bits,NULL,0),out=CreateBitmap(10,10,1,32,NULL);
    if(!dst || !src || !in || !out || !bits)return 1;
    for(int y=0;y<6600;y++)bits[640*y]=(BYTE)(0x87+y*17);
    HGDIOBJ a=SelectObject(src,in),b=SelectObject(dst,out);
    if(!a || !b)return 1;
    int failed=0;
    for(int type=zoom;type<3;type++)for(int sign=0;sign<(type?4:1);sign++){
        HDC rec=CreateEnhMetaFileW(dst,NULL,NULL,NULL);
        if(!rec || !PatBlt(dst,0,0,10,10,WHITENESS))return 1;
        int side=zoom?7:3,from=zoom?4:8;
        int x=sign&1?side:1,y=sign&2?side:1,w=sign&1?-side:side,h=sign&2?-side:side;
        COLORREF reference[64];
        if(zoom)rop=sign&1;
        DWORD op=rop?(DWORD[]){SRCINVERT,SRCAND,SRCPAINT,NOTSRCCOPY}[sign]:SRCCOPY;
        fprintf(logfile,"%s/%d_%d",zoom?"Zoom":"Whole",type,sign);
        if(rop)fprintf(logfile," rop=%08lx",op);
        for(int j=0;j<2;j++){
            HDC target=j?rec:dst;
            if(rop && !PatBlt(target,2,1,1,8,BLACKNESS))failed=1;
            if(!SetStretchBltMode(target,COLORONCOLOR))failed=1;
            int ok=type==0?BitBlt(target,1,1,8,8,src,0,0,op):
                   type==1?StretchBlt(target,x,y,w,h,src,0,0,from,from,op):
                           StretchDIBits(target,x,y,w,h,0,6600-from,from,from,bits,bi,DIB_RGB_COLORS,op);
            fprintf(logfile," %s=%d",j?"record":"direct",ok);
            if(!j)sample(dst);
            if(zoom && !j)for(int k=0;k<64;k++)reference[k]=GetPixel(dst,1+k%8,1+k/8);
            if(zoom && !ok)failed=1;
        }
        HENHMETAFILE emf=CloseEnhMetaFile(rec);
        if(!emf || !PatBlt(dst,0,0,10,10,WHITENESS))return 1;
        int ok=EnumEnhMetaFile(NULL,emf,visit,dst,NULL);
        fprintf(logfile," play=%d",ok);sample(dst);
        if(zoom){
            int diff=0;
            for(int k=0;k<64;k++)
                if(reference[k]==CLR_INVALID || reference[k]!=GetPixel(dst,1+k%8,1+k/8))diff++;
            fprintf(logfile," diff=%d",diff);
            if(diff)failed=1;
        }
        fputc('\n',logfile);
        if(!ok)failed=1;
        /* 微软 GetEnhMetaFileBits。每幅前带四字节长度，交给 print-emf.m --whole-files、--zoom-files 或 --source-files。 */
        if(emit){
            UINT n=GetEnhMetaFileBits(emf,0,NULL);
            BYTE *buf=n?malloc(n):NULL;
            if(!buf || GetEnhMetaFileBits(emf,n,buf)!=n || fwrite(&n,sizeof(n),1,stdout)!=1 ||
               fwrite(buf,1,n,stdout)!=n)failed=1;
            free(buf);
        }
        DeleteEnhMetaFile(emf);
    }
    SelectObject(src,a);SelectObject(dst,b);DeleteObject(in);DeleteObject(out);
    DeleteDC(src);DeleteDC(dst);
    return failed || fflush(stdout)!=0;
}
