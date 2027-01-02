/* SPDX-License-Identifier: MIT */
/* 把画布交给控件画：WM_ERASEBKGND、WM_PAINT、WM_PRINTCLIENT、WM_PRINT 各带一张自己的画布，哪些格子被盖到 */
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define N(a) (sizeof(a)/sizeof((a)[0]))
enum { W=120, H=60 };
static const DWORD MARK=0x00123456;
static DWORD *bits; static HDC mem; static int asks; static char heard[200];
static LRESULT CALLBACK parent(HWND w,UINT m,WPARAM p,LPARAM l)
{
    if(asks){ const char *s=m==WM_ERASEBKGND?"erase ":m==WM_PRINTCLIENT?"print ":m==WM_CTLCOLORBTN||m==WM_CTLCOLORSTATIC||m==WM_CTLCOLOREDIT||m==WM_CTLCOLORLISTBOX?"color ":m==WM_NOTIFY&&((NMHDR*)l)->code==NM_CUSTOMDRAW?"custom ":""; if(strlen(heard)<180) strcat(heard,s); }
    return DefWindowProcW(w,m,p,l);
}
static void fresh(void){ int i; GdiFlush(); for(i=0;i<W*H;i++) bits[i]=MARK; }
static int left(int x0,int y0,int x1,int y1){ int x,y,n=0; GdiFlush(); for(y=y0;y<y1;y++) for(x=x0;x<x1;x++) n+=(bits[y*W+x]&0xffffff)==MARK; return n; }
/* 九宫格：. 一点没碰，# 全盖了，+ 盖了一部分 */
static void show(int w,int h){ int x,y; printf("["); for(y=0;y<3;y++){ for(x=0;x<4;x++){ int a=w*x/4,b=w*(x+1)/4,c=h*y/3,d=h*(y+1)/3,all=(b-a)*(d-c),n=left(a,c,b,d); printf("%c",n==all?'.':n?'+':'#'); } if(y<2) printf(" "); } printf("]"); }
static void row(const char *name,HWND w,int cw,int ch)
{
    static const struct { const char *name; UINT msg; LPARAM l; } m[]={{"erase",WM_ERASEBKGND,0},{"paint",WM_PAINT,0},{"client",WM_PRINTCLIENT,PRF_CLIENT},{"client+erase",WM_PRINTCLIENT,PRF_CLIENT|PRF_ERASEBKGND},{"print",WM_PRINT,PRF_CLIENT},{"print+erase",WM_PRINT,PRF_CLIENT|PRF_ERASEBKGND}}; int i,k;
    for(k=0;k<2;k++)
    {
        printf("%s%s",name,k?" cut":"");
        for(i=0;i<(int)N(m);i++)
        {
            LRESULT r; HRGN g=0; int s=SaveDC(mem); MSG q; while(PeekMessageW(&q,0,0,0,PM_REMOVE)) DispatchMessageW(&q); fresh(); if(k){ g=CreateRectRgn(0,0,cw/2,ch); SelectClipRgn(mem,g); }
            heard[0]=0; asks=1; r=SendMessageW(w,m[i].msg,(WPARAM)mem,m[i].l); asks=0; printf(" | %s %s",m[i].name,i==0?(r?"1":"0"):""); show(cw,ch); if(heard[0]) printf(" %.40s",heard); RestoreDC(mem,s); if(g) DeleteObject(g);
        }
        printf("\n");
    }
}
static HWND make(const WCHAR *cls,DWORD st,HWND p,int w,int h){ HWND c=CreateWindowExW(0,cls,L"Kea",WS_CHILD|WS_VISIBLE|st,0,0,w,h,p,(HMENU)7,GetModuleHandleW(0),0); SetWindowPos(c,0,0,0,w,h,SWP_NOZORDER); UpdateWindow(c); return c; }
static void act(void){ static const char m[]="<?xml version='1.0' encoding='UTF-8' standalone='yes'?><assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'><dependency><dependentAssembly><assemblyIdentity type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'/></dependentAssembly></dependency></assembly>"; WCHAR d[MAX_PATH],f[MAX_PATH]; HANDLE h; DWORD n; ACTCTXW a={sizeof a}; ULONG_PTR c; GetTempPathW(MAX_PATH,d); GetTempFileNameW(d,L"kea",0,f); h=CreateFileW(f,GENERIC_WRITE,0,0,CREATE_ALWAYS,0,0); WriteFile(h,m,sizeof m-1,&n,0); CloseHandle(h); a.lpSource=f; h=CreateActCtxW(&a); if(h!=INVALID_HANDLE_VALUE) ActivateActCtx(h,&c); DeleteFileW(f); }
int main(int c,char **v)
{
    WNDCLASSW k={0}; HWND p; BITMAPINFO b={{sizeof(BITMAPINFOHEADER)}}; HBITMAP bm; INITCOMMONCONTROLSEX ic={sizeof ic,0x7fff}; const char *s=c>1?v[1]:"new"; BOOL (WINAPI *init)(INITCOMMONCONTROLSEX*); int i;
    setvbuf(stdout,0,_IONBF,0); if(strcmp(s,"old")) act(); init=(void*)GetProcAddress(LoadLibraryW(L"comctl32.dll"),"InitCommonControlsEx"); init(&ic);
    k.lpfnWndProc=parent; k.hInstance=GetModuleHandleW(0); k.lpszClassName=L"KeaParent"; k.hbrBackground=(HBRUSH)(COLOR_BTNFACE+1); RegisterClassW(&k); p=CreateWindowExW(0,L"KeaParent",0,WS_POPUP|WS_VISIBLE|WS_CLIPCHILDREN,50,50,300,200,0,0,k.hInstance,0); UpdateWindow(p);
    b.bmiHeader.biWidth=W; b.bmiHeader.biHeight=-H; b.bmiHeader.biPlanes=1; b.bmiHeader.biBitCount=32; mem=CreateCompatibleDC(0); bm=CreateDIBSection(0,&b,0,(void**)&bits,0,0); SelectObject(mem,bm);
    for(i=0;i<8;i++)
    {   /* 列表：平常、双缓冲、没有底色、没有东西 */
        static const DWORD ex[]={0,LVS_EX_DOUBLEBUFFER}; HWND w=make(WC_LISTVIEWW,(i&1?LVS_LIST:LVS_REPORT|LVS_NOCOLUMNHEADER),p,W,H); char n[60]; int e=i>>1&1,empty=i>>2&1,q; LVCOLUMNW cl={LVCF_WIDTH,0,40}; LVITEMW it={LVIF_TEXT}; SendMessageW(w,LVM_SETEXTENDEDLISTVIEWSTYLE,0,ex[e]); SendMessageW(w,LVM_INSERTCOLUMNW,0,(LPARAM)&cl); it.pszText=(WCHAR*)L"ab"; if(!empty) for(q=0;q<2;q++) SendMessageW(w,LVM_INSERTITEMW,0,(LPARAM)&it); UpdateWindow(w); snprintf(n,sizeof n,"list%s%s%s",i&1?" small":" report",e?" double":"",empty?" empty":""); row(n,w,W,H); DestroyWindow(w);
    }
    for(i=0;i<2;i++){ HWND w=make(WC_LISTVIEWW,LVS_REPORT|LVS_NOCOLUMNHEADER,p,W,H); SendMessageW(w,LVM_SETEXTENDEDLISTVIEWSTYLE,0,i?LVS_EX_DOUBLEBUFFER:0); SendMessageW(w,LVM_SETBKCOLOR,0,CLR_NONE); UpdateWindow(w); row(i?"list none double":"list none",w,W,H); DestroyWindow(w); }
    for(i=0;i<2;i++){ HWND w=make(WC_TREEVIEWW,TVS_HASLINES,p,W,H); TVINSERTSTRUCTW t; memset(&t,0,sizeof t); t.hInsertAfter=TVI_LAST; t.item.mask=TVIF_TEXT; t.item.pszText=(WCHAR*)L"ab"; SendMessageW(w,TVM_INSERTITEMW,0,(LPARAM)&t); SendMessageW(w,TV_FIRST+44,4,i?4:0); UpdateWindow(w); row(i?"tree double":"tree",w,W,H); DestroyWindow(w); }
    {
        static const struct { const char *name; const WCHAR *cls; DWORD st; int h; } t[]={{"header",WC_HEADERW,0,20},{"toolbar",TOOLBARCLASSNAMEW,CCS_NORESIZE|CCS_NOPARENTALIGN,30},{"toolbar flat",TOOLBARCLASSNAMEW,CCS_NORESIZE|CCS_NOPARENTALIGN|TBSTYLE_FLAT|TBSTYLE_TRANSPARENT,30},{"status",STATUSCLASSNAMEW,CCS_NORESIZE|CCS_NOPARENTALIGN,20},{"tab",WC_TABCONTROLW,0,60},{"progress",PROGRESS_CLASSW,0,20},{"trackbar",TRACKBAR_CLASSW,0,30},{"updown",UPDOWN_CLASSW,0,20},{"rebar",REBARCLASSNAMEW,CCS_NORESIZE|CCS_NOPARENTALIGN,30},{"button",L"Button",BS_PUSHBUTTON,24},{"check",L"Button",BS_AUTOCHECKBOX,24},{"group",L"Button",BS_GROUPBOX,40},{"edit",L"Edit",0,24},{"memo",L"Edit",ES_MULTILINE,40},{"static",L"Static",0,24},{"rect",L"Static",SS_GRAYRECT,24},{"listbox",L"ListBox",LBS_NOINTEGRALHEIGHT,40},{"combo",L"ComboBox",CBS_DROPDOWNLIST,24},{"combo edit",L"ComboBox",CBS_DROPDOWN,24},{"scroll",L"ScrollBar",SBS_HORZ,20},{"link",L"SysLink",0,24},{"pager",WC_PAGESCROLLERW,0,30},{"month",MONTHCAL_CLASSW,0,60},{"date",DATETIMEPICK_CLASSW,0,24},{"ip",WC_IPADDRESSW,0,24}};
        for(i=0;i<(int)N(t);i++){ HWND w=make(t[i].cls,t[i].st,p,W,t[i].h); RECT r; if(!w){ printf("%s no window\n",t[i].name); continue; } if(!strcmp(t[i].name,"header")){ HDITEMW h; memset(&h,0,sizeof h); h.mask=HDI_TEXT|HDI_WIDTH; h.cxy=40; h.pszText=(WCHAR*)L"ab"; SendMessageW(w,HDM_INSERTITEMW,0,(LPARAM)&h); } if(!strcmp(t[i].name,"tab")){ TCITEMW h; memset(&h,0,sizeof h); h.mask=TCIF_TEXT; h.pszText=(WCHAR*)L"ab"; SendMessageW(w,TCM_INSERTITEMW,0,(LPARAM)&h); } if(!strcmp(t[i].name,"listbox")) SendMessageW(w,LB_ADDSTRING,0,(LPARAM)L"ab"); UpdateWindow(w); GetClientRect(w,&r); row(t[i].name,w,min(r.right,W),min(r.bottom,H)); DestroyWindow(w); }
    }
    printf("done\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(),0); return 0;
}
