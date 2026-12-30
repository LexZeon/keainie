/* SPDX-License-Identifier: MIT
 * 底座无窗口模式的开销。文档「QueryPerformanceCounter」「SetCursorPos」。
 * 在客户区来回挪一像素，连取消息、分派一起量。不能在真桌面运行。-luser32 */
#include <windows.h>
#include <stdio.h>

static unsigned moves;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_MOUSEMOVE) moves++;
    return DefWindowProcW(w,m,wp,lp);
}

static void bench(HWND w, int kind, int count)
{
    LARGE_INTEGER f, start, end;
    MSG msg;
    QueryPerformanceFrequency(&f);
    moves = 0;
    QueryPerformanceCounter(&start);
    for (int i=0;i<count;i++) {
        if (kind == 0) SendMessageW(w,WM_NULL,0,0);
        if (kind == 1) SendMessageW(w,WM_NCHITTEST,0,MAKELPARAM(300,250));
        if (kind == 2) {
            SetCursorPos(300+(i&1),250);
            while (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) DispatchMessageW(&msg);
        }
    }
    QueryPerformanceCounter(&end);
    printf("%s %.1f %d %u\n", kind==0 ? "null" : kind==1 ? "hit" : "move",
           (end.QuadPart-start.QuadPart)*1e9/(f.QuadPart*(double)count),count,moves);
}

int main(void)
{
    SetProcessDPIAware();
    WNDCLASSW c = { .lpfnWndProc=proc, .lpszClassName=L"cost", .hInstance=GetModuleHandleW(NULL) };
    if (!RegisterClassW(&c)) return 1;
    HWND w = CreateWindowW(c.lpszClassName,L"",WS_OVERLAPPEDWINDOW|WS_VISIBLE,100,100,700,420,NULL,NULL,c.hInstance,NULL);
    if (!w) return 2;
    MSG msg;
    while (PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) DispatchMessageW(&msg);
    bench(w,0,160000);
    bench(w,1,100000);
    bench(w,2,8000);
    DestroyWindow(w);
    return moves == 8000 ? 0 : 3;
}
