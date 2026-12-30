/* SPDX-License-Identifier: MIT
 * 微软 Bitmap Compression、StretchDIBits、EnumEnhMetaFile、PlayEnhMetaFileRecord。
 * 接 Print/sample_stretchRLE4、stretchRLE8。只在内存画，问整图、跳点和提前结束。
 * MinGW-w64 -std=c11 -O1 -static -lgdi32 */
#include <windows.h>
#include <fcntl.h>
#include <io.h>
#include <stdio.h>

static FILE *logfile;

static int CALLBACK visit(HDC dc,HANDLETABLE *table,const ENHMETARECORD *r,int count,LPARAM data)
{
    (void)dc;
    if(r->iType==EMR_STRETCHDIBITS && r->nSize>=80){
        const EMRSTRETCHDIBITS *b=(const EMRSTRETCHDIBITS *)r;
        fprintf(logfile," src=%ld,%ld,%ld,%ld bytes=%lu",b->xSrc,b->ySrc,b->cxSrc,b->cySrc,b->cbBitsSrc);
        if(b->offBmiSrc<=r->nSize-sizeof(BITMAPINFOHEADER)){
            BITMAPINFOHEADER h;
            memcpy(&h,(const BYTE *)r+b->offBmiSrc,sizeof(h));
            fprintf(logfile," image=%ld,%ld,%u,%lu,%lu",h.biWidth,h.biHeight,h.biBitCount,h.biCompression,h.biSizeImage);
        }
    }else if(r->iType!=EMR_SETSTRETCHBLTMODE)return 1;
    return PlayEnhMetaFileRecord((HDC)data,table,r,count);
}

static void sample(HDC dc)
{
    for(int y=0;y<8;y++){
        fputc('/',logfile);
        for(int x=0;x<8;x++){
            COLORREF c=GetPixel(dc,x,y);
            fputc(c==RGB(255,0,0)?'r':c==RGB(0,0,255)?'b':c==RGB(0,255,0)?'g':
                  c==0?'k':c==0xffffff?'.':'?',logfile);
        }
    }
}

static DWORD encode(BYTE *v,int depth,int kind)
{
    BYTE *p=v;
    if(kind<2){
        /* 每行二十个 255 点的游程。RLE4 每段重起高半字节。 */
        for(int y=6599;y>=0;y--){
            for(int j=0;j<20;j++){
                *p++=255;
                *p++=(y+j+(y>=3300))%2?(depth==4?0x21:2):(depth==4?0x12:1);
            }
            *p++=0;*p++=0;
        }
    }else{
        for(int j=0;j<8;j++){
            *p++=3;*p++=depth==4?0x12:1;
            if(kind==2){
                *p++=0;*p++=2;*p++=2;*p++=0;
                *p++=3;*p++=depth==4?0x21:2;
            }
            if(kind==4)break;
            *p++=0;*p++=0;
        }
    }
    *p++=0;*p++=1;
    return (DWORD)(p-v);
}

int main(int argc,char **argv)
{
    int emit=argc==2 && !strcmp(argv[1],"--emit");
    logfile=emit?stderr:stdout;
    if(emit && _setmode(_fileno(stdout),_O_BINARY)<0)return 1;
    HDC dc=CreateCompatibleDC(NULL);
    HBITMAP bitmap=CreateBitmap(8,8,1,32,NULL);
    BYTE *bits=malloc(42*6600+2);
    if(!dc || !bitmap || !bits)return 1;
    HGDIOBJ old=SelectObject(dc,bitmap);
    if(!old)return 1;
    int failed=0;
    for(int d=4;d<=8;d+=4)for(int k=0;k<(emit?2:5);k++){
        struct { BITMAPINFOHEADER h; DWORD colors[3]; } info={0};
        info.h.biSize=sizeof(info.h);info.h.biWidth=k<2?5100:8;info.h.biHeight=k<2?6600:8;
        info.h.biBitCount=d;info.h.biPlanes=1;info.h.biCompression=d==4?BI_RLE4:BI_RLE8;
        info.h.biSizeImage=encode(bits,d,k);
        info.h.biClrUsed=3;info.colors[0]=0x00ff00;info.colors[1]=0xff0000;info.colors[2]=0x0000ff;
        HDC rec=CreateEnhMetaFileW(dc,NULL,NULL,NULL);
        if(!rec || !PatBlt(dc,0,0,8,8,WHITENESS))return 1;
        int direct=0,record=0;
        COLORREF pixels[64];
        int x=k<2?251:0,y=k==0?6592:0;
        fprintf(logfile,"RLE/%d_%d",d,k);
        for(int j=0;j<2;j++){
            HDC out=j?rec:dc;
            if(!SetStretchBltMode(out,COLORONCOLOR))return 1;
            SetLastError(0xdeadbeef);
            int n=StretchDIBits(out,0,0,8,8,x,y,8,8,bits,(BITMAPINFO *)&info,DIB_RGB_COLORS,SRCCOPY);
            fprintf(logfile," %s=%d/%08lx",j?"record":"direct",n,GetLastError());
            if(!j){
                direct=n;
                sample(dc);
                for(int i=0;i<64;i++)pixels[i]=GetPixel(dc,i%8,i/8);
            }else record=n;
        }
        HENHMETAFILE emf=CloseEnhMetaFile(rec);
        if(!emf || !PatBlt(dc,0,0,8,8,WHITENESS))return 1;
        int ok=EnumEnhMetaFile(NULL,emf,visit,dc,NULL);
        fprintf(logfile," play=%d",ok);sample(dc);
        if(k<2){
            int bad=0,diff=0;
            for(int i=0;i<64;i++){
                int x=i%8,y=i/8;
                COLORREF want=(y+k+(d==4?x+1:x>=4))%2?RGB(0,0,255):RGB(255,0,0);
                bad+=pixels[i]!=want;
                diff+=pixels[i]!=GetPixel(dc,x,y);
            }
            fprintf(logfile," bad=%d diff=%d",bad,diff);
            if(!direct || !record || !ok || bad || diff)failed=1;
        }
        fputc('\n',logfile);
        if(emit){
            UINT n=GetEnhMetaFileBits(emf,0,NULL);
            BYTE *buf=n?malloc(n):NULL;
            if(!buf || GetEnhMetaFileBits(emf,n,buf)!=n || fwrite(&n,4,1,stdout)!=1 ||
               fwrite(buf,1,n,stdout)!=n)return 1;
            free(buf);
        }
        DeleteEnhMetaFile(emf);
    }
    SelectObject(dc,old);DeleteObject(bitmap);DeleteDC(dc);free(bits);
    return fflush(stdout)!=0 || failed;
}
