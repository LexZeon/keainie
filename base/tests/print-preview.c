/* SPDX-License-Identifier: LGPL-2.1-or-later
 * 微软 CreateEnhMetaFileW、PlayEnhMetaFile、StretchDIBits、StartDocW。
 * 只认 ADR 0334 的英文虚拟 PDF，输出到新建的临时目录。 */
#define UNICODE
#include <windows.h>
#include <winspool.h>
#include <stdio.h>

static HDC printer(void){
    WCHAR name[]=L"Save as PDF";
    HANDLE h;
    DWORD n=0;
    HDC dc=NULL;
    if(!OpenPrinterW(name,&h,NULL))return NULL;
    GetPrinterW(h,2,NULL,0,&n);
    PRINTER_INFO_2W *q=calloc(1,n);
    if(q && GetPrinterW(h,2,(BYTE *)q,n,&n) && q->pDevMode && q->pPrinterName &&
       q->pDriverName && q->pPortName && !wcscmp(q->pPrinterName,name) &&
       !wcscmp(q->pDriverName,L"winspool.drv") && !wcscmp(q->pPortName,L"PORTPROMPT:")){
        DEVMODEW *dm=q->pDevMode;
        dm->dmFields|=DM_PAPERSIZE|DM_COPIES|DM_ORIENTATION;
        dm->dmPaperSize=DMPAPER_LETTER;
        dm->dmCopies=1;
        dm->dmOrientation=DMORIENT_PORTRAIT;
        dc=CreateDCW(L"WINSPOOL",name,NULL,dm);
    }
    free(q);
    ClosePrinter(h);
    return dc;
}

/* 600 DPI 设备上的 Letter。显式给出整页的 0.01 毫米边框，避免按墨迹自动裁边。 */
static HENHMETAFILE preview(HDC ref){
    RECT frame={0,0,21590,27940},red={400,400,1200,1200};
    HDC dc=CreateEnhMetaFileW(ref,NULL,&frame,NULL);
    if(!dc)return NULL;
    HBRUSH brush=CreateSolidBrush(RGB(255,0,0));
    HFONT font=CreateFontW(-120,0,0,0,400,0,0,0,DEFAULT_CHARSET,0,0,0,0,L"Arial");
    int ok=GetObjectType(dc)==OBJ_ENHMETADC && brush && font && SelectObject(dc,font) && TextOutW(dc,400,1500,L"Preview",7)
        && SaveDC(dc) && IntersectClipRect(dc,0,0,800,1200)!=ERROR
        && FillRect(dc,&red,brush) && RestoreDC(dc,-1);
    HENHMETAFILE emf=CloseEnhMetaFile(dc);
    DeleteObject(font);
    DeleteObject(brush);
    ENHMETAHEADER header;
    ok=ok && emf && GetEnhMetaFileHeader(emf,sizeof(header),&header)==sizeof(header)
        && header.szlDevice.cx==5100 && header.szlDevice.cy==6600;
    if(!ok && emf){DeleteEnhMetaFile(emf);emf=NULL;}
    return emf;
}

/* 300 ppi 自绘色块，四角颜色各异，加低位噪声。负高度让第一行对应纸张上沿。 */
static int image(HDC dc){
    enum {w=2550,h=3300};
    BITMAPINFO info={.bmiHeader={sizeof(BITMAPINFOHEADER),w,-h,1,32,BI_RGB}};
    DWORD *src=malloc(w*h*4);
    if(!src)return 0;
    DWORD seed=77;
    for(int y=0;y<h;y++)for(int x=0;x<w;x++){
        seed=seed*1664525u+1013904223u;
        DWORD color=y<h/2?(x<w/2?0xff0000:0xff00):(x<w/2?0xff:0);
        src[y*w+x]=color|((seed>>8)&0x0f0f0f);
    }
    int lines=StretchDIBits(dc,0,0,5100,6600,0,0,w,h,src,&info,DIB_RGB_COLORS,SRCCOPY);
    free(src);
    return lines==h;
}

int main(int argc,char **argv){
    if(argc!=2 || (strcmp(argv[1],"vector") && strcmp(argv[1],"image")))return 2;
    int pages=!strcmp(argv[1],"vector")?500:1;
    WCHAR file[MAX_PATH];
    DWORD n=GetTempPathW(MAX_PATH,file);
    if(!n || n>MAX_PATH-32)return 3;
    wcscat(file,L"keainie-preview");
    if(!CreateDirectoryW(file,NULL))return 4;
    wcscat(file,L"\\page.pdf");
    HDC dc=printer();
    if(!dc || GetDeviceCaps(dc,HORZRES)!=5100 || GetDeviceCaps(dc,VERTRES)!=6600)return 5;
    DOCINFOW info={sizeof(info),L"Preview",file,NULL,0};
    LARGE_INTEGER hz,start,end;
    if(!QueryPerformanceFrequency(&hz) || !QueryPerformanceCounter(&start))return 6;
    HENHMETAFILE emf=pages==1?NULL:preview(dc);
    if(pages>1 && !emf)return 7;
    if(StartDocW(dc,&info)<=0)return 8;
    int done=0;
    for(;done<pages;done++){
        RECT full={0,0,5100,6600},half={600,1200,3150,4500};
        if(StartPage(dc)<=0 || !(emf?PlayEnhMetaFile(dc,emf,done%2?&half:&full):image(dc)) ||
           EndPage(dc)<=0)break;
    }
    int ok=done==pages;
    if(ok)ok=EndDoc(dc)>0;
    else AbortDoc(dc);
    QueryPerformanceCounter(&end);
    printf("%s pages=%d ok=%d ms=%.2f\n",argv[1],done,ok,1000.*(end.QuadPart-start.QuadPart)/hz.QuadPart);
    if(emf)DeleteEnhMetaFile(emf);
    DeleteDC(dc);
    return !ok;
}
