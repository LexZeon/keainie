/* SPDX-License-Identifier: MIT
 * 据微软 ExtFloodFill、SetROP2、EnumEnhMetaFile、PlayEnhMetaFileRecord 和 Window/be_flood。
 * 对照内存中直画、录制和逐条回放。只画内存 DIB，不打开打印机。 */
#include <windows.h>
#include <stdio.h>

static int CALLBACK visit(HDC dc,HANDLETABLE *table,const ENHMETARECORD *r,int count,LPARAM data)
{
    (void)dc;
    if(r->iType==EMR_HEADER || r->iType==EMR_EOF)return 1;
    BOOL ok=PlayEnhMetaFileRecord((HDC)data,table,r,count);
    printf(" %lu",r->iType);
    if(r->iType==EMR_EXTFLOODFILL && r->nSize>=24){
        printf("(%ld,%ld,%08lx,%lu)=%d",(LONG)r->dParm[0],(LONG)r->dParm[1],r->dParm[2],r->dParm[3],ok);
        /* 起点无效时也让后面的记录继续。 */
        return 1;
    }
    return ok;
}

int main(void)
{
    BITMAPINFO info={0};
    info.bmiHeader=(BITMAPINFOHEADER){sizeof(BITMAPINFOHEADER),18,-8,1,32,BI_RGB,0,0,0,0,0};
    HDC dc=CreateCompatibleDC(NULL);
    DWORD *bits=NULL;
    HBITMAP image=CreateDIBSection(dc,&info,DIB_RGB_COLORS,(void **)&bits,NULL,0);
    if(!dc || !image || !bits)return 1;
    HGDIOBJ old=SelectObject(dc,image);
    HBRUSH blue=CreateSolidBrush(RGB(0,0,255));
    if(!old || !blue)return 2;
    for(int k=0;k<6;k++)for(int surface=0;surface<2;surface++)for(int record=0;record<2;record++){
        GdiFlush();
        for(int i=0;i<18*8;i++)bits[i]=i%18==9?0:i%18==6?0xff0000:0xffffff;
        HDC dst=record?CreateEnhMetaFileW(dc,NULL,NULL,NULL):dc;
        if(!dst || !SaveDC(dst) || !SelectObject(dst,k==1?GetStockObject(NULL_BRUSH):blue) ||
           !SetROP2(dst,k==2?R2_XORPEN:R2_COPYPEN))return 3;
        if(k==4 && ExcludeClipRect(dst,1,1,4,4)==ERROR)return 4;
        if(k==5){
            XFORM m={1,0,0,1,7.5f,0};
            if(!SetGraphicsMode(dst,GM_ADVANCED) || !SetWorldTransform(dst,&m))return 5;
        }
        BOOL ok=ExtFloodFill(dst,k==3?9:2,2,surface?0xffffff:0,surface?FLOODFILLSURFACE:FLOODFILLBORDER);
        printf("PrintFlood/%d_%d_%d\tdraw=%d",k,surface,record,ok);
        if(!RestoreDC(dst,-1))return 6;
        if(record){
            HENHMETAFILE emf=CloseEnhMetaFile(dst);
            if(!emf || !SaveDC(dc))return 7;
            printf(" play=%d",EnumEnhMetaFile(NULL,emf,visit,dc,NULL));
            if(!RestoreDC(dc,-1))return 8;
            DeleteEnhMetaFile(emf);
        }
        GdiFlush();
        for(int j=0;j<18*8;j++){
            if(j%18==0)putchar('/');
            DWORD v=bits[j]&0xffffff;
            putchar(v==0xffffff?'.':v==0?'#':v==255?'b':v==0xff0000?'r':v==0xffff00?'y':v==0xff00ff?'m':'?');
        }
        putchar('\n');
    }
    SelectObject(dc,old);DeleteObject(image);DeleteObject(blue);DeleteDC(dc);
    return 0;
}
