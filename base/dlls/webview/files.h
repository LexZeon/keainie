// SPDX-License-Identifier: LGPL-2.1-or-later
// SDK Profile.DefaultDownloadFolderPath、DownloadStartingEventArgs.ResultFilePath。
// 只向环境 C 盘写。拦住父目录、数据流、盘符和设备路径，下载文件名不能指定目录。
static BOOL valid_path(LPCWSTR s,BOOL folder)
{
    if (!s || _wcsnicmp(s,L"C:\\",3) || wcslen(s)>32000) return FALSE;
    s+=3;
    if (!*s) return folder;
    for (;;) {
        size_t n=wcscspn(s,L"\\");
        if (!n || s[n-1]=='.' || s[n-1]==' ') return FALSE;
        for (size_t i=0;i<n;i++) if (s[i]<32 || wcschr(L"<>:\"/|?*",s[i])) return FALSE;
        // Win32「Naming Files, Paths, and Namespaces」：设备名加扩展名仍是设备。
        size_t stem=wcscspn(s,L".\\");
        while (stem && s[stem-1]==' ') stem--;
        if (stem==3 && (!_wcsnicmp(s,L"CON",3) || !_wcsnicmp(s,L"PRN",3) ||
            !_wcsnicmp(s,L"AUX",3) || !_wcsnicmp(s,L"NUL",3))) return FALSE;
        if (stem==4 && (!_wcsnicmp(s,L"COM",3) || !_wcsnicmp(s,L"LPT",3)) &&
            wcschr(L"123456789¹²³",s[3])) return FALSE;
        if (!s[n]) return TRUE;
        s+=n+1;
    }
}
HR Profile_put_DefaultDownloadFolderPath(Obj *o,LPCWSTR s)
{
    CHECK(o);
    return valid_path(s,TRUE)?replace(&o->text[0],s):E_INVALIDARG;
}
HR Profile_get_DefaultDownloadFolderPath(Obj *o,LPWSTR *p)
{
    CHECK(o);
    if (!o->text[0]) {
        WCHAR path[32768];
        DWORD n=ExpandEnvironmentStringsW(L"%USERPROFILE%\\Downloads",path,32768);
        if (!n || n>32768 || !valid_path(path,TRUE)) return E_FAIL;
        return copy(path,p);
    }
    return copy(o->text[0],p);
}
STR(Operation,ResultFilePath,text[1])
STR(Operation,MimeType,text[2])
STR(Operation,ContentDisposition,text[3])
GET(Operation,State,int,o->status)
GET(Operation,TotalBytesToReceive,INT64,o->total)
GET(Operation,BytesReceived,INT64,o->received)
GET(Operation,CanResume,BOOL,FALSE)
HR Operation_Cancel(Obj *o)
{
    CHECK(o);
    if (!o->status && !o->cancel) {
        o->cancel=TRUE;
        if (o->web) {
            // 字节可能已在 STA 排队。即使底层已经收尾，也不再提交临时文件。
            command(o->web,CancelDownload,o->tag,0,NULL);
        }
    }
    return S_OK;
}
HR Download_get_ResultFilePath(Obj *o,LPWSTR *out)
{
    CHECK(o);
    return copy(o->operation->text[1],out);
}
HR Download_put_ResultFilePath(Obj *o,LPCWSTR path)
{
    CHECK(o);
    if (!valid_path(path,FALSE)) return E_INVALIDARG;
    HRESULT hr=replace(&o->operation->text[1],path);
    if (SUCCEEDED(hr)) o->dirty=TRUE;
    return hr;
}
static BOOL init_download(Obj *w,Obj *e,Packet *p)
{
    Obj *op=e->operation=make(Operation);
    if (!op) return FALSE;
    op->tag=p->tag; op->total=p->expires>=0 && p->expires<0x1p63?(INT64)p->expires:-1;
    LPCWSTR uri=p->text,name=next(uri),mime=next(name);
    op->text[0]=_wcsdup(uri); op->text[2]=_wcsdup(mime); op->text[3]=_wcsdup(next(mime));
    if (!op->text[0] || !op->text[2] || !op->text[3]) return FALSE;
    LPWSTR folder=NULL;
    if (FAILED(Profile_get_DefaultDownloadFolderPath(w->profile,&folder))) return FALSE;
    if (!*name || wcspbrk(name,L"\\/:") || wcslen(name)>255) name=L"download";
    size_t n=wcslen(folder)+wcslen(name)+2;
    WCHAR *path=op->text[1]=calloc(n,sizeof(WCHAR));
    if (path) swprintf(path,n,L"%ls%ls%ls",folder,folder[wcslen(folder)-1]=='\\'?L"":L"\\",name);
    CoTaskMemFree(folder);
    return valid_path(path,FALSE);
}
// SDK PrintToPdf：只接受绝对路径，同一时间一次。用临时文件，完整写完才替换。
// DownloadOperation 同样在 STA 落盘。宿主自己指定的 ResultFilePath 照文档覆盖，默认位置绝不替换同名文件。
static HRESULT start_file(Obj *w,Obj *item,Handler *h,unsigned tag,BOOL replace)
{
    Link *l=calloc(1,sizeof(*l));
    if (!l) return E_OUTOFMEMORY;
    l->kind=h?PdfResult:DownloadResult; l->id=tag; l->replace=replace;
    l->handler=h; l->data=item; retain(item);
    if (h) h->v->AddRef(h);
    l->next=w->links; w->links=l;
    if (!h) item->web=w;
    HRESULT hr=command(w,h?PrintPdf:SaveDownload,tag,0,NULL);
    if (FAILED(hr)) {
        Link *old=take(w,l->kind,tag);
        if (old) unlink_one(old);
    }
    return hr;
}
HR Web_PrintToPdf(Obj *w,LPCWSTR path,Obj *settings,Handler *h)
{
    CHECK(w);
    if (!h) return E_POINTER;
    if (!valid_path(path,FALSE)) return E_INVALIDARG;
    if (settings && settings->v!=tables[Print]) return E_INVALIDARG;
    if (w->printing) return E_ABORT;
    Obj *item=make(Operation);
    if (!item) return E_OUTOFMEMORY;
    w->printing=TRUE;
    HRESULT hr=replace(&item->text[1],path);
    if (SUCCEEDED(hr)) hr=start_file(w,item,h,++w->serial,TRUE);
    if (FAILED(hr)) w->printing=FALSE;
    release(item);
    return hr;
}
static HRESULT save_download(Obj *w,Obj *e)
{
    Obj *op=e->operation;
    HRESULT hr;
    // 没有默认下载界面，须由宿主接手或者明确指定保存位置。
    if (e->cancel || op->cancel || (!e->handled && !e->dirty && !w->profile->text[0])) hr=command(w,CancelDownload,e->tag,0,NULL);
    else {
        hr=start_file(w,op,NULL,e->tag,e->dirty);
        if (SUCCEEDED(hr)) return hr;
        command(w,CancelDownload,e->tag,0,NULL);
    }
    op->status=1;
    if (!w->closed) fire(op,StateChanged,NULL);
    return hr;
}
// SDK DownloadStartingEventArgs.ResultFilePath：目录还没有就建好。建不成的由随后的 CreateFileW 报错。
static void make_folders(LPCWSTR file)
{
    WCHAR *path=_wcsdup(file);
    if (!path) return;
    for (WCHAR *p=wcschr(path+3,'\\');p;p=wcschr(p+1,'\\')) {
        *p=0; CreateDirectoryW(path,NULL); *p='\\';
    }
    free(path);
}
static HRESULT write_part(Link *l,Packet *p)
{
    if (!l->file) {
        WCHAR *path=l->data->text[1];
        size_t n=wcslen(path)+64;
        WCHAR *temporary=calloc(n,sizeof(WCHAR));
        if (!temporary) return E_OUTOFMEMORY;
        swprintf(temporary,n,L"%ls.%lu.%u.tmp",path,GetCurrentProcessId(),l->id);
        if (l->kind==DownloadResult) make_folders(path);
        HANDLE f=CreateFileW(temporary,GENERIC_WRITE|DELETE,0,NULL,CREATE_NEW,FILE_ATTRIBUTE_NORMAL,NULL);
        DWORD error=GetLastError();
        free(temporary);
        if (f==INVALID_HANDLE_VALUE) return HRESULT_FROM_WIN32(error);
        l->file=f;
    }
    DWORD n=0;
    if (!WriteFile(l->file,p->text,p->value,&n,NULL) || n!=p->value) return STG_E_WRITEFAULT;
    l->data->received+=n;
    return S_OK;
}
// 微软 FILE_RENAME_INFO、FlushFileBuffers，真机 two-files/random、save.c。
// ADR 0366：写完先查刷盘结果，再拿同一个句柄改名。只有 PDF 和宿主指定的下载位置允许替换目标。
static HRESULT commit_file(Link *l)
{
    LPCWSTR path=l->data->text[1];
    DWORD bytes=(DWORD)(wcslen(path)*sizeof(WCHAR)); // valid_path 限 32000 个字
    DWORD size=sizeof(FILE_RENAME_INFO)+bytes;
    FILE_RENAME_INFO *info=calloc(1,size);
    if (!info) return E_OUTOFMEMORY;
    info->ReplaceIfExists=l->replace;
    info->FileNameLength=bytes;
    memcpy(info->FileName,path,bytes);
    HRESULT hr=S_OK;
    if (!FlushFileBuffers(l->file) || !SetFileInformationByHandle(l->file,FileRenameInfo,info,size))
        hr=HRESULT_FROM_WIN32(GetLastError());
    free(info);
    return hr;
}
static void file_event(Obj *w,Packet *p)
{
    BOOL pdf=p->op==PdfData || p->op==PdfEnd;
    Link *l=take(w,pdf?PdfResult:DownloadResult,p->tag);
    if (!l) return;
    Obj *item=l->data;
    if (p->op==PdfData || p->op==DownloadData) {
        if (SUCCEEDED(l->written) && !item->cancel) l->written=write_part(l,p);
        if (!pdf && SUCCEEDED(l->written) && !item->cancel) fire(item,BytesReceivedChanged,NULL);
        if (!w->closed) { l->next=w->links; w->links=l; return; }
    } else {
        if (!p->value || item->cancel) l->written=E_FAIL;
        if (!l->file && SUCCEEDED(l->written)) { p->value=0; l->written=write_part(l,p); }
        if (l->file) {
            if (SUCCEEDED(l->written)) l->written=commit_file(l);
            close_draft(l,FAILED(l->written));
        }
        if (pdf) {
            w->printing=FALSE;
            l->handler->v->printed(l->handler,l->written,SUCCEEDED(l->written));
        } else {
            item->web=NULL; item->status=SUCCEEDED(l->written)?2:1;
            fire(item,StateChanged,NULL);
        }
    }
    unlink_one(l);
}
