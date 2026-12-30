/* SPDX-License-Identifier: MIT */
/* 微软「WM_GETICON」「WNDCLASSEXW」「SetCaretPos」「GetSystemMetricsForDpi」
 * 「TTM_SETDELAYTIME」「TTM_TRACKPOSITION」。问默认过程、类和跟踪气泡各自怎么选。
 * 不改系统闪烁间隔，不挪鼠标。--ani、--blink 另在自己的窗口上试动画、闪烁。 */
#define UNICODE
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <commctrl.h>
#include <stdio.h>
#include <string.h>

static int width(HICON h)
{
    ICONINFO info;
    BITMAP bm = {0};
    if (!h || !GetIconInfo(h, &info)) return 0;
    GetObject(info.hbmMask, sizeof bm, &bm);
    DeleteObject(info.hbmMask);
    if (info.hbmColor) DeleteObject(info.hbmColor);
    return bm.bmWidth;
}

/* 「CURSORINFO」「LoadImageW」及 Window/cursor_sys_*。再问跨感知的共享和热点。 */
static void pointers(void)
{
    const int ids[]={32512,32513,32514,32515,32516,32642,32643,32644,32645,32646,32648,32649,32650,32651,32671,32672};
    CURSORINFO ci={.cbSize=sizeof ci};
    printf("Cursor/info\tsize=%u ok=%d",(unsigned)sizeof ci,GetCursorInfo(&ci));
    ci.cbSize=sizeof ci+4;
    SetLastError(0xdead);
    BOOL ok=GetCursorInfo(&ci);
    printf(" large=%d/%lu\n",ok,GetLastError());
    for (unsigned i=0;i<sizeof ids/sizeof ids[0];i++) {
        LPCWSTR name=MAKEINTRESOURCE(ids[i]);
        HCURSOR c=LoadCursor(NULL,name);
        ICONINFO info={0};
        if (!GetIconInfo(c,&info)) {printf("Cursor/%d\tmissing\n",ids[i]);continue;}
        DPI_AWARENESS_CONTEXT was=SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
        HCURSOR other=LoadCursor(NULL,name);
        SetThreadDpiAwarenessContext(was);
        printf("Cursor/%d\t%d hot=%lu,%lu color=%d other=%d same=%d\n",ids[i],width(c),
            info.xHotspot,info.yHotspot,!!info.hbmColor,width(other),other==c);
        DeleteObject(info.hbmMask);
        if (info.hbmColor) DeleteObject(info.hbmColor);
    }
}

static void icons(HWND w, const char *key)
{
    HICON big = (HICON)SendMessage(w, WM_GETICON, ICON_BIG, 0);
    HICON sm = (HICON)SendMessage(w, WM_GETICON, ICON_SMALL, 0);
    HICON alt = (HICON)SendMessage(w, WM_GETICON, ICON_SMALL2, 0);
    HICON cb = (HICON)GetClassLongPtr(w,GCLP_HICON);
    HICON cs = (HICON)GetClassLongPtr(w,GCLP_HICONSM);
    WNDCLASSEX wc = {.cbSize=sizeof wc};
    GetClassInfoEx(GetModuleHandle(NULL), L"CursorEdges", &wc);
    printf("Icons/%s\tclass=%d,%d same=%d info=%d win=%d,%d,%d alt=%s stable=%d\n",
        key,width(cb),width(cs),cs && cs==cb,width(wc.hIconSm),width(big),width(sm),width(alt),
        !alt?"none":alt==big?"big":alt==sm?"small":alt==cs?"class":alt==cb?"classbig":"other",
        alt==(HICON)SendMessage(w,WM_GETICON,ICON_SMALL2,0));
}

static void delays(HWND t, const char *key)
{
    printf("Tip/%s\t%ld %ld %ld\n",key,(long)SendMessage(t,TTM_GETDELAYTIME,TTDT_INITIAL,0),
        (long)SendMessage(t,TTM_GETDELAYTIME,TTDT_RESHOW,0),(long)SendMessage(t,TTM_GETDELAYTIME,TTDT_AUTOPOP,0));
}

static BOOL CALLBACK screen(HMONITOR m,HDC dc,LPRECT bounds,LPARAM data)
{
    HWND t=(HWND)data;
    MONITORINFO mi={.cbSize=sizeof mi};
    RECT r={0};
    (void)dc;
    (void)bounds;
    if (!GetMonitorInfo(m,&mi)) return TRUE;
    for (int i=0;i<2;i++) {
        int x=i?mi.rcWork.right-5:mi.rcWork.left+44, y=i?mi.rcWork.bottom-5:mi.rcWork.top+50;
        SendMessage(t,TTM_TRACKPOSITION,0,MAKELPARAM(x,y));
        GetWindowRect(t,&r);
        printf("Tip/screen\t%ld,%ld %d,%d -> %ld,%ld,%ld,%ld same=%d\n",mi.rcWork.left,mi.rcWork.top,
            x,y,r.left,r.top,r.right,r.bottom,MonitorFromWindow(t,MONITOR_DEFAULTTONULL)==m);
    }
    return TRUE;
}

static void tip(HWND w, DWORD style)
{
    HWND t=CreateWindowEx(0,TOOLTIPS_CLASS,NULL,WS_POPUP|TTS_ALWAYSTIP|style,0,0,0,0,w,NULL,NULL,NULL);
    TOOLINFO tool={.cbSize=sizeof tool,.uFlags=TTF_TRACK|TTF_ABSOLUTE,.hwnd=w,.uId=1,.lpszText=L"Tip test"};
    if (!t || !SendMessage(t,TTM_ADDTOOL,0,(LPARAM)&tool)) {puts("Tip/error");return;}
    if (!style) {
        printf("Tip/double\t%u\n",GetDoubleClickTime());
        delays(t,"default");
        SendMessage(t,TTM_SETDELAYTIME,TTDT_AUTOMATIC,250);
        delays(t,"250");
        for (int i=1;i<=3;i++) SendMessage(t,TTM_SETDELAYTIME,i,100+i);
        delays(t,"own");
        for (int i=1;i<=3;i++) SendMessage(t,TTM_SETDELAYTIME,i,-1);
        delays(t,"reset");
        SendMessage(t,TTM_SETDELAYTIME,TTDT_AUTOMATIC,MAKELPARAM(-1,0));
        delays(t,"low");
    }
    printf("Tip/balloon\t%d\n",!!style);
    SendMessage(t,TTM_TRACKPOSITION,0,MAKELPARAM(70,70));
    SendMessage(t,TTM_TRACKACTIVATE,TRUE,(LPARAM)&tool);
    EnumDisplayMonitors(NULL,NULL,screen,(LPARAM)t);
    SendMessage(t,TTM_TRACKACTIVATE,FALSE,(LPARAM)&tool);
    DestroyWindow(t);
}

/* 「GetGuiResources」只数本进程。没有实现时给错误码，不能把两次零当作没漏。 */
static void gdi_count(void)
{
    SetLastError(0);
    DWORD count=GetGuiResources(GetCurrentProcess(),GR_GDIOBJECTS);
    DWORD error=GetLastError();
    if (!count && error) printf(" ?/%lu",error);
    else printf(" %lu",count);
}

/* 「CreateIconFromResourceEx」「DrawIconEx」：自己填两张 8×8 的 CUR，步序红、蓝、红，
 * 首尾虽是同一张，停留分别为 6 和 18 个 1/60 秒。--skip 只用第二张。 */
static void ani(HWND w, int live, int skip)
{
    BYTE bytes[1024]={0};
    unsigned n=0;
#define PUT(v) do { DWORD a=(v); memcpy(bytes+n,&a,4); n+=4; } while(0)
#define ID(s) do { memcpy(bytes+n,s,4); n+=4; } while(0)
    ID("RIFF"); PUT(0); ID("ACON"); ID("anih"); PUT(36);
    PUT(36); PUT(2); PUT(3); PUT(8); PUT(8); PUT(32); PUT(1); PUT(6); PUT(3);
    ID("rate"); PUT(12); PUT(6); PUT(12); PUT(18);
    ID("seq "); PUT(12); PUT(skip); PUT(1); PUT(skip);
    ID("LIST"); PUT(4+2*(8+350)); ID("fram");
    for (int i=0;i<2;i++) {
        ID("icon"); PUT(350);
        BYTE cur[22]={0,0,2,0,1,0,8,8,0,0,1,0,1,0,72,1,0,0,22};
        memcpy(bytes+n,cur,sizeof cur); n+=sizeof cur;
        PUT(40); PUT(8); PUT(16); PUT(0x200001);
        n+=24;
        for (int j=0;j<64;j++) PUT(i?0xff0000ff:0xffff0000);
        n+=32;
    }
    DWORD len=n-8;
    memcpy(bytes+4,&len,4);
    HCURSOR c=CreateIconFromResourceEx(bytes,n,FALSE,0x30000,8,8,0);
    HDC dc=CreateCompatibleDC(NULL);
    HBITMAP bm=CreateBitmap(8,8,1,32,NULL);
    HGDIOBJ old=SelectObject(dc,bm);
    printf("Ani/draw\t%d",!!c);
    for (int i=0;i<3;i++) {
        BOOL ok=DrawIconEx(dc,0,0,c,8,8,i,NULL,DI_NORMAL);
        printf(" %d/%06lx",ok,GetPixel(dc,2,2));
    }
    puts("");
    SelectObject(dc,old);DeleteObject(bm);DeleteDC(dc);
    if (c && live) {
        ShowWindow(w,SW_SHOW);
        HCURSOR saved=SetCursor(c);
        DWORD start=GetTickCount();
        while (GetTickCount()-start<6000) {
            MSG msg;
            while (PeekMessage(&msg,NULL,0,0,PM_REMOVE)) DispatchMessage(&msg);
            Sleep(10);
        }
        SetCursor(saved);
    }
    if (c) DestroyCursor(c);
    if (skip) {
        /* 「DestroyCursor」：前面已跑过一次。看两批创建、销毁前后的计数。 */
        printf("Ani/gdi");
        gdi_count();
        for (int batch=0;batch<2;batch++) {
            int done=0;
            for (int i=0;i<32;i++) {
                c=CreateIconFromResourceEx(bytes,n,FALSE,0x30000,8,8,0);
                if (!c || !DestroyCursor(c)) break;
                done++;
            }
            printf(" done=%d",done);
            gdi_count();
        }
        puts("");
    }
}

/* 「CreateCaret」「GetCaretBlinkTime」和 Window/mo_caret_paint。只看自己的客户区。
 * 一次在原位闪，挪动后再等一轮。输出是像素变化的相对毫秒，不能拿绝对数值作及格线。 */
static void blink(HWND w)
{
    ShowWindow(w,SW_SHOW);
    UpdateWindow(w);
    HDC dc=GetDC(w);
    RECT r={0,0,80,80};
    FillRect(dc,&r,GetStockObject(WHITE_BRUSH));
    UINT ms=GetCaretBlinkTime();
    if (ms && ms<=2000 && CreateCaret(w,NULL,2,14)) {
        SetCaretPos(10,12);
        ShowCaret(w);
        DWORD start=GetTickCount();
        COLORREF last=CLR_INVALID;
        int x=10;
        printf("Caret/blink\t%u",ms);
        while (GetTickCount()-start<3*ms) {
            MSG msg;
            while (PeekMessage(&msg,NULL,0,0,PM_REMOVE)) DispatchMessage(&msg);
            DWORD dt=GetTickCount()-start;
            if (x==10 && dt>=ms+ms/2) {
                SetCaretPos(30,12);
                printf(" moved=%lu/%06lx",dt,GetPixel(dc,10,12));
                x=30;
                last=CLR_INVALID;
            }
            COLORREF sample=GetPixel(dc,x,12);
            if (last!=sample) printf(" %lu/%06lx",dt,sample);
            last=sample;
            Sleep(10);
        }
        HideCaret(w);
        printf(" hidden=%06lx\n",GetPixel(dc,30,12));
        DestroyCaret();
    }
    ReleaseDC(w,dc);
}

int main(int argc, char **argv)
{
    if (argc>1 && !strcmp(argv[1],"--skip")) {
        ani(NULL,0,1);
        return 0;
    }
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    InitCommonControls();
    HINSTANCE mod=GetModuleHandle(NULL);
    HICON large=LoadIcon(NULL,IDI_APPLICATION), small=LoadImage(NULL,IDI_ERROR,IMAGE_ICON,16,16,LR_SHARED);
    WNDCLASSEX wc={.cbSize=sizeof wc,.lpfnWndProc=DefWindowProc,.hInstance=mod,.hIcon=large,.lpszClassName=L"CursorEdges"};
    if (!RegisterClassEx(&wc)) return 1;
    HWND w=CreateWindow(wc.lpszClassName,L"Cursor",WS_OVERLAPPEDWINDOW,100,100,420,300,0,0,mod,0);
    if (!w) return 2;
    printf("Cursor/size\tdpi=%u metrics=%d,%d arrow=%d\n",GetDpiForWindow(w),GetSystemMetrics(SM_CXCURSOR),
        GetSystemMetrics(SM_CYCURSOR),width(LoadCursor(NULL,IDC_ARROW)));
    pointers();
    icons(w,"class");
    HICON previous=(HICON)SetClassLongPtr(w,GCLP_HICONSM,(LONG_PTR)small);
    printf("Icons/old\tzero=%d big=%d\n",!previous,previous==large);
    icons(w,"both");
    SendMessage(w,WM_SETICON,ICON_BIG,(LPARAM)LoadIcon(NULL,IDI_INFORMATION));
    icons(w,"big");
    SendMessage(w,WM_SETICON,ICON_SMALL,(LPARAM)small);
    icons(w,"small");
    SendMessage(w,WM_SETICON,ICON_SMALL,0);
    icons(w,"clearwin");
    SetClassLongPtr(w,GCLP_HICONSM,0);
    icons(w,"clear");
    SendMessage(w,WM_SETICON,ICON_BIG,0);
    icons(w,"end");
    SetClassLongPtr(w,GCLP_HICON,0);
    icons(w,"empty");
    SetClassLongPtr(w,GCLP_HICON,(LONG_PTR)large);
    icons(w,"replace");
    HICON copy=CopyIcon(large);
    SetClassLongPtr(w,GCLP_HICON,(LONG_PTR)copy);
    icons(w,"copy");
    SetClassLongPtr(w,GCLP_HICON,(LONG_PTR)large);
    if (copy) DestroyIcon(copy);
    POINT p={0},q={0};
    BOOL made=CreateCaret(w,NULL,2,11);
    DPI_AWARENESS_CONTEXT saved=SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
    BOOL moved=SetCaretPos(17,23);
    GetCaretPos(&p);
    SetThreadDpiAwarenessContext(saved);
    GetCaretPos(&q);
    printf("Caret/pos\t%d %d %ld,%ld %ld,%ld blink=%u\n",made,moved,p.x,p.y,q.x,q.y,GetCaretBlinkTime());
    DestroyCaret();
    tip(w,0);tip(w,TTS_BALLOON);
    ani(w,argc>1 && !strcmp(argv[1],"--ani"),0);
    if (argc>1 && !strcmp(argv[1],"--blink")) blink(w);
    DestroyWindow(w);
    UnregisterClass(wc.lpszClassName,mod);
    return 0;
}
