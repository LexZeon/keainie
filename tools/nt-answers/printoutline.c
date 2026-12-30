/* SPDX-License-Identifier: MIT
 * 据微软 BeginPath、ExtTextOutW、GetPath、EnumEnhMetaFile、PlayEnhMetaFileRecord。
 * 接 Window/path_text_*。只用内存 DC 和内存 EMF，问裁剪、错行和字格交叠时
 * 记录了哪些轮廓、笔尖在哪里。比较直接画和逐条回放，既不打印也不存文件。
 * MinGW-w64 -std=c11 -O1 -static -lgdi32 */
#include <windows.h>
#include <stdio.h>

enum { SIDE=256 };

static void path_info(HDC dc)
{
    POINT pos={0},p[1024];
    BYTE type[1024];
    int n=GetPath(dc,p,type,1024),figures=0;
    DWORD hash=0;
    for(int i=0;i<n;i++){
        if(type[i]==PT_MOVETO)figures++;
        hash=(hash*33+type[i])*33+(DWORD)p[i].x;
        hash=hash*33+(DWORD)p[i].y;
    }
    int ok=GetCurrentPositionEx(dc,&pos);
    printf(" path=%d,%d,%08lx cp=%d,%ld,%ld",n,figures,hash,ok,pos.x,pos.y);
}

static int CALLBACK visit(HDC ignored,HANDLETABLE *table,const ENHMETARECORD *r,int count,LPARAM data)
{
    HDC dc=(HDC)data;
    (void)ignored;
    if(r->iType==EMR_EXTTEXTOUTW && r->nSize>=sizeof(EMREXTTEXTOUTW)){
        const EMRTEXT *e=&((const EMREXTTEXTOUTW *)r)->emrtext;
        printf(" text=%lx,%lu,%lu",e->fOptions,e->nChars,e->offDx);
    }
    if(!PlayEnhMetaFileRecord(dc,table,r,count))return 0;
    if(r->iType==EMR_ENDPATH)path_info(dc);
    return 1;
}

int main(void)
{
    BITMAPINFO info={0};
    info.bmiHeader=(BITMAPINFOHEADER){sizeof(BITMAPINFOHEADER),SIDE,-SIDE,1,32,BI_RGB,0,0,0,0,0};
    HDC dc=CreateCompatibleDC(NULL);
    void *mem=NULL;
    HBITMAP image=CreateDIBSection(dc,&info,DIB_RGB_COLORS,&mem,NULL,0);
    HFONT font=CreateFontW(-36,0,0,0,400,0,0,0,DEFAULT_CHARSET,OUT_TT_ONLY_PRECIS,0,NONANTIALIASED_QUALITY,0,L"Arial");
    if(!dc || !mem || !image || !font)return 1;
    HGDIOBJ old=SelectObject(dc,image),was=SelectObject(dc,font);
    WORD ids[3];
    if(!old || !was || GetGlyphIndicesW(dc,L"OIO",3,ids,0)!=3)return 1;
    for(int flags=0;flags<=6;flags+=2)for(int back=1;back<=2;back++)
    for(int rule=1;rule<=2;rule++)for(int glyph=0;glyph<2;glyph++)for(int rec=0;rec<2;rec++){
        if(!PatBlt(dc,0,0,SIDE,SIDE,WHITENESS) || !SaveDC(dc))return 1;
        HDC d=rec?CreateEnhMetaFileW(dc,NULL,NULL,NULL):dc;
        if(!d || !SelectObject(d,font) || !SelectObject(d,GetStockObject(BLACK_BRUSH)))return 1;
        SetBkMode(d,back);SetBkColor(d,RGB(255,0,0));SetTextColor(d,RGB(0,0,255));
        SetTextAlign(d,TA_UPDATECP|TA_BASELINE);SetPolyFillMode(d,rule);
        if(!MoveToEx(d,60,110,NULL) || !BeginPath(d))return 1;
        const RECT box={80,60,150,140};
        const INT dx[]={44,16,24,-16,40,9};
        UINT f=flags|ETO_PDY|(glyph?ETO_GLYPH_INDEX:0);
        int ok=ExtTextOutW(d,10,10,f,flags?&box:NULL,glyph?(LPCWSTR)ids:L"OIO",3,dx);
        if(!EndPath(d))return 1;
        printf("PrintOutline/%d_%d_%d_%d_%d\ttextok=%d",flags,back,rule,glyph,rec,ok);
        path_info(d);
        printf(" fill=%d",FillPath(d));
        if(rec){
            HENHMETAFILE emf=CloseEnhMetaFile(d);
            if(!emf)return 1;
            int play=EnumEnhMetaFile(NULL,emf,visit,dc,NULL);
            printf(" play=%d",play);
            DeleteEnhMetaFile(emf);
        }
        GdiFlush();
        int black=0,red=0,blue=0;
        for(int j=0;j<SIDE*SIDE;j++){
            DWORD c=((DWORD *)mem)[j]&0xffffff;
            black+=c==0;red+=c==0xff0000;blue+=c==255;
        }
        printf(" ink=%d,%d,%d\n",black,red,blue);
        if(!RestoreDC(dc,-1))return 1;
    }
    SelectObject(dc,was);SelectObject(dc,old);
    DeleteObject(font);DeleteObject(image);DeleteDC(dc);
    return 0;
}
