/* SPDX-License-Identifier: MIT
 * 文档「Mixed-Mode DPI Scaling and DPI-aware APIs」「SetThreadDpiAwarenessContext」
 * 「GetDpiForWindow」「DPI_HOSTING_BEHAVIOR」。不带清单，-luser32 -lgdi32 -limm32 -lcomctl32。
 * 每个线程运行一遍同一组检查。共用鼠标，依次运行。参数 2 强制核对两倍，1 核对一倍。
 * 会移动光标，最后恢复。出错打印检查项，退出码非零。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <imm.h>
#include <commctrl.h>
#include <stdio.h>
#include <stdlib.h>

static int scale, kind, failed, checks;
static HWND watched;
static struct {
    WINDOWPOS changing, changed;
    RECT nc, paint, sizing;
    LPARAM size, move, mouse;
    int paints, changes, moved, minmax;
} seen;

#define CHECK(test) do { checks++; if (!(test)) { failed++; printf("Mixed/%d_fail%d\t%s\n",kind,__LINE__,#test); } } while (0)
static int box(RECT r, int x, int y, int w, int h)
{
    return r.left == x && r.top == y && r.right == x+w && r.bottom == y+h;
}
static int position(WINDOWPOS p, int x, int y, int w, int h)
{
    return p.x == x && p.y == y && p.cx == w && p.cy == h;
}
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_APP) return GetDpiForSystem();
    if (w == watched) {
        switch (m) {
        case WM_WINDOWPOSCHANGING: seen.changing = *(WINDOWPOS *)b; break;
        case WM_WINDOWPOSCHANGED: seen.changed = *(WINDOWPOS *)b; break;
        case WM_NCCALCSIZE: seen.nc = *(RECT *)b; break;
        case WM_GETMINMAXINFO: seen.minmax++; break;
        case WM_SIZE: seen.size = b; break;
        case WM_MOVE: seen.move = b; break;
        case WM_MOUSEMOVE: seen.mouse = b; seen.moved++; break;
        /* 文档「WM_ENTERSIZEMOVE」「WM_SIZING」。在模态循环里挪动光标，
         * 不按鼠标键。用计时器兜底，不能把答题机器留在拖动里。 */
        case WM_ENTERSIZEMOVE:
            SetTimer(w,1,1000,NULL);
            SetCursorPos(161,151);
            PostMessageW(w,WM_LBUTTONUP,0,0);
            break;
        case WM_TIMER:
            if (a == 1) { KillTimer(w,1); ReleaseCapture(); }
            break;
        case WM_SIZING: seen.sizing = *(RECT *)b; break;
        case WM_EXITSIZEMOVE: KillTimer(w,1); break;
        case WM_DPICHANGED: seen.changes++; break;
        case WM_PAINT: {
            PAINTSTRUCT ps;
            BeginPaint(w, &ps);
            seen.paint = ps.rcPaint;
            seen.paints++;
            EndPaint(w, &ps);
            return 0;
        }
        }
    }
    return DefWindowProcW(w,m,a,b);
}
static HWND make(DWORD ex, DWORD style, HWND parent)
{
    HWND w = CreateWindowExW(ex,L"MixedDpi",L"",style,20,30,320,240,parent,0,GetModuleHandleW(NULL),NULL);
    CHECK(w != NULL);
    return w;
}
static void pump(DWORD ms)
{
    DWORD start = GetTickCount();
    MSG msg;
    do {
        if (PeekMessageW(&msg,0,0,0,PM_REMOVE)) DispatchMessageW(&msg);
        else Sleep(1);
    } while (GetTickCount()-start < ms);
}
/* 「GetWindowRect」「WINDOWPLACEMENT」「MapWindowPoints」「GetClipBox」。
 * 对同一扇窗口从两种上下文读，坐标随调用者，窗口 DPI 和窗口过程不变。 */
static void view(HWND w, int x, int y, int width, int height, UINT dpi)
{
    RECT r = {0}, c = {0}, clip = {0};
    WINDOWPLACEMENT p = {.length = sizeof(p)};
    POINT pt = {7,9};
    CHECK(GetWindowRect(w,&r) && box(r,x,y,width,height));
    CHECK(GetClientRect(w,&c) && box(c,0,0,width,height));
    CHECK(GetWindowPlacement(w,&p) && EqualRect(&p.rcNormalPosition,&r));
    CHECK(ClientToScreen(w,&pt) && pt.x == x+7 && pt.y == y+9);
    CHECK(ScreenToClient(w,&pt) && pt.x == 7 && pt.y == 9);
    MapWindowPoints(w,NULL,&pt,1);
    CHECK(pt.x == x+7 && pt.y == y+9);
    CHECK(GetDpiForWindow(w) == dpi && (UINT)SendMessageW(w,WM_APP,0,0) == dpi);
    HDC dc = GetDC(w);
    CHECK(GetDeviceCaps(dc,LOGPIXELSX) == (int)GetDpiForSystem());
    CHECK(GetClipBox(dc,&clip) && EqualRect(&clip,&c));
    ReleaseDC(w,dc);
    dc = GetWindowDC(w);
    CHECK(GetClipBox(dc,&clip) && EqualRect(&clip,&c));
    ReleaseDC(w,dc);
}
/* 「InvalidateRect」「GetUpdateRect」「RedrawWindow」「BeginPaint」「ScrollWindowEx」。
 * 奇数边不能经过一倍表。最后一行和最后一列必须能画、能拷出。 */
static void paint(HWND w)
{
    RECT r = {7,9,113,85}, got = {0};
    ValidateRect(w,NULL);
    CHECK(InvalidateRect(w,&r,FALSE) && GetUpdateRect(w,&got,FALSE) && EqualRect(&r,&got));
    CHECK(ValidateRect(w,&r) && !GetUpdateRect(w,NULL,FALSE));
    CHECK(RedrawWindow(w,&r,NULL,RDW_INVALIDATE | RDW_UPDATENOW));
    CHECK(EqualRect(&seen.paint,&r) && !GetUpdateRect(w,NULL,FALSE));
    CHECK(ScrollWindowEx(w,7,0,NULL,NULL,NULL,&got,SW_INVALIDATE) != ERROR);
    CHECK(box(got,0,0,7,501));
    ValidateRect(w,NULL);
    HRGN shape = CreateRectRgn(0,0,801,501), copy = CreateRectRgn(0,0,0,0);
    CHECK(SetWindowRgn(w,shape,TRUE));
    CHECK(GetWindowRgn(w,copy) && GetRgnBox(copy,&got) && box(got,0,0,801,501));
    DeleteObject(copy);
    CHECK(SetWindowRgn(w,NULL,TRUE));
    UpdateWindow(w);
    HDC dc = GetDC(w), mem = CreateCompatibleDC(dc);
    HBITMAP bmp = CreateCompatibleBitmap(dc,801,501);
    HGDIOBJ old = SelectObject(mem,bmp);
    COLORREF color = RGB(3,119,213);
    CHECK(SetPixel(dc,800,500,color) == color);
    CHECK(BitBlt(mem,0,0,801,501,dc,0,0,SRCCOPY) && GetPixel(mem,800,500) == color);
    /* 「PrintWindow」重画时 proc 只确认更新区，最后一格仍是原色。 */
    int printed = PrintWindow(w,mem,PW_CLIENTONLY);
    CHECK(printed);
    printf("Mixed/%d_print\tok=%d\n",kind,printed);
    HWND layer = make(WS_EX_LAYERED,WS_POPUP,NULL);
    SIZE size = {301,203};
    POINT from = {0,0}, to = {66,88};
    CHECK(UpdateLayeredWindow(layer,NULL,&to,&size,mem,&from,0,NULL,ULW_OPAQUE));
    CHECK(GetWindowRect(layer,&got) && box(got,66,88,301,203));
    DestroyWindow(layer);
    SelectObject(mem,old);
    DeleteObject(bmp);
    DeleteDC(mem);
    ReleaseDC(w,dc);
}
/* 「WindowFromPoint」「WM_MOUSEMOVE」「TrackMouseEvent」「SetCapture」「SetCaretPos」。 */
static void pointer(HWND w)
{
    POINT pt = {0};
    CHECK(SetCursorPos(143,137));
    pump(50);
    CHECK(GetCursorPos(&pt) && pt.x == 143 && pt.y == 137);
    CHECK(WindowFromPoint(pt) == w);
    CHECK(seen.moved && LOWORD(seen.mouse) == 42 && HIWORD(seen.mouse) == 54);
    TRACKMOUSEEVENT t = {sizeof(t),TME_LEAVE,w,0};
    CHECK(TrackMouseEvent(&t));
    SetCapture(w);
    CHECK(GetCapture() == w);
    CHECK(SetCursorPos(145,139));
    pump(50);
    CHECK(LOWORD(seen.mouse) == 44 && HIWORD(seen.mouse) == 56);
    CHECK(ReleaseCapture());
    CHECK(CreateCaret(w,NULL,1,16) && SetCaretPos(71,33));
    CHECK(GetCaretPos(&pt) && pt.x == 71 && pt.y == 33);
    DestroyCaret();
}
/* 「ImmSetCompositionWindow」「ImmSetCandidateWindow」是客户区坐标。
 * 「TTM_TRACKPOSITION」「TTF_ABSOLUTE」用屏幕坐标。没有输入法时单记有没有上下文。 */
static void floating(HWND w)
{
    HIMC im = ImmGetContext(w);
    if (im) {
        COMPOSITIONFORM comp = {.dwStyle=CFS_POINT,.ptCurrentPos={71,33}}, c = {0};
        CANDIDATEFORM cand = {.dwStyle=CFS_CANDIDATEPOS,.ptCurrentPos={71,49}}, d = {0};
        int ca = ImmSetCompositionWindow(im,&comp) && ImmGetCompositionWindow(im,&c);
        int cb = ImmSetCandidateWindow(im,&cand) && ImmGetCandidateWindow(im,0,&d);
        printf("Mixed/%d_ime\tcomposition=%d,%ld,%ld candidate=%d,%ld,%ld\n",
               kind,ca,c.ptCurrentPos.x,c.ptCurrentPos.y,cb,d.ptCurrentPos.x,d.ptCurrentPos.y);
        if (ca) CHECK(c.ptCurrentPos.x == 71 && c.ptCurrentPos.y == 33);
        if (cb) CHECK(d.ptCurrentPos.x == 71 && d.ptCurrentPos.y == 49);
        ImmReleaseContext(w,im);
    } else printf("Mixed/%d_ime\tcontext=0\n",kind);
    INITCOMMONCONTROLSEX init = {sizeof(init),ICC_WIN95_CLASSES};
    CHECK(InitCommonControlsEx(&init));
    HWND tip = CreateWindowExW(0,TOOLTIPS_CLASSW,NULL,WS_POPUP|TTS_ALWAYSTIP,
                               0,0,0,0,w,NULL,GetModuleHandleW(NULL),NULL);
    TTTOOLINFOW info = {.cbSize=sizeof(info),.uFlags=TTF_TRACK|TTF_ABSOLUTE,.hwnd=w,.uId=1,.lpszText=L"text"};
    CHECK(tip && SendMessageW(tip,TTM_ADDTOOLW,0,(LPARAM)&info));
    POINT pt = {71,33};
    ClientToScreen(w,&pt);
    SendMessageW(tip,TTM_TRACKPOSITION,0,MAKELPARAM(pt.x,pt.y));
    SendMessageW(tip,TTM_TRACKACTIVATE,TRUE,(LPARAM)&info);
    RECT r = {0};
    CHECK(GetWindowRect(tip,&r) && GetDpiForWindow(tip)==GetDpiForWindow(w));
    /* 跟踪点与窗口外框之间有边距，文档没规定几像素。只核对两次移动的差。 */
    SendMessageW(tip,TTM_TRACKPOSITION,0,MAKELPARAM(pt.x+53,pt.y+29));
    RECT moved = {0};
    CHECK(GetWindowRect(tip,&moved));
    printf("Mixed/%d_tip\tpoint=%ld,%ld at=%ld,%ld delta=%ld,%ld\n",
           kind,pt.x,pt.y,r.left,r.top,moved.left-r.left,moved.top-r.top);
    CHECK(moved.left-r.left == 53 && moved.top-r.top == 29);
    SendMessageW(tip,TTM_TRACKACTIVATE,FALSE,(LPARAM)&info);
    DestroyWindow(tip);
}
static DWORD WINAPI one(void *arg)
{
    kind = (int)(INT_PTR)arg;
    DPI_AWARENESS_CONTEXT ctx = (DPI_AWARENESS_CONTEXT)(INT_PTR)-kind;
    DPI_AWARENESS_CONTEXT old = SetThreadDpiAwarenessContext(ctx);
    CHECK(old != NULL);
    int s = kind == 1 ? 1 : scale;
    UINT dpi = 96*s;
    CHECK(GetDpiForSystem() == dpi);
    HWND w = make(0,WS_POPUP|WS_VISIBLE,NULL);
    watched = w;
    ZeroMemory(&seen,sizeof(seen));
    CHECK(SetWindowPos(w,NULL,100,80,800,500,SWP_NOZORDER));
    CHECK(position(seen.changing,100,80,800,500) && position(seen.changed,100,80,800,500));
    CHECK(box(seen.nc,100,80,800,500));
    CHECK(LOWORD(seen.size) == 800 && HIWORD(seen.size) == 500);
    CHECK(LOWORD(seen.move) == 100 && HIWORD(seen.move) == 80);
    view(w,100,80,800,500,dpi);
    ValidateRect(w,NULL);
    InvalidateRect(w,NULL,FALSE);
    UpdateWindow(w);
    CHECK(box(seen.paint,0,0,800,500));
    printf("Mixed/%d_pos\tdpi=%u pos=%d,%d,%d,%d size=%u,%u paint=%ld,%ld\n",kind,
           GetDpiForWindow(w),seen.changed.x,seen.changed.y,seen.changed.cx,seen.changed.cy,
           LOWORD(seen.size),HIWORD(seen.size),seen.paint.right,seen.paint.bottom);
    int other = kind == 1 ? scale : 1;
    SetThreadDpiAwarenessContext(kind == 1 ? DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 : DPI_AWARENESS_CONTEXT_UNAWARE);
    view(w,100*other/s,80*other/s,800*other/s,500*other/s,dpi);
    RECT dirty = {8*other,6*other,52*other,38*other}, read = {0};
    ValidateRect(w,NULL);
    CHECK(InvalidateRect(w,&dirty,FALSE) && GetUpdateRect(w,&read,FALSE) && EqualRect(&dirty,&read));
    UpdateWindow(w);
    CHECK(box(seen.paint,8*s,6*s,44*s,32*s));
    CHECK(MoveWindow(w,120*other/s,90*other/s,700*other/s,440*other/s,TRUE));
    CHECK(position(seen.changed,120,90,700,440));
    SetThreadDpiAwarenessContext(ctx);
    HDWP batch = BeginDeferWindowPos(1);
    batch = DeferWindowPos(batch,w,NULL,100,80,800,500,SWP_NOZORDER);
    CHECK(batch && EndDeferWindowPos(batch));
    WINDOWPLACEMENT p = {.length=sizeof(p)};
    CHECK(GetWindowPlacement(w,&p) && box(p.rcNormalPosition,100,80,800,500));
    SetRect(&p.rcNormalPosition,101,83,902,584);
    CHECK(SetWindowPlacement(w,&p));
    view(w,101,83,801,501,dpi);
    paint(w);
    floating(w);
    pointer(w);
    SendMessageW(w,WM_SYSCOMMAND,SC_SIZE | WMSZ_BOTTOMRIGHT,0);
    RECT sized;
    CHECK(GetWindowRect(w,&sized) && EqualRect(&seen.sizing,&sized) && box(sized,101,83,817,513));
    CHECK(MoveWindow(w,101,83,801,501,TRUE));
    ShowWindow(w,SW_MAXIMIZE);
    RECT r;
    CHECK(IsZoomed(w) && GetClientRect(w,&r) && r.right == GetSystemMetrics(SM_CXSCREEN));
    ShowWindow(w,SW_MINIMIZE);
    CHECK(IsIconic(w));
    ShowWindow(w,SW_RESTORE);
    if (IsZoomed(w)) ShowWindow(w,SW_RESTORE);
    CHECK(GetWindowRect(w,&r) && box(r,101,83,801,501));
    CHECK(seen.changes == 0);
    watched = NULL;
    DestroyWindow(w);
    /* 「AdjustWindowRectExForDpi」「WM_GETMINMAXINFO」「WM_NCHITTEST」。 */
    HWND frame = make(0,WS_OVERLAPPEDWINDOW,NULL);
    watched = frame;
    seen.minmax = 0;
    SetRect(&r,0,0,500,300);
    CHECK(AdjustWindowRectExForDpi(&r,WS_OVERLAPPEDWINDOW,FALSE,0,dpi));
    CHECK(MoveWindow(frame,30,30,r.right-r.left,r.bottom-r.top,FALSE));
    CHECK(GetClientRect(frame,&r) && box(r,0,0,500,300) && seen.minmax);
    CHECK(SendMessageW(frame,WM_NCHITTEST,0,MAKELPARAM(31,31)) == HTTOPLEFT);
    /* 「GetMenuItemRect」「MenuItemFromPoint」「GetMenuBarInfo」都用屏幕坐标。 */
    HMENU menu = CreateMenu();
    CHECK(menu && AppendMenuW(menu,MF_STRING,1,L"File") && SetMenu(frame,menu));
    ShowWindow(frame,SW_SHOWNOACTIVATE);
    RECT item;
    CHECK(GetMenuItemRect(frame,menu,0,&item));
    SetThreadDpiAwarenessContext(kind == 1 ? DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 : DPI_AWARENESS_CONTEXT_UNAWARE);
    CHECK(GetMenuItemRect(frame,menu,0,&r));
    CHECK(abs(r.left*s - item.left*other) <= 1 && abs(r.bottom*s - item.bottom*other) <= 1);
    POINT hit = {(r.left+r.right)/2,(r.top+r.bottom)/2};
    CHECK(MenuItemFromPoint(frame,menu,hit) == 0);
    MENUBARINFO bar = {.cbSize=sizeof(bar)};
    CHECK(GetMenuBarInfo(frame,OBJID_MENU,1,&bar) && EqualRect(&r,&bar.rcBar));
    SetThreadDpiAwarenessContext(ctx);
    watched = NULL;
    DestroyWindow(frame);
    SetThreadDpiAwarenessContext(old);
    return 0;
}
static void hosting(int mixed)
{
    DPI_AWARENESS_CONTEXT old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    DPI_HOSTING_BEHAVIOR was = SetThreadDpiHostingBehavior((DPI_HOSTING_BEHAVIOR)mixed);
    CHECK((int)GetThreadDpiHostingBehavior() == mixed);
    HWND w = make(0,WS_POPUP|WS_VISIBLE,NULL);
    SetThreadDpiHostingBehavior(was);
    CHECK((int)GetWindowDpiHostingBehavior(w) == mixed);
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
    HWND child = make(0,WS_CHILD|WS_VISIBLE,w);
    CHECK(AreDpiAwarenessContextsEqual(GetWindowDpiAwarenessContext(child),
          mixed ? DPI_AWARENESS_CONTEXT_UNAWARE : DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2));
    RECT r;
    GetClientRect(child,&r);
    printf("Mixed/host%d\tdpi=%u client=%ld,%ld\n",mixed,GetDpiForWindow(child),r.right,r.bottom);
    CHECK(GetDpiForWindow(child) == (UINT)(mixed ? 96 : 96*scale));
    /* 「SetParent」：默认托管下同进程不同感知不能换父窗口。 */
    HWND separate = make(0,WS_POPUP,NULL);
    if (!mixed) {
        SetLastError(0);
        CHECK(!SetParent(separate,w) && GetLastError() == ERROR_INVALID_STATE);
    }
    DestroyWindow(separate);
    if (mixed) {
        /* 「DPI_HOSTING_BEHAVIOR_MIXED」「BitBlt」：同屏两种画面，子窗口写一个点，
         * 父窗口按像素读。20,30 是子窗口在父客户区内的位置。 */
        UpdateWindow(w);
        UpdateWindow(child);
        HDC dc = GetDC(child);
        COLORREF color = RGB(11,77,213);
        CHECK(SetPixel(dc,5,7,color) == color && GetPixel(dc,5,7) == color);
        ReleaseDC(child,dc);
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        POINT p = {5*scale,7*scale};
        MapWindowPoints(child,w,&p,1);
        CHECK(p.x == 25*scale && p.y == 37*scale);
        dc = GetDC(w);
        COLORREF sample = GetPixel(dc,p.x+scale-1,p.y+scale-1);
        printf("Mixed/pixel\tchild=%06lx parent=%06lx pos=%ld,%ld\n",color,sample,p.x,p.y);
        CHECK(sample == color);
        ReleaseDC(w,dc);
        CHECK(ScrollWindowEx(w,4*scale,2*scale,NULL,NULL,NULL,NULL,SW_SCROLLCHILDREN) != ERROR);
        p = (POINT){0,0};
        MapWindowPoints(child,w,&p,1);
        CHECK(p.x == 24*scale && p.y == 32*scale);
    }
    DestroyWindow(w);
    SetThreadDpiAwarenessContext(old);
}
int main(int argc,char **argv)
{
    setvbuf(stdout,NULL,_IONBF,0);
    scale = argc>1 ? atoi(argv[1]) : 1;
    POINT saved = {0};
    GetCursorPos(&saved);
    WNDCLASSW k = {.lpfnWndProc=proc,.hInstance=GetModuleHandleW(NULL),.lpszClassName=L"MixedDpi"};
    if (!RegisterClassW(&k)) return 2;
    HWND early = make(0,WS_POPUP,NULL);
    int modes[] = {1,2,4};
    for (int i=0;i<3;i++) {
        HANDLE thread = CreateThread(NULL,0,one,(void *)(INT_PTR)modes[i],0,NULL);
        if (!thread || WaitForSingleObject(thread,30000) != WAIT_OBJECT_0) return 3;
        CloseHandle(thread);
    }
    kind = 0;
    hosting(0);
    hosting(1);
    DPI_AWARENESS_CONTEXT old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
    HWND fixed = make(0,WS_POPUP,NULL);
    SetThreadDpiAwarenessContext(old);
    ShowWindow(early,SW_SHOWNOACTIVATE);
    ValidateRect(early,NULL);
    CHECK(SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2));
    CHECK(GetDpiForWindow(early) == (UINT)(96*scale) && GetDpiForWindow(fixed) == 96);
    RECT r;
    CHECK(GetWindowRect(early,&r) && box(r,20*scale,30*scale,320*scale,240*scale));
    if (scale > 1) {
        CHECK(GetUpdateRect(early,&r,FALSE) && box(r,0,0,320*scale,240*scale));
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(early,&ps);
        CHECK(box(ps.rcPaint,0,0,320*scale,240*scale));
        CHECK(GetClipBox(dc,&r) && box(r,0,0,320*scale,240*scale));
        EndPaint(early,&ps);
        CHECK(!GetUpdateRect(early,NULL,FALSE));
    }
    DestroyWindow(fixed);
    DestroyWindow(early);
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
    SetCursorPos(saved.x,saved.y);
    printf("Mixed/end\tchecks=%d failed=%d\n",checks,failed);
    return failed != 0;
}
