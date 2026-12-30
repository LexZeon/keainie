// SPDX-License-Identifier: MIT
// 微软 ID2D1PrintControl、IPrintDocumentPackageTargetFactory、Print Ticket API。
// 只认默认的虚拟 PDF，核对驱动和端口。每次新建目录，每个目标都给文件流，不问保存位置。
#define UNICODE
#include "d2dprobe.h"
#include <dwrite.h>
#include <wincodec.h>
#include <ocidl.h>
HRESULT WINAPI SHCreateStreamOnFileEx(LPCWSTR,DWORD,DWORD,BOOL,IStream *,IStream **);
#include <prntvpt.h>

#define SLOT(o,n,r,...) ((r (WINAPI *)(void *, ##__VA_ARGS__))(*(void ***)(o))[n])
static const GUID cls={0x348ef17d,0x6c81,0x4982,{0x92,0xb4,0xee,0x18,0x8a,0x43,0x86,0x7a}};
static const GUID iid={0xd2959bf7,0xb31b,0x4a3d,{0x96,0,0x71,0x2e,0xb1,0x33,0x5b,0xa4}};
static const GUID status_iid={0xed90c8ad,0x5c34,0x4d05,{0xa1,0xec,0x0e,0x8a,0x9b,0x3a,0xd7,0xaf}};
static WCHAR directory[MAX_PATH],printer[256];
static IUnknown *target_factory;
static ID2D1Device *device;
static ID2D1CommandList *list;
static IWICImagingFactory *wic;

static HRESULT ask(const char *step,HRESULT hr){
    printf("Print2D/%s\t%08lx\n",step,(unsigned long)hr);
    return hr;
}
typedef struct {UINT32 id;INT32 doc,page,total,completion;HRESULT hr;} Status;
/* 真 Windows print2d 两卷：终态和 Close、Unadvise 的返回会交错。每份作业
 * 单独记，按收到的顺序输出。超时后到的回调也不能唤醒下一份作业。 */
struct events {
    IDispatch iface;
    LONG refs;
    HANDLE terminal;
    SRWLOCK lock;
    unsigned count;
    Status items[32];
};
static ULONG WINAPI event_ref(IDispatch *p){
    return InterlockedIncrement(&((struct events *)p)->refs);
}
static ULONG WINAPI event_release(IDispatch *p){
    struct events *e=(struct events *)p;
    LONG refs=InterlockedDecrement(&e->refs);
    if(!refs){CloseHandle(e->terminal);free(e);}
    return refs;
}
static HRESULT WINAPI event_query(IDispatch *p,REFIID id,void **out){
    *out=NULL;
    if(!IsEqualGUID(id,&IID_IUnknown)&&!IsEqualGUID(id,&IID_IDispatch)&&!IsEqualGUID(id,&status_iid))return E_NOINTERFACE;
    *out=p;event_ref(p);
    return S_OK;
}
static HRESULT WINAPI updated(IDispatch *p,Status *s){
    struct events *e=(struct events *)p;
    AcquireSRWLockExclusive(&e->lock);
    if(e->count<ARRAYSIZE(e->items))e->items[e->count]=*s;
    e->count++;
    ReleaseSRWLockExclusive(&e->lock);
    if(s->completion)SetEvent(e->terminal);
    return S_OK;
}
static void report(struct events *e){
    Status items[ARRAYSIZE(e->items)];
    AcquireSRWLockShared(&e->lock);
    unsigned n=e->count;
    memcpy(items,e->items,sizeof(items));
    ReleaseSRWLockShared(&e->lock);
    if(n>ARRAYSIZE(items)){puts("Print2D/status\toverflow");n=ARRAYSIZE(items);}
    for(unsigned i=0;i<n;i++){
        Status *s=&items[i];
        printf("Print2D/status\tjob=%d doc=%d page=%d total=%d completion=%d hr=%08lx\n",
               !!s->id,s->doc,s->page,s->total,s->completion,(unsigned long)s->hr);
    }
}
static HRESULT WINAPI invoke(IDispatch *p,DISPID id,REFIID riid,LCID l,WORD flags,DISPPARAMS *args,
                             VARIANT *result,EXCEPINFO *ex,UINT *bad){
    if(id!=1||args->cArgs!=1||V_VT(args->rgvarg)!=VT_RECORD)return DISP_E_MEMBERNOTFOUND;
    return updated(p,V_RECORD(args->rgvarg));
}
static HRESULT WINAPI count_info(IDispatch *p,UINT *count){*count=0;return S_OK;}
static HRESULT WINAPI type_info(IDispatch *p,UINT n,LCID l,ITypeInfo **out){return E_NOTIMPL;}
static HRESULT WINAPI names(IDispatch *p,REFIID id,WCHAR **s,UINT n,LCID l,DISPID *out){return E_NOTIMPL;}
static struct {IDispatchVtbl base;HRESULT (WINAPI *change)(IDispatch *,Status *);} methods={
    {event_query,event_ref,event_release,count_info,type_info,names,invoke},updated};

static IConnectionPoint *subscribe(IUnknown *target,struct events *e,DWORD *cookie){
    IConnectionPointContainer *c=NULL;
    IConnectionPoint *p=NULL;
    HRESULT hr=ask("container",IUnknown_QueryInterface(target,&IID_IConnectionPointContainer,(void **)&c));
    if(SUCCEEDED(hr))hr=ask("point",IConnectionPointContainer_FindConnectionPoint(c,&status_iid,&p));
    if(SUCCEEDED(hr))ask("advise",IConnectionPoint_Advise(p,(IUnknown *)&e->iface,cookie));
    DROP(c);
    return p;
}
static IStream *bad_ticket(void){
    IStream *s=NULL;
    ULONG n;
    LARGE_INTEGER zero={0};
    if(FAILED(CreateStreamOnHGlobal(NULL,TRUE,&s)))return NULL;
    if(FAILED(IStream_Write(s,"<bad/>",6,&n))||n!=6||FAILED(IStream_Seek(s,zero,STREAM_SEEK_SET,NULL))){
        DROP(s);return NULL;
    }
    return s;
}
static void tickets(DEVMODEW *dm){
    HPTPROVIDER h=NULL;
    IStream *s=NULL,*caps=NULL,*bad=bad_ticket();
    PDEVMODEW out=NULL;
    ULONG n=0;
    LARGE_INTEGER zero={0};
    if(FAILED(ask("openPT",PTOpenProvider(printer,1,&h))))goto done;
    if(FAILED(ask("stream",CreateStreamOnHGlobal(NULL,TRUE,&s)))||
       FAILED(ask("capsStream",CreateStreamOnHGlobal(NULL,TRUE,&caps))))goto done;
    dm->dmFields|=DM_ORIENTATION|DM_PAPERSIZE|DM_COPIES|DM_COLOR|DM_DUPLEX;
    dm->dmPaperSize=DMPAPER_A4;dm->dmOrientation=2;dm->dmCopies=3;dm->dmColor=1;dm->dmDuplex=3;
    if(SUCCEEDED(ask("convert",PTConvertDevModeToPrintTicket(h,dm->dmSize+dm->dmDriverExtra,dm,kPTJobScope,s)))){
        IStream_Seek(s,zero,STREAM_SEEK_SET,NULL);
        if(SUCCEEDED(ask("reverse",PTConvertPrintTicketToDevMode(h,s,kPrinterDefaultDevmode,kPTJobScope,&n,&out,NULL)))&&out){
            printf("Print2D/mode\t%d %d %d %d %d\n",out->dmPaperSize,out->dmOrientation,out->dmCopies,out->dmColor,out->dmDuplex);
            PTReleaseMemory(out);out=NULL;
        }
        IStream_Seek(s,zero,STREAM_SEEK_SET,NULL);
        ask("getcaps",PTGetPrintCapabilities(h,s,caps,NULL));
    }
    if(bad)ask("badPT",PTConvertPrintTicketToDevMode(h,bad,kPrinterDefaultDevmode,kPTJobScope,&n,&out,NULL));
    if(out)PTReleaseMemory(out);
done:
    if(h)ask("closePT",PTCloseProvider(h));
    DROP(s);DROP(caps);DROP(bad);
}

// Learn PushLayer、FillMesh、Gaussian blur。三个局部图块同页，文字仍在图块外。
static HRESULT local_images(ID2D1RenderTarget *rt,ID2D1Brush *red){
    ID2D1Mesh *mesh=NULL;
    ID2D1TessellationSink *sink=NULL;
    ID2D1Bitmap *bitmap=NULL;
    ID2D1Effect *effect=NULL;
    ID2D1Image *image=NULL;
    D2D1_LAYER_PARAMETERS layer={0};
    D2D1_RECT_F box={64,200,160,248};
    D2D1_TRIANGLE triangle={{200,200},{260,200},{200,260}};
    D2D1_BITMAP_PROPERTIES bp={{DXGI_FORMAT_B8G8R8A8_UNORM,D2D1_ALPHA_MODE_PREMULTIPLIED},96,96};
    D2D1_SIZE_U size={32,32};
    D2D1_POINT_2F pos={320,200};
    UINT pixels[32*32];
    HRESULT hr;
    for(int i=0;i<32*32;i++)pixels[i]=0xff0000ff;
    layer.contentBounds=box;
    layer.opacity=.5f;
    layer.maskTransform._11=layer.maskTransform._22=1;
    CALL(rt,PushLayer,&layer,NULL);
    CALL(rt,FillRectangle,&box,red);
    CALL(rt,PopLayer);
    hr=ask("mesh",CALL(rt,CreateMesh,&mesh));
    if(SUCCEEDED(hr))hr=ask("meshOpen",CALL(mesh,Open,&sink));
    if(SUCCEEDED(hr)){
        CALL(sink,AddTriangles,&triangle,1);
        hr=ask("meshClose",CALL(sink,Close));
    }
    if(SUCCEEDED(hr)){
        CALL(rt,SetAntialiasMode,D2D1_ANTIALIAS_MODE_ALIASED);
        CALL(rt,FillMesh,mesh,red);
        CALL(rt,SetAntialiasMode,D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        hr=ask("bitmap",CALL(rt,CreateBitmap,size,pixels,128,&bp,&bitmap));
    }
    if(SUCCEEDED(hr))hr=ask("blur",CALL(dc,CreateEffect,&CLSID_D2D1GaussianBlur,&effect));
    if(SUCCEEDED(hr)){
        CALL(effect,SetInput,0,(ID2D1Image *)bitmap,TRUE);
        CALL(effect,GetOutput,&image);
        if(image)SLOT(dc,83,void,void *,void *,void *,int,int)(dc,image,&pos,NULL,1,0);
        else hr=E_FAIL;
    }
    DROP(image);DROP(effect);DROP(bitmap);DROP(sink);DROP(mesh);
    return hr;
}
static HRESULT draw(BOOL images){
    ID2D1RenderTarget *rt=(ID2D1RenderTarget *)dc;
    ID2D1SolidColorBrush *black=NULL,*red=NULL;
    IDWriteFactory *dw=NULL;
    IDWriteTextFormat *fmt=NULL;
    IDWriteTextLayout *layout=NULL;
    DWRITE_LINE_METRICS line;
    UINT32 n=0;
    D2D1_RECT_F box={64,128,160,176};
    D2D1_COLOR_F ink={0,0,0,1},fill={1,0,0,1};
    HRESULT hr=ask("list",SLOT(dc,67,HRESULT,void *)(dc,&list));
    if(SUCCEEDED(hr))hr=ask("write",DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED,&IID_IDWriteFactory,(IUnknown **)&dw));
    if(SUCCEEDED(hr))hr=ask("format",CALL(dw,CreateTextFormat,L"Arial",NULL,DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STRETCH_NORMAL,16,L"en-US",&fmt));
    if(SUCCEEDED(hr))hr=ask("layout",CALL(dw,CreateTextLayout,L"Print 123",9,fmt,640,64,&layout));
    if(SUCCEEDED(hr))hr=ask("metrics",CALL(layout,GetLineMetrics,&line,1,&n));
    if(SUCCEEDED(hr))hr=ask("black",CALL(rt,CreateSolidColorBrush,&ink,NULL,&black));
    if(SUCCEEDED(hr))hr=ask("red",CALL(rt,CreateSolidColorBrush,&fill,NULL,&red));
    if(SUCCEEDED(hr)){
        D2D1_POINT_2F at={64,96-line.baseline};
        SLOT(dc,74,void,void *)(dc,list);
        CALL(rt,BeginDraw);
        CALL(rt,FillRectangle,&box,(ID2D1Brush *)red);
        CALL(rt,DrawTextLayout,at,layout,(ID2D1Brush *)black,D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);
        if(images)hr=local_images(rt,(ID2D1Brush *)red);
        HRESULT end=ask("endDraw",CALL(rt,EndDraw,NULL,NULL));
        if(SUCCEEDED(hr))hr=end;
        SLOT(dc,74,void,void *)(dc,NULL);
        if(SUCCEEDED(hr))hr=ask("listClose",SLOT(list,5,HRESULT)(list));
    }
    DROP(black);DROP(red);DROP(layout);DROP(fmt);DROP(dw);
    return hr;
}
static HRESULT page(IUnknown *p,IStream *ticket){
    D2D_SIZE_F size={816,1056};
    D2D1_TAG a=0,b=0;
    return ask("AddPage",SLOT(p,3,HRESULT,void *,D2D_SIZE_F,IStream *,D2D1_TAG *,D2D1_TAG *)(p,list,size,ticket,&a,&b));
}
static int run(int which){
    int pages=0,ok=0;
    IUnknown *t=NULL,*p=NULL;
    IConnectionPoint *point=NULL;
    IStream *s=NULL,*bad=bad_ticket();
    DWORD cookie=0;
    WCHAR file[MAX_PATH];
    HRESULT hr;
    struct events *e=calloc(1,sizeof(*e));
    printf("Print2D/case\t%d\n",which);
    if(!e){DROP(bad);return 0;}
    e->iface.lpVtbl=&methods.base;
    e->refs=1;
    InitializeSRWLock(&e->lock);
    if(!(e->terminal=CreateEventW(NULL,TRUE,FALSE,NULL))){free(e);DROP(bad);return 0;}
    swprintf(file,MAX_PATH,L"%ls\\d%d.pdf",directory,which);
    if(!bad || FAILED(ask("output",SHCreateStreamOnFileEx(file,STGM_WRITE|STGM_SHARE_EXCLUSIVE|STGM_FAILIFTHERE,
           FILE_ATTRIBUTE_NORMAL,TRUE,NULL,&s))))goto done;
    hr=ask("target",SLOT(target_factory,3,HRESULT,LPCWSTR,LPCWSTR,IStream *,IStream *,IUnknown **)(
            target_factory,printer,L"Print2D",s,which==3?bad:NULL,&t));
    if(FAILED(hr)||!t)goto done;
    point=subscribe(t,e,&cookie);
    D2D1_PRINT_CONTROL_PROPERTIES props={0,192,D2D1_COLOR_SPACE_SRGB};
    hr=ask("control",SLOT(device,5,HRESULT,void *,void *,void *,IUnknown **)(device,wic,t,which==5?&props:NULL,&p));
    if(FAILED(hr)||!p)goto done;
    if(which==0)for(int j=0;j<20;j++){if(FAILED(page(p,NULL)))break;pages++;}
    if(which==2)page(p,bad);
    if(which==3 || which==5)page(p,NULL);
    if(which==4){page(p,NULL);ask("Cancel",SLOT(t,5,HRESULT)(t));}
    hr=ask("Close",SLOT(p,4,HRESULT)(p));
    ok=SUCCEEDED(hr) && pages==20;
    ask("Close2",SLOT(p,4,HRESULT)(p));
    page(p,NULL);
    if(cookie){
        DWORD wait=WaitForSingleObject(e->terminal,5000);
        if(SUCCEEDED(hr) || wait!=WAIT_OBJECT_0)printf("Print2D/wait\t%lu\n",wait);
    }
done:
    if(cookie)ask("unadvise",IConnectionPoint_Unadvise(point,cookie));
    DROP(point);DROP(p);DROP(t);DROP(s);DROP(bad);
    report(e);
    event_release(&e->iface);
    return ok;
}
static int gdi(DEVMODEW *dm){
    WCHAR file[MAX_PATH];
    swprintf(file,MAX_PATH,L"%ls\\gdi.pdf",directory);
    DOCINFOW info={sizeof(info),L"Print2D",file,NULL,0};
    dm->dmFields|=DM_PAPERSIZE|DM_COPIES|DM_ORIENTATION;
    dm->dmPaperSize=DMPAPER_LETTER;dm->dmCopies=1;dm->dmOrientation=1;
    HDC h=CreateDCW(L"WINSPOOL",printer,NULL,dm);
    if(!h)return 0;
    int dpi=GetDeviceCaps(h,LOGPIXELSY);
    HFONT font=CreateFontW(-MulDiv(16,dpi,96),0,0,0,400,0,0,0,DEFAULT_CHARSET,0,0,0,0,L"Arial");
    HBRUSH brush=CreateSolidBrush(RGB(255,0,0));
    RECT box={MulDiv(64,dpi,96),MulDiv(128,dpi,96),MulDiv(160,dpi,96),MulDiv(176,dpi,96)};
    int ok=font&&brush&&StartDocW(h,&info)>0;
    for(int j=0;ok && j<20;j++){
        ok=StartPage(h)>0 && SelectObject(h,font) && SetBkMode(h,TRANSPARENT) &&
           SetTextAlign(h,TA_BASELINE)!=GDI_ERROR && FillRect(h,&box,brush) &&
           TextOutW(h,MulDiv(64,dpi,96),dpi,L"Print 123",9) && EndPage(h)>0;
    }
    if(ok)ok=EndDoc(h)>0;else AbortDoc(h);
    DeleteDC(h);DeleteObject(font);DeleteObject(brush);
    printf("Print2D/gdi\t%d\n",ok);
    return ok;
}
/* 无设备作业测试也要核对这三项，和整卷共用同一道检查。 */
static int prepare_pdf(PRINTER_INFO_2W **out){
    WCHAR temp[MAX_PATH];
    DWORD n=256,bytes=0;
    HANDLE h=NULL;
    setvbuf(stdout,NULL,_IONBF,0);
    if(!GetDefaultPrinterW(printer,&n))return 2;
    int win=!lstrcmpiW(printer,L"Microsoft Print to PDF");
    if(!win && lstrcmpiW(printer,L"Save as PDF") && lstrcmpiW(printer,L"\x5b58\x6210 PDF"))return 2;
    if(!OpenPrinterW(printer,&h,NULL))return 3;
    GetPrinterW(h,2,NULL,0,&bytes);
    PRINTER_INFO_2W *q=calloc(1,bytes);
    if(!q||!GetPrinterW(h,2,(BYTE *)q,bytes,&bytes)||!q->pPortName||!q->pDriverName||!q->pDevMode||
        lstrcmpiW(q->pPortName,L"PORTPROMPT:")||lstrcmpiW(q->pDriverName,win?L"Microsoft Print To PDF":L"winspool.drv"))return 4;
    ClosePrinter(h);
    n=GetTempPathW(MAX_PATH,temp);
    if(!n||n>MAX_PATH-65)return 5;
    swprintf(directory,MAX_PATH,L"%lskeainie-print2d-%lu-%lu",temp,GetCurrentProcessId(),GetTickCount());
    if(!CreateDirectoryW(directory,NULL))return 6;
    *out=q;
    return 0;
}
int main(void){
    PRINTER_INFO_2W *q=NULL;
    int result=prepare_pdf(&q);
    if(result)return result;
    result=1;
    BOOL ready=start();
    if(FAILED(init))return 7;
    int ok=gdi(q->pDevMode);
    tickets(q->pDevMode);
    free(q);
    if(SUCCEEDED(ask("factory",CoCreateInstance(&cls,NULL,CLSCTX_INPROC_SERVER,&iid,(void **)&target_factory))) &&
       ready && SUCCEEDED(ask("wic",CoCreateInstance(&CLSID_WICImagingFactory,NULL,CLSCTX_INPROC_SERVER,
           &IID_IWICImagingFactory,(void **)&wic))) && SUCCEEDED(draw(FALSE))){
        SLOT(dc,73,void,void *)(dc,&device);
        if(device){
            if(!run(0))ok=0;
            for(int k=1;k<5;k++)run(k);
            DROP(list);list=NULL;
            if(SUCCEEDED(draw(TRUE)))run(5);
            result=!ok;
        }
    }
    DROP(list);DROP(device);DROP(wic);DROP(target_factory);
    finish();
    return result;
}
