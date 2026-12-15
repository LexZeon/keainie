// SPDX-License-Identifier: MIT
// Mac 真输入题（ADR 0272）：开一个窗口，按顺序打出收到的每条键盘、鼠标消息，最后打线程看到的几个键和光标。
// 底座照 macinput/script.txt 往 AppKit 的事件队列放造好的事件（环境变量 KEAINIE_BASE_FAKE_INPUT），和真的键盘鼠标走同一条路；
// 打出的和 macinput/expected.tsv 比（macinput.sh）。期望的消息照 ADR 0271 里真 Windows 答过的规矩写：
// Mac 的键按美式键盘的同一个位置换成虚拟键、扫描码，Option 当 Alt。
// 底座现在只给 D3D 用的窗口建 Mac 那一半（ADR 0238），所以这里在窗口上建一个 D3D11 交换链（DXMT）；不画东西。
// 底座还没做计时器，3 秒用 PeekMessage 加 Sleep 转。
//
// 编译（mingw-w64）：x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o macinput.exe macinput.c -ld3d11 -luser32
#define COBJMACROS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d11.h>
#include <stdio.h>

static int seen;
static POINT origin;

static void say(const char *what, const char *format, ...) {
    char text[128];
    va_list args;
    va_start(args, format);
    vsnprintf(text, sizeof text, format, args);
    va_end(args);
    printf("MacInput/%02d\t%s %s\n", ++seen, what, text);
    fflush(stdout);
}

static LRESULT CALLBACK proc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
    short x = (short)LOWORD(lparam), y = (short)HIWORD(lparam);
    switch (message) {
    case WM_KEYDOWN:
    case WM_KEYUP:
    case WM_SYSKEYDOWN:
    case WM_SYSKEYUP:
        say("key", "%04x:%x:%08lx", message, (unsigned)wparam, (unsigned long)lparam);
        return 0;
    case WM_CHAR:
    case WM_SYSCHAR:
        say("char", "%04x:%x", message, (unsigned)wparam);
        return 0;
    case WM_MOUSEMOVE:
    case WM_LBUTTONDOWN:
    case WM_LBUTTONUP:
    case WM_RBUTTONDOWN:
    case WM_RBUTTONUP:
    case WM_MBUTTONDOWN:
    case WM_MBUTTONUP:
        say("mouse", "%04x:%x:%d,%d", message, (unsigned)wparam, x, y);
        return 0;
    case WM_MOUSEWHEEL:
        // 滚轮的坐标是屏幕上的：减去客户区左上角，和窗口摆在哪无关
        say("wheel", "%d:%x:%d,%d", (short)HIWORD(wparam), LOWORD(wparam), x - origin.x, y - origin.y);
        return 0;
    }
    return DefWindowProcW(hwnd, message, wparam, lparam);
}

int main(void) {
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"KeainieMacInput";
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    if (!RegisterClassW(&wc)) {
        printf("MacInput/error\tregister %lu\n", GetLastError());
        return 1;
    }
    HWND hwnd = CreateWindowExW(0, wc.lpszClassName, L"Keainie Mac input", WS_OVERLAPPEDWINDOW, 100, 100, 400, 300, NULL,
                                NULL, wc.hInstance, NULL);
    if (!hwnd) {
        printf("MacInput/error\tcreate %lu\n", GetLastError());
        return 1;
    }
    ShowWindow(hwnd, SW_SHOW);
    UpdateWindow(hwnd);
    ClientToScreen(hwnd, &origin);
    printf("MacInput/origin\t%ld,%ld\n", origin.x, origin.y);
    DXGI_SWAP_CHAIN_DESC desc = {0};
    desc.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    desc.BufferCount = 2;
    desc.OutputWindow = hwnd;
    desc.Windowed = TRUE;
    desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    IDXGISwapChain *chain = NULL;
    ID3D11Device *device = NULL;
    HRESULT hr = D3D11CreateDeviceAndSwapChain(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &desc,
                                               &chain, &device, NULL, NULL);
    printf("MacInput/device\t%s\n", SUCCEEDED(hr) ? "ok" : "failed");
    fflush(stdout);
    if (FAILED(hr)) {
        return 1;
    }
    IDXGISwapChain_Present(chain, 0, 0);
    // 造的事件 3 秒内放完（macinput/script.txt）
    DWORD start = GetTickCount();
    MSG msg;
    while (GetTickCount() - start < 3000) {
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Sleep(10);
    }
    POINT at;
    GetCursorPos(&at);
    printf("MacInput/state\tshift=%04x menu=%04x a=%04x cursor=%ld,%ld\n", (unsigned short)GetKeyState(VK_SHIFT),
           (unsigned short)GetKeyState(VK_MENU), (unsigned short)GetKeyState('A'), at.x - origin.x, at.y - origin.y);
    printf("END\tok\n");
    fflush(stdout);
    IDXGISwapChain_Release(chain);
    ID3D11Device_Release(device);
    return 0;
}
