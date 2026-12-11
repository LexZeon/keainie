// SPDX-License-Identifier: MIT
// DPI 探针：报告系统 DPI、屏幕尺寸，建一个 400x300（96 DPI 下的逻辑大小）客户区的窗口，留几秒，方便在 macOS 上量
// 它实际占多少点。用法：dpi-probe.exe [aware|unaware] [秒数=4]
// aware：按 DPI 缩放自己（像现代程序、Chrome 内核那样）；unaware：不声明 DPI 感知（像老程序那样）。
#include <windows.h>
#include <stdio.h>
#include <string.h>

static LRESULT CALLBACK proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_PAINT) {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(hwnd, &ps);
        RECT r;
        GetClientRect(hwnd, &r);
        FillRect(dc, &r, (HBRUSH)GetStockObject(WHITE_BRUSH));
        HFONT font = CreateFontW(-MulDiv(12, GetDeviceCaps(dc, LOGPIXELSY), 72), 0, 0, 0, FW_NORMAL, 0, 0, 0,
                                 DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, L"Tahoma");
        HGDIOBJ old = SelectObject(dc, font);
        DrawTextW(dc, L"Keainie DPI probe 12pt", -1, &r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        SelectObject(dc, old);
        DeleteObject(font);
        EndPaint(hwnd, &ps);
        return 0;
    }
    if (msg == WM_TIMER) {
        DestroyWindow(hwnd);
        return 0;
    }
    if (msg == WM_DESTROY) {
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

int main(int argc, char **argv) {
    int aware = argc > 1 && !strcmp(argv[1], "aware");
    int secs = argc > 2 ? atoi(argv[2]) : 4;
    if (aware) {
        BOOL(WINAPI * set_ctx)(HANDLE) = (void *)GetProcAddress(GetModuleHandleA("user32.dll"), "SetProcessDpiAwarenessContext");
        if (!set_ctx || !set_ctx((HANDLE)-4 /* PER_MONITOR_AWARE_V2 */)) SetProcessDPIAware();
    }
    HDC screen = GetDC(NULL);
    int logpx = GetDeviceCaps(screen, LOGPIXELSX);
    ReleaseDC(NULL, screen);
    UINT(WINAPI * dpi_sys)(void) = (void *)GetProcAddress(GetModuleHandleA("user32.dll"), "GetDpiForSystem");
    printf("mode=%s logpixels=%d dpi_system=%u screen=%dx%d\n", aware ? "aware" : "unaware", logpx,
           dpi_sys ? dpi_sys() : 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieDpiProbe";
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    RegisterClassW(&wc);
    // 现代程序按自己拿到的 DPI 放大窗口；老程序不管，直接用 400x300。
    int scale = aware ? logpx : 96;
    RECT r = {0, 0, MulDiv(400, scale, 96), MulDiv(300, scale, 96)};
    AdjustWindowRect(&r, WS_OVERLAPPEDWINDOW, FALSE);
    HWND hwnd = CreateWindowW(L"KeainieDpiProbe", L"Keainie DPI probe", WS_OVERLAPPEDWINDOW, 100, 100, r.right - r.left,
                              r.bottom - r.top, NULL, NULL, wc.hInstance, NULL);
    ShowWindow(hwnd, SW_SHOW);
    UpdateWindow(hwnd);
    RECT c;
    GetClientRect(hwnd, &c);
    printf("client=%ldx%ld\n", c.right, c.bottom);
    fflush(stdout);
    SetTimer(hwnd, 1, secs * 1000, NULL);
    MSG msg;
    while (GetMessageW(&msg, NULL, 0, 0) > 0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    printf("RESULT ok\n");
    return 0;
}
