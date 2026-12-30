// SPDX-License-Identifier: MIT
/* 接 glass.c 的 *_bounds。文档 DWMWA_EXTENDED_FRAME_BOUNDS、GetWindowRect。
 * 逐屏感知，和真机原题一样记物理像素。请分别在已有的 100% 和高缩放桌面运行。
 * 库 -ldwmapi -luser32。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <dwmapi.h>
#include <stdio.h>

static void measure(HWND h, const char *step)
{
    RECT window, frame;
    HRESULT hr;
    if (!GetWindowRect(h, &window)) {
        printf(" %s window-error%lu", step, GetLastError());
        return;
    }
    hr = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &frame, sizeof(frame));
    printf(" %s %08lx", step, (unsigned long)hr);
    if (hr == S_OK)
        printf(" %ld,%ld,%ld,%ld", frame.left - window.left, frame.top - window.top,
               window.right - frame.right, window.bottom - frame.bottom);
}

int main(void)
{
    static const DWORD styles[] = {
        WS_OVERLAPPEDWINDOW, WS_POPUP | WS_BORDER, WS_POPUP | WS_THICKFRAME, WS_POPUP | WS_DLGFRAME,
        WS_POPUP | WS_CAPTION, WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_POPUP | WS_CAPTION | WS_THICKFRAME
    };
    MARGINS sheet = {-1, -1, -1, -1};
    WNDCLASSW wc = {0};
    if (!SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) return 1;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpfnWndProc = DefWindowProcW;
    wc.lpszClassName = L"FrameAnswer";
    if (!RegisterClassW(&wc)) return 2;
    for (int tool = 0; tool < 2; ++tool)
    for (unsigned i = 0; i < sizeof(styles)/sizeof(styles[0]); ++i) {
        HWND h = CreateWindowExW(tool ? WS_EX_TOOLWINDOW : 0, wc.lpszClassName, L"frame", styles[i],
                                 120, 120, 260, 160, NULL, NULL, wc.hInstance, NULL);
        if (!h) return 3;
        printf("Bounds/%d_%08lx dpi%u", tool, styles[i], GetDpiForWindow(h));
        measure(h, "hidden");
        ShowWindow(h, SW_SHOWNOACTIVATE);
        DwmFlush();
        measure(h, "shown");
        printf(" extend%08lx", (unsigned long)DwmExtendFrameIntoClientArea(h, &sheet));
        DwmFlush();
        measure(h, "sheet");
        ShowWindow(h, SW_MAXIMIZE);
        DwmFlush();
        measure(h, "max");
        puts("");
        DestroyWindow(h);
    }
    return 0;
}
