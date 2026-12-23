/* SPDX-License-Identifier: MIT
 * 窗口在交换链的第一张画面到之前、换一条交换链的当口，屏幕上是什么颜色（BACKLOG B124：Steam 顶上的菜单闪黑）。
 *   popup.exe <先显示还是先画：show|draw> <隔几毫秒才画第一张> <几回> [样子，可以几个连着写]
 *     null   窗口类没有底刷，程序也什么都不画
 *     blt    老的位块传送式交换链（DISCARD），不写是翻转式
 *     child  交换链开在盖满小窗口的子窗口上（子窗口没有底刷）
 *     erase  子窗口有底刷（蓝的）
 *     black  子窗口有底刷（黑的）
 *     noredir  子窗口带 WS_EX_NOREDIRECTIONBITMAP（连同 LAYERED、TRANSPARENT、NOPARENTNOTIFY，Chromium 开交换链的那扇就是这几样）
 *     bare   子窗口只带 WS_EX_NOREDIRECTIONBITMAP，不分层
 *     clip   小窗口带 WS_CLIPCHILDREN
 *     nest   子窗口里再盖满一扇底刷是蓝的孙窗口
 *     top    小窗口自己带 WS_EX_NOREDIRECTIONBITMAP
 *     swap   画好红的以后：放掉交换链、再建一条、画蓝的，每步隔 100 毫秒
 *     park   画好红的以后照 Chromium 收菜单、再弹菜单那样做：藏起来、子窗口缩成 0、换一条 64×64 的交换链画黑的；
 *            再弹出来：子窗口拉大、显示、放掉小的、建大的、画蓝的，每步隔 100 毫秒
 *     grow   一开始就是 0×0 的子窗口，交一张 64×64 的黑画面；拉大、换大的交换链、马上画红的，只画这一张
 *     zero   小窗口建出来是 0×0 的，建好交换链才拉到 300×200
 *     mini   画好红的以后：最小化、这时候交一张蓝的、还原，以后不再画，每步隔 100 毫秒
 *     late   窗口先显示、底刷先画好，100 毫秒以后才建交换链
 *     fast   画完只再等 100 毫秒（弹很多回的时候用）
 * 底下一扇黄窗口；每回弹一扇 300×200 的小窗口（类的底刷是绿的），用 D3D11 的交换链画红色。
 * 每毫秒从屏幕上读小窗口正中那一点，打出颜色变过几次、各在第几毫秒（颜色是 bbggrr），方括号里是程序做了哪一步。
 * 旁边有一个 <程序>.wait 文件的话，底下的窗口出来以后先等它被删掉再开始（录屏的人录上了再删，最多等 10 秒）。
 * 分层的子窗口要程序带兼容声明（Windows 8 起），没有就建不出来：旁边放一份 <程序>.manifest。
 */
#define COBJMACROS
#include <windows.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static LARGE_INTEGER freq;
static ID3D11Device *device;
static ID3D11DeviceContext *context;
static IDXGIFactory2 *factory;
static double from;
static COLORREF last;
static double now(void) { LARGE_INTEGER n; QueryPerformanceCounter(&n); return n.QuadPart * 1000.0 / freq.QuadPart; }
static void pump(void) { MSG m; while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) TranslateMessage(&m), DispatchMessageW(&m); }
static void rest(double ms) { for (double until = now() + ms; now() < until; Sleep(1)) pump(); }

static IDXGISwapChain1 *make(HWND on, int w, int h, const char *how)
{
    DXGI_SWAP_CHAIN_DESC1 d = { 0 };
    IDXGISwapChain1 *chain;
    d.Width = w, d.Height = h, d.Format = DXGI_FORMAT_B8G8R8A8_UNORM, d.SampleDesc.Count = 1, d.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT, d.BufferCount = 2;
    d.SwapEffect = strstr(how, "blt") ? DXGI_SWAP_EFFECT_DISCARD : DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
    if (FAILED(IDXGIFactory2_CreateSwapChainForHwnd(factory, (IUnknown *)device, on, &d, NULL, NULL, &chain))) printf("no chain\n"), exit(1);
    return chain;
}

static void paint(IDXGISwapChain1 *chain, float r, float g, float b)
{
    ID3D11Texture2D *back_buffer;
    ID3D11RenderTargetView *view;
    const float color[4] = { r, g, b, 1 };
    IDXGISwapChain1_GetBuffer(chain, 0, &IID_ID3D11Texture2D, (void **)&back_buffer);
    ID3D11Device_CreateRenderTargetView(device, (ID3D11Resource *)back_buffer, NULL, &view);
    ID3D11DeviceContext_ClearRenderTargetView(context, view, color);
    ID3D11RenderTargetView_Release(view), ID3D11Texture2D_Release(back_buffer);
    IDXGISwapChain1_Present(chain, 0, 0);
}

static void drop(IDXGISwapChain1 *chain) /* 翻转式的要清掉现场、冲一下才真放，不然同一扇窗口上建不出下一条 */
{
    IDXGISwapChain1_Release(chain);
    ID3D11DeviceContext_ClearState(context), ID3D11DeviceContext_Flush(context);
}

static void watch(double ms) /* 盯着小窗口正中那一点，变了就打出来 */
{
    for (double until = now() + ms; now() < until; Sleep(1)) {
        pump();
        HDC screen = GetDC(NULL);
        const COLORREF c = GetPixel(screen, 400, 350);
        ReleaseDC(NULL, screen);
        if (c != last) printf(" %.0f=%06lx", now() - from, (unsigned long)c), last = c;
    }
}
#define STEP(what) printf(" [%s %.0f]", what, now() - from)

static void add(const WCHAR *name, HBRUSH brush)
{
    WNDCLASSW c = { 0 };
    c.lpfnWndProc = DefWindowProcW, c.lpszClassName = name, c.hbrBackground = brush;
    RegisterClassW(&c);
}

int main(int argc, char **argv)
{
    const int show_first = argc < 2 || strcmp(argv[1], "draw"), delay = argc > 2 ? atoi(argv[2]) : 100, turns = argc > 3 ? atoi(argv[3]) : 3;
    const char *how = argc > 4 ? argv[4] : "";
    QueryPerformanceFrequency(&freq);
    add(L"under", CreateSolidBrush(RGB(255, 255, 0)));
    add(L"small", strstr(how, "null") ? NULL : CreateSolidBrush(RGB(0, 255, 0)));
    add(L"inner", strstr(how, "erase") ? CreateSolidBrush(RGB(0, 0, 255)) : strstr(how, "black") ? GetStockObject(BLACK_BRUSH) : NULL);
    add(L"nested", CreateSolidBrush(RGB(0, 0, 255)));
    HWND back = CreateWindowExW(0, L"under", L"B124", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 600, 500, NULL, NULL, NULL, NULL);
    UpdateWindow(back);
    WCHAR wait[MAX_PATH + 8];
    wait[GetModuleFileNameW(NULL, wait, MAX_PATH)] = 0;
    lstrcatW(wait, L".wait");
    for (int i = 0; i < 100 && GetFileAttributesW(wait) != INVALID_FILE_ATTRIBUTES; i++) rest(100);
    rest(500);
    if (FAILED(D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &device, NULL, &context)) &&
        FAILED(D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_WARP, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &device, NULL, &context))) return printf("no device\n"), 1;
    IDXGIDevice *dxgi;
    IDXGIAdapter *adapter;
    ID3D11Device_QueryInterface(device, &IID_IDXGIDevice, (void **)&dxgi);
    IDXGIDevice_GetAdapter(dxgi, &adapter);
    IDXGIAdapter_GetParent(adapter, &IID_IDXGIFactory2, (void **)&factory);
    const DWORD layered = WS_EX_NOPARENTNOTIFY | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP;
    for (int turn = 0; turn < turns; turn++) {
        const int zero = strstr(how, "zero") != NULL;
        HWND w = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | (strstr(how, "top") ? WS_EX_NOREDIRECTIONBITMAP : 0), L"small", L"",
                                 WS_POPUP | (strstr(how, "clip") ? WS_CLIPCHILDREN : 0), 250, 250, zero ? 0 : 300, zero ? 0 : 200, back, NULL, NULL, NULL), on = w;
        if (strstr(how, "child")) on = CreateWindowExW(strstr(how, "noredir") ? layered : strstr(how, "bare") ? WS_EX_NOREDIRECTIONBITMAP : 0, L"inner", L"", WS_CHILD | WS_VISIBLE, 0, 0, 300, 200, w, NULL, NULL, NULL);
        if (strstr(how, "nest")) CreateWindowExW(0, L"nested", L"", WS_CHILD | WS_VISIBLE, 0, 0, 300, 200, on, NULL, NULL, NULL);
        if (strstr(how, "late")) ShowWindow(w, SW_SHOWNOACTIVATE), rest(100);
        IDXGISwapChain1 *chain;
        if (strstr(how, "grow")) {
            SetWindowPos(on, NULL, 0, 0, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE);
            chain = make(on, 64, 64, how), paint(chain, 0, 0, 0), rest(100);
        } else chain = make(on, 300, 200, how);
        if (zero) SetWindowPos(w, NULL, 0, 0, 300, 200, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        from = now(), last = 0xffffffff;
        printf("%s %s %d:", show_first ? "show" : "draw", how, turn);
        if (show_first) ShowWindow(w, SW_SHOWNOACTIVATE), STEP("show");
        watch(delay);
        if (strstr(how, "grow")) {
            SetWindowPos(on, NULL, 0, 0, 300, 200, SWP_NOZORDER | SWP_NOACTIVATE);
            IDXGISwapChain1_ResizeBuffers(chain, 2, 300, 200, DXGI_FORMAT_UNKNOWN, 0), STEP("grow");
        }
        paint(chain, 1, 0, 0), STEP("draw");
        if (!show_first) ShowWindow(w, SW_SHOWNOACTIVATE), STEP("show");
        if (strstr(how, "swap")) {
            watch(100), drop(chain), STEP("drop");
            watch(100), chain = make(on, 300, 200, how), STEP("make");
            watch(100), paint(chain, 0, 0, 1), STEP("draw");
        } else if (strstr(how, "park")) {
            watch(100), ShowWindow(w, SW_HIDE), STEP("hide");
            if (on != w) SetWindowPos(on, NULL, 0, 0, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE);
            drop(chain), chain = make(on, 64, 64, how), paint(chain, 0, 0, 0), STEP("park");
            watch(200);
            if (on != w) SetWindowPos(on, NULL, 0, 0, 300, 200, SWP_NOZORDER | SWP_NOACTIVATE);
            ShowWindow(w, SW_SHOWNOACTIVATE), STEP("show");
            watch(100), drop(chain), STEP("drop");
            watch(100), chain = make(on, 300, 200, how), STEP("make");
            watch(100), paint(chain, 0, 0, 1), STEP("draw");
        }
        if (strstr(how, "mini")) {
            watch(100), ShowWindow(w, SW_SHOWMINNOACTIVE), STEP("minimize");
            watch(100), paint(chain, 0, 0, 1), STEP("draw");
            watch(200), ShowWindow(w, SW_SHOWNOACTIVATE), STEP("restore");
        }
        watch(strstr(how, "fast") || strstr(how, "swap") || strstr(how, "park") ? 100 : 300);
        printf("\n");
        IDXGISwapChain1_Release(chain);
        DestroyWindow(w);
        rest(200);
    }
    return 0;
}
