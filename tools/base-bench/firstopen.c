// SPDX-License-Identifier: MIT
// 微软文档 CreateWindowExW、ShowWindow、UpdateWindow。窗口在底座的无头桌面上，画完马上退。
#include <windows.h>

int WINAPI WinMain(HINSTANCE app, HINSTANCE previous, LPSTR arguments, int show)
{
    HWND window = CreateWindowExW(0, L"STATIC", L"First open", WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT, CW_USEDEFAULT, 320, 180, NULL, NULL, app, NULL);
    if (!window) return 1;
    ShowWindow(window, SW_SHOW);
    if (!IsWindowVisible(window) || !UpdateWindow(window)) return 2;
    return DestroyWindow(window) ? 0 : 3;
}
