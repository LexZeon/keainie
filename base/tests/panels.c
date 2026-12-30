/* SPDX-License-Identifier: LGPL-2.1-or-later
 * 微软 OPENFILENAMEA/W。用 -fshort-wchar 按 UTF-16 数位置，不用宿主的宽字符库。 */
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
typedef unsigned UINT, DWORD;
typedef uint16_t WCHAR, WORD;
typedef int BOOL;
enum { FALSE, TRUE, OFN_ALLOWMULTISELECT=512, OFN_EXTENSIONDIFFERENT=1024,
       FNERR_BUFFERTOOSMALL=0x3003, FNERR_INVALIDFILENAME=0x3002, KP_LIMIT=1048576 };
typedef struct {
    WCHAR *lpstrFile, *lpstrFileTitle;
    UINT nMaxFile, nMaxFileTitle, Flags, nFilterIndex;
    WORD nFileOffset, nFileExtension;
} OPENFILENAMEW;
static DWORD error;
#define COMDLG32_SetCommDlgExtendedError(e) (error = (e))
#define min(a,b) ((a)<(b)?(a):(b))
static UINT lstrlenW(const WCHAR *s) { UINT i=0; while (s[i]) i++; return i; }
static WCHAR *wcsrchr(WCHAR *s, WCHAR c) {
    WCHAR *p=NULL;
    for (;*s;s++) if (*s==c) p=s;
    return p;
}
static int wcsncmp(WCHAR *a,WCHAR *b,UINT n) { return memcmp(a,b,n*2); }
static int lstrcmpiW(const WCHAR *a,const WCHAR *b) {
    while (*a && *a==*b) {a++; b++;}
    return *a-*b;
}
static void lstrcpynW(WCHAR *out,const WCHAR *in,UINT cap) {
    while (--cap && *in) *out++=*in++;
    *out=0;
}
static int kp_bytes(const WCHAR *s,int n,char *out,int cap) {
    if (out && cap<n) return 0;
    for (int i=0;i<n;i++) {
        if (s[i]>127) return 0;
        if (out) out[i]=s[i];
    }
    return n;
}
/* 微软 EnableWindow、PeekMessage 和 OnFileOk。只做函数替身，不连窗口服务。 */
#include <stdlib.h>
typedef uintptr_t ULONG_PTR;
typedef void *HWND;
typedef int HRESULT, IFileDialog;
typedef struct { UINT message,wParam; } MSG;
enum { WM_QUIT=18, PM_REMOVE, GA_ROOT, QS_ALLINPUT, MWMO_INPUTAVAILABLE };
struct kp_request { DWORD op,status,capacity; ULONG_PTR output; };
static HWND focus;
static int enabled,alive,dispatched,abort_count,scenario,foreign_calls,quit,timers,paints;
#define GetWindowThreadProcessId(w,p) (scenario==3 ? 2 : 1)
#define GetCurrentThreadId() 1
static HWND GetFocus(void) { return focus; }
static HWND GetAncestor(HWND owner,int how) { return owner; }
static BOOL IsWindowEnabled(HWND w) { return enabled; }
static BOOL IsWindow(HWND w) { return alive; }
static void EnableWindow(HWND w,BOOL e) { if (scenario==3) foreign_calls++; enabled=e; focus=0; }
static void SetFocus(HWND w) { focus=w; }
static void SetActiveWindow(HWND w) { assert(enabled && alive); }
static void MsgWaitForMultipleObjectsEx(int n,void *p,int ms,int mask,int flags) { assert(ms>0); }
static BOOL PeekMessageW(MSG *msg,void *w,int a,int b,int flags) {
    msg->message=scenario==4 ? WM_QUIT : dispatched%2 ? 0x113 : 0xf;
    msg->wParam=17;
    return TRUE;
}
static void TranslateMessage(MSG *msg) {}
static void close_panel(void);
static void DispatchMessageW(MSG *msg) {
    dispatched++;
    if (msg->message==0x113) timers++;
    if (msg->message==0xf) paints++;
    if (scenario==1) alive=0;
    if (scenario==5) close_panel();
}
static void PostQuitMessage(UINT code) { quit=code; }
static BOOL kp_send(struct kp_request *req) {
    if (!req->op) { req->status=1; return scenario!=2; }
    assert(!enabled || scenario==3);
    if (req->op==2) abort_count++;
    req->status=req->op==2 || dispatched ? 2:1;
    return TRUE;
}

typedef struct {int refs,called,deny;} IFileDialogEvents;
typedef struct {DWORD cookie; IFileDialogEvents *pfde;} events_client;
typedef struct {
    DWORD events_next_cookie;
    events_client events_clients[3];
    int IFileDialog2_iface;
    HWND dlg_hwnd;
    BOOL panel_active;
    BOOL panel_closed;
    HRESULT panel_hr;
    void *psia_results, *psi_folder;
} FileDialogImpl;
typedef FileDialogImpl IFileDialog2;
#define WINAPI
#define TRACE(...)
#define impl_from_IFileDialog2(p) (p)
#define EndDialog(w,hr) ((void)0)
#define LIST_FOR_EACH_ENTRY(c,list,t,m) for (c=*(list);c<*(list)+3;++c)
enum { S_OK, S_FALSE, E_NOTIMPL };
/* 微软 SHGetPathFromIDListW。借来的 shell32 在 GetNextElementW 里只抄剩下能放的部分。
 * 检查走到这个入口以前就拒绝过长的名字，包括第二项。 */
enum { MAX_PATH=260, E_FAIL=-1, E_OUTOFMEMORY=-2, ERROR_FILENAME_EXCED_RANGE=206 };
#define HRESULT_FROM_WIN32(e) (-(e))
typedef void *LPITEMIDLIST, *IShellItem, **PCIDLIST_ABSOLUTE_ARRAY;
static int truncated;
static LPITEMIDLIST SHSimpleIDListFromPath(WCHAR *path) {
    WCHAR copy[MAX_PATH];
    lstrcpynW(copy,path,MAX_PATH);
    if (lstrlenW(copy)!=lstrlenW(path)) truncated++;
    return path;
}
#define SHCreateShellItemArrayFromIDLists(n,p,r) S_OK
#define ILFree(p) ((void)(p))
#define FAILED(hr) ((hr)<0)
#define SUCCEEDED(hr) ((hr)>=0)
#define set_file_name(d,n) ((void)0)
#define IShellItemArray_GetItemAt(a,n,p) E_FAIL
#define IShellItem_Release(p) ((void)(p))
#define IShellItem_GetParent(p,f) ((void)0)
static FileDialogImpl dialog;
static void IFileDialogEvents_AddRef(IFileDialogEvents *e) {e->refs++;}
static void IFileDialogEvents_Release(IFileDialogEvents *e) {e->refs--;}
static HRESULT IFileDialogEvents_OnFileOk(IFileDialogEvents *e,IFileDialog *d) {
    assert(e->refs==1);
    e->called++;
    if (scenario==6) close_panel();
    if (e->deny) {
        dialog.events_clients[0].cookie=0;
        return S_FALSE;
    }
    return S_OK;
}
#include "panels.inc"

static void close_panel(void) { IFileDialog2_fnClose(&dialog,-1); }

static void pump_and_events(void) {
    WCHAR *out;
    IFileDialogEvents a={.deny=1}, b={0};
    for (scenario=0;scenario<5;scenario++) {
        struct kp_request req={.capacity=32};
        enabled=alive=1;
        focus=(HWND)9;
        dispatched=abort_count=0;
        assert(kp_show(&req,(HWND)1,&out)==(scenario==2 ? 0:2));
        assert(!out);
        if (scenario==0) assert(timers==16 && paints==16 && enabled && focus==(HWND)9);
        if (scenario==1) assert(abort_count==1 && !focus);
        if (scenario==2) assert(!dispatched && enabled && focus==(HWND)9);
        if (scenario==4) assert(abort_count==1 && !dispatched && quit==17);
    }
    dialog.events_next_cookie=2;
    dialog.events_clients[0]=(events_client){1,&a};
    dialog.events_clients[1]=(events_client){2,&b};
    assert(panel_file_ok(&dialog)==S_FALSE && !b.called && !a.refs);
    assert(panel_file_ok(&dialog)==S_OK && b.called==1 && !b.refs);
    struct kp_request req={.capacity=32};
    scenario=5;
    enabled=alive=1;
    dispatched=abort_count=0;
    dialog.panel_active=1;
    assert(kp_show_until(&req,(HWND)1,&out,&dialog.panel_closed)==2);
    assert(!out && abort_count==1 && dispatched==1 && enabled && dialog.panel_hr==-1);
    assert(!foreign_calls);
    scenario=6;
    dialog.panel_closed=0;
    assert(panel_file_ok(&dialog)==S_FALSE && dialog.panel_closed && !b.refs);
    puts("替身：计时器、重画、主人销毁、焦点恢复、回退、跨线程、WM_QUIT、Close、OnFileOk 否决并退订通过");
}

int main(void) {
    WCHAR paths[MAX_PATH+16]=L"C:\\a\0C:\\dir\\";
    WCHAR *second=paths+5;
    for (int i=7;i<MAX_PATH-1;i++) second[i]='x';
    assert(panel_results(&dialog,paths)==S_OK && !truncated);
    memcpy(second+MAX_PATH-4,L".csv",5*sizeof(WCHAR));
    HRESULT hr=panel_results(&dialog,paths);
    printf("Shell 多选第二项 260 字符，成功 %d，截短 %d 次\n",SUCCEEDED(hr),truncated);
    if (hr!=HRESULT_FROM_WIN32(ERROR_FILENAME_EXCED_RANGE) || truncated) return 1;
    WCHAR b[128],title[32],root[128]=L"Y:\\a\0Y:\\b\0", other[]=L"C:\\a\0D:\\b\0";
    WCHAR single[]=L"C:\\一😀\\abc.csv\0";
    WCHAR many[]=L"C:\\目录\\a.txt\0C:\\目录\\二😀.csv\0C:\\目录\\三\0";
    WCHAR expected[]=L"C:\\目录\0a.txt\0二😀.csv\0三\0";
    OPENFILENAMEW o={b,title,128,32,0};
    assert(kp_copy(&o,0,single,2,L"txt"));
    assert(o.nFileOffset==7 && o.nFileExtension==11 && o.nFilterIndex==2);
    assert(o.Flags & OFN_EXTENSIONDIFFERENT);
    assert(!lstrcmpiW(title,L"abc.csv"));
    o.Flags=OFN_ALLOWMULTISELECT;
    memset(b,0xff,sizeof b);
    assert(kp_copy(&o,0,many,1,L""));
    assert(!memcmp(b,expected,sizeof(expected)) && o.nFileOffset==6 && !o.nFileExtension);
    assert(kp_copy(&o,1,root,1,L""));
    assert(!memcmp(b,"Y:\\\0a\0b\0",9) && o.nFileOffset==4);
    assert(!kp_copy(&o,0,other,1,L"") && error==FNERR_INVALIDFILENAME);
    for (int ansi=0;ansi<=1;ansi++) {
        WCHAR shortbuf[64]=L"X:\\dir\\a\0X:\\dir\\bbb\0";
        o.nMaxFile=2;
        memset(b,0xff,sizeof b);
        assert(!kp_copy(&o,ansi,shortbuf,1,L""));
        assert(error==FNERR_BUFFERTOOSMALL && b[0]==14 && b[1]==0xffff);
    }
    pump_and_events();
    puts("A/W：盘根、同目录三项、双零、跨盘拒绝、短缓冲 0x3003 长度 14、UTF-16 偏移通过");
}
