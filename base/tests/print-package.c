// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 AddPage、Close、Cancel 和 IStream::Write。用内存替身在通知里取消、在第二页报错和在交付时短写。
// 取补丁里原来的状态转换，不接触打印设备，也不模拟线程调度。
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <stddef.h>
#include <wchar.h>
typedef int LONG,HRESULT,HANDLE,EPrintTicketScope;
typedef unsigned int DWORD,UINT;
typedef unsigned char BYTE;
typedef uintptr_t ULONG_PTR;
typedef wchar_t WCHAR;
typedef struct {int dmOrientation,dmPrintQuality,dmPaperSize;} DEVMODEW;
typedef struct {void *type;DEVMODEW *mode;int access;} PRINTER_DEFAULTSW;
typedef struct {WCHAR *name,*file,*type;} DOC_INFO_1W;
typedef struct {int short_write,writes;} IStream;
typedef struct {int unused;} IPrintDocumentPackageTarget;
typedef struct {int JobId,CurrentDocument,CurrentPage,CurrentPageTotal,Completion,PackageStatus;} PrintDocumentPackageStatus;
enum {PrintDocumentPackageCompletion_InProgress,PrintDocumentPackageCompletion_Completed,
      PrintDocumentPackageCompletion_Canceled,PrintDocumentPackageCompletion_Failed};
enum {S_OK=0,E_FAIL=-1,E_OUTOFMEMORY=-2,E_PENDING=(int)0x8000000a,D2DERR_PRINT_JOB_CLOSED=-4,D2DERR_WRONG_STATE=-5,
      STG_E_WRITEFAULT=-6,E_PRINTTICKET_FORMAT=-7};
#define WINAPI
#define FAILED(x) ((x)<0)
#define SUCCEEDED(x) ((x)>=0)
#define DM_PAPERSIZE 2
#define DM_ORIENTATION 1
#define DMORIENT_LANDSCAPE 2
#define DMORIENT_PORTRAIT 1
#define OWNER(p,m) ((struct target *)((BYTE *)(p)-offsetof(struct target,m)))
#define InterlockedExchange(p,v) __atomic_exchange_n(p,v,__ATOMIC_SEQ_CST)
#define InterlockedCompareExchange(p,v,w) __sync_val_compare_and_swap(p,w,v)
#define retain(p) ((void)0)
#define release(p) ((void)0)
#define CoTaskMemFree free
#define DocumentPropertiesW(w,h,n,out,in,flags) (*(out)=*(in),1)
#define GetLastError() 0
#define ERROR_CANCELLED 1223
#define IStream_Commit(s,f) S_OK
#define ERROR_PRINT_CANCELLED 63
#define HRESULT_FROM_WIN32(x) ((HRESULT)(0x80070000|(x)))
#define kPTPageScope 0
/* 模拟读到一半坏掉，不能把前半张票的纸号和方向留下来。 */
static HRESULT read_ticket(IStream *s,int scope,DEVMODEW *dm,DWORD *fields){
    dm->dmPrintQuality=300;
    *fields|=DM_PAPERSIZE;
    return E_PRINTTICKET_FORMAT;
}
#define ResetPrinterW(h,d) ((d)->mode->dmPrintQuality==600)
#define StartDocPrinterW(h,l,i) ((i)?0:0)
#define StartPagePrinter(h) 1
#define EndPagePrinter(h) 1
#define EndDocPrinter(h) 0
#define WritePrinter(h,b,n,w) ((void)(b),*(w)=(n),1)
#define AbortPrinter(h) (++aborted)
#define IStream_Write(s,b,n,w) ((s)->writes++,*(w)=(n)-(s)->short_write,S_OK)
struct package {int unused;};
typedef HRESULT (*package_render)(void *,UINT,BYTE **,DWORD *);
struct target {
    IPrintDocumentPackageTarget iface;
    struct package package;
    LONG phase,busy,bound;
    HANDLE printer;
    WCHAR *name;
    IStream *stream;
    DEVMODEW mode;
    DWORD fields;
    PrintDocumentPackageStatus status;
};
static int aborted,published,called,cancel_at;
static DWORD KeainiePackage(HANDLE h,DWORD op,ULONG_PTR a,ULONG_PTR b){
    if(op==0)return 42;
    if(op==1)return a==21590 && b==27940;
    if(op==2){published++;return 5;}
    return op==3 && b==5;
}
static HRESULT cancel(IPrintDocumentPackageTarget *);
static int terminal,wrong;
static void notify(struct target *t){
    PrintDocumentPackageStatus s=t->status;
    if(terminal || s.JobId!=42)wrong++;
    if(s.Completion)terminal++;
    else{
        if(s.CurrentDocument || s.CurrentPage!=called || s.CurrentPageTotal!=called+1 || s.PackageStatus!=E_PENDING)wrong++;
        if(++called==cancel_at)cancel(&t->iface);
    }
}
#include "package-test.h"
static HRESULT render(void *arg,UINT dpi,BYTE **bytes,DWORD *length){
    if(arg || dpi!=600)return E_FAIL;
    *length=1;
    *bytes=calloc(1,1);
    return *bytes?S_OK:E_OUTOFMEMORY;
}
int main(void){
    /* 真 Windows print2d 两卷：20 页、空作业、坏的页票和作业票、加完页取消。
     * 再验第二页失败、回调里取消和流短写，不许发布半份。 */
    const int want[]={0,(int)0x80520114,E_FAIL,(int)0x8007003f,(int)0x8007003f,STG_E_WRITEFAULT,0,0,(int)0x8007003f};
    const int pages[]={20,0,1,1,2,1,1,1,1};
    for(unsigned k=0;k<sizeof(want)/sizeof(*want);k++){
        IStream stream={.short_write=k==5};
        struct target t={.stream=&stream,.mode={1,600,1}};
        struct package *p=&t.package;
        published=aborted=called=terminal=wrong=0;
        cancel_at=k==3?1:k==4?2:0;
        if(k==7 && (apply_ticket(&stream,2,&t.mode,&t.fields) || t.fields || t.mode.dmPrintQuality!=600))return 1;
        if(bind_control(p) || bind_control(p)!=D2DERR_WRONG_STATE)return 2;
        for(int j=1;j<=pages[k];j++){
            int hr=add_page(p,816,1056,k==6?&stream:NULL,render,NULL);
            if(hr!=(j==cancel_at?CANCELLED:0) || called!=j || terminal!=(j==cancel_at))return 3;
        }
        if(k==2 && add_page(p,816,1056,NULL,render,&t)!=E_FAIL)return 4;
        if(k==8 && (cancel(&t.iface) || terminal))return 5;
        int hr=finish(p,S_OK),canceled=want[k]==CANCELLED;
        if(hr!=want[k] || t.status.PackageStatus!=(canceled?S_OK:hr) || t.phase!=3)return 6;
        if(t.status.Completion!=(canceled?2:hr?3:1) || t.status.CurrentDocument!=(called?0:-1) ||
           t.status.CurrentPage!=called-1 || t.status.CurrentPageTotal!=called || called!=pages[k])return 7;
        if(finish(p,S_OK)!=(hr?hr:D2DERR_PRINT_JOB_CLOSED) || terminal!=1 || wrong)return 8;
        if(published!=(!hr||k==5) || stream.writes!=published || aborted!=!!hr)return 9;
    }
    puts("jobs=9 pages=20 empty=80520114 cancel=8007003f callback_cancel=2 bad_ticket=2 short_write=1 second_page_error=1");
    return 0;
}
