// SPDX-License-Identifier: MIT
// 文档「DoDragDrop」「IDropSource」「IDropTarget」「CF_HDROP」「WM_DROPFILES」。
// x86_64-w64-mingw32-gcc -O1 -Wall -static dragreal.c -o dragreal.exe -lole32 -luuid -lshell32
// 不给参数在 Windows 自己动鼠标。--stage 由 dragreal.py 操作无窗口台子。
#define COBJMACROS
#include <windows.h>
#include <ole2.h>
#include <shlobj.h>
#include <stdio.h>
#include <stdarg.h>

enum { OLE, LEGACY, BOTH, PARENT, REFUSE, CLEAR, DISABLED, REVOKE, FAIL_DROP, COUNT };
static const char *names[] = {"ole","wm","both","parent","refuse","transparent","disabled","revoke","fail"};
static const struct test { const char *name; int slot, key, escape; } tests[] = {
    {"ole",OLE}, {"wm",LEGACY}, {"both",BOTH}, {"parent",PARENT}, {"refuse",REFUSE},
    {"transparent",CLEAR}, {"disabled",DISABLED},
    {"ctrl",OLE,VK_CONTROL}, {"shift",OLE,VK_SHIFT}, {"alt",OLE,VK_MENU},
    {"wm-ctrl",LEGACY,VK_CONTROL}, {"wm-shift",LEGACY,VK_SHIFT}, {"wm-alt",LEGACY,VK_MENU},
    {"revoke",REVOKE}, {"escape",OLE,0,1}, {"fail",FAIL_DROP}
};
#define NTEST (sizeof(tests)/sizeof(tests[0]))
#define ROWS 48
// 文档「Sharing Files and Memory」。只用来对时、收答案和认窗口。文件和效果一律走 OLE。
struct logbook {
    LONG count, queries, entered, over, dropped, wm;
    DWORD last_keys, last_offer;
    POINTL last_point;
    char line[ROWS][144];
};
struct shared {
    LONG ready, current, finish, drained, stop;
    HWND outer[COUNT], inner[COUNT];
    struct logbook book[NTEST];
};
static struct shared *s;
static LONG load(LONG *p) { return InterlockedCompareExchange(p,0,0); }
static struct logbook *book(void) { return &s->book[load(&s->current)]; }
static void note(const char *fmt, ...) {
    struct logbook *b = book();
    LONG i = InterlockedIncrement(&b->count)-1;
    if (i >= ROWS) return;
    va_list args;
    va_start(args,fmt);
    vsnprintf(b->line[i],sizeof(b->line[i]),fmt,args);
    va_end(args);
}
static const char *which(HWND w) {
    if (!w) return "none";
    for (int i=0; i<COUNT; ++i) {
        if (w==s->outer[i]) return names[i];
        if (w==s->inner[i]) return "child";
    }
    return "other";
}
static int xof(int slot) { return 120+slot*68; }
enum { Y=130, SX=60, SY=55 };

// 文档「IDataObject::GetData」「DROPFILES」。每次给一块新的可移动内存，名字的末尾两个零。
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
    return f && f->cfFormat==CF_HDROP && f->dwAspect==DVASPECT_CONTENT && f->lindex==-1 &&
        (f->tymed & TYMED_HGLOBAL) ? S_OK : DV_E_FORMATETC;
}
static HRESULT WINAPI get_data(IDataObject *self, FORMATETC *f, STGMEDIUM *m) {
    static const WCHAR paths[]=L"C:\\one.txt\0C:\\two 2.txt\0";
    if (!m) return E_POINTER;
    if (available(self,f)!=S_OK) return DV_E_FORMATETC;
    HGLOBAL h=GlobalAlloc(GHND,sizeof(DROPFILES)+sizeof(paths));
    DROPFILES *d=h ? GlobalLock(h) : NULL;
    if (!d) { if (h) GlobalFree(h); return E_OUTOFMEMORY; }
    d->pFiles=sizeof(*d);
    d->fWide=TRUE;
    memcpy(d+1,paths,sizeof(paths));
    GlobalUnlock(h);
    *m=(STGMEDIUM){.tymed=TYMED_HGLOBAL,.hGlobal=h};
    return S_OK;
}
static HRESULT WINAPI formats(IDataObject *self,DWORD how,IEnumFORMATETC **out) {
    FORMATETC f={CF_HDROP,NULL,DVASPECT_CONTENT,-1,TYMED_HGLOBAL};
    return how==DATADIR_GET ? SHCreateStdEnumFmtEtc(1,&f,out) : E_NOTIMPL;
}
static HRESULT WINAPI here(IDataObject *self,FORMATETC *f,STGMEDIUM *m) { return E_NOTIMPL; }
static HRESULT WINAPI canonical(IDataObject *self,FORMATETC *f,FORMATETC *out) { return E_NOTIMPL; }
static HRESULT WINAPI store(IDataObject *self,FORMATETC *f,STGMEDIUM *m,BOOL release) { return E_NOTIMPL; }
static HRESULT WINAPI advise(IDataObject *self,FORMATETC *f,DWORD mode,IAdviseSink *sink,DWORD *id) { return OLE_E_ADVISENOTSUPPORTED; }
static HRESULT WINAPI unadvise(IDataObject *self,DWORD id) { return OLE_E_ADVISENOTSUPPORTED; }
static HRESULT WINAPI advice(IDataObject *self,IEnumSTATDATA **out) { return OLE_E_ADVISENOTSUPPORTED; }
static IDataObjectVtbl data_methods={data_query,data_add,data_release,get_data,here,available,canonical,store,formats,advise,unadvise,advice};
static IDataObject data={&data_methods};

// 文档「RegisterDragDrop」：接收线程自己登记、取消息。父子分别登记时要认得是谁收到。
struct receiver { IDropTarget iface; HWND w; BOOL registered; };
static struct receiver targets[COUNT][2];
OBJECT(IDropTarget,target)
static HRESULT record(IDropTarget *self,const char *op,IDataObject *obj,DWORD keys,POINTL p,DWORD *effect) {
    struct receiver *r=CONTAINING_RECORD(self,struct receiver,iface);
    DWORD offered=*effect;
    // 文档「IDropTarget::DragOver」：由目标选效果。固定选复制，和 OLE 给的入参及只收消息的默认效果分开看。
    *effect &= r->w==s->outer[REFUSE] ? DROPEFFECT_NONE : DROPEFFECT_COPY;
    char result[48]="";
    if (obj) {
        FORMATETC f={CF_HDROP,NULL,DVASPECT_CONTENT,-1,TYMED_HGLOBAL};
        STGMEDIUM m={0};
        HRESULT hr=IDataObject_GetData(obj,&f,&m);
        if (hr==S_OK) {
            snprintf(result,sizeof(result)," files=%u",DragQueryFileW(m.hGlobal,~0u,NULL,0));
            ReleaseStgMedium(&m);
        } else snprintf(result,sizeof(result)," data=%08lx",hr);
    }
    note("%s %s keys=%lx pt=%ld,%ld effect=%lx->%lx%s",op,which(r->w),keys,p.x,p.y,offered,*effect,result);
    return S_OK;
}
static HRESULT WINAPI enter(IDropTarget *self,IDataObject *obj,DWORD keys,POINTL p,DWORD *effect) {
    struct receiver *r=CONTAINING_RECORD(self,struct receiver,iface);
    struct logbook *b=book();
    b->entered=load(&b->queries);
    b->last_offer=~0u;
    record(self,"Enter",obj,keys,p,effect);
    if (r->w==s->outer[REVOKE] && r->registered) {
        HRESULT hr=RevokeDragDrop(r->w);
        if (SUCCEEDED(hr)) r->registered=FALSE;
        note("Revoke %08lx",hr);
    }
    return S_OK;
}
static HRESULT WINAPI over(IDropTarget *self,DWORD keys,POINTL p,DWORD *effect) {
    struct logbook *b=book();
    // 同一地点反复悬停只记有无。键、点、效果或接收者变了另记一次。
    if (b->over && b->last_keys==keys && b->last_offer==*effect &&
        b->last_point.x==p.x && b->last_point.y==p.y) {
        *effect &= ((struct receiver *)self)->w==s->outer[REFUSE] ? 0 : DROPEFFECT_COPY;
        return S_OK;
    }
    b->over=1;
    b->last_keys=keys;
    b->last_offer=*effect;
    b->last_point=p;
    return record(self,b->entered==load(&b->queries) ? "Over first=yes" : "Over first=no",NULL,keys,p,effect);
}
static HRESULT WINAPI leave(IDropTarget *self) {
    note("Leave %s",which(((struct receiver *)self)->w));
    return S_OK;
}
static HRESULT WINAPI drop(IDropTarget *self,IDataObject *obj,DWORD keys,POINTL p,DWORD *effect) {
    book()->dropped=1;
    BOOL fail=((struct receiver *)self)->w==s->outer[FAIL_DROP];
    record(self,fail ? "Drop E_FAIL" : "Drop",obj,keys,p,effect);
    return fail ? E_FAIL : S_OK;
}
static IDropTargetVtbl target_methods={target_query,target_add,target_release,enter,over,leave,drop};
static LRESULT CALLBACK receive(HWND w,UINT msg,WPARAM wp,LPARAM lp) {
    if (msg==WM_DROPFILES) {
        HDROP h=(HDROP)wp;
        POINT p={0};
        BOOL client=DragQueryPoint(h,&p);
        book()->wm++;
        note("WM_DROPFILES %s pt=%ld,%ld fNC=%d files=%u afterDrop=%d",which(w),p.x,p.y,!client,
             DragQueryFileW(h,~0u,NULL,0),!!book()->dropped);
        DragFinish(h);
        return 0;
    }
    return DefWindowProcW(w,msg,wp,lp);
}
static BOOL install(int i,int inner,HWND w) {
    if (!w) return FALSE;
    if ((!inner && (i==LEGACY || i==BOTH || i==REFUSE || i==FAIL_DROP)) || (inner && i==PARENT))
        DragAcceptFiles(w,TRUE);
    if (i==LEGACY || (inner && i==PARENT)) return TRUE;
    struct receiver *r=&targets[i][inner];
    r->iface.lpVtbl=&target_methods;
    r->w=w;
    r->registered=RegisterDragDrop(w,&r->iface)==S_OK;
    return r->registered;
}
static DWORD WINAPI destination(void *unused) {
    if (FAILED(OleInitialize(NULL))) goto bad;
    WNDCLASSW wc={.lpfnWndProc=receive,.hInstance=GetModuleHandleW(NULL),.lpszClassName=L"DragReceiver"};
    if (!RegisterClassW(&wc)) goto bad;
    HWND top=CreateWindowExW(WS_EX_TOPMOST,wc.lpszClassName,L"Targets",WS_POPUP,90,100,630,90,NULL,NULL,wc.hInstance,NULL);
    if (!top) goto bad;
    DWORD style=WS_CHILD|WS_VISIBLE;
    for (int i=0; i<COUNT; ++i) {
        HWND w=s->outer[i]=CreateWindowW(wc.lpszClassName,L"Outer",style,68*i,0,64,80,top,NULL,wc.hInstance,NULL);
        if (!install(i,0,w)) goto bad;
        if (i==PARENT || i==CLEAR || i==DISABLED) {
            s->inner[i]=CreateWindowExW(i==CLEAR ? WS_EX_TRANSPARENT : 0,wc.lpszClassName,L"Inner",
                style|(i==DISABLED ? WS_DISABLED : 0),8,9,48,50,w,NULL,wc.hInstance,NULL);
            if (!install(i,1,s->inner[i])) goto bad;
        }
    }
    ShowWindow(top,SW_SHOWNOACTIVATE);
    InterlockedExchange(&s->ready,1);
    while (!load(&s->stop)) {
        // 先看源是否已从 DoDragDrop 返回，再取尽已投递的 WM_DROPFILES，才许换题。
        LONG done=load(&s->finish);
        MSG m;
        while (PeekMessageW(&m,NULL,0,0,PM_REMOVE)) DispatchMessageW(&m);
        InterlockedExchange(&s->drained,done);
        MsgWaitForMultipleObjects(0,NULL,FALSE,5,QS_ALLINPUT);
    }
    for (int i=0; i<COUNT; ++i) for (int j=0; j<2; ++j)
        if (targets[i][j].registered) RevokeDragDrop(targets[i][j].w);
    DestroyWindow(top);
    OleUninitialize();
    return 0;
bad:
    InterlockedExchange(&s->ready,-1);
    return 1;
}

// 文档「IDropSource::QueryContinueDrag」「SendInput」。先把按下交给源，进拖放循环才移到目标。
// 到了目标至少让一轮查询走完，再送松手或 ESC。等真的按键状态回来才答 DROP 或 CANCEL。
static HWND source;
static BOOL stage, releasing;
static volatile BOOL moved;
static LONG arrived;
static DWORD feedback, started;
static LONG pressed, held, escaping;
static const struct test *test;
static void input(DWORD mouse,WORD key,BOOL up) {
    INPUT in={0};
    if (key) {
        in.type=INPUT_KEYBOARD;
        in.ki.wVk=key;
        in.ki.dwFlags=up ? KEYEVENTF_KEYUP : 0;
    } else in.mi.dwFlags=mouse;
    if (!SendInput(1,&in,sizeof(in))) note("SendInput failed");
}
static void clean(void) {
    if (InterlockedExchange(&pressed,0)) input(MOUSEEVENTF_LEFTUP,0,0);
    if (InterlockedExchange(&escaping,0)) input(0,VK_ESCAPE,1);
    LONG key=InterlockedExchange(&held,0);
    if (key) input(0,key,1);
}
static LRESULT CALLBACK send_proc(HWND w,UINT msg,WPARAM wp,LPARAM lp) {
    if (msg==WM_APP && !moved && test) {
        int x=xof(test->slot);
        moved=TRUE;
        if (stage) printf("@move %d %d\n",x,Y);
        else {
            if (!SetCursorPos(x,Y)) note("SetCursorPos failed");
            input(MOUSEEVENTF_MOVE,0,0);
        }
        return 0;
    }
    return DefWindowProcW(w,msg,wp,lp);
}
OBJECT(IDropSource,source)
static HRESULT WINAPI proceed(IDropSource *self,BOOL esc,DWORD keys) {
    LONG q=InterlockedIncrement(&book()->queries);
    POINT p;
    if (esc || !(keys&MK_LBUTTON)) {
        note("Query %s keys=%lx escape=%d",esc ? "cancel" : "drop",keys,!!esc);
        return esc ? DRAGDROP_S_CANCEL : DRAGDROP_S_DROP;
    }
    // 首次查询可能比投给源窗口的消息还早。
    if (!moved) {
        send_proc(source,WM_APP,0,0);
        return S_OK;
    }
    if (!arrived && GetCursorPos(&p) && p.x==xof(test->slot) && p.y==Y) {
        arrived=q;
        // 再动一下，不用等悬停计时器。首轮连问与否按查询的序号区分。
        if (!stage) input(MOUSEEVENTF_MOVE,0,0);
    }
    if (!releasing && arrived && q>arrived) {
        releasing=TRUE;
        if (stage) printf("@up %d %d %d\n",xof(test->slot),Y,test->escape);
        else if (test->escape) {
            InterlockedExchange(&escaping,1);
            input(0,VK_ESCAPE,0);
        } else {
            input(MOUSEEVENTF_LEFTUP,0,1);
            InterlockedExchange(&pressed,0);
        }
    }
    if (q>100 || GetTickCount()-started>500) {
        note("Query input missing keys=%lx",keys);
        return DRAGDROP_S_CANCEL;
    }
    return S_OK;
}
static HRESULT WINAPI give(IDropSource *self,DWORD effect) {
    feedback=effect;
    return DRAGDROP_S_USEDEFAULTCURSORS;
}
// 真 Windows 的 DoDragDrop 只在来了鼠标、键盘消息时才问源一回，也不分发投来的 WM_APP，没人动鼠标就一直等。
static LONG dragging;
static DWORD WINAPI jiggle(void *unused) {
    while (load(&dragging)) {
        Sleep(15);
        if (!load(&dragging)) break;
        if (!moved) send_proc(source,WM_APP,0,0);
        else input(MOUSEEVENTF_MOVE,0,0);
    }
    return 0;
}
static IDropSourceVtbl source_methods={source_query,source_add,source_release,proceed,give};
static IDropSource src={&source_methods};

static BOOL run_one(unsigned i,const char *group) {
    InterlockedExchange(&s->current,i);
    test=&tests[i];
    moved=releasing=FALSE;
    feedback=arrived=0;
    POINT point={xof(test->slot),Y};
    printf("%s/%s hit=%s\n",group,test->name,which(WindowFromPoint(point)));
    SetForegroundWindow(source);
    SetFocus(source);
    if (stage) printf("@down %d %d %x\n",SX,SY,test->key);
    else {
        SetCursorPos(SX,SY);
        if (test->key) {
            InterlockedExchange(&held,test->key);
            input(0,test->key,0);
        }
        InterlockedExchange(&pressed,1);
        input(MOUSEEVENTF_LEFTDOWN,0,0);
    }
    MSG m;
    started=GetTickCount();
    BOOL down=FALSE;
    while (!down && GetTickCount()-started<450) {
        if (!PeekMessageW(&m,NULL,0,0,PM_REMOVE)) { Sleep(1); continue; }
        down=m.hwnd==source && m.message==WM_LBUTTONDOWN;
        DispatchMessageW(&m);
    }
    if (!down) { puts("no button"); clean(); return FALSE; }
    PostMessageW(source,WM_APP,0,0);
    DWORD effect=0;
    HANDLE mover=NULL;
    if (!stage) {
        InterlockedExchange(&dragging,1);
        mover=CreateThread(NULL,0,jiggle,NULL,0,NULL);
    }
    HRESULT hr=DoDragDrop(&data,&src,DROPEFFECT_COPY|DROPEFFECT_MOVE|DROPEFFECT_LINK,&effect);
    InterlockedExchange(&dragging,0);
    if (mover) { WaitForSingleObject(mover,1000); CloseHandle(mover); }
    if (stage) printf("@clean %ld %ld %x %d\n",point.x,point.y,test->key,test->escape || !releasing);
    else clean();
    InterlockedExchange(&s->finish,i+1);
    while (load(&s->drained)!=(LONG)i+1) Sleep(1);
    struct logbook *b=book();
    for (int j=0; j<b->count && j<ROWS; ++j) puts(b->line[j]);
    if (b->count>ROWS) puts("overflow");
    printf("Result hr=%08lx effect=%lx feedback=%lx over=%s wm=%s\n",hr,effect,feedback,
           b->over ? "yes":"no",b->wm ? "yes":"no");
    return TRUE;
}

// 文档「TerminateProcess」。另起一条只管限时的线程，不依赖 STA 取消息。子进程也守同一个截止点。
static DWORD deadline;
static BOOL child;
static DWORD WINAPI timeout_notice(void *unused) {
    clean();
    static const char msg[]="timeout\nEND\n";
    DWORD n;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),msg,sizeof(msg)-1,&n,NULL);
    return 0;
}
static DWORD WINAPI limit(void *unused) {
    LONG left=(LONG)(deadline-GetTickCount());
    if (left>0) Sleep(left>25000 ? 25000 : left);
    if (!child) {
        // 标准输出也可能堵住，松键和报错最多给 150 毫秒。
        HANDLE notify=CreateThread(NULL,0,timeout_notice,NULL,0,NULL);
        if (notify) WaitForSingleObject(notify,150);
    }
    TerminateProcess(GetCurrentProcess(),2);
    return 2;
}
static BOOL group(BOOL remote) {
    HANDLE worker;
    WCHAR name[64];
    swprintf(name,64,L"Local\\DragReal-%lu-%d",GetCurrentProcessId(),remote);
    HANDLE map=CreateFileMappingW(INVALID_HANDLE_VALUE,NULL,PAGE_READWRITE,0,sizeof(*s),name);
    if (!map || GetLastError()==ERROR_ALREADY_EXISTS) return FALSE;
    s=MapViewOfFile(map,FILE_MAP_ALL_ACCESS,0,0,0);
    if (!s) return FALSE;
    if (remote) {
        WCHAR path[1024],line[1200];
        STARTUPINFOW si={.cb=sizeof(si)};
        PROCESS_INFORMATION pi;
        DWORD len=GetModuleFileNameW(NULL,path,1024);
        if (!len || len>=1024) return FALSE;
        swprintf(line,1200,L"\"%ls\" --receiver %ls %lu",path,name,deadline);
        if (!CreateProcessW(path,line,NULL,NULL,FALSE,0,NULL,NULL,&si,&pi)) {
            printf("CreateProcess error=%lu\n",GetLastError());
            return FALSE;
        }
        CloseHandle(pi.hThread);
        worker=pi.hProcess;
    } else worker=CreateThread(NULL,0,destination,NULL,0,NULL);
    if (!worker) return FALSE;
    while (!load(&s->ready) && WaitForSingleObject(worker,5)==WAIT_TIMEOUT) {}
    BOOL ok=load(&s->ready)==1;
    if (!ok) puts("no receiver");
    for (unsigned i=0; ok && i<NTEST; ++i) ok=run_one(i,remote ? "process":"thread");
    InterlockedExchange(&s->stop,1);
    if (WaitForSingleObject(worker,700)!=WAIT_OBJECT_0) return FALSE;
    CloseHandle(worker);
    UnmapViewOfFile(s);
    CloseHandle(map);
    return ok;
}
int main(int argc,char **argv) {
    deadline=GetTickCount()+25000;
    child=argc==4 && !strcmp(argv[1],"--receiver");
    if (child) deadline=strtoul(argv[3],NULL,10);
    HANDLE watch=CreateThread(NULL,0,limit,NULL,0,NULL);
    if (!watch) { if (!child) puts("no watchdog\nEND"); return 2; }
    CloseHandle(watch);
    SetProcessDPIAware();
    if (child) {
        HANDLE map=OpenFileMappingA(FILE_MAP_ALL_ACCESS,FALSE,argv[2]);
        if (!map || !(s=MapViewOfFile(map,FILE_MAP_ALL_ACCESS,0,0,0))) return 1;
        return destination(NULL);
    }
    setbuf(stdout,NULL);
    // 台子没有进程间通道时单跑 thread 这组，真 Windows 仍然两组都问。
    BOOL threads_only=argc==2 && !strcmp(argv[1],"--stage-thread");
    stage=threads_only || (argc==2 && !strcmp(argv[1],"--stage"));
    WNDCLASSW wc={.lpfnWndProc=send_proc,.hInstance=GetModuleHandleW(NULL),.lpszClassName=L"DragSource"};
    BOOL ok=SUCCEEDED(OleInitialize(NULL)) && RegisterClassW(&wc);
    if (ok) source=CreateWindowExW(WS_EX_TOPMOST,wc.lpszClassName,L"Source",WS_POPUP|WS_VISIBLE,20,20,90,65,NULL,NULL,wc.hInstance,NULL);
    ok=source && group(FALSE) && (threads_only || group(TRUE));
    if (source) { DestroyWindow(source); OleUninitialize(); }
    if (!ok) puts("incomplete");
    puts("END");
    return !ok;
}
