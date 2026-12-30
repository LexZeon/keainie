// SPDX-License-Identifier: MIT
// 手动检查。微软「IDropTarget」「DoDragDrop」「Shell Clipboard Formats」「DragQueryFileW」。
// COM 对象的写法沿用 tools/nt-answers/dragreal.c。只在用户亲手按 U 时打开测试网址。
#define COBJMACROS
#include <windows.h>
#include <ole2.h>
#include <shlobj.h>
#include <stdio.h>

static int mode=1;
static BOOL legacy;
static UINT group,contents,rtf;
// 微软 Rich Edit 的 CF_RTF 和 RTF 1.9.1。5 只给富文本，6 另给纯文字。
static const char rich[]="{\\rtf1\\ansi\\uc1{\\b \\u23383?} plain}";
#define OBJECT(T,tag) \
static LONG tag##_refs=1; \
static ULONG WINAPI tag##_add(T *self) { return InterlockedIncrement(&tag##_refs); } \
static ULONG WINAPI tag##_release(T *self) { return InterlockedDecrement(&tag##_refs); } \
static HRESULT WINAPI tag##_query(T *self,REFIID iid,void **out) { \
    if (!out) return E_POINTER; \
    *out=NULL; \
    if (!IsEqualIID(iid,&IID_IUnknown) && !IsEqualIID(iid,&IID_##T)) return E_NOINTERFACE; \
    *out=self; tag##_add(self); return S_OK; \
}
OBJECT(IDataObject,data)

static HRESULT WINAPI available(IDataObject *self, FORMATETC *f) {
    if (!f || f->dwAspect!=DVASPECT_CONTENT) return DV_E_FORMATETC;
    if (mode==4 && f->cfFormat==contents && (f->lindex==0 || f->lindex==1))
        return (f->tymed & (f->lindex==0 ? TYMED_ISTREAM : TYMED_HGLOBAL)) ? S_OK : DV_E_TYMED;
    if (mode==6 && f->cfFormat==CF_UNICODETEXT && f->lindex==-1 && (f->tymed & TYMED_HGLOBAL)) return S_OK;
    UINT offered[]={0,CF_UNICODETEXT,CF_DIB,CF_HDROP,group,rtf,rtf};
    return f->lindex==-1 && f->cfFormat==offered[mode] && (f->tymed & TYMED_HGLOBAL) ? S_OK : DV_E_FORMATETC;
}

static HRESULT bytes(STGMEDIUM *m,const void *src,size_t len) {
    HGLOBAL h=GlobalAlloc(GHND,len);
    void *ptr=h ? GlobalLock(h) : NULL;
    if (!ptr) { if (h) GlobalFree(h); return E_OUTOFMEMORY; }
    memcpy(ptr,src,len);
    GlobalUnlock(h);
    *m=(STGMEDIUM){.tymed=TYMED_HGLOBAL,.hGlobal=h};
    return S_OK;
}

static HRESULT WINAPI get_data(IDataObject *self, FORMATETC *f, STGMEDIUM *m) {
    if (!m) return E_POINTER;
    HRESULT hr=available(self,f);
    if (hr!=S_OK) return hr;
    if (mode==5 || mode==6) {
        static const WCHAR plain[]=L"字 plain";
        if (f->cfFormat==rtf) return bytes(m,rich,sizeof(rich));
        return bytes(m,plain,sizeof(plain));
    }
    if (mode==1) {
        static const WCHAR text[]=L"拖出来了\r\n第二行";
        return bytes(m,text,sizeof(text));
    }
    if (mode==2) {
        struct { BITMAPINFOHEADER header; DWORD colors[4]; } img={
            {sizeof(BITMAPINFOHEADER),2,2,1,32,BI_RGB,16}, {0xff0000,0xff00,0xff,0xffffff}};
        return bytes(m,&img,sizeof(img));
    }
    if (mode==3) {
        struct { DROPFILES header; WCHAR path[MAX_PATH+1]; } list={{sizeof(DROPFILES),{0,0},FALSE,TRUE}};
        DWORD n=GetModuleFileNameW(NULL,list.path,MAX_PATH);
        if (!n || n>=MAX_PATH) return E_FAIL;
        return bytes(m,&list,sizeof(list));
    }
    if (f->cfFormat==group) {
        struct { UINT count; FILEDESCRIPTORW files[2]; } pair={2};
        for (int i=0;i<2;i++) {
            pair.files[i].dwFlags=FD_FILESIZE;
            pair.files[i].nFileSizeLow=5;
            lstrcpyW(pair.files[i].cFileName,i==0 ? L"first.txt" : L"第二.txt");
        }
        puts("FileGroupDescriptorW");
        return bytes(m,&pair,sizeof(pair));
    }
    printf("FileContents index=%ld\n",f->lindex);
    if (f->lindex) return bytes(m,"12345",5);
    IStream *stream=NULL;
    hr=CreateStreamOnHGlobal(NULL,TRUE,&stream);
    if (FAILED(hr)) return hr;
    LARGE_INTEGER zero={0};
    if (IStream_Write(stream,"abcde",5,NULL)!=S_OK || IStream_Seek(stream,zero,STREAM_SEEK_SET,NULL)!=S_OK) {
        IStream_Release(stream);
        return E_FAIL;
    }
    *m=(STGMEDIUM){.tymed=TYMED_ISTREAM,.pstm=stream};
    return S_OK;
}
static HRESULT WINAPI formats(IDataObject *self,DWORD how,IEnumFORMATETC **out) { return E_NOTIMPL; }
static HRESULT WINAPI here(IDataObject *self,FORMATETC *f,STGMEDIUM *m) { return E_NOTIMPL; }
static HRESULT WINAPI canonical(IDataObject *self,FORMATETC *f,FORMATETC *out) { return E_NOTIMPL; }
static HRESULT WINAPI store(IDataObject *self,FORMATETC *f,STGMEDIUM *m,BOOL release) { return E_NOTIMPL; }
static HRESULT WINAPI advise(IDataObject *self,FORMATETC *f,DWORD mode,IAdviseSink *sink,DWORD *id) { return OLE_E_ADVISENOTSUPPORTED; }
static HRESULT WINAPI unadvise(IDataObject *self,DWORD id) { return OLE_E_ADVISENOTSUPPORTED; }
static HRESULT WINAPI advice(IDataObject *self,IEnumSTATDATA **out) { return OLE_E_ADVISENOTSUPPORTED; }
static IDataObjectVtbl data_methods={data_query,data_add,data_release,get_data,here,available,canonical,store,formats,advise,unadvise,advice};
static IDataObject data={&data_methods};


OBJECT(IDropSource,source)
static HRESULT WINAPI more(IDropSource *self,BOOL esc,DWORD keys) {
    return esc ? DRAGDROP_S_CANCEL : (keys&MK_LBUTTON) ? S_OK : DRAGDROP_S_DROP;
}
static HRESULT WINAPI feedback(IDropSource *self,DWORD effect) { return DRAGDROP_S_USEDEFAULTCURSORS; }
static IDropSourceVtbl src={source_query,source_add,source_release,more,feedback};
static IDropSource sender={&src};

static void files(HDROP h) {
    UINT n=DragQueryFileW(h,~0u,NULL,0);
    printf("files=%u\n",n);
    for (UINT i=0;i<n;i++) {
        WCHAR path[1024];
        if (!DragQueryFileW(h,i,path,1024)) continue;
        HANDLE file=CreateFileW(path,GENERIC_READ,FILE_SHARE_READ,NULL,OPEN_EXISTING,0,NULL);
        BYTE b[4]={0};
        DWORD got=0;
        if (file!=INVALID_HANDLE_VALUE) {
            ReadFile(file,b,sizeof(b),&got,NULL);
            CloseHandle(file);
        }
        printf("read=%lu prefix=%02x%02x%02x%02x\n",got,b[0],b[1],b[2],b[3]);
    }
}

#ifdef EARLY_SAVE
// 微软 IDropTarget::DragEnter、DragQueryFileW、CreateFileW。只在测试环境的承诺文件旁
// 另存一份标记，不改拖入的文件，也不在普通文件所在的共享目录写东西。
static BOOL refuse;
static void early_save(HDROP h) {
    WCHAR path[1024],temp[MAX_PATH];
    DWORD n=GetTempPathW(MAX_PATH,temp);
    if (!n || n>=MAX_PATH || _wcsnicmp(temp,L"C:\\",3)) return;
    UINT len=DragQueryFileW(h,0,NULL,0);
    if (len<=n+38 || len>=1024 || DragQueryFileW(h,0,path,1024)!=len) return;
    if (_wcsnicmp(path,temp,n) || wcsncmp(path+n,L"Drop-",5) ||
        wcsspn(path+n+5,L"0123456789abcdef")!=32 || path[n+37]!=L'\\' ||
        wcschr(path+n+38,L'\\') || GetFileAttributesW(path)==INVALID_FILE_ATTRIBUTES) return;
    wcscpy(path+n+38,refuse ? L"early-refuse.txt" : L"early-accept.txt");
    HANDLE f=CreateFileW(path,GENERIC_WRITE,0,NULL,CREATE_NEW,0,NULL);
    DWORD done=0;
    if (f!=INVALID_HANDLE_VALUE) {
        WriteFile(f,"save",4,&done,NULL);
        CloseHandle(f);
    }
    printf("Enter refuse=%d written=%lu\n",refuse,done);
}
#endif

OBJECT(IDropTarget,target)
static HRESULT WINAPI over(IDropTarget *t,DWORD keys,POINTL p,DWORD *effect) {
    *effect &= DROPEFFECT_COPY;
#ifdef EARLY_SAVE
    if (refuse) *effect=DROPEFFECT_NONE;
#endif
    return S_OK;
}
static HRESULT WINAPI enter(IDropTarget *t,IDataObject *obj,DWORD keys,POINTL p,DWORD *effect) {
#ifdef EARLY_SAVE
    FORMATETC f={CF_HDROP,NULL,DVASPECT_CONTENT,-1,TYMED_HGLOBAL};
    STGMEDIUM m={0};
    if (IDataObject_GetData(obj,&f,&m)==S_OK) {
        early_save(m.hGlobal);
        ReleaseStgMedium(&m);
    }
#endif
    return over(t,keys,p,effect);
}
static HRESULT WINAPI leave(IDropTarget *t) { return S_OK; }
static HRESULT WINAPI drop(IDropTarget *t,IDataObject *obj,DWORD keys,POINTL p,DWORD *effect) {
    const char *names[]={"HDROP","DIB","DIBV5","UNICODETEXT","PNG","UniformResourceLocatorW","HTML Format","Rich Text Format"};
    UINT ids[]={CF_HDROP,CF_DIB,CF_DIBV5,CF_UNICODETEXT};
    for (size_t i=0;i<sizeof(names)/sizeof(names[0]);i++) {
        FORMATETC f={i<4 ? ids[i] : RegisterClipboardFormatA(names[i]),NULL,DVASPECT_CONTENT,-1,TYMED_HGLOBAL};
        STGMEDIUM m={0};
        if (IDataObject_GetData(obj,&f,&m)==S_OK) {
            printf("Drop %s bytes=%zu\n",names[i],(size_t)GlobalSize(m.hGlobal));
            if (i==0) files(m.hGlobal);
            ReleaseStgMedium(&m);
        }
    }
    return over(t,keys,p,effect);
}
static IDropTargetVtbl dest={target_query,target_add,target_release,enter,over,leave,drop};
static IDropTarget receiver={&dest};

static LRESULT CALLBACK proc(HWND w,UINT msg,WPARAM wp,LPARAM lp) {
    switch (msg) {
    case WM_CREATE:
        printf("RegisterDragDrop=%08lx\n",RegisterDragDrop(w,&receiver));
        return 0;
    case WM_KEYDOWN:
        if (lp&(1L<<30)) return 0;
#ifdef EARLY_SAVE
        if (wp=='R') { refuse=!refuse; printf("refuse=%d\n",refuse); }
#endif
        if (wp>='1' && wp<='6') { mode=wp-'0'; printf("mode=%d\n",mode); }
        if (wp=='W') {
            legacy=!legacy;
            if (legacy) RevokeDragDrop(w);
            DragAcceptFiles(w,legacy);
            if (!legacy) printf("RegisterDragDrop=%08lx\n",RegisterDragDrop(w,&receiver));
            puts(legacy ? "WM_DROPFILES" : "OLE");
        }
        if (wp=='U')
            printf("open=%d\n",(INT_PTR)ShellExecuteW(w,L"open",L"https://example.org/",NULL,NULL,SW_SHOWNORMAL)>32);
        if (wp=='T') {
            DWORD value=9,n=sizeof(value);
            LONG rc=RegGetValueW(HKEY_CURRENT_USER,L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                                 L"AppsUseLightTheme",RRF_RT_REG_DWORD,NULL,&value,&n);
            printf("AppsUseLightTheme rc=%ld value=%lu\n",rc,value);
        }
        return 0;
    case WM_MOUSEWHEEL:
        printf("wheel=%d ctrl=%d\n",GET_WHEEL_DELTA_WPARAM(wp),!!(wp&MK_CONTROL));
        return 0;
    case WM_LBUTTONDOWN: {
        DWORD effect=0;
        HRESULT hr=DoDragDrop(&data,&sender,DROPEFFECT_COPY,&effect);
        printf("DoDragDrop=%08lx effect=%lu\n",hr,effect);
        return 0;
    }
    case WM_DROPFILES:
        files((HDROP)wp);
        DragFinish((HDROP)wp);
        return 0;
    case WM_DESTROY:
        if (!legacy) RevokeDragDrop(w);
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(w,msg,wp,lp);
}

int main(void) {
    setvbuf(stdout,NULL,_IONBF,0);
    if (FAILED(OleInitialize(NULL))) return 1;
    group=RegisterClipboardFormatW(L"FileGroupDescriptorW");
    contents=RegisterClipboardFormatW(L"FileContents");
    rtf=RegisterClipboardFormatW(L"Rich Text Format");
    if (!rtf) return 3;
    WNDCLASSW c={.lpfnWndProc=proc,.hInstance=GetModuleHandleW(NULL),.lpszClassName=L"macfeel",
                 .hCursor=LoadCursorW(NULL,MAKEINTRESOURCEW(32512)),.hbrBackground=(HBRUSH)(COLOR_WINDOW+1)};
    if (!RegisterClassW(&c) || !CreateWindowW(c.lpszClassName,L"拖放测试  1 文字  2 图片  3 文件  4 承诺  W 切换",
        WS_OVERLAPPEDWINDOW|WS_VISIBLE,100,100,620,350,NULL,NULL,c.hInstance,NULL)) return 2;
    MSG msg;
    while (GetMessageW(&msg,NULL,0,0)>0) { TranslateMessage(&msg); DispatchMessageW(&msg); }
    OleUninitialize();
    return 0;
}
