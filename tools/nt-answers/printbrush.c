/* SPDX-License-Identifier: MIT
 * 微软 SetBrushOrgEx、SetWorldTransform、PatBlt、EnumEnhMetaFile、PlayEnhMetaFileRecord。
 * 接 Window/dibdraw_tile_*。只用内存 DC，比较直接画、逐记录回放的图案和原点。 */
#include <windows.h>
#include <stdio.h>

static int CALLBACK visit(HDC dc,HANDLETABLE *table,const ENHMETARECORD *r,int count,LPARAM data)
{
    (void)dc;
    if(r->iType==EMR_HEADER || r->iType==EMR_EOF)return 1;
    printf(" %lu",r->iType);
    if(r->iType==EMR_SETBRUSHORGEX && r->nSize>=16)
        printf("(%ld,%ld)",(LONG)r->dParm[0],(LONG)r->dParm[1]);
    if(r->iType==EMR_RECTANGLE && r->nSize>=24)
        printf("(%ld,%ld,%ld,%ld)",(LONG)r->dParm[0],(LONG)r->dParm[1],(LONG)r->dParm[2],(LONG)r->dParm[3]);
    if(r->iType==EMR_BITBLT && r->nSize>=100)printf("(%08lx)",r->dParm[8]);
    return PlayEnhMetaFileRecord((HDC)data,table,r,count);
}

static int draw(HDC dc,HBRUSH brush,int mode,int op)
{
    XFORM m={1,0,0,1,0,0};
    if(mode==1){m.eM11=2;m.eM22=2;}
    if(mode==2){m.eM21=.5f;m.eDx=-3.25f;}
    if(mode==3){m.eM11=-1;m.eDx=24;}
    if(!SaveDC(dc))return 0;
    int ok=SelectObject(dc,brush) && SelectObject(dc,GetStockObject(NULL_PEN)) &&
        SetBkMode(dc,TRANSPARENT) && SetBrushOrgEx(dc,7,5,NULL) &&
        ExcludeClipRect(dc,4,3,9,8)!=ERROR && SetGraphicsMode(dc,GM_ADVANCED) &&
        SetWorldTransform(dc,&m);
    int w=mode==1?10:20,h=mode==1?5:10;
    if(ok)ok=op==2?Rectangle(dc,1,1,w+1,h+1):PatBlt(dc,1,1,w,h,op?PATINVERT:PATCOPY);
    return RestoreDC(dc,-1) && ok;
}

int main(void)
{
    BITMAPINFO info={0};
    info.bmiHeader=(BITMAPINFOHEADER){sizeof(BITMAPINFOHEADER),24,-12,1,32,BI_RGB,0,0,0,0,0};
    HDC dc=CreateCompatibleDC(NULL);
    DWORD *pixels=NULL;
    HBITMAP out=CreateDIBSection(dc,&info,DIB_RGB_COLORS,(void **)&pixels,NULL,0);
    if(!dc || !out || !pixels)return 1;
    HGDIOBJ old=SelectObject(dc,out);
    struct {BITMAPINFOHEADER header;DWORD bits[9];} tile={
        {sizeof(BITMAPINFOHEADER),3,-3,1,32,BI_RGB,36,0,0,0,0},{1,2,3,4,5,6,7,8,9}
    };
    HBRUSH brushes[]={CreateDIBPatternBrushPt(&tile,DIB_RGB_COLORS),CreateHatchBrush(HS_CROSS,RGB(0,0,1))};
    if(!old || !brushes[0] || !brushes[1])return 2;
    int failed=0;
    for(int k=0;k<2;k++)for(int mode=0;mode<4;mode++)for(int op=0;op<3;op++)for(int record=0;record<2;record++){
        if(!PatBlt(dc,0,0,24,12,WHITENESS))return 3;
        HDC target=record?CreateEnhMetaFileW(dc,NULL,NULL,NULL):dc;
        if(!target)return 4;
        int ok=draw(target,brushes[k],mode,op);
        printf("PrintBrush/%d_%d_%d_%d\tdraw=%d",k,mode,op,record,ok);
        if(!ok)failed=1;
        if(record){
            HENHMETAFILE emf=CloseEnhMetaFile(target);
            if(!emf || !SaveDC(dc))return 5;
            ok=EnumEnhMetaFile(NULL,emf,visit,dc,NULL);
            printf(" play=%d",ok);
            if(!ok || !RestoreDC(dc,-1))failed=1;
            DeleteEnhMetaFile(emf);
        }
        GdiFlush();
        for(int j=0;j<24*12;j++){
            if(j%24==0)putchar('/');
            DWORD v=pixels[j]&0xffffff;
            if(op==1 && v!=0xffffff)v^=0xffffff;
            putchar(v==0xffffff?'.':v>=1 && v<=9?'0'+(int)v:'?');
        }
        putchar('\n');
    }
    SelectObject(dc,old);DeleteObject(out);DeleteDC(dc);
    DeleteObject(brushes[0]);DeleteObject(brushes[1]);
    return failed;
}
