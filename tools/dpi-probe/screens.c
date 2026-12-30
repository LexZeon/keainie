/* SPDX-License-Identifier: MIT
 * ADR 0339：只在底座的无窗口台子跑。微软「GetPixel」「WindowFromPoint」「WM_DPICHANGED」。
 * 跨屏后在客户区画一个点，在桌面 DC 上按屏幕坐标读回来，再检查鼠标命中和 DC 范围。
 * 链接 -luser32 -lgdi32。
 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>

static int displays, matches, placed, dragging;
static BOOL CALLBACK area(HMONITOR monitor, HDC dc, RECT *r, LPARAM hwnd)
{
    RECT client;
    (void)dc;
    GetClientRect((HWND)hwnd,&client);
    if (monitor == MonitorFromWindow((HWND)hwnd,MONITOR_DEFAULTTONEAREST) &&
        EqualRect(r,&client)) ++matches;
    return TRUE;
}

static LRESULT CALLBACK proc(HWND h,UINT m,WPARAM w,LPARAM l)
{
    if (m == WM_LBUTTONDOWN) {
        SendMessageW(h,WM_SYSCOMMAND,SC_MOVE | HTCAPTION,0);
        dragging=0;
        return 0;
    }
    if (m == WM_ENTERSIZEMOVE) {
        puts(dragging==1 ? "move 1134 238" : "move 117 119");
        puts(dragging==1 ? "left up 1134 238" : "left up 117 119");
        fflush(stdout);
    }
    if (m == WM_WINDOWPOSCHANGED && !(((WINDOWPOS *)l)->flags & SWP_NOMOVE))
        placed = ((WINDOWPOS *)l)->x;
    if (m == WM_DISPLAYCHANGE) ++displays;
    if (m == WM_DPICHANGED) {
        RECT r = *(RECT *)l;
        SetWindowPos(h,NULL,r.left,r.top,r.right-r.left,r.bottom-r.top,SWP_NOZORDER|SWP_NOACTIVATE);
        return 0;
    }
    return DefWindowProcW(h,m,w,l);
}

int main(int argc, char **argv)
{
    WNDCLASSW wc = {.lpfnWndProc=proc,.hInstance=GetModuleHandleW(NULL),.lpszClassName=L"Pixels"};
    if (argc != 2 || strcmp(argv[1],"headless")) return 1;
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if (!RegisterClassW(&wc)) return 2;
    HWND h = CreateWindowW(wc.lpszClassName,L"",WS_POPUP|WS_VISIBLE,100,100,120,80,NULL,NULL,wc.hInstance,NULL);
    if (!h) return 3;
    for (int i=0; i<4; ++i) {
        int x = i==1 ? 1100 : i==2 ? 2300 : 100;
        POINT p = {17,19}, q = {0};
        SetWindowPos(h,NULL,x,100,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE);
        if (i==2 && placed!=x) return 7;
        ClientToScreen(h,&p);
        SetCursorPos(p.x,p.y);
        GetCursorPos(&q);
        HDC dc = GetDC(h), screen = GetDC(NULL);
        RECT clip, client;
        GetClipBox(dc,&clip);
        GetClientRect(h,&client);
        matches = 0;
        EnumDisplayMonitors(dc,NULL,area,(LPARAM)h);
        printf("clip=%ld,%ld matches=%d\n",clip.right,clip.bottom,matches);
        if (!EqualRect(&clip,&client) || matches!=1) return 6;
        SetPixel(dc,17,19,RGB(11,22,33));
        COLORREF local = GetPixel(dc,17,19), pixel = GetPixel(screen,p.x,p.y);
        ReleaseDC(NULL,screen);
        ReleaseDC(h,dc);
        int hit = WindowFromPoint(q)==h;
        printf("dpi=%u pt=%ld,%ld mouse=%ld,%ld hit=%d local=%06lx screen=%06lx\n",
               GetDpiForWindow(h),p.x,p.y,q.x,q.y,hit,local,pixel);
        if (p.x!=x+17 || p.y!=119 || q.x!=p.x || q.y!=p.y || !hit || pixel!=RGB(11,22,33) || pixel!=local) return 4;
    }
    /* 微软「WM_SYSCOMMAND」「WM_ENTERSIZEMOVE」。让台子真的按下、拖过接缝、松开，再拖回来。 */
    for (int i=1;i<=2;++i) {
        dragging=i;
        puts(i==1 ? "left down 117 119" : "left down 1134 238");
        fflush(stdout);
        ULONGLONG end = GetTickCount64()+5000;
        while (dragging && GetTickCount64()<end) {
            MSG msg;
            if (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) DispatchMessageW(&msg);
            else Sleep(5);
        }
        RECT r;
        POINT pt;
        GetWindowRect(h,&r);
        GetCursorPos(&pt);
        ScreenToClient(h,&pt);
        printf("drag dpi=%u x=%ld client=%ld,%ld\n",GetDpiForWindow(h),r.left,pt.x,pt.y);
        if (dragging || GetDpiForWindow(h)!=(i==1 ? 192u : 96u) ||
            pt.x!=(i==1 ? 34 : 17) || pt.y!=(i==1 ? 38 : 19)) return 8;
    }
    /* 系统感知仍画 96 DPI。由每显示器感知的桌面 DC 查同一点放大后的四个像素。 */
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
    HWND fixed = CreateWindowW(wc.lpszClassName,L"",WS_POPUP|WS_VISIBLE,1100,100,120,80,NULL,NULL,wc.hInstance,NULL);
    HDC dc=GetDC(fixed);
    SetPixel(dc,17,19,RGB(11,22,33));
    ReleaseDC(fixed,dc);
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    HDC screen=GetDC(NULL);
    int pixels=0;
    for (int y=238;y<240;++y) for (int x=1234;x<1236;++x)
        pixels+=GetPixel(screen,x,y)==RGB(11,22,33);
    ReleaseDC(NULL,screen);
    printf("system dpi=%u pixels=%d\n",GetDpiForWindow(fixed),pixels);
    if (pixels!=4 || GetDpiForWindow(fixed)!=96) return 9;
    DestroyWindow(fixed);
    /* 微软「MonitorFromWindow」按交集最大的屏。两次都只过中点一小步，平分等答案。 */
    const int edge[] = {939,942,882,879};
    const UINT near_dpi[] = {96,192,192,96};
    for (int i=0; i<4; ++i) {
        SetWindowPos(h,NULL,edge[i],100,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE);
        printf("edge x=%d dpi=%u\n",edge[i],GetDpiForWindow(h));
        if (GetDpiForWindow(h)!=near_dpi[i]) return 10;
    }
    SetWindowPos(h,NULL,100,100,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE);
    /* 用台子换屏，经过窗口线程的消息队列。改分辨率不改倍数，最后拔掉窗口所在的屏。 */
    const char *commands[] = {"2,1","wide","2","1,2"};
    const UINT want[] = {192,96,192,96};
    const int widths[] = {2000,2400,2400,1000};
    for (int i=0; i<4; ++i) {
        if (i==1) SetWindowPos(h,NULL,2600,100,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE);
        printf("screens %s\n",commands[i]);
        fflush(stdout);
        ULONGLONG end = GetTickCount64()+5000;
        while (displays<=i && GetTickCount64()<end) {
            MSG msg;
            if (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) DispatchMessageW(&msg);
            else Sleep(5);
        }
        RECT r = {0};
        GetWindowRect(h,&r);
        printf("change=%d width=%d dpi=%u x=%ld\n",displays,GetSystemMetrics(0),GetDpiForWindow(h),r.left);
        if (displays!=i+1 || GetSystemMetrics(0)!=widths[i] || GetDpiForWindow(h)!=want[i] ||
            (i==2 && r.left>=widths[i])) return 5;
    }
    DestroyWindow(h);
    return 0;
}
