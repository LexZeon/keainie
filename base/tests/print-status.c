/* SPDX-License-Identifier: LGPL-2.1-or-later
 * 真 Windows print2d 的六份作业。只测文档目标、票据和连接点，给补丁 0481 的内部接口
 * 送一张空白 EMF，代替 D2D 画页。保留原探针的订阅、回调和输出顺序。 */
#define main full_probe
#include "../../tools/nt-answers/print2d.c"
#undef main
#include "keainie_package.h"

/* [MS-EMFSPOOL] EMRI_METAFILE_DATA、EMRI_METAFILE_EXT 和 [MS-EMF] 的头尾。 */
static HRESULT blank(void *arg,UINT dpi,BYTE **data,DWORD *size){
    static const DWORD words[]={
        12,108,1,88,[12]=0x464d4520,0x10000,108,2,1,
        [24]=14,20,0,0,20,13,8,116,0
    };
    if(!(*data=CoTaskMemAlloc(sizeof(words))))return E_OUTOFMEMORY;
    memcpy(*data,words,sizeof(words));
    *size=sizeof(words);
    return S_OK;
}

static int job(int which){
    IStream *out=NULL,*bad=bad_ticket();
    IUnknown *t=NULL;
    IConnectionPoint *point=NULL;
    struct package *p=NULL;
    DWORD cookie=0;
    int ok=0;
    struct events *e=calloc(1,sizeof(*e));
    if(!e)return 0;
    e->iface.lpVtbl=&methods.base;
    e->refs=1;
    InitializeSRWLock(&e->lock);
    e->terminal=CreateEventW(NULL,TRUE,FALSE,NULL);
    printf("Print2D/case\t%d\n",which);
    if(!e->terminal || !bad || FAILED(CreateStreamOnHGlobal(NULL,TRUE,&out)))goto done;
    if(FAILED(ask("target",SLOT(target_factory,3,HRESULT,LPCWSTR,LPCWSTR,IStream *,IStream *,IUnknown **)(
            target_factory,printer,L"Print2D",out,which==3?bad:NULL,&t))))goto done;
    point=subscribe(t,e,&cookie);
    if(!cookie || FAILED(IUnknown_QueryInterface(t,&package_iid,(void **)&p)) || FAILED(p->ops->bind(p)))goto done;
    int n=which==0?20:which==1?0:1;
    for(int i=0;i<n;i++){
        if(FAILED(ask("AddPage",p->ops->page(p,816,1056,which==2?bad:NULL,blank,NULL))))goto done;
    }
    if(which==4)ask("Cancel",SLOT(t,5,HRESULT)(t));
    HRESULT hr=ask("Close",p->ops->finish(p,S_OK));
    STATSTG stat;
    ok=WaitForSingleObject(e->terminal,5000)==WAIT_OBJECT_0 &&
       SUCCEEDED(IStream_Stat(out,&stat,STATFLAG_NONAME)) && (SUCCEEDED(hr)?stat.cbSize.QuadPart>0:!stat.cbSize.QuadPart);
done:
    if(cookie)ask("unadvise",IConnectionPoint_Unadvise(point,cookie));
    if(p)p->ops->release(p);
    DROP(point);DROP(t);DROP(out);DROP(bad);
    report(e);
    event_release(&e->iface);
    return ok;
}

int main(void){
    PRINTER_INFO_2W *q=NULL;
    int error=prepare_pdf(&q);
    if(error)return error;
    if(wcscmp(printer,L"Save as PDF") || FAILED(CoInitializeEx(NULL,COINIT_MULTITHREADED)))return 7;
    int ok=gdi(q->pDevMode);
    tickets(q->pDevMode);
    free(q);
    if(FAILED(ask("factory",CoCreateInstance(&cls,NULL,CLSCTX_INPROC_SERVER,&iid,(void **)&target_factory))))ok=0;
    for(int k=0;ok && k<6;k++)ok=job(k);
    DROP(target_factory);
    CoUninitialize();
    return !ok;
}
