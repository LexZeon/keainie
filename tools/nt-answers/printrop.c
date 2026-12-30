/* SPDX-License-Identifier: MIT
 * 据微软 PatBlt、SetMapMode、EnumEnhMetaFile、PlayEnhMetaFileRecord。
 * 在小剪区内画超过 3200 万点的目标，比较直画、录制参数和逐条回放。只用内存 DC。 */
#include <windows.h>
#include <stdio.h>

static int CALLBACK replay(HDC dc,HANDLETABLE *table,const ENHMETARECORD *r,int count,LPARAM data)
{
    (void)dc;
    if(r->iType==EMR_HEADER || r->iType==EMR_EOF)return 1;
    printf(" %lu",r->iType);
    if(r->iType==EMR_BITBLT && r->nSize>=100){
        const DWORD *a=r->dParm;
        printf("(%ld,%ld,%ld,%ld,%08lx,bmi=%lu,bits=%lu)",
               (LONG)a[4],(LONG)a[5],(LONG)a[6],(LONG)a[7],a[8],a[20],a[22]);
    }
    return PlayEnhMetaFileRecord((HDC)data,table,r,count);
}

static int paint(HDC dc,HBRUSH red,int mode,DWORD rop)
{
    if(!SaveDC(dc))return 0;
    int ready=SelectObject(dc,red) && IntersectClipRect(dc,1,1,15,9)!=ERROR &&
              ExcludeClipRect(dc,6,3,9,7)!=ERROR;
    if(mode==1)ready=ready && SetMapMode(dc,MM_ANISOTROPIC) &&
        SetWindowExtEx(dc,510,1100,NULL) && SetViewportExtEx(dc,1,1,NULL);
    int x=mode==1?1020:mode==2?12:2,y=mode==1?2200:mode==3?8:2;
    int ok=ready && PatBlt(dc,x,y,mode==2?-5100:5100,mode==3?-6600:6600,rop);
    return RestoreDC(dc,-1) && ok;
}

int main(void)
{
    BITMAPINFO info={0};
    info.bmiHeader=(BITMAPINFOHEADER){sizeof(BITMAPINFOHEADER),16,-10,1,32,BI_RGB,0,0,0,0,0};
    HDC dc=CreateCompatibleDC(NULL);
    DWORD *bits=NULL;
    HBITMAP image=CreateDIBSection(dc,&info,DIB_RGB_COLORS,(void **)&bits,NULL,0);
    HBRUSH red=CreateSolidBrush(RGB(255,0,0));
    if(!dc || !image || !bits || !red)return 1;
    HGDIOBJ old=SelectObject(dc,image);
    if(!old)return 2;
    for(int mode=0;mode<4;mode++)for(int op=0;op<2;op++)for(int record=0;record<2;record++){
        GdiFlush();
        for(int k=0;k<160;k++)bits[k]=k%16<8?0xffffff:0;
        HDC dst=record?CreateEnhMetaFileW(dc,NULL,NULL,NULL):dc;
        if(!dst)return 3;
        int ok=paint(dst,red,mode,op?PATINVERT:DSTINVERT);
        printf("PrintRop/%d_%d_%d\tdraw=%d",mode,op,record,ok);
        if(record){
            HENHMETAFILE emf=CloseEnhMetaFile(dst);
            if(!emf || !SaveDC(dc))return 4;
            int played=EnumEnhMetaFile(NULL,emf,replay,dc,NULL);
            printf(" play=%d",played);
            if(!RestoreDC(dc,-1))return 5;
            DeleteEnhMetaFile(emf);
        }
        GdiFlush();
        for(int k=0;k<160;k++){
            if(k%16==0)putchar('/');
            DWORD v=bits[k]&0xffffff;
            putchar(v==0xffffff?'.':v==0?'#':v==0xff0000?'r':v==0xffff?'c':'?');
        }
        putchar('\n');
    }
    SelectObject(dc,old);DeleteObject(red);DeleteObject(image);DeleteDC(dc);
    return 0;
}
