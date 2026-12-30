/* SPDX-License-Identifier: MIT
 * 微软 MaskBlt、PlgBlt、EnumEnhMetaFile 和 PlayEnhMetaFileRecord。
 * 接 Window/be_maskblt、be_plgblt。用内存 DC 问两张位图各录多少，掩码起点不对齐时读哪些位。
 * MinGW-w64 -std=c11 -O1 -static -lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <fcntl.h>
#include <io.h>

static FILE *logfile;
static int variant=-1;

/* [MS-EMF] EMR_MASKBLT、EMR_PLGBLT，Window/dibdraw_mask_10 和 up。
 * 在自己录的小图后换上同样的位，分别给倒序色表、正倒行和空掩码。 */
static int alternate(HDC dst,HANDLETABLE *table,const ENHMETARECORD *r,int count)
{
    if(r->nSize>65536)return 0;
    BYTE *buf=calloc(1,r->nSize+96);
    if(!buf)return 0;
    memcpy(buf,r,r->nSize);
    ENHMETARECORD *copy=(ENHMETARECORD *)buf;
    DWORD *m=(DWORD *)(buf+(r->iType==EMR_MASKBLT?108:120));
    if(variant==2)memset(m,0,20);
    else{
        BITMAPINFO *bi=(BITMAPINFO *)(buf+r->nSize);
        bi->bmiHeader.biSize=40;bi->bmiHeader.biWidth=16;bi->bmiHeader.biHeight=variant?-12:12;
        bi->bmiHeader.biPlanes=1;bi->bmiHeader.biBitCount=1;
        bi->bmiColors[0]=(RGBQUAD){255,255,255,0};
        for(int y=0;y<8;y++){
            BYTE *line=buf+r->nSize+48+4*(variant?2+y:9-y);
            line[0]=(BYTE)(0x51+y*31);line[1]=(BYTE)(0xa3+y*27);
        }
        m[0]=DIB_RGB_COLORS;m[1]=r->nSize;m[2]=48;m[3]=r->nSize+48;m[4]=48;
        copy->nSize+=96;
    }
    int ok=PlayEnhMetaFileRecord(dst,table,copy,count);
    free(buf);
    return ok;
}

static int CALLBACK visit(HDC dc,HANDLETABLE *table,const ENHMETARECORD *r,int count,LPARAM data)
{
    (void)dc;
    if(r->iType==EMR_MASKBLT && r->nSize>=128){
        const EMRMASKBLT *m=(const EMRMASKBLT *)r;
        fprintf(logfile," rop=%08lx src=%ld,%ld,%lu mask=%ld,%ld,%lu",m->dwRop,
                m->xSrc,m->ySrc,m->cbBitsSrc,m->xMask,m->yMask,m->cbBitsMask);
    }else if(r->iType==EMR_PLGBLT && r->nSize>=140){
        const EMRPLGBLT *m=(const EMRPLGBLT *)r;
        fprintf(logfile," plg=%ld,%ld,%lu mask=%ld,%ld,%lu",
                m->xSrc,m->ySrc,m->cbBitsSrc,m->xMask,m->yMask,m->cbBitsMask);
    }else return 1;
    if(variant>=0)return alternate((HDC)data,table,r,count);
    return PlayEnhMetaFileRecord((HDC)data,table,r,count);
}

static int sample(HDC dc,COLORREF ref[64],int compare)
{
    int diff=0;
    for(int y=1;y<=8;y++){
        fputc('/',logfile);
        for(int x=1;x<=8;x++){
            COLORREF v=GetPixel(dc,x,y);
            int at=8*(y-1)+x-1;
            if(compare)diff+=v!=ref[at];else ref[at]=v;
            fputc(v==RGB(255,255,255)?'.':v==RGB(255,0,0)?'r':v==RGB(0,0,255)?'b':
                  v==0?'k':v==RGB(0,255,255)?'c':v==RGB(255,255,0)?'y':'?',logfile);
        }
    }
    return diff;
}

static HBITMAP plane(HDC dc,int large,int mask)
{
    struct { BITMAPINFOHEADER h; RGBQUAD rgb[2]; } info={0};
    info.h.biSize=sizeof(info.h);info.h.biWidth=large?5100:16;info.h.biHeight=large?-6600:-12;
    info.h.biPlanes=1;info.h.biBitCount=1;
    if(mask)info.rgb[1]=(RGBQUAD){255,255,255,0};
    else {info.rgb[0].rgbRed=255;info.rgb[1].rgbBlue=255;}
    BYTE *bits=NULL;
    HBITMAP image=CreateDIBSection(dc,(BITMAPINFO *)&info,DIB_RGB_COLORS,(void **)&bits,NULL,0);
    if(!image || !bits)return NULL;
    for(int j=0;j<8;j++){
        BYTE *p=bits+(j+(mask?2:1))*(large?640:4);
        p[0]=(BYTE)(mask?0x51+j*31:0x87+j*17);
        p[1]=(BYTE)(mask?0xa3+j*27:0);
    }
    return image;
}

int main(int argc,char **argv)
{
    int emit=argc>=2 && !strcmp(argv[1],"--emit");
    int small=argc==2 && !strcmp(argv[1],"--small");
    int first=argc==3?atoi(argv[2]):0;
    if(first<0 || first>5)return 1;
    logfile=emit?stderr:stdout;
    if(emit && _setmode(_fileno(stdout),_O_BINARY)<0)return 1;
    HDC dst=CreateCompatibleDC(NULL),src=CreateCompatibleDC(NULL);
    HBITMAP out=CreateBitmap(10,10,1,32,NULL);
    if(!dst || !src || !out)return 1;
    HGDIOBJ old=SelectObject(dst,out);
    if(!old)return 1;
    int failed=0;
    for(int k=first;k<(argc==3?first+1:6);k++){
        COLORREF ref[64];
        if(small)variant=k%3;
        HBITMAP in=plane(src,!small && k!=1,0),mask=plane(src,!small && k!=0,1);
        if(!in || !mask)return 1;
        HGDIOBJ prev=SelectObject(src,in);
        HDC rec=CreateEnhMetaFileW(dst,NULL,NULL,NULL);
        if(!prev || !rec || !PatBlt(dst,0,0,10,10,WHITENESS))return 1;
        POINT pts[3][3]={{{1,1},{9,1},{1,9}},{{9,1},{9,9},{1,1}},{{9,1},{1,1},{9,9}}};
        fprintf(logfile,"Mask/%d",k);
        for(int j=0;j<2;j++){
            HDC target=j?rec:dst;
            DWORD rop=k==2?MAKEROP4(SRCINVERT,SRCCOPY):MAKEROP4(SRCCOPY,BLACKNESS);
            HBITMAP use=variant==2?NULL:mask;
            int ok=k<3?MaskBlt(target,1,1,8,8,src,0,1,use,3,2,rop):
                       PlgBlt(target,pts[k-3],src,0,1,8,8,use,3,2);
            fprintf(logfile," %s=%d",j?"record":"direct",ok);
            if(!j)sample(dst,ref,0);
            if(!ok)failed=1;
        }
        HENHMETAFILE emf=CloseEnhMetaFile(rec);
        if(!emf || !PatBlt(dst,0,0,10,10,WHITENESS))return 1;
        int ok=EnumEnhMetaFile(NULL,emf,visit,dst,NULL);
        fprintf(logfile," play=%d",ok);int diff=sample(dst,ref,1);
        fprintf(logfile," diff=%d\n",diff);
        if(!ok)failed=1;
        /* 微软 GetEnhMetaFileBits。长度和记录依次交给 print-emf.m --mask-files。 */
        if(emit){
            UINT n=GetEnhMetaFileBits(emf,0,NULL);
            BYTE *buf=n?malloc(n):NULL;
            if(!buf || GetEnhMetaFileBits(emf,n,buf)!=n || fwrite(&n,sizeof(n),1,stdout)!=1 ||
               fwrite(buf,1,n,stdout)!=n)failed=1;
            free(buf);
        }
        DeleteEnhMetaFile(emf);SelectObject(src,prev);DeleteObject(in);DeleteObject(mask);
    }
    SelectObject(dst,old);DeleteObject(out);DeleteDC(src);DeleteDC(dst);
    return failed || fflush(stdout)!=0;
}
