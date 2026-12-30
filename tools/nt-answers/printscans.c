/* SPDX-License-Identifier: MIT
 * 微软 SetDIBitsToDevice、EnumEnhMetaFile、PlayEnhMetaFileRecord 和 Window/dib_to_device。
 * 同一幅图分三次贴，检查录到哪几行。只用内存 DC。--emit 另给 Mac 侧逐点验 PDF。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static const int starts[]={2,0,4};
static int records,wrong;
static int CALLBACK replay(HDC dc,HANDLETABLE *table,const ENHMETARECORD *r,int count,LPARAM data)
{
    (void)dc;
    if(r->iType==EMR_HEADER || r->iType==EMR_EOF)return 1;
    if(r->iType==EMR_SETDIBITSTODEVICE && r->nSize>=76){
        const EMRSETDIBITSTODEVICE *a=(const EMRSETDIBITSTODEVICE *)r;
        printf(" [%ld,%ld,%ld,%ld,%lu+%lu,%lu]",a->xDest,a->yDest,a->cxSrc,a->cySrc,
               a->iStartScan,a->cScans,a->cbBitsSrc);
        if(a->iStartScan!=(DWORD)starts[records%3] || a->cScans!=2 || a->cbBitsSrc!=64)wrong++;
        records++;
    }
    return PlayEnhMetaFileRecord((HDC)data,table,r,count);
}
static DWORD sample(int x,int y)
{
    return (DWORD)((x+1)*0x1b0000+(y+1)*0x2300+0x55);
}
static int draw(HDC dst,int mode,int top)
{
    BITMAPINFO info={0};
    info.bmiHeader=(BITMAPINFOHEADER){40,8,top?-6:6,1,32,BI_RGB,0,0,0,0,0};
    XFORM m={0,1,-1,0,24,0};
    if(!SaveDC(dst))return 0;
    if(mode==1 && (!SetMapMode(dst,MM_ANISOTROPIC) || !SetWindowExtEx(dst,1,1,NULL) ||
                   !SetViewportExtEx(dst,2,2,NULL)))return 0;
    if(mode==2 && (!SetGraphicsMode(dst,GM_ADVANCED) || !SetWorldTransform(dst,&m)))return 0;
    for(int k=0;k<3;k++){
        /* 各次只交前两行，余下填相同的灰色，使两种录制长度都可读。 */
        DWORD pixels[48];
        memset(pixels,0x55,sizeof(pixels));
        for(int j=0;j<16;j++){
            int row=starts[k]+j/8;
            pixels[j]=sample(j%8,top?row:5-row);
        }
        int n=SetDIBitsToDevice(dst,4,4,8,6,0,0,starts[k],2,pixels,&info,DIB_RGB_COLORS);
        printf(" %d",n);
    }
    return RestoreDC(dst,-1);
}
int main(int argc,char **argv)
{
    BITMAPINFO info={0};
    info.bmiHeader=(BITMAPINFOHEADER){40,32,-24,1,32,BI_RGB,0,0,0,0,0};
    HDC dc=CreateCompatibleDC(NULL);
    DWORD *bits=NULL;
    HBITMAP image=CreateDIBSection(dc,&info,DIB_RGB_COLORS,(void **)&bits,NULL,0);
    if(!dc || !image || !bits)return 1;
    HGDIOBJ old=SelectObject(dc,image);
    if(!old)return 2;
    int bad=0;
    for(int mode=0;mode<3;mode++)for(int top=0;top<2;top++)for(int rec=0;rec<2;rec++){
        GdiFlush();
        memset(bits,255,32*24*4);
        HDC dst=rec?CreateEnhMetaFileW(dc,NULL,NULL,NULL):dc;
        printf("PrintScans/%d_%d_%d",mode,top,rec);
        if(!dst || !draw(dst,mode,top))return 3;
        if(rec){
            HENHMETAFILE emf=CloseEnhMetaFile(dst);
            if(!emf || !SaveDC(dc) || !SetGraphicsMode(dc,GM_ADVANCED))return 4;
            int played=EnumEnhMetaFile(NULL,emf,replay,dc,NULL);
            printf(" play=%d",played);
            if(!RestoreDC(dc,-1))return 5;
            if(argc==2 && !strcmp(argv[1],"--emit")){
                BYTE bytes[8192];
                UINT size=GetEnhMetaFileBits(emf,sizeof(bytes),bytes);
                if(!size || size>sizeof(bytes))return 6;
                printf("\nEMF %d %d ",mode,top);
                for(UINT j=0;j<size;j++)printf("%02x",bytes[j]);
            }
            DeleteEnhMetaFile(emf);
        }
        GdiFlush();
        int changed=0,miss=0;
        for(int y=0;y<24;y++)for(int x=0;x<32;x++){
            int a=x-(mode==1?8:mode==2?20:4),b=y-(mode==1?8:4);
            DWORD want=a>=0 && a<8 && b>=0 && b<6?sample(a,b):0xffffff;
            DWORD got=bits[32*y+x]&0xffffff;
            changed+=got!=0xffffff;
            miss+=want!=got;
        }
        printf(" changed=%d bad=%d\n",changed,miss);
        bad+=miss;
    }
    printf("records=%d band_mismatch=%d pixel_mismatch=%d\n",records,wrong,bad);
    SelectObject(dc,old);DeleteObject(image);DeleteDC(dc);
    return argc==2 && !strcmp(argv[1],"--check") && (wrong || records!=18 || bad);
}
