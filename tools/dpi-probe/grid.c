/* SPDX-License-Identifier: MIT
 * 文档「GetDpiForWindow」「CreateFontW」「WM_MOUSEMOVE」。台子用的窗口，左上角定在 (100,120)。
 * 格子故意宽高都是奇数，定位到单个像素。小字按 9 磅选，窗口过程里也查 DPI。
 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <imm.h>

static LRESULT CALLBACK grid(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(hwnd,&ps);
        RECT r;
        GetClientRect(hwnd,&r);
        FillRect(dc,&r,GetStockObject(WHITE_BRUSH));
        for (int y=0; y<31; y++) for (int x=y&1; x<65; x+=2)
            SetPixel(dc,7+x,9+y,RGB(0,0,0));
        int height = -MulDiv(9,GetDeviceCaps(dc,LOGPIXELSY),72);
        HFONT font = CreateFontW(height,0,0,0,FW_NORMAL,FALSE,FALSE,FALSE,DEFAULT_CHARSET,0,0,0,0,L"Segoe UI");
        HGDIOBJ old=SelectObject(dc,font);
        TextOutW(dc,7,44,L"HiDPI 0123",10);
        SelectObject(dc,old);
        DeleteObject(font);
        /* 文档「GetPixel」给 COLORREF。把字的每个像素发给台子，连抗锯齿的灰色都逐点对。 */
        printf("ink ");
        for (int y=44; y<44-2*height; y++) for (int x=7; x<r.right; x++)
            printf("%06lx",GetPixel(dc,x,y));
        printf("\n");
        EndPaint(hwnd,&ps);
        printf("paint dpi=%u size=%ldx%ld font=%d\n",GetDpiForWindow(hwnd),r.right,r.bottom,height);
        fflush(stdout);
        return 0;
    }
    if (msg==WM_MOUSEMOVE) {
        POINT p = {0};
        GetCursorPos(&p);
        printf("move screen=%ld,%ld client=%d,%d hit=%d\n",p.x,p.y,(short)LOWORD(lp),(short)HIWORD(lp),WindowFromPoint(p)==hwnd);
        fflush(stdout);
    }
    if (msg==WM_DESTROY) PostQuitMessage(0);
    return DefWindowProcW(hwnd,msg,wp,lp);
}

int main(int argc, char **argv)
{
    if (argc>1 && !strcmp(argv[1],"aware") && !SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) return 1;
    if (argc>1 && !strcmp(argv[1],"mixed") && !SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) return 1;
    int s = GetDpiForSystem()/96;
    printf("screen=%dx%d\n",GetSystemMetrics(SM_CXSCREEN),GetSystemMetrics(SM_CYSCREEN));
    NONCLIENTMETRICSW n = { .cbSize=sizeof(n) };
    if (!SystemParametersInfoW(SPI_GETNONCLIENTMETRICS,sizeof(n),&n,0)) return 5;
    printf("caption=%d menu=%d font=%ld\n",n.iCaptionHeight,n.iMenuHeight,n.lfMenuFont.lfHeight);
    WNDCLASSW wc = { .lpfnWndProc=grid, .hInstance=GetModuleHandleW(NULL), .lpszClassName=L"Grid" };
    if (!RegisterClassW(&wc)) return 2;
    HWND h=CreateWindowW(wc.lpszClassName,L"Grid",WS_POPUP|WS_VISIBLE,100,120,180*s,90*s,NULL,NULL,wc.hInstance,NULL);
    if (!h) return 3;
    /* 「ImmSetCompositionWindow」「COMPOSITIONFORM」：台子按屏幕单位核对当前位置。 */
    SetFocus(h);
    HIMC im = ImmGetContext(h);
    COMPOSITIONFORM form = {.dwStyle=CFS_POINT,.ptCurrentPos={71,33}};
    if (im) {
        ImmSetCompositionWindow(im,&form);
        ImmReleaseContext(h,im);
    }
    UpdateWindow(h);
    SetTimer(h,1,15000,NULL);
    MSG m;
    while (GetMessageW(&m,NULL,0,0)>0) {
        if (m.message==WM_TIMER) return 4;
        DispatchMessageW(&m);
    }
    return 0;
}
