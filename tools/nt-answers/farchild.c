/* SPDX-License-Identifier: MIT */
/* 微软「Window Features」「SetParent」「AttachThreadInput」「WM_PARENTNOTIFY」。
 * 桌面 1024×768，运行时不要碰键鼠。A、B 是两扇父窗口，S 是 A 的本地孩子，C 在另一进程。
 * 用继承的映射对步，不用窗口消息发令，免得把本来在等的窗口叫醒。-lgdi32 -luser32 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { READY = 1, CREATE, TOP, HANG, CHANGE, DROP, SNAP, FOCUS, DETACH, ATTACH,
       GREEN, OVER, STUCK, DPI, DESTROY, END };
struct book {
    volatile LONG command, done;
    HWND a,b,s,c;
    volatile LONG used[2];
    char log[2][32768], answer[1024];
};
static struct book *p;
static int side;
static int neighbors;
static LONG read_to[2];
static const char *name(HWND w) {
    if (!w) return "-";
    if (w == p->a) return "A";
    if (w == p->b) return "B";
    if (w == p->s) return "S";
    if (w == p->c) return "C";
    return w == GetDesktopWindow() ? "desktop" : "?";
}
static void note(HWND w, const char *msg) {
    char *buf = p->log[side];
    /* 每边只有一个写手。先写再公布长度，读的一方不清别人的缓冲。 */
    size_t n = p->used[side];
    if (n + 96 >= sizeof(p->log[side])) return;
    int count=snprintf(buf+n,96,"%s.%s ",name(w),msg);
    if (count>0 && count<96) InterlockedExchange(&p->used[side],(LONG)n+count);
}
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b) {
    if (m == WM_NCCREATE) *(HWND *)((CREATESTRUCTA *)b)->lpCreateParams = w;
    switch (m) {
#define M(x) case WM_##x: note(w,#x); break
    M(NCCREATE); M(CREATE); M(DESTROY); M(NCDESTROY); M(CLOSE); M(MOVE);
    M(WINDOWPOSCHANGING); M(WINDOWPOSCHANGED); M(PAINT); M(ERASEBKGND);
    M(SETFOCUS); M(KILLFOCUS); M(LBUTTONDOWN); M(LBUTTONUP); M(MOUSEACTIVATE);
    M(DPICHANGED); M(DPICHANGED_BEFOREPARENT); M(DPICHANGED_AFTERPARENT);
    case WM_SHOWWINDOW: note(w,a?"show":"hide"); break;
    case WM_SIZE: note(w,a==SIZE_MINIMIZED?"min":"size"); break;
    case WM_PARENTNOTIFY:
        note(w,LOWORD(a)==WM_CREATE?"notify-create":LOWORD(a)==WM_DESTROY?"notify-destroy":
               LOWORD(a)==WM_LBUTTONDOWN?"notify-click":"notify-other");
        break;
    }
    return DefWindowProcA(w,m,a,b);
}
static void pump(unsigned ms) {
    DWORD start = GetTickCount();
    do {
        MSG m;
        while (PeekMessageA(&m,NULL,0,0,PM_REMOVE)) DispatchMessageA(&m);
        Sleep(2);
    } while (GetTickCount()-start < ms);
}
static HWND make(HWND *out, HWND parent, int x, int y, int w, int h) {
    return CreateWindowA("FarChild","",WS_VISIBLE | (parent ? WS_CHILD|WS_CLIPSIBLINGS : WS_POPUP|WS_CLIPCHILDREN),
                         x,y,w,h,parent,NULL,GetModuleHandleA(NULL),out);
}
static void paint(HWND w, COLORREF color) {
    if (!w) return;
    HDC dc = GetDC(w);
    RECT r;
    GetClientRect(w,&r);
    HBRUSH brush = CreateSolidBrush(color);
    FillRect(dc,&r,brush);
    DeleteObject(brush);
    ReleaseDC(w,dc);
    GdiFlush();
}
static BOOL CALLBACK visit(HWND w, LPARAM arg) {
    char *s = (char *)arg;
    if (strlen(s)<60) strcat(s,name(w));
    return TRUE;
}
static void snapshot(char *out) {
    HWND c=p->c;
    RECT r={0};
    char list[64]="";
    POINT pt={30,30};
    ClientToScreen(p->a,&pt);
    EnumChildWindows(p->a,visit,(LPARAM)list);
    GetWindowRect(c,&r);
    snprintf(out,1024,"live=%d visible=%d parent=%s ancestor=%s root=%s A.child=%d B.child=%d A.enum=%s A.first=%s prev=%s next=%s hit=%s rect=%ld,%ld,%ld,%ld",
             IsWindow(c),IsWindowVisible(c),name(GetParent(c)),name(GetAncestor(c,GA_PARENT)),
             name(GetAncestor(c,GA_ROOT)),IsChild(p->a,c),IsChild(p->b,c),list,
             name(GetWindow(p->a,GW_CHILD)),name(GetWindow(c,GW_HWNDPREV)),name(GetWindow(c,GW_HWNDNEXT)),
             name(WindowFromPoint(pt)),r.left,r.top,r.right,r.bottom);
}
static void input(char *out, int ok) {
    GUITHREADINFO a={.cbSize=sizeof(a)}, c={.cbSize=sizeof(c)};
    BOOL aa=GetGUIThreadInfo(GetWindowThreadProcessId(p->a,NULL),&a);
    BOOL cc=GetGUIThreadInfo(GetWindowThreadProcessId(p->c,NULL),&c);
    snprintf(out,1024,"ok=%d focus=%s A=%d,%s,%s C=%d,%s,%s",ok,name(GetFocus()),
             aa,name(a.hwndFocus),name(a.hwndActive),cc,name(c.hwndFocus),name(c.hwndActive));
}
static void awareness(char *out) {
    snprintf(out,1024,"thread=%d A=%d/%u C=%d/%u",
        GetAwarenessFromDpiAwarenessContext(GetThreadDpiAwarenessContext()),
        GetAwarenessFromDpiAwarenessContext(GetWindowDpiAwarenessContext(p->a)),GetDpiForWindow(p->a),
        GetAwarenessFromDpiAwarenessContext(GetWindowDpiAwarenessContext(p->c)),GetDpiForWindow(p->c));
}
static void parents(void) {
    p->a=make(&p->a,NULL,60,60,300,220);
    p->b=make(&p->b,NULL,480,60,300,220);
    p->s=make(&p->s,p->a,100,60,120,100);
}
static int worker(int reverse) {
    if (reverse) parents();
    InterlockedExchange(&p->done,READY);
    DWORD start=GetTickCount();
    while (GetTickCount()-start<60000) {
        pump(2);
        LONG cmd=InterlockedExchange(&p->command,0);
        if (!cmd) continue;
        char *s=p->answer;
        *s=0;
        HWND c=p->c;
        SetLastError(0);
        switch (cmd) {
        case CREATE: case TOP:
            p->c=make(&p->c,cmd==TOP?NULL:p->a,20,20,160,100);
            snprintf(s,1024,"created=%d error=%lu",!!p->c,p->c?0UL:GetLastError());
            break;
        case HANG: case CHANGE: case DROP: {
            if (cmd==HANG || (cmd==CHANGE && !GetParent(c))) SetWindowLongA(c,GWL_STYLE,WS_CHILD|WS_VISIBLE|WS_CLIPSIBLINGS);
            SetLastError(0);
            HWND old=SetParent(c,cmd==DROP?NULL:cmd==CHANGE?p->b:p->a);
            DWORD err=GetLastError();
            if (cmd==DROP) SetWindowLongA(c,GWL_STYLE,WS_POPUP|WS_VISIBLE);
            snprintf(s,1024,"old=%s error=%lu parent=%s",name(old),old?0UL:err,name(GetParent(c)));
            break;
        }
        case SNAP: snapshot(s); break;
        case FOCUS: SetFocus(c); input(s,GetFocus()==c); break;
        case DETACH: case ATTACH:
            input(s,AttachThreadInput(GetCurrentThreadId(),GetWindowThreadProcessId(p->a,NULL),cmd==ATTACH));
            break;
        case GREEN: case OVER:
            if (cmd==OVER) SetWindowLongA(c,GWL_STYLE,GetWindowLongA(c,GWL_STYLE)&~WS_CLIPSIBLINGS);
            paint(c,RGB(0,255,0)); break;
        case STUCK: {
            BOOL ok=MoveWindow(c,25,25,160,100,TRUE);
            RECT r={0};
            GetWindowRect(c,&r);
            snprintf(s,1024,"move=%d at=%ld,%ld",ok,r.left,r.top);
            break;
        }
        case DPI: awareness(s); break;
        case DESTROY: snprintf(s,1024,"destroyed=%d",DestroyWindow(c)); break;
        case END: return 0;
        }
        InterlockedExchange(&p->done,cmd);
    }
    return 2;
}
static void logs(const char *tag) {
    pump(80);
    for (int i=0;i<2;i++) {
        LONG end=InterlockedCompareExchange(&p->used[i],0,0);
        int count=(int)(end-read_to[i]);
        printf("%s/%s %.*s\n",tag,i?"helper":"main",count?count:1,count?p->log[i]+read_to[i]:"-");
        read_to[i]=end;
    }
}
static HANDLE helper;
static void stop(void) {
    if (WaitForSingleObject(helper,0)==WAIT_TIMEOUT) TerminateProcess(helper,9);
    WaitForSingleObject(helper,3000);
    CloseHandle(helper);
}
static void ask(int cmd, const char *tag) {
    if (cmd!=READY) {
        InterlockedExchange(&p->done,0);
        InterlockedExchange(&p->command,cmd);
    }
    if (cmd==STUCK) {
        Sleep(600);
        printf("busy/before-pump completed=%d\n",p->done==cmd);
    }
    DWORD start=GetTickCount();
    while (InterlockedCompareExchange(&p->done,0,0)!=cmd) {
        if (GetTickCount()-start>8000 || WaitForSingleObject(helper,0)!=WAIT_TIMEOUT) {
            printf("%s no-answer\n",tag); stop(); exit(3);
        }
        pump(2);
    }
    if (*p->answer) printf("%s %s\n",tag,p->answer);
    logs(tag);
}
static void state(const char *tag) {
    char buf[1024];
    snapshot(buf);
    printf("%s/main-tree %s\n",tag,buf);
    char key[96];
    snprintf(key,sizeof(key),"%s/helper-tree",tag);
    ask(SNAP,key);
}
static void points(const char *tag) {
    pump(80);
    HDC dc=GetDC(NULL);
    printf("%s/pixels %06lx %06lx %06lx\n",tag,GetPixel(dc,90,90),GetPixel(dc,180,140),GetPixel(dc,260,140));
    ReleaseDC(NULL,dc);
}
/* 第 67、68 行的两个问号只说明邻居不是已命名的窗口。另问 GetWindow 的方向、
 * 邻居归哪一方、是否可见和置顶。不印窗口标题、句柄和进程号。 */
static void neighbor(UINT direction, const char *tag) {
    HWND w=GetWindow(p->c,direction);
    DWORD pid=0, main_pid=0, helper_pid=0;
    GetWindowThreadProcessId(p->a,&main_pid);
    GetWindowThreadProcessId(p->c,&helper_pid);
    if (w) GetWindowThreadProcessId(w,&pid);
    printf("neighbor/%s name=%s process=%s visible=%d topmost=%d shell=%d",tag,name(w),
           !pid?"-":pid==main_pid?"main":pid==helper_pid?"helper":"other",
           w && IsWindowVisible(w),w && (GetWindowLongW(w,GWL_EXSTYLE)&WS_EX_TOPMOST),w && w==GetShellWindow());
    /* 同一方向上先后遇到的已知窗口。遍历时桌面可能还在变。 */
    printf(" known=");
    for (int i=0;w && i<4096;i++,w=GetWindow(w,direction)) {
        if (w==p->a || w==p->b) printf("%s",name(w));
        if (w==p->c) break;
    }
    puts("");
}
static void scenario(int mode) {
    read_to[0]=read_to[1]=0;
    SECURITY_ATTRIBUTES sa={sizeof(sa),NULL,TRUE};
    HANDLE map=CreateFileMappingA(INVALID_HANDLE_VALUE,&sa,PAGE_READWRITE,0,sizeof(*p),NULL);
    p=MapViewOfFile(map,FILE_MAP_ALL_ACCESS,0,0,sizeof(*p));
    if (!p) exit(4);
    if (mode!=2) parents();
    char path[MAX_PATH], cmd[2*MAX_PATH];
    GetModuleFileNameA(NULL,path,MAX_PATH);
    snprintf(cmd,sizeof(cmd),"\"%s\" %llu %d",path,(unsigned long long)(ULONG_PTR)map,mode);
    STARTUPINFOA si={.cb=sizeof(si)};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(path,cmd,NULL,NULL,TRUE,0,NULL,NULL,&si,&pi)) exit(5);
    helper=pi.hProcess;
    CloseHandle(pi.hThread);
    ask(READY,"ready");
    if (!p->a || !p->b || !p->s) { stop(); exit(6); }
    if (mode==2) {
        p->c=make(&p->c,p->a,20,20,160,100);
        printf("reverse created=%d\n",!!p->c);
        logs("reverse");
        stop(); logs("kill-parent");
        printf("kill-parent live=%d C.live=%d parent=%s visible=%d\n",IsWindow(p->a),IsWindow(p->c),name(GetParent(p->c)),IsWindowVisible(p->c));
        if (IsWindow(p->c)) DestroyWindow(p->c);
    } else if (mode==3) {
        /* SetParent 可能改了进程感知，直接建孩子要换一个新进程问。 */
        ask(DPI,"dpi/before-create"); ask(CREATE,"dpi/create"); ask(DPI,"dpi/after-create");
        if (p->c) state("dpi/created");
        stop();
    } else if (mode==1) {
        ask(TOP,"dpi/top"); ask(DPI,"dpi/before");
        if (p->c) ask(HANG,"dpi/hang");
        ask(DPI,"dpi/after");
        stop(); logs("kill-child");
        printf("kill-child A.live=%d C.live=%d A.first=%s\n",IsWindow(p->a),IsWindow(p->c),name(GetWindow(p->a,GW_CHILD)));
    } else {
        ask(CREATE,"create"); state("created");
        if (p->c) {
            SetWindowPos(p->s,HWND_TOP,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE);
            paint(p->s,RGB(0,0,255)); ask(GREEN,"green"); paint(p->a,RGB(255,0,0)); points("clip");
            ask(OVER,"over"); points("no-siblings");
            SetWindowLongA(p->a,GWL_STYLE,GetWindowLongA(p->a,GWL_STYLE)&~WS_CLIPCHILDREN);
            paint(p->a,RGB(255,0,0)); points("no-children");
            SetForegroundWindow(p->a);
            POINT old;
            BOOL saved=GetCursorPos(&old);
            if (saved && SetCursorPos(90,90) && WindowFromPoint((POINT){90,90})==p->c) {
                INPUT click[2]={0};
                click[0].mi.dwFlags=MOUSEEVENTF_LEFTDOWN;
                click[1].mi.dwFlags=MOUSEEVENTF_LEFTUP;
                printf("click sent=%u\n",SendInput(2,click,sizeof(INPUT)));
            } else puts("click skipped");
            logs("click"); if (saved) SetCursorPos(old.x,old.y);
            char buf[1024]; input(buf,1); printf("click/input %s\n",buf);
            ask(FOCUS,"focus"); ask(DETACH,"detach-input"); ask(ATTACH,"attach-input"); ask(DETACH,"detach-again");
            ask(STUCK,"busy");
            MoveWindow(p->a,100,100,300,220,TRUE); state("move");
            MoveWindow(p->a,100,100,120,90,TRUE); state("resize");
            ShowWindow(p->a,SW_HIDE); state("hide");
            ShowWindow(p->a,SW_SHOW); logs("show");
            ShowWindow(p->a,SW_MINIMIZE); state("minimize");
            ShowWindow(p->a,SW_RESTORE); logs("restore");
            ask(CHANGE,"change"); state("changed"); ask(DROP,"drop"); state("dropped");
            if (neighbors) {
                neighbor(GW_HWNDPREV,"prev");
                neighbor(GW_HWNDNEXT,"next");
            }
            ask(HANG,"hang"); state("hung");
            ask(DESTROY,"destroy"); ask(CREATE,"recreate");
            SendMessageA(p->a,WM_CLOSE,0,0); state("close");
        }
        ask(TOP,"ordinary/top");
        if (p->c) ask(CHANGE,"ordinary/change");
        stop(); logs("ordinary/kill-child");
        printf("ordinary/kill-child B.live=%d C.live=%d B.first=%s\n",IsWindow(p->b),IsWindow(p->c),name(GetWindow(p->b,GW_CHILD)));
    }
    if (IsWindow(p->a)) DestroyWindow(p->a);
    if (IsWindow(p->b)) DestroyWindow(p->b);
    UnmapViewOfFile(p); CloseHandle(map);
}
int main(int argc, char **argv) {
    setbuf(stdout,NULL);
    neighbors=argc==2 && !strcmp(argv[1],"--neighbors");
    side=argc==3;
    int mode=side?atoi(argv[2]):0;
    if (mode!=1 && mode!=3) SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    WNDCLASSA wc={.lpfnWndProc=proc,.hInstance=GetModuleHandleA(NULL),.lpszClassName="FarChild"};
    if (!RegisterClassA(&wc)) return 1;
    if (side) {
        p=MapViewOfFile((HANDLE)(ULONG_PTR)strtoull(argv[1],NULL,10),FILE_MAP_ALL_ACCESS,0,0,sizeof(*p));
        return p?worker(mode==2):2;
    }
    for (int i=0;i<4;i++) scenario(i);
    return 0;
}
