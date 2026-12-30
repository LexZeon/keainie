/* SPDX-License-Identifier: MIT
 * 微软 SelectPalette、SetPaletteEntries、CreateDIBPatternBrushPt、EnumEnhMetaFile、PlayEnhMetaFileRecord。
 * 接 Palette 和 PalUse。只用内存 DC 和内存 EMF，看看录制时索引会不会变成固定颜色。
 * MinGW-w64 -std=c11 -O1 -static -lgdi32 */
#include <windows.h>
#include <stdio.h>

static int CALLBACK visit(HDC dc,HANDLETABLE *table,const ENHMETARECORD *r,int count,LPARAM data)
{
    (void)dc;
    if(r->iType==EMR_HEADER || r->iType==EMR_EOF)return 1;
    printf(" %lu",r->iType);
    const DWORD *p=r->dParm;
    switch(r->iType){
    case EMR_CREATEPALETTE:printf("(%lu,%08lx)",p[0],p[1]);break;
    case EMR_SELECTPALETTE:printf("(%lx)",p[0]);break;
    case EMR_SETPALETTEENTRIES:printf("(%lu,%lu,%lu)",p[0],p[1],p[2]);break;
    case EMR_RESIZEPALETTE:printf("(%lu,%lu)",p[0],p[1]);break;
    case EMR_CREATEBRUSHINDIRECT:printf("(%lu,%lx)",p[0],p[2]);break;
    case EMR_CREATEDIBPATTERNBRUSHPT:printf("(%lu,%lu,%lu)",p[0],p[1],p[3]);break;
    case EMR_STRETCHDIBITS:printf("(%lu,%lu)",p[14],p[11]);break;
    case EMR_SETPIXELV:printf("(%lx)",p[2]);break;
    }
    return PlayEnhMetaFileRecord((HDC)data,table,r,count);
}

static void sample(HDC dc)
{
    for(int y=0;y<4;y++){
        putchar('/');
        for(int x=0;x<12;x++)printf("%06lx%s",GetPixel(dc,x,y),x==11?"":",");
    }
}
struct tile { BITMAPINFOHEADER header; WORD indices[2]; BYTE bits[4]; };
static int draw(HDC dc,int change,HPALETTE *palette,HBRUSH *brush,HBRUSH *pattern)
{
    struct { WORD version,count; PALETTEENTRY e[4]; } entries={
        0x300,4,{{20,40,60,0},{250,50,30,0},{40,230,70,0},{70,80,220,0}}
    };
    struct tile b={{sizeof(BITMAPINFOHEADER),4,1,1,8,BI_RGB,4,0,0,2,0},{1,3},{0,1,0,1}};
    *palette=CreatePalette((LOGPALETTE *)&entries);
    *brush=CreateSolidBrush(PALETTEINDEX(3));
    *pattern=CreateDIBPatternBrushPt(&b,DIB_PAL_COLORS);
    if(!*palette || !*brush || !*pattern)return 0;
    HPALETTE old=SelectPalette(dc,*palette,FALSE);
    HGDIOBJ was=SelectObject(dc,*brush);
    if(!old || !was)return 0;
    int ok=1;
    for(int x=0;x<12;x+=4){
        if(x==4){
            if(!SaveDC(dc))return 0;
            if(change==0){
                if(!SelectPalette(dc,GetStockObject(DEFAULT_PALETTE),FALSE))return 0;
            }else if(change==1){
                PALETTEENTRY e={255,200,20,0};
                printf(" set=%u",SetPaletteEntries(*palette,3,1,&e));
            }else printf(" resize=%d",ResizePalette(*palette,2));
        }
        if(x==8 && !RestoreDC(dc,-1))return 0;
        RealizePalette(dc);
        if(!PatBlt(dc,x,0,4,1,PATCOPY) || !SelectObject(dc,*pattern) ||
           !PatBlt(dc,x,1,4,1,PATCOPY) || !SelectObject(dc,*brush))ok=0;
        printf(" lines=%d",StretchDIBits(dc,x,2,4,1,0,0,4,1,b.bits,(BITMAPINFO *)&b,DIB_PAL_COLORS,SRCCOPY));
        for(int j=0;j<4;j++)if(!SetPixelV(dc,x+j,3,PALETTEINDEX(j)))ok=0;
    }
    SelectObject(dc,was);SelectPalette(dc,old,FALSE);
    return ok;
}
int main(void)
{
    HDC dc=CreateCompatibleDC(NULL);
    HBITMAP out=CreateBitmap(12,4,1,32,NULL);
    if(!dc || !out)return 1;
    HGDIOBJ was=SelectObject(dc,out);
    if(!was)return 1;
    int failed=0;
    for(int change=0;change<3;change++)for(int record=0;record<2;record++){
        if(!PatBlt(dc,0,0,12,4,WHITENESS))return 1;
        HDC dest=record?CreateEnhMetaFileW(dc,NULL,NULL,NULL):dc;
        HPALETTE palette=NULL;
        HBRUSH brush=NULL,pattern=NULL;
        if(!dest)return 1;
        printf("PrintPalette/%d_%d\t",change,record);
        int ok=draw(dest,change,&palette,&brush,&pattern);
        printf(" draw=%d",ok);
        if(!ok)failed=1;
        if(record){
            HENHMETAFILE emf=CloseEnhMetaFile(dest);
            if(!emf || !SaveDC(dc))return 1;
            ok=EnumEnhMetaFile(NULL,emf,visit,dc,NULL);
            printf(" play=%d",ok);
            if(!ok || !RestoreDC(dc,-1))failed=1;
            DeleteEnhMetaFile(emf);
        }
        sample(dc);puts("");
        DeleteObject(pattern);DeleteObject(brush);DeleteObject(palette);
    }
    SelectObject(dc,was);DeleteObject(out);DeleteDC(dc);
    return failed;
}
