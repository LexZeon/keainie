/* SPDX-License-Identifier: MIT
 * 微软 ExtCreatePen、SetBkMode、WidenPath、PlayEnhMetaFile。接 Window/extpen_draw_user。
 * 问奇数项、含零、自定表和几何点划线的节拍，比较直接画、录下的表和回放。
 * 只用内存 DC、内存 EMF。MinGW-w64 -std=c11 -O1 -static -lgdi32 */
#include <windows.h>
#include <stdio.h>

static int CALLBACK visit(HDC dc,HANDLETABLE *table,const ENHMETARECORD *r,int count,LPARAM data)
{
    (void)dc;(void)table;(void)count;(void)data;
    if(r->iType==EMR_EXTCREATEPEN && r->nSize>=52){
        printf(" stored=%lx/%lu/%lu",r->dParm[5],r->dParm[6],r->dParm[10]);
        for(DWORD j=0;j<r->dParm[10] && j<(r->nSize-52)/4;j++)printf(",%lu",r->dParm[11+j]);
    }
    if(r->iType==EMR_WIDENPATH)printf(" widen-record");
    return 1;
}

static int draw(HDC dc,HPEN pen,int widen)
{
    HGDIOBJ old=SelectObject(dc,pen);
    if(!old || SetBkColor(dc,RGB(255,0,0))==CLR_INVALID || !SetBkMode(dc,OPAQUE))return 0;
    HGDIOBJ brush=SelectObject(dc,GetStockObject(BLACK_BRUSH));
    int ok=brush && (!widen || BeginPath(dc)) && MoveToEx(dc,0,4,NULL) && LineTo(dc,20,4) && LineTo(dc,96,4);
    if(widen && ok){
        ok=EndPath(dc);
        SetLastError(0xdead);
        int w=WidenPath(dc);
        printf(" widen=%d,%lu",w,GetLastError());
        ok=FillPath(dc) && ok;
    }
    SelectObject(dc,brush);
    SelectObject(dc,old);
    return ok;
}

static void row(HDC dc)
{
    putchar(' ');
    for(int x=0;x<96;x++){
        COLORREF c=GetPixel(dc,x,4);
        putchar(c==0?'#':c==RGB(255,0,0)?'r':c==RGB(255,255,255)?'.':'?');
    }
}

int main(void)
{
    static const DWORD parts[][4]={{3,1},{3,1,2},{0,2,3,1},{3,0,2,4},{1}};
    static const DWORD counts[]={2,3,4,4,1,0,0,0};
    static const DWORD styles[]={PS_USERSTYLE,PS_USERSTYLE,PS_USERSTYLE,PS_USERSTYLE,PS_USERSTYLE,
                                 PS_DOT,PS_DASHDOT,PS_DASHDOTDOT};
    HDC dc=CreateCompatibleDC(NULL);
    HBITMAP bitmap=CreateBitmap(96,8,1,32,NULL);
    HGDIOBJ old=dc && bitmap?SelectObject(dc,bitmap):NULL;
    if(!old)return 1;
    LOGBRUSH brush={BS_SOLID,0,0};
    RECT bounds={0,0,96,8};
    /* CreateEnhMetaFile 的外框用 0.01 毫米。固定全幅，免得空白或只画了一行时被拉满。 */
    RECT frame={0,0,MulDiv(9600,GetDeviceCaps(dc,HORZSIZE),GetDeviceCaps(dc,HORZRES)),
                    MulDiv(800,GetDeviceCaps(dc,VERTSIZE),GetDeviceCaps(dc,VERTRES))};
    if(frame.right<=0 || frame.bottom<=0)return 6;
    for(int geo=0;geo<2;geo++)for(int j=0;j<8;j++)for(int widen=0;widen<2;widen++){
        DWORD style=styles[j]|(geo?PS_GEOMETRIC|PS_ENDCAP_FLAT:PS_COSMETIC);
        SetLastError(0xdead);
        HPEN pen=ExtCreatePen(style,geo?4:1,&brush,counts[j],counts[j]?parts[j]:NULL);
        DWORD error=GetLastError();
        printf("Dash/%d_%d_%d pen=%d,%lu",geo,j,widen,pen!=NULL,error);
        if(pen){
            if(!PatBlt(dc,0,0,96,8,WHITENESS) || !draw(dc,pen,widen))printf(" direct-failed");
            row(dc);
            HDC record=CreateEnhMetaFileW(dc,NULL,&frame,NULL);
            if(!record)return 2;
            if(!draw(record,pen,widen))printf(" record-failed");
            HENHMETAFILE emf=CloseEnhMetaFile(record);
            if(!emf)return 3;
            ENHMETAHEADER header={0};
            if(!GetEnhMetaFileHeader(emf,sizeof(header),&header))return 4;
            printf(" frame=%ld,%ld,%ld,%ld",header.rclFrame.left,header.rclFrame.top,
                   header.rclFrame.right,header.rclFrame.bottom);
            if(!EnumEnhMetaFile(NULL,emf,visit,NULL,NULL))return 5;
            if(!PatBlt(dc,0,0,96,8,WHITENESS) || !PlayEnhMetaFile(dc,emf,&bounds))printf(" replay-failed");
            row(dc);
            DeleteEnhMetaFile(emf);
            DeleteObject(pen);
        }
        putchar('\n');
    }
    SelectObject(dc,old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    return 0;
}
