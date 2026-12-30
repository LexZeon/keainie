/* SPDX-License-Identifier: MIT
 * 微软「MonitorFromWindow」「WM_GETDPISCALEDSIZE」「WM_DPICHANGED」。
 * 等答案：隐藏窗口跨不同倍数的屏时，建议矩形怎样定位？子树各阶段看到多少 DPI？
 * 两块屏的边界、等面积的选择、切换线程后的坐标和 GetDpiForMonitor 一起记。库 -luser32 -lshcore -lgdi32。
 * 不显示窗口、不动光标、不改系统设置。只有一块屏时也记下四种视图。
 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <shellscalingapi.h>
#include <stdio.h>

static HMONITOR monitors[16];
static RECT areas[16];
static UINT dpis[16];
static int count, custom, primary;
static HWND parent, child, leaf;
static BOOL CALLBACK screen(HMONITOR h, HDC dc, RECT *r, LPARAM data)
{
    UINT x = 0, y = 0;
    MONITORINFO info = { .cbSize = sizeof info };
    (void)dc;
    GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &x, &y);
    GetMonitorInfoW(h, &info);
    printf("view=%d monitor=%d dpi=%u,%u rect=%ld,%ld,%ld,%ld info=%d\n",
           (int)data, count, x,y,r->left,r->top,r->right,r->bottom,EqualRect(r,&info.rcMonitor));
    if (info.dwFlags & MONITORINFOF_PRIMARY) primary=count;
    areas[count] = *r;
    monitors[count] = h;
    dpis[count++] = x;
    return count < 16;
}

static LRESULT CALLBACK procedure(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m >= 0x2e0 && m <= 0x2e4 && m != 0x2e1) {
        printf("  %c %x wp=%lx dpi=%u,%u,%u", h == parent ? 'P' : h == child ? 'C' : 'G',
               m,(DWORD)w,GetDpiForWindow(parent),GetDpiForWindow(child),GetDpiForWindow(leaf));
        if (m == 0x2e4) {
            SIZE *s = (SIZE *)l;
            printf(" pending=%ld,%ld\n",s->cx,s->cy);
            if (custom) { s->cx = 222; s->cy = 144; return TRUE; }
            return FALSE;
        }
        if (m == WM_DPICHANGED) {
            RECT r = *(RECT *)l;
            printf(" offer=%ld,%ld,%ld,%ld\n",r.left,r.top,r.right,r.bottom);
            SetWindowPos(h,NULL,r.left,r.top,r.right-r.left,r.bottom-r.top,SWP_NOACTIVATE|SWP_NOZORDER);
            return 0;
        }
        printf(" lp=%lx\n",(DWORD)l);
    }
    return DefWindowProcW(h,m,w,l);
}

static HWND make(HWND owner, DWORD style, LONG x, LONG y)
{
    return CreateWindowW(L"DpiScreens",L"",style,x,y,120,80,owner,NULL,GetModuleHandleW(NULL),NULL);
}

static void check(int i)
{
    RECT r = {0}, c = {0}, p = {0};
    POINT a = {7,9};
    GetWindowRect(parent,&r);
    GetClientRect(parent,&c);
    ClientToScreen(parent,&a);
    HWND popup = make(parent,WS_POPUP,a.x,a.y);
    GetWindowRect(popup,&p);
    HDC dc = GetDC(parent);
    RECT clip = {0};
    GetClipBox(dc,&clip);
    ReleaseDC(parent,dc);
    printf("dest=%d match=%d dpi=%u rect=%ld,%ld size=%ld,%ld clip=%ld,%ld pt=%ld,%ld popup=%ld,%ld,%u\n",
           i,MonitorFromWindow(parent,MONITOR_DEFAULTTONEAREST)==monitors[i],GetDpiForWindow(parent),
           r.left,r.top,c.right,c.bottom,clip.right,clip.bottom,a.x,a.y,p.left,p.top,GetDpiForWindow(popup));
    DestroyWindow(popup);
}

int main(void)
{
    WNDCLASSW wc = { .lpfnWndProc=procedure, .hInstance=GetModuleHandleW(NULL), .lpszClassName=L"DpiScreens" };
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if (!RegisterClassW(&wc)) return 1;
    for (int v = 1; v <= 4; ++v) {
        SetThreadDpiAwarenessContext((DPI_AWARENESS_CONTEXT)(INT_PTR)-v);
        count = 0;
        EnumDisplayMonitors(NULL,NULL,screen,v);
        if (!count) return 2;
        if (count < 2) continue;
        int other = primary ? 0 : 1;
        for (int j=0;j<count;++j)
            if (dpis[j] != dpis[primary]) { other=j; break; }
        parent = make(NULL,WS_POPUP,areas[primary].left+100,areas[primary].top+100);
        child = make(parent,WS_CHILD,4,6);
        leaf = make(child,WS_CHILD,2,3);
        if (!parent || !child || !leaf) return 3;
        check(primary);
        for (int k = 0; k < 4; ++k) {
            int i = k%2 ? primary : other;
            custom = k == 2;
            SetWindowPos(parent,NULL,areas[i].left+100,areas[i].top+100,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE);
            check(i);
        }
        RECT a=areas[primary], b=areas[other];
        LONG top=max(a.top,b.top)+80;
        if ((a.right==b.left || a.left==b.right) && top+80<=min(a.bottom,b.bottom)) {
            LONG seam=a.right==b.left ? a.right : a.left;
            SetWindowPos(parent,NULL,seam-60,top,120,80,SWP_NOZORDER|SWP_NOACTIVATE);
            printf("edge primary=%d\n",MonitorFromWindow(parent,MONITOR_DEFAULTTONEAREST)==monitors[primary]);
        } else puts("edge skipped");
        DestroyWindow(parent);
    }
    return 0;
}
