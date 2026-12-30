/* SPDX-License-Identifier: MIT
 * 微软 ExtTextOutW、GetGlyphIndicesW、SetTextAlign、EnumEnhMetaFile、PlayEnhMetaFileRecord。
 * 接 Window/text_out_align。只用内存位图和内存 EMF，比较原文和字形号的字格、墨迹和收笔。
 * MinGW-w64 -std=c11 -O1 -static -lgdi32 */
#include <windows.h>
#include <stdio.h>

enum { SIDE=300 };

static int CALLBACK visit(HDC unused,HANDLETABLE *table,const ENHMETARECORD *r,int count,LPARAM data)
{
    (void)unused;
    if(r->iType==EMR_EXTTEXTOUTW && r->nSize>=sizeof(EMREXTTEXTOUTW)){
        const EMRTEXT *e=&((const EMREXTTEXTOUTW *)r)->emrtext;
        printf(" emf=%ld,%ld:%lx:%lu",e->ptlReference.x,e->ptlReference.y,e->fOptions,e->offDx);
        DWORD n=e->fOptions&ETO_PDY?6:3;
        if(e->nChars==3 && e->offDx && e->offDx<=r->nSize && n*sizeof(INT)<=r->nSize-e->offDx){
            INT dx[6];
            memcpy(dx,(const BYTE *)r+e->offDx,n*sizeof(INT));
            for(DWORD j=0;j<n;j++)printf(",%d",dx[j]);
        }
    }
    return PlayEnhMetaFileRecord((HDC)data,table,r,count);
}

static void measure(const DWORD *bits,DWORD color)
{
    int left=SIDE,top=SIDE,right=-1,bottom=-1,n=0;
    for(int y=0;y<SIDE;y++)for(int x=0;x<SIDE;x++)if((bits[y*SIDE+x]&0xffffff)==color){
        if(x<left)left=x;
        if(y<top)top=y;
        if(x>right)right=x;
        if(y>bottom)bottom=y;
        n++;
    }
    printf(" %d:%d,%d,%d,%d",n,left,top,right,bottom);
}

int main(void)
{
    BITMAPINFO b={0};
    b.bmiHeader=(BITMAPINFOHEADER){sizeof(BITMAPINFOHEADER),SIDE,-SIDE,1,32,BI_RGB,0,0,0,0,0};
    HDC dc=CreateCompatibleDC(NULL);
    void *bits=NULL;
    HBITMAP bm=CreateDIBSection(dc,&b,DIB_RGB_COLORS,&bits,NULL,0);
    HFONT font=CreateFontW(-32,0,0,0,400,0,0,0,DEFAULT_CHARSET,0,0,NONANTIALIASED_QUALITY,0,L"Arial");
    if(!dc || !bits || !bm || !font)return 1;
    HGDIOBJ old=SelectObject(dc,bm),was=SelectObject(dc,font);
    WORD ids[3];
    if(!old || !was || GetGlyphIndicesW(dc,L"HIH",3,ids,0)!=3)return 1;
    const UINT align[]={TA_LEFT,TA_CENTER,TA_RIGHT};
    int failed=0;
    for(int a=0;a<3;a++)for(int mode=0;mode<4;mode++)for(int glyph=0;glyph<2;glyph++)for(int rec=0;rec<2;rec++){
        if(!PatBlt(dc,0,0,SIDE,SIDE,WHITENESS) || !SaveDC(dc))return 1;
        HDC d=rec?CreateEnhMetaFileW(dc,NULL,NULL,NULL):dc;
        if(!d || !SelectObject(d,font) || !MoveToEx(d,150,150,NULL))return 1;
        SetTextAlign(d,align[a]|TA_BASELINE|TA_UPDATECP);
        SetBkMode(d,OPAQUE);SetBkColor(d,RGB(255,0,0));SetTextColor(d,0);
        const INT dx[]={44,24,41},pdy[]={44,16,24,-16,41,mode==3?17:0};
        UINT flags=(glyph?ETO_GLYPH_INDEX:0)|(mode>=2?ETO_PDY:0);
        int ok=ExtTextOutW(d,10,10,flags,NULL,glyph?(LPCWSTR)ids:L"HIH",3,mode>=2?pdy:mode?dx:NULL);
        POINT p;
        if(!GetCurrentPositionEx(d,&p))return 1;
        printf("PrintGlyph/%d_%d_%d_%d\tdraw=%d cp=%ld,%ld",a,mode,glyph,rec,ok,p.x,p.y);
        if(!ok)failed=1;
        if(rec){
            HENHMETAFILE emf=CloseEnhMetaFile(d);
            if(!emf)return 1;
            ok=EnumEnhMetaFile(NULL,emf,visit,dc,NULL);
            if(!GetCurrentPositionEx(dc,&p))return 1;
            printf(" play=%d cp=%ld,%ld",ok,p.x,p.y);
            if(!ok)failed=1;
            DeleteEnhMetaFile(emf);
        }
        GdiFlush();measure(bits,0xff0000);measure(bits,0);puts("");
        if(!RestoreDC(dc,-1))return 1;
    }
    SelectObject(dc,was);SelectObject(dc,old);
    DeleteObject(font);DeleteObject(bm);DeleteDC(dc);
    return failed;
}
