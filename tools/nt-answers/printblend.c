/* SPDX-License-Identifier: MIT
 * 据微软 AlphaBlend、TransparentBlt、BLENDFUNCTION、EnumEnhMetaFile 和 GetEnhMetaFileBits。
 * 接 Window/be_alpha_pixel、be_transparent_down。只取大图右下角，核录制长度、透明度和回放取样。
 * MinGW-w64 -std=c11 -O1 -static -lgdi32 -lmsimg32 */
#include <windows.h>
#include <stdio.h>
#include <fcntl.h>
#include <io.h>

static FILE *logfile;

static int CALLBACK visit(HDC dc,HANDLETABLE *table,const ENHMETARECORD *r,int count,LPARAM data)
{
    (void)dc;
    if((r->iType==EMR_ALPHABLEND || r->iType==EMR_TRANSPARENTBLT) && r->nSize>=108){
        /* [MS-EMF] 两种记录中混合参数和颜色键都占 EMRSTRETCHBLT 的 dwRop 那一格。 */
        const EMRSTRETCHBLT *b=(const EMRSTRETCHBLT *)r;
        fprintf(logfile," type=%lu op=%08lx bytes=%lu src=%ld,%ld,%ld,%ld",r->iType,b->dwRop,
                b->cbBitsSrc,b->xSrc,b->ySrc,b->cxSrc,b->cySrc);
    }else if(r->iType==EMR_HEADER || r->iType==EMR_EOF)return 1;
    else fprintf(logfile," other=%lu",r->iType);
    return PlayEnhMetaFileRecord((HDC)data,table,r,count);
}

static void sample(HDC dc)
{
    for(int y=1;y<=3;y++){
        fputc('/',logfile);
        for(int x=1;x<=3;x++){
            COLORREF v=GetPixel(dc,x,y);
            fprintf(logfile,"%02x%02x%02x",GetRValue(v),GetGValue(v),GetBValue(v));
        }
    }
}

int main(int argc,char **argv)
{
    int emit=argc==2 && !strcmp(argv[1],"--emit");
    logfile=emit?stderr:stdout;
    if(emit && _setmode(_fileno(stdout),_O_BINARY)<0)return 1;
    HDC src=CreateCompatibleDC(NULL),dst=CreateCompatibleDC(NULL);
    BITMAPINFO info={0};
    info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth=5100;info.bmiHeader.biHeight=-6600;
    info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;
    DWORD *bits=NULL;
    HBITMAP in=CreateDIBSection(src,&info,DIB_RGB_COLORS,(void **)&bits,NULL,0),out=CreateBitmap(5,5,1,32,NULL);
    if(!src || !dst || !in || !out || !bits)return 1;
    HGDIOBJ a=SelectObject(src,in),b=SelectObject(dst,out);
    if(!a || !b)return 1;
    const DWORD colors[]={0x55550000,0,0xff0000ff,0xff00ff00};
    for(int y=0;y<8;y++)for(int x=0;x<8;x++)
        bits[5100*(6592+y)+5092+x]=colors[(x+3*y)%4];
    int failed=0;
    for(int mode=0;mode<3;mode++){
        HDC rec=CreateEnhMetaFileW(dst,NULL,NULL,NULL);
        if(!rec || !PatBlt(dst,0,0,5,5,WHITENESS))return 1;
        fprintf(logfile,"Blend/%d",mode);
        BLENDFUNCTION blend={AC_SRC_OVER,0,153,mode==2?AC_SRC_ALPHA:0};
        for(int j=0;j<2;j++){
            HDC target=j?rec:dst;
            int ok=mode?AlphaBlend(target,1,1,3,3,src,5092,6592,8,8,blend):
                        TransparentBlt(target,1,1,3,3,src,5092,6592,8,8,RGB(0,0,255));
            fprintf(logfile," %s=%d",j?"record":"direct",ok);
            if(!ok)failed=1;
            if(!j)sample(dst);
        }
        HENHMETAFILE emf=CloseEnhMetaFile(rec);
        if(!emf || !PatBlt(dst,0,0,5,5,WHITENESS))return 1;
        int ok=EnumEnhMetaFile(NULL,emf,visit,dst,NULL);
        fprintf(logfile," play=%d",ok);sample(dst);fputc('\n',logfile);
        if(!ok)failed=1;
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
