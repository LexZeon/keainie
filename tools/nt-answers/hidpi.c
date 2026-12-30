/* SPDX-License-Identifier: MIT
 * 文档「Setting the default DPI awareness for a process」「DPI_AWARENESS_CONTEXT」
 * 「High DPI Desktop Application Development on Windows」。在 96 DPI 也能分清上下文和显式给 DPI 的调用。
 * 库：-luser32 -lgdi32 -lshcore
 * 不给参数时每种次序另起进程。再把 hidpi.manifest.rc 编成资源一起链接跑一遍，问清单和三种入口谁赢。
 * 单跑一行用 hidpi.exe <次序>，0 不声明，1、2、3 先调三种入口之一，4、5、6 建窗以后再调。
 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <shellscalingapi.h>
#include <stdio.h>

static int mode, changes;
static int context(DPI_AWARENESS_CONTEXT value)
{
    for (int i = 1; i <= 5; i++)
        if (AreDpiAwarenessContextsEqual(value, (DPI_AWARENESS_CONTEXT)(INT_PTR)-i)) return i;
    return 0;
}
static LRESULT CALLBACK proc(HWND h, UINT msg, WPARAM w, LPARAM l)
{
    /* 文档「WM_DPICHANGED」：只记系统送的消息。单屏上切线程，窗口的有效 DPI 会不会变？ */
    if (msg == WM_DPICHANGED) {
        const RECT *r = (const RECT *)l;
        printf("HiDpi/%d_change%d\tdpi=%u,%u suggested=%ld,%ld,%ld,%ld\n",mode,++changes,
               LOWORD(w),HIWORD(w),r->left,r->top,r->right,r->bottom);
    }
    if (msg == WM_APP) return context(GetThreadDpiAwarenessContext());
    return DefWindowProcW(h, msg, w, l);
}
static void declare(int n, int step)
{
    SetLastError(0xdead);
    LONG ok;
    if (n == 1) ok = SetProcessDPIAware();
    else if (n == 2) ok = SetProcessDpiAwareness(PROCESS_PER_MONITOR_DPI_AWARE);
    else ok = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    DWORD error = GetLastError();
    printf("HiDpi/%d_set%d\tapi=%d ret=%08lx error=%lu ctx=%d\n",mode,step,n,ok,error,
           context(GetThreadDpiAwarenessContext()));
}
static void view(HWND h, int step)
{
    RECT r = {0}, c = {0};
    POINT p = {3, 5}, q = p;
    HMONITOR mon = MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY);
    UINT x = 0, y = 0;
    DEVMODEW dm = { .dmSize = sizeof(dm) };
    GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &x, &y);
    EnumDisplaySettingsW(NULL, ENUM_CURRENT_SETTINGS, &dm);
    GetWindowRect(h, &r);
    GetClientRect(h, &c);
    ClientToScreen(h, &p);
    MapWindowPoints(h, NULL, &q, 1);
    HDC dc = GetDC(h);
    printf("HiDpi/%d_view%d\tctx=%d win=%d proc=%d sys=%u dpi=%u mon=%u,%u mode=%u caps=%d,%d rect=%ld,%ld,%ld,%ld client=%ld,%ld pt=%ld,%ld map=%ld,%ld\n",
           mode,step,context(GetThreadDpiAwarenessContext()),context(GetWindowDpiAwarenessContext(h)),
           (int)SendMessageW(h,WM_APP,0,0),GetDpiForSystem(),GetDpiForWindow(h),x,y,
           dm.dmLogPixels,
           GetDeviceCaps(dc,LOGPIXELSX),GetDeviceCaps(dc,LOGPIXELSY),
           r.left,r.top,r.right,r.bottom,c.right,c.bottom,p.x,p.y,q.x,q.y);
    ReleaseDC(h,dc);
}
static int one(void)
{
    WNDCLASSW wc = { .lpfnWndProc=proc, .hInstance=GetModuleHandleW(NULL), .lpszClassName=L"DpiTest" };
    printf("HiDpi/%d_start\tctx=%d\n",mode,context(GetThreadDpiAwarenessContext()));
    if (mode >= 1 && mode <= 3) declare(mode,0);
    if (!RegisterClassW(&wc)) return 1;
    HWND h = CreateWindowW(wc.lpszClassName,L"",WS_POPUP,100,120,400,300,NULL,NULL,wc.hInstance,NULL);
    if (!h) return 2;
    if (mode > 3) declare(mode-3,0);
    view(h,0);
    if (mode) {
        declare(mode%3+1,1);
        declare((mode+1)%3+1,2);
    }
    for (int i = 1; i <= 5; i++) {
        DPI_AWARENESS_CONTEXT ctx = (DPI_AWARENESS_CONTEXT)(INT_PTR)-i;
        DPI_AWARENESS_CONTEXT old = SetThreadDpiAwarenessContext(ctx);
        POINT p = {110,130};
        BOOL a = LogicalToPhysicalPointForPerMonitorDPI(h,&p);
        LONG px = p.x, py = p.y;
        BOOL b = PhysicalToLogicalPointForPerMonitorDPI(h,&p);
        printf("HiDpi/%d_ctx%d\told=%d aware=%d dpi=%u toPhysical=%d,%ld,%ld toLogical=%d,%ld,%ld\n",
               mode,i,context(old),GetAwarenessFromDpiAwarenessContext(ctx),GetDpiFromDpiAwarenessContext(ctx),a,px,py,b,p.x,p.y);
        view(h,i);
        /* 文档「SetThreadDpiAwarenessContext」：再开一扇，切回去以后问它，区分创建者和调用者。 */
        HWND other = CreateWindowW(wc.lpszClassName,L"",WS_POPUP,100,120,400,300,NULL,NULL,wc.hInstance,NULL);
        if (old) SetThreadDpiAwarenessContext(old);
        if (other) {
            view(other,i+5);
            DestroyWindow(other);
        }
    }
    DestroyWindow(h);
    printf("HiDpi/%d_changes\t%d\n",mode,changes);
    if (mode==0) {
        /* 文档「SetProcessDpiAwarenessContext」：建过窗口又全关掉以后，和窗口还在时是否一样？ */
        declare(3,3);
    }
    if (!mode) for (UINT dpi=96; dpi<=192; dpi+=24) {
        RECT r = {0,0,400,300};
        NONCLIENTMETRICSW n = { .cbSize=sizeof(n) };
        BOOL ok = AdjustWindowRectExForDpi(&r,WS_OVERLAPPEDWINDOW,TRUE,0,dpi);
        BOOL got = SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS,sizeof(n),&n,0,dpi);
        printf("HiDpi/for%u\tframe=%d cap=%d menu=%d rect=%d,%ld,%ld,%ld,%ld spi=%d,%d,%d,%ld\n",dpi,
               GetSystemMetricsForDpi(SM_CXFRAME,dpi),GetSystemMetricsForDpi(SM_CYCAPTION,dpi),
               GetSystemMetricsForDpi(SM_CYMENU,dpi),ok,r.left,r.top,r.right,r.bottom,got,n.iCaptionHeight,n.iMenuHeight,n.lfMenuFont.lfHeight);
    }
    return 0;
}
int main(int argc, char **argv)
{
    if (argc>1) { mode=atoi(argv[1]); return one(); }
    WCHAR path[MAX_PATH], cmd[2*MAX_PATH];
    DWORD len = GetModuleFileNameW(NULL,path,MAX_PATH);
    if (!len || len>=MAX_PATH) return 3;
    for (int i=0; i<=6; i++) {
        STARTUPINFOW si = { .cb = sizeof(si) };
        PROCESS_INFORMATION pi;
        swprintf(cmd,2*MAX_PATH,L"\"%ls\" %d",path,i);
        if (!CreateProcessW(path,cmd,NULL,NULL,TRUE,0,NULL,NULL,&si,&pi)) return 4;
        DWORD code=1;
        WaitForSingleObject(pi.hProcess,INFINITE);
        GetExitCodeProcess(pi.hProcess,&code);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
        if (code) return 5;
    }
    return 0;
}
