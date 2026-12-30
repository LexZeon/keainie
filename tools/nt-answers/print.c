/* SPDX-License-Identifier: MIT
 * 微软 EnumPrinters、DEVMODEW、GetDeviceCaps、PrintDlg(Ex)、StartDoc、AbortDoc。
 * 只碰两种 PDF 虚拟设备，绝不按默认打印机投递。不写队列名、文件名、作业号。
 * 编译带 -lwinspool -lgdi32 -lmsimg32 -lcomdlg32 -lole32。 */
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <objbase.h>
#include <commdlg.h>
#include <winspool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MARK 0xdeadbeef
/* 真 Windows 2025 的 portrait 返回 0，随后 62 次 StartDoc 都失败。
 * --reuse 保留原 DC，--fresh 只在这组样本前换 DC。无参数的题和原卷不变。 */
static int detail, trace, isolate, rle_first, timed;
#define ASK(label,expr) do { SetLastError(MARK); int value=(expr); DWORD err=GetLastError(); \
    printf("Print/%s\t%d %08lx\n",label,value,(unsigned long)err); } while(0)

static void mode(const char *what, const DEVMODEW *d)
{
    if (!d) return;
    printf("Print/%s\tspec=%u driver=%u size=%u extra=%u fields=%08lx paper=%d width=%d length=%d orientation=%d copies=%d color=%d duplex=%d dpi=%d,%d scale=%d bin=%d collate=%d tt=%d\n",
        what,d->dmSpecVersion,d->dmDriverVersion,d->dmSize,d->dmDriverExtra,(unsigned long)d->dmFields,
        d->dmPaperSize,d->dmPaperWidth,d->dmPaperLength,d->dmOrientation,d->dmCopies,d->dmColor,d->dmDuplex,
        d->dmPrintQuality,d->dmYResolution,d->dmScale,d->dmDefaultSource,d->dmCollate,d->dmTTOption);
}

static int pdf(const PRINTER_INFO_2W *p)
{
    if (!p->pPrinterName || !p->pDriverName || !p->pPortName || lstrcmpiW(p->pPortName,L"PORTPROMPT:")) return 0;
    if (!lstrcmpiW(p->pPrinterName,L"Microsoft Print to PDF") && !lstrcmpiW(p->pDriverName,L"Microsoft Print To PDF")) return 1;
    return !lstrcmpiW(p->pDriverName,L"winspool.drv") &&
        (!lstrcmpiW(p->pPrinterName,L"Save as PDF") || !lstrcmpiW(p->pPrinterName,L"\x5b58\x6210 PDF"));
}

static void caps(HDC dc)
{
#define CAP(x) {#x,x}
    static const struct {const char *name; int key;} fields[]={
        CAP(DRIVERVERSION),CAP(TECHNOLOGY),CAP(HORZSIZE),CAP(VERTSIZE),CAP(HORZRES),CAP(VERTRES),
        CAP(BITSPIXEL),CAP(PLANES),CAP(NUMBRUSHES),CAP(NUMPENS),CAP(NUMMARKERS),CAP(NUMFONTS),
        CAP(NUMCOLORS),CAP(PDEVICESIZE),CAP(CURVECAPS),CAP(LINECAPS),CAP(POLYGONALCAPS),CAP(TEXTCAPS),
        CAP(CLIPCAPS),CAP(RASTERCAPS),CAP(ASPECTX),CAP(ASPECTY),CAP(ASPECTXY),CAP(LOGPIXELSX),CAP(LOGPIXELSY),
        CAP(SIZEPALETTE),CAP(NUMRESERVED),CAP(COLORRES),CAP(PHYSICALWIDTH),CAP(PHYSICALHEIGHT),
        CAP(PHYSICALOFFSETX),CAP(PHYSICALOFFSETY),CAP(SCALINGFACTORX),CAP(SCALINGFACTORY),CAP(VREFRESH),
        CAP(DESKTOPVERTRES),CAP(DESKTOPHORZRES),CAP(BLTALIGNMENT),CAP(SHADEBLENDCAPS),CAP(COLORMGMTCAPS)
    };
    for (unsigned j=0;j<sizeof(fields)/sizeof(fields[0]);j++)
        printf("Print/%s\t%d\n",fields[j].name,GetDeviceCaps(dc,fields[j].key));
}

static void draw(HDC dc)
{
    /* 设备单位。600 DPI 时每 100 像素是 12 点。 */
    SetBkMode(dc,TRANSPARENT);
    HFONT font=CreateFontW(-72,0,0,0,400,0,0,0,DEFAULT_CHARSET,0,0,0,0,L"Arial");
    HGDIOBJ prev=SelectObject(dc,font);
    ASK("text",TextOutW(dc,100,100,L"Keainie PDF 123 \x4f60\x597d",18));
    HFONT rotated=CreateFontW(-68,0,450,450,400,0,0,0,DEFAULT_CHARSET,0,0,0,0,L"Arial");
    SelectObject(dc,rotated);
    ASK("rotate",TextOutW(dc,1200,600,L"Rotate",6));
    SelectObject(dc,prev);
    DeleteObject(rotated); DeleteObject(font);
    HPEN pen=CreatePen(PS_SOLID,14,RGB(0,0,255));
    prev=SelectObject(dc,pen);
    MoveToEx(dc,100,300,NULL);
    ASK("line",LineTo(dc,900,300));
    HBRUSH brush=CreateSolidBrush(RGB(255,0,0));
    HGDIOBJ old=SelectObject(dc,brush);
    ASK("rect",Rectangle(dc,100,400,500,700));
    int save=SaveDC(dc);
    ASK("clip",IntersectClipRect(dc,700,400,900,700));
    ASK("clipped",Rectangle(dc,600,350,1000,750));
    if (save) RestoreDC(dc,save);
    SelectObject(dc,prev);SelectObject(dc,old);
    DeleteObject(pen);DeleteObject(brush);
    TRIVERTEX v[]={{100,800,0xff00,0,0,0},{900,1000,0,0,0xff00,0}};
    GRADIENT_RECT gr={0,1};
    ASK("gradient",GradientFill(dc,v,2,&gr,1,GRADIENT_FILL_RECT_H));
    HDC mem=CreateCompatibleDC(NULL);
    BITMAPINFO info={0};
    info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth=2; info.bmiHeader.biHeight=2;
    info.bmiHeader.biPlanes=1; info.bmiHeader.biBitCount=32;
    DWORD *pixels=NULL;
    HBITMAP image=CreateDIBSection(mem,&info,DIB_RGB_COLORS,(void **)&pixels,NULL,0);
    if (image && pixels) {
        old=SelectObject(mem,image);
        pixels[0]=pixels[1]=0x80000080; pixels[2]=pixels[3]=0x80008000;
        BLENDFUNCTION blend={AC_SRC_OVER,0,255,AC_SRC_ALPHA};
        ASK("alpha",AlphaBlend(dc,100,1100,400,400,mem,0,0,2,2,blend));
        SelectObject(mem,old); DeleteObject(image);
    }
    DeleteDC(mem);
}

/* ISO 32000 的明文页字典。只答页数、第一种页面尺寸，遇压缩对象流且读不到就报未知。 */
static void summary(const char *label,const WCHAR *path)
{
    HANDLE h=CreateFileW(path,GENERIC_READ,FILE_SHARE_READ,NULL,OPEN_EXISTING,0,NULL);
    if(h==INVALID_HANDLE_VALUE){
        if(detail)printf("Print/%s_open_error\t%08lx\n",label,(unsigned long)GetLastError());
        printf("Print/%s\tabsent\n",label);return;
    }
    DWORD size=GetFileSize(h,NULL),read=0;
    char *buf=size<32000000?calloc(1,size+1):NULL;
    int pages=0;
    double x=0,y=0,w=0,l=0;
    if(buf && ReadFile(h,buf,size,&read,NULL)){
        for(DWORD j=0;j+10<read;j++){
            if(!memcmp(buf+j,"/Type",5)){
                const char *p=buf+j+5;p+=strspn(p," \t\r\n");
                if(!strncmp(p,"/Page",5) && strchr(" \t\r\n/>",p[5]))pages++;
            }
            if(!w && !memcmp(buf+j,"/MediaBox",9))
                sscanf(buf+j+9," [ %lf %lf %lf %lf",&x,&y,&w,&l);
        }
    }
    printf("Print/%s\tpages=%d points=%.1fx%.1f\n",label,pages?pages:-1,w-x,l-y);
    free(buf);CloseHandle(h);
}

static void job(HDC dc,WCHAR *folder,int n,DEVMODEW *landscape)
{
    WCHAR file[MAX_PATH];
    wsprintfW(file,L"%s\\%d.pdf",folder,n);
    DOCINFOW doc={sizeof(doc),L"Keainie PDF",file,NULL,0};
    SetLastError(MARK);
    int id=StartDocW(dc,&doc);
    DWORD err=GetLastError();
    printf("Print/start%d\t%d %08lx\n",n,id>0?1:id,(unsigned long)err);
    if(id<=0)return;
    for(int j=0;j<(n?n:1);j++){
        /* 微软 ResetDC：两页之间换方向，上一页不能跟着变。 */
        if(j==1 && landscape){
            HDC changed=ResetDCW(dc,landscape);
            printf("Print/reset\t%d %d %d\n",changed!=NULL,GetDeviceCaps(dc,PHYSICALWIDTH),GetDeviceCaps(dc,PHYSICALHEIGHT));
            if(changed)dc=changed;
        }
        if(StartPage(dc)<=0){printf("Print/startpage%d_%d\tfail %lu\n",n,j,(unsigned long)GetLastError());AbortDoc(dc);return;}
        printf("Print/startpage%d_%d\tok\n",n,j);
        if(n==1)draw(dc);
        else TextOutW(dc,120,120,j?L"Second":L"First",j?6:5);
        if(!n){ ASK("abort",AbortDoc(dc)); summary("aborted",file);return; }
        SetLastError(MARK);
        int end=EndPage(dc);err=GetLastError();
        printf("Print/endpage%d_%d\t%d %08lx\n",n,j,end,(unsigned long)err);
        if(end<=0){AbortDoc(dc);return;}
    }
    ASK(n==1?"end1":"end2",EndDoc(dc));
    summary(n==1?"one":"two",file);
}

static void dialogs(void)
{
    PRINTDLGW p={0};
    p.lStructSize=sizeof(p);p.Flags=PD_RETURNDEFAULT|PD_RETURNDC;
    ASK("dialog",PrintDlgW(&p));
    printf("Print/dlgdc\t%d\n",p.hDC!=NULL);
    if(p.hDC)DeleteDC(p.hDC);
    GlobalFree(p.hDevNames);GlobalFree(p.hDevMode);
    PRINTDLGEXW ex={0};
    ex.lStructSize=sizeof(ex);ex.Flags=PD_RETURNDEFAULT|PD_RETURNDC|PD_NOPAGENUMS;
    ex.hwndOwner=GetDesktopWindow();ex.nStartPage=START_PAGE_GENERAL;
    HRESULT hr=PrintDlgExW(&ex);
    printf("Print/dlgex\t%08lx dc=%d\n",(unsigned long)hr,ex.hDC!=NULL);
    if(ex.hDC)DeleteDC(ex.hDC);
    GlobalFree(ex.hDevNames);GlobalFree(ex.hDevMode);
}

/* 微软 EnumForms、DeviceCapabilities。答案只带编号和尺寸，绝不带队列名。 */
static void questions(HANDLE h,PRINTER_INFO_2W *p,DEVMODEW *dm)
{
    DWORD n=0,need=0;
    ASK("forms_short",EnumFormsW(h,1,NULL,0,&need,&n));
    BYTE *buf=need && need<16000000?calloc(1,need):NULL;
    if(buf){
        DWORD capacity=need;
        BOOL ok;
        ASK("forms",ok=EnumFormsW(h,1,buf,capacity,&need,&n));
        printf("Print/forms_count\t%lu\n",(unsigned long)n);
        /* 微软 FORM_INFO_1W，按千分之一毫米记大小和可印范围，不收自定义名称。 */
        if(detail && ok && n<=capacity/sizeof(FORM_INFO_1W)){
            FORM_INFO_1W *f=(FORM_INFO_1W *)buf;
            for(DWORD j=0;j<n;j++)printf("Print/form_%03lu\t%lu %ld %ld %ld %ld %ld %ld\n",
                j,f[j].Flags,f[j].Size.cx,f[j].Size.cy,f[j].ImageableArea.left,
                f[j].ImageableArea.top,f[j].ImageableArea.right,f[j].ImageableArea.bottom);
        }
        free(buf);
    }
    for(int j=1;j<=35;j++){
        char key[32];
        snprintf(key,sizeof(key),"cap_%02d",j);
        ASK(key,DeviceCapabilitiesW(p->pPrinterName,p->pPortName,j,NULL,dm));
    }
    int count=DeviceCapabilitiesW(p->pPrinterName,p->pPortName,DC_PAPERS,NULL,dm);
    if(count>0 && count<=32767 && DeviceCapabilitiesW(p->pPrinterName,p->pPortName,DC_PAPERSIZE,NULL,dm)==count){
        WORD *ids=calloc(count,sizeof(*ids));
        POINT *sizes=calloc(count,sizeof(*sizes));
        if(ids && sizes && DeviceCapabilitiesW(p->pPrinterName,p->pPortName,DC_PAPERS,(WCHAR *)ids,dm)==count &&
           DeviceCapabilitiesW(p->pPrinterName,p->pPortName,DC_PAPERSIZE,(WCHAR *)sizes,dm)==count){
            for(int j=0;j<count;j++)printf("Print/paper_%02d\t%u %ld %ld\n",j,ids[j],sizes[j].x,sizes[j].y);
        }
        free(ids);free(sizes);
    }
}

static int calls;
static BOOL CALLBACK keep(HDC dc,int error){calls++;return TRUE;}

/* 自己画的 8×8 纯红块，用 base/tests/print-emf.m 的 compressed 调 ImageIO 编。 */
static const BYTE jpeg[]={
    255,216,255,224,0,16,74,70,73,70,0,1,1,0,0,72,0,72,0,0,
    255,225,0,64,69,120,105,102,0,0,77,77,0,42,0,0,0,8,0,1,
    135,105,0,4,0,0,0,1,0,0,0,26,0,0,0,0,0,2,160,2,
    0,4,0,0,0,1,0,0,0,8,160,3,0,4,0,0,0,1,0,0,
    0,8,0,0,0,0,255,192,0,17,8,0,8,0,8,3,1,34,0,2,
    17,1,3,17,1,255,196,0,31,0,0,1,5,1,1,1,1,1,1,0,
    0,0,0,0,0,0,0,1,2,3,4,5,6,7,8,9,10,11,255,196,
    0,181,16,0,2,1,3,3,2,4,3,5,5,4,4,0,0,1,125,1,
    2,3,0,4,17,5,18,33,49,65,6,19,81,97,7,34,113,20,50,129,
    145,161,8,35,66,177,193,21,82,209,240,36,51,98,114,130,9,10,22,23,
    24,25,26,37,38,39,40,41,42,52,53,54,55,56,57,58,67,68,69,70,
    71,72,73,74,83,84,85,86,87,88,89,90,99,100,101,102,103,104,105,106,
    115,116,117,118,119,120,121,122,131,132,133,134,135,136,137,138,146,147,148,149,
    150,151,152,153,154,162,163,164,165,166,167,168,169,170,178,179,180,181,182,183,
    184,185,186,194,195,196,197,198,199,200,201,202,210,211,212,213,214,215,216,217,
    218,225,226,227,228,229,230,231,232,233,234,241,242,243,244,245,246,247,248,249,
    250,255,196,0,31,1,0,3,1,1,1,1,1,1,1,1,1,0,0,0,
    0,0,0,1,2,3,4,5,6,7,8,9,10,11,255,196,0,181,17,0,
    2,1,2,4,4,3,4,7,5,4,4,0,1,2,119,0,1,2,3,17,
    4,5,33,49,6,18,65,81,7,97,113,19,34,50,129,8,20,66,145,161,
    177,193,9,35,51,82,240,21,98,114,209,10,22,36,52,225,37,241,23,24,
    25,26,38,39,40,41,42,53,54,55,56,57,58,67,68,69,70,71,72,73,
    74,83,84,85,86,87,88,89,90,99,100,101,102,103,104,105,106,115,116,117,
    118,119,120,121,122,130,131,132,133,134,135,136,137,138,146,147,148,149,150,151,
    152,153,154,162,163,164,165,166,167,168,169,170,178,179,180,181,182,183,184,185,
    186,194,195,196,197,198,199,200,201,202,210,211,212,213,214,215,216,217,218,226,
    227,228,229,230,231,232,233,234,242,243,244,245,246,247,248,249,250,255,219,0,
    67,0,2,2,2,2,2,2,3,2,2,3,5,3,3,3,5,6,5,5,
    5,5,6,8,6,6,6,6,6,8,10,8,8,8,8,8,8,10,10,10,
    10,10,10,10,10,12,12,12,12,12,12,14,14,14,14,14,15,15,15,15,
    15,15,15,15,15,15,255,219,0,67,1,2,2,2,4,4,4,7,4,4,
    7,16,11,9,11,16,16,16,16,16,16,16,16,16,16,16,16,16,16,16,
    16,16,16,16,16,16,16,16,16,16,16,16,16,16,16,16,16,16,16,16,
    16,16,16,16,16,16,16,16,16,16,16,16,16,16,16,255,221,0,4,0,
    1,255,218,0,12,3,1,0,2,17,3,17,0,63,0,248,190,138,40,175,
    229,51,253,252,63,255,217,
};
static const BYTE png[]={
    137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82,0,0,0,8,
    0,0,0,8,8,6,0,0,0,196,15,190,139,0,0,0,1,115,82,71,
    66,0,174,206,28,233,0,0,0,56,101,88,73,102,77,77,0,42,0,0,
    0,8,0,1,135,105,0,4,0,0,0,1,0,0,0,26,0,0,0,0,
    0,2,160,2,0,4,0,0,0,1,0,0,0,8,160,3,0,4,0,0,
    0,1,0,0,0,8,0,0,0,0,182,76,89,104,0,0,0,23,73,68,
    65,84,24,25,99,252,207,192,0,68,184,1,19,110,41,136,204,240,80,0,
    0,18,91,2,14,26,245,183,27,0,0,0,0,73,69,78,68,174,66,96,
    130,
};

/* 微软 BITMAPINFOHEADER、Bitmap Compression。每行八个红点，RLE4 和 RLE8 都带结束符。 */
static int dib_page(HDC dc,unsigned which)
{
    static const int depths[]={1,4,8,16,24,32,16,4,8};
    struct {BITMAPINFOHEADER h;DWORD table[256];} info={0};
    BYTE buf[256]={0};
    int j=which%9,d=depths[j],stride=((d*8+31)/32)*4;
    if(which>=18){
        const BYTE *data=which%2?png:jpeg;
        info.h.biSize=sizeof(info.h);info.h.biWidth=info.h.biHeight=8;
        info.h.biPlanes=1;info.h.biCompression=which%2?BI_PNG:BI_JPEG;
        info.h.biSizeImage=which%2?sizeof(png):sizeof(jpeg);
        if(which<20)return StretchDIBits(dc,40,40,160,160,0,0,8,8,data,(BITMAPINFO *)&info,DIB_RGB_COLORS,SRCCOPY);
        return SetDIBitsToDevice(dc,40,40,8,8,0,0,0,8,data,(BITMAPINFO *)&info,DIB_RGB_COLORS);
    }
    info.h.biSize=sizeof(info.h);info.h.biWidth=info.h.biHeight=8;
    info.h.biBitCount=d;info.h.biPlanes=1;
    info.h.biCompression=j==6?BI_BITFIELDS:j==7?BI_RLE4:j==8?BI_RLE8:BI_RGB;
    if(j==6){info.table[0]=0xf800;info.table[1]=0x7e0;info.table[2]=31;}
    if(d<=8){info.h.biClrUsed=2;info.table[1]=0xff0000;}
    for(int y=0;y<8;y++){
        BYTE *row=buf+y*stride;
        if(j>=7){buf[4*y]=8;buf[4*y+1]=d==4?17:1;}
        else if(d<=8)memset(row,d==8?1:d==4?17:255,stride);
        else for(int x=0;x<8;x++){
            if(d==16)row[x*2+1]=j==6?248:124;
            else row[x*d/8+2]=255;
        }
    }
    if(j>=7){buf[31]=1;info.h.biSizeImage=32;}
    if(which<9)return StretchDIBits(dc,40,40,160,160,0,0,8,8,buf,(BITMAPINFO *)&info,DIB_RGB_COLORS,SRCCOPY);
    return SetDIBitsToDevice(dc,40,40,8,8,0,0,0,8,buf,(BITMAPINFO *)&info,DIB_RGB_COLORS);
}

/* 微软 Drawing Functions、Path Functions、Bitmap Functions。每种画法一份一页，失败不影响别的页。 */
static int example(HDC dc,unsigned j)
{
    if(j==59){
        /* [MS-EMFPLUS] 双格式头、GetDC 和结束记录。图形由 GDI 备份画一次。 */
        DWORD header[]={0x2b464d45,0x14001,28,16,0xdbc01002,0,600,600,0x4004,12,0};
        DWORD eof[]={0x2b464d45,0x4002,12,0};
        GdiComment(dc,sizeof(header),(BYTE *)header);
        HBRUSH brush=CreateSolidBrush(RGB(255,0,0));
        HGDIOBJ old=SelectObject(dc,brush);
        int done=Rectangle(dc,40,40,200,200);
        SelectObject(dc,old);DeleteObject(brush);
        GdiComment(dc,sizeof(eof),(BYTE *)eof);
        return done;
    }
    /* SmallTextOut 没有单独的 Win32 入口。另用手写记录量低字节和 Unicode 两种。 */
    if(j==60)return TextOutW(dc,40,40,L"ABC",3);
    if(j>=37)return dib_page(dc,j-37);
    int saved=SaveDC(dc),ok=0;
    if(!saved)return 0;
    LOGBRUSH lb={BS_SOLID,RGB(0,0,255),0};
    HPEN pen=ExtCreatePen(PS_GEOMETRIC|PS_ENDCAP_FLAT|PS_JOIN_MITER|PS_SOLID,12,&lb,0,NULL);
    HBRUSH red=CreateSolidBrush(RGB(255,0,0)),other=NULL;
    HRGN r=CreateRectRgn(40,40,200,200);
    POINT points[]={{40,40},{200,40},{60,200}};
    BYTE types[]={PT_MOVETO,PT_LINETO,PT_LINETO|PT_CLOSEFIGURE};
    int dx[]={60,90,60};
    HFONT font=NULL;
    HDC mem=NULL;
    HBITMAP bits=NULL,mask=NULL;
    SelectObject(dc,red);SelectObject(dc,pen);MoveToEx(dc,40,120,NULL);
    if(j>=13 && j<=20){
        mem=CreateCompatibleDC(NULL);
        bits=CreateBitmap(8,8,1,32,NULL);
        WORD rows[8]={240,240,240,240,240,240,240,240};
        mask=CreateBitmap(8,8,1,1,rows);
        SelectObject(mem,bits);SelectObject(mem,red);PatBlt(mem,0,0,8,8,PATCOPY);
    }
    if(j>=21 && j<=24){
        font=CreateFontW(-40,0,0,0,400,0,1,0,DEFAULT_CHARSET,0,0,0,0,L"Arial");
        SelectObject(dc,font);SetBkColor(dc,RGB(255,255,0));SetBkMode(dc,OPAQUE);
    }
    switch(j){
    case 0:ok=RoundRect(dc,40,40,200,200,100,100);break;
    case 1:ok=Arc(dc,40,40,200,200,200,120,40,120);break;
    case 2:ok=Chord(dc,40,40,200,200,200,120,40,120);break;
    case 3:ok=Pie(dc,40,40,200,200,200,120,40,120);break;
    case 4:ok=ArcTo(dc,40,40,200,200,200,120,40,120);break;
    case 5:ok=AngleArc(dc,120,120,80,0,180);break;
    case 6:ok=PolyDraw(dc,points,types,3);break;
    case 7:ok=FillRgn(dc,r,red);break;
    case 8:ok=FrameRgn(dc,r,red,16,8);break;
    case 9:ok=PaintRgn(dc,r);break;
    case 10:ok=InvertRgn(dc,r);break;
    case 11:ok=SetPixelV(dc,60,60,RGB(255,0,0));break;
    case 12:other=CreateHatchBrush(HS_CROSS,RGB(255,0,0));SelectObject(dc,other);ok=Rectangle(dc,40,40,200,200);break;
    case 13:other=CreatePatternBrush(bits);SelectObject(dc,other);ok=Rectangle(dc,40,40,200,200);break;
    case 14:ok=MaskBlt(dc,40,40,8,8,mem,0,0,mask,0,0,MAKEROP4(SRCCOPY,0xaa0029));break;
    case 15:ok=PlgBlt(dc,points,mem,0,0,8,8,mask,0,0);break;
    case 16:ok=TransparentBlt(dc,40,40,160,160,mem,0,0,8,8,RGB(0,255,0));break;
    case 17:case 18:case 19:case 20:{
        DWORD ops[]={SRCAND,SRCPAINT,SRCINVERT,NOTSRCCOPY};
        Rectangle(dc,40,40,200,200);
        ok=StretchBlt(dc,40,40,160,160,mem,0,0,8,8,ops[j-17]);break;
    }
    case 21:ok=ExtTextOutA(dc,40,40,0,NULL,"A C",3,dx);break;
    case 22:{POLYTEXTW text={40,40,3,L"A C",0,{0},dx};ok=PolyTextOutW(dc,&text,1);break;}
    case 23:{POLYTEXTA text={40,40,3,"A C",0,{0},dx};ok=PolyTextOutA(dc,&text,1);break;}
    case 24:SetTextJustification(dc,30,1);ok=TextOutW(dc,40,40,L"A C",3);break;
    case 25:case 26:case 27:case 28:
        BeginPath(dc);Ellipse(dc,40,40,200,200);EndPath(dc);
        if(j==25){SelectClipPath(dc,RGN_COPY);ok=Rectangle(dc,20,20,220,220);}
        if(j==26)ok=StrokeAndFillPath(dc);
        if(j==27)ok=WidenPath(dc) && FillPath(dc);
        if(j==28)ok=FlattenPath(dc) && StrokePath(dc);
        break;
    case 29:case 30:case 31:case 32:case 33:
        IntersectClipRect(dc,100,20,240,240);ExtSelectClipRgn(dc,r,j-28);
        ok=Rectangle(dc,20,20,240,240);break;
    case 34:ok=ExtFloodFill(dc,80,80,RGB(255,255,255),FLOODFILLSURFACE);break;
    case 35:ok=Rectangle(dc,40,40,200,200);break;
    case 36:SetROP2(dc,R2_XORPEN);ok=Rectangle(dc,40,40,200,200);break;
    }
    RestoreDC(dc,saved);
    if(mem)DeleteDC(mem);
    if(bits)DeleteObject(bits);
    if(mask)DeleteObject(mask);
    if(other)DeleteObject(other);
    if(font)DeleteObject(font);
    DeleteObject(red);DeleteObject(r);DeleteObject(pen);
    return ok;
}

static void more(HDC dc,WCHAR *folder,DEVMODEW *dm)
{
    static const char *names[]={"RoundRect","Arc","Chord","Pie","ArcTo","AngleArc","PolyDraw","FillRgn",
        "FrameRgn","PaintRgn","InvertRgn","SetPixelV","Hatch","Pattern","MaskBlt","PlgBlt","TransparentBlt",
        "SRCAND","SRCPAINT","SRCINVERT","NOTSRCCOPY","ExtTextOutA","PolyTextOutW","PolyTextOutA","Justify",
        "SelectClipPath","StrokeAndFillPath","WidenPath","FlattenPath","AND","OR","XOR","DIFF","COPY","Flood",
        "Pen","ROP2","stretch1","stretch4","stretch8","stretch16","stretch24","stretch32","stretch565","stretchRLE4",
        "stretchRLE8","set1","set4","set8","set16","set24","set32","set565","setRLE4","setRLE8",
        "stretchJPEG","stretchPNG","setJPEG","setPNG","Dual","ShortText"};
    /* --trace 复问 SetAbortProc。只在样本全部结束以后打各阶段的累计数，回调里不做输出。 */
    int history[sizeof(names)/sizeof(*names)+1][5]={{0}};
    /* 真 Windows --fresh、--trace 同序列的回调总数不同。--timed 问间隔是否有影响：
     * 每隔几份在 StartDoc 前多等一会儿，记下调用前后的毫秒数，不在回调里计时。 */
    ULONGLONG ticks[sizeof(history)/sizeof(*history)][2]={{0}};
    unsigned used=0;
    WORD next=NEXTBAND;
    dm->dmOrientation=DMORIENT_PORTRAIT;
    if(detail)SetLastError(MARK);
    HDC changed=ResetDCW(dc,dm);
    if(detail)printf("Print/portrait_error\t%08lx\n",(unsigned long)GetLastError());
    printf("Print/portrait\t%d\n",!!changed);
    if(changed)dc=changed;
    ASK("setabort",SetAbortProc(dc,keep));
    ASK("queryband",Escape(dc,QUERYESCSUPPORT,sizeof(next),(const char *)&next,NULL));
    for(unsigned j=0;j<=sizeof(names)/sizeof(*names);j++){
        if(isolate && j)break;
        /* --fresh 中 setRLE4 在第 54 个作业才失败。换到新 DC 第一页，再用普通图形问下一个作业。 */
        unsigned sample=j;
        if(rle_first){
            if(j>1)break;
            sample=0;
            if(!j)while(sample<sizeof(names)/sizeof(*names) && strcmp(names[sample],"setRLE4"))sample++;
            if(sample==sizeof(names)/sizeof(*names))break;
        }
        WCHAR path[MAX_PATH];
        wsprintfW(path,L"%s\\sample-%u.pdf",folder,j);
        DOCINFOW doc={sizeof(doc),L"Keainie PDF",path,NULL,0};
        if(timed){
            if(j && j%6==0)Sleep(8u << (j/6-1));
            ticks[j][0]=GetTickCount64();
        }
        if(detail)SetLastError(MARK);
        int start=StartDocW(dc,&doc);
        DWORD start_error=GetLastError();
        if(timed)ticks[j][1]=GetTickCount64();
        history[j][0]=calls;
        used=j+1;
        if(start<=0){
            if(detail)printf("Print/start_error_%u\t%d %08lx\n",j,start,(unsigned long)start_error);
            printf("Print/sample_%u\tstart failed\n",j);continue;
        }
        if(StartPage(dc)<=0){AbortDoc(dc);printf("Print/sample_%u\tpage failed\n",j);continue;}
        history[j][1]=calls;
        if(j==sizeof(names)/sizeof(*names)){
            RECT band={0};
            ASK("nextband",Escape(dc,NEXTBAND,0,NULL,&band));
            printf("Print/band\t%ld %ld %ld %ld\n",band.left,band.top,band.right,band.bottom);
            AbortDoc(dc);break;
        }
        SetLastError(MARK);
        int result=example(dc,sample);
        DWORD err=GetLastError();
        history[j][2]=calls;
        int page=EndPage(dc);
        history[j][3]=calls;
        int done=page>0?EndDoc(dc):0;
        if(page<=0)AbortDoc(dc);
        history[j][4]=calls;
        printf("Print/sample_%s\t%d %08lx page=%d end=%d\n",names[sample],result,(unsigned long)err,page,done);
    }
    printf("Print/abort_calls\t%d\n",calls);
    if(trace)for(unsigned j=0;j<used;j++){
        int *n=history[j];
        if(timed)printf("Print/ms_%u\t%llu %llu\n",j,ticks[j][0]-ticks[0][0],ticks[j][1]-ticks[0][0]);
        printf("Print/calls_%u\tstart=%d page=%d draw=%d endpage=%d done=%d\n",j,n[0],n[1],n[2],n[3],n[4]);
    }
}

int main(int argc,char **argv)
{
    timed=argc==2 && !strcmp(argv[1],"--timed");
    trace=timed || (argc==2 && !strcmp(argv[1],"--trace"));
    rle_first=argc==2 && !strcmp(argv[1],"--rle-first");
    int fresh=trace || rle_first || (argc==2 && !strcmp(argv[1],"--fresh"));
    int abort_only=argc==2 && !strcmp(argv[1],"--abort-only");
    int idle_only=argc==2 && !strcmp(argv[1],"--idle-only");
    isolate=abort_only || idle_only;
    detail=fresh || isolate || (argc==2 && !strcmp(argv[1],"--reuse"));
    if(argc!=1 && !detail)return 8;
    setvbuf(stdout,NULL,_IONBF,0);
    DWORD flags=PRINTER_ENUM_LOCAL|PRINTER_ENUM_CONNECTIONS,n=0,size=0;
    WCHAR def[256]={0};DWORD len=256;
    ASK("default",GetDefaultPrinterW(def,&len));
    ASK("enum_short",EnumPrintersW(flags,NULL,2,NULL,0,&size,&n));
    PRINTER_INFO_2W *all=calloc(1,size);
    if(!all || !EnumPrintersW(flags,NULL,2,(BYTE *)all,size,&size,&n))return 1;
    printf("Print/count\t%lu\n",(unsigned long)n);
    PRINTER_INFO_2W *p=NULL;
    for(DWORD j=0;j<n;j++)if(pdf(&all[j])){p=&all[j];break;}
    if(!p){puts("Print/pdf\tabsent");return 2;}
    WCHAR *name=p->pPrinterName;
    printf("Print/pdf\tdefault=%d attr=%08lx status=%08lx priority=%lu typeRaw=%d processor=%d\n",
        !lstrcmpiW(def,name),(unsigned long)p->Attributes,(unsigned long)p->Status,(unsigned long)p->Priority,
        p->pDatatype&&!lstrcmpiW(p->pDatatype,L"RAW"),!!p->pPrintProcessor);
    mode("enum_mode",p->pDevMode);
    HANDLE h=NULL;
    ASK("open",OpenPrinterW(name,&h,NULL));
    if(!h)return 3;
    LONG bytes=DocumentPropertiesW(NULL,h,name,NULL,NULL,0);
    printf("Print/mode_bytes\t%ld\n",(long)bytes);
    DEVMODEW *dm=bytes>=(LONG)sizeof(*dm)?calloc(1,bytes):NULL;
    if(!dm)return 4;
    ASK("properties",DocumentPropertiesW(NULL,h,name,dm,NULL,DM_OUT_BUFFER));
    mode("mode",dm);
    ASK("papers",DeviceCapabilitiesW(name,p->pPortName,DC_PAPERS,NULL,dm));
    dm->dmFields|=DM_COPIES|DM_COLOR|DM_DUPLEX|DM_ORIENTATION|DM_PAPERSIZE;
    dm->dmCopies=3;dm->dmColor=DMCOLOR_MONOCHROME;dm->dmDuplex=DMDUP_HORIZONTAL;
    dm->dmOrientation=DMORIENT_LANDSCAPE;dm->dmPaperSize=DMPAPER_LETTER;
    ASK("merge",DocumentPropertiesW(NULL,h,name,dm,dm,DM_IN_BUFFER|DM_OUT_BUFFER));
    mode("merged",dm);
    ClosePrinter(h);
    HDC alt=CreateDCW(L"WINSPOOL",name,NULL,dm);
    if(alt){
        printf("Print/landscape\t%d %d\n",GetDeviceCaps(alt,PHYSICALWIDTH),GetDeviceCaps(alt,PHYSICALHEIGHT));
        DeleteDC(alt);
    }
    dm->dmCopies=1;dm->dmDuplex=DMDUP_SIMPLEX;dm->dmColor=DMCOLOR_COLOR;
    if(!lstrcmpiW(def,name))dialogs();
    HDC dc=CreateDCW(L"WINSPOOL",name,NULL,NULL);
    printf("Print/dc\t%d\n",dc!=NULL);
    if(!dc)return 5;
    caps(dc);
    WCHAR folder[MAX_PATH],temp[MAX_PATH];
    DWORD t=GetTempPathW(MAX_PATH,temp);
    if(!t || t>MAX_PATH-48)return 6;
    wsprintfW(folder,L"%skeainie-print-%lu",temp,GetCurrentProcessId());
    if(!CreateDirectoryW(folder,NULL))return 7;
    job(dc,folder,1,NULL); job(dc,folder,2,dm);
    /* --reuse 的 ResetDC 失败，分开问取消作业和空闲时的调用。各只试一次后续作业。 */
    if(!idle_only)job(dc,folder,0,NULL);
    if(!abort_only){
        ASK("endpage_idle",EndPage(dc));
        ASK("enddoc_idle",EndDoc(dc));
        ASK("abort_idle",AbortDoc(dc));
        ASK("startpage_idle",StartPage(dc));
    }
    if(OpenPrinterW(name,&h,NULL)){
        /* 微软 DEVMODEW：照公开区和私有区的总大小复制，在复制品上问能力。 */
        size_t full=(size_t)dm->dmSize+dm->dmDriverExtra;
        if(full>=sizeof(*dm) && full<=(size_t)bytes){
            DEVMODEW *copy=malloc(full);
            if(copy){
                memcpy(copy,dm,full);
                printf("Print/mode_copy\t%d\n",full==(size_t)bytes);
                questions(h,p,copy);
                free(copy);
            }
        }
        ClosePrinter(h);
    }
    if(fresh){
        DeleteDC(dc);
        dc=CreateDCW(L"WINSPOOL",name,NULL,NULL);
        if(!dc)return 9;
    }
    more(dc,folder,dm);
    if(detail){
        /* 原卷 32 位 EndDoc 成功，紧接着却读不到。样本问完后再读一次。 */
        WCHAR path[MAX_PATH];
        for(int j=1;j<=2;j++){
            wsprintfW(path,L"%s\\%d.pdf",folder,j);
            summary(j==1?"later_one":"later_two",path);
        }
    }
    free(dm);
    DeleteDC(dc);
    free(all);
    return 0;
}
