/* SPDX-License-Identifier: LGPL-2.1-or-later */
/* 子窗口上的 D3D 画面在屏幕上露出哪几块：浏览器内核、录屏的预览、三维看图的都这样画。
 * 每一步以后从屏幕上每 40 点取一点，一行一串字母：r 父窗口、g 子窗口的 D3D、y 套在里头的 D3D、b 盖在上面的普通窗口、
 * w 另一扇顶层窗口、. 别的。
 * 参数 `wait`：每一步说完停住，等标准输入来一行再往下走（childview.py 拿它对真的 Mac 窗口的截图）。
 * 库：-ld3d11 -ldxgi -ldwmapi -lgdi32 -luser32 */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <d3d11.h>
#include <dwmapi.h>
#include <stdio.h>
#include <string.h>

enum { WIDE = 400, HIGH = 280, STEP = 40 };
static ID3D11Device *device;
static ID3D11DeviceContext *context;
static IDXGIFactory *factory;
static HWND top, other;
static int waits;

struct view {
    HWND hwnd;
    IDXGISwapChain *chain;
    float color[4];
};

static LRESULT CALLBACK proc(HWND hwnd, UINT message, WPARAM wparam, LPARAM lparam) {
    if (message == WM_NCCREATE) /* 建的时候就露着的，建完以前已经擦过一遍 */
        SetWindowLongPtrA(hwnd, GWLP_USERDATA, (LONG_PTR)((CREATESTRUCTA *)lparam)->lpCreateParams);
    if (message == WM_ERASEBKGND) {
        RECT rect;
        COLORREF color = (COLORREF)GetWindowLongPtrA(hwnd, GWLP_USERDATA);
        if (color == CLR_NONE) return 1; /* D3D 画的，GDI 不擦 */
        HBRUSH brush = CreateSolidBrush(color);
        GetClientRect(hwnd, &rect);
        FillRect((HDC)wparam, &rect, brush);
        DeleteObject(brush);
        return 1;
    }
    return DefWindowProcA(hwnd, message, wparam, lparam);
}

static DWORD top_style = WS_POPUP | WS_CLIPCHILDREN;

static HWND make(HWND parent, int x, int y, int w, int h, COLORREF color) {
    DWORD style = parent ? WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS : top_style;
    HWND hwnd = CreateWindowExA(parent ? 0 : WS_EX_TOPMOST, "childview", "childview", style, x, y, w, h, parent, NULL,
                                GetModuleHandleA(NULL), (void *)(ULONG_PTR)color);
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    return hwnd;
}

static DXGI_SWAP_EFFECT effect = DXGI_SWAP_EFFECT_DISCARD;

static struct view view(HWND parent, int x, int y, int w, int h, float r, float g, float b) {
    struct view v = {.color = {r, g, b, 1}};
    DXGI_SWAP_CHAIN_DESC desc = {.BufferDesc.Format = DXGI_FORMAT_B8G8R8A8_UNORM, .SampleDesc.Count = 1,
                                 .BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT, .BufferCount = effect == DXGI_SWAP_EFFECT_DISCARD ? 1 : 2, .Windowed = TRUE,
                                 .SwapEffect = effect};
    v.hwnd = make(parent, x, y, w, h, CLR_NONE);
    desc.OutputWindow = v.hwnd;
    HRESULT hr = IDXGIFactory_CreateSwapChain(factory, (IUnknown *)device, &desc, &v.chain);
    if (FAILED(hr)) printf("交换链 %08lx\n", (unsigned long)hr);
    return v;
}

static void draw(struct view *v) {
    ID3D11Texture2D *back = NULL;
    ID3D11RenderTargetView *target = NULL;
    if (!v->chain) return;
    if (FAILED(IDXGISwapChain_GetBuffer(v->chain, 0, &IID_ID3D11Texture2D, (void **)&back))) return;
    if (SUCCEEDED(ID3D11Device_CreateRenderTargetView(device, (ID3D11Resource *)back, NULL, &target))) {
        ID3D11DeviceContext_ClearRenderTargetView(context, target, v->color);
        ID3D11RenderTargetView_Release(target);
    }
    ID3D11Texture2D_Release(back);
    IDXGISwapChain_Present(v->chain, 0, 0);
}

static void pump(int ms) {
    DWORD end = GetTickCount() + ms;
    MSG msg;
    do {
        while (PeekMessageA(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&msg);
        Sleep(5);
    } while ((LONG)(end - GetTickCount()) > 0);
}

static char letter(COLORREF c) {
    int r = GetRValue(c) > 128, g = GetGValue(c) > 128, b = GetBValue(c) > 128;
    static const char names[] = {'.', 'r', 'g', 'y', 'b', '.', '.', 'w'};
    return names[r | g << 1 | b << 2];
}

static void say(const char *name, struct view *a, struct view *b) {
    HDC screen, memory;
    HBITMAP bitmap;
    RECT at;
    int i, x, y;
    for (i = 0; i < 3; i++) {
        if (a) draw(a);
        if (b) draw(b);
        pump(40);
    }
    DwmFlush();
    screen = GetDC(NULL);
    memory = CreateCompatibleDC(screen);
    bitmap = CreateCompatibleBitmap(screen, WIDE, HIGH);
    SelectObject(memory, bitmap);
    for (i = 0; i < (other ? 2 : 1); i++) {
        GetWindowRect(i ? other : top, &at);
        BitBlt(memory, 0, 0, WIDE, HIGH, screen, at.left, at.top, SRCCOPY);
        for (y = STEP / 2; y < HIGH; y += STEP) {
            char row[WIDE / STEP + 1] = "";
            for (x = STEP / 2; x < WIDE; x += STEP) row[x / STEP] = letter(GetPixel(memory, x, y));
            printf("%s%s\t%d\t%s\n", name, i ? " 另一扇" : "", y / STEP, row);
        }
    }
    DeleteDC(memory);
    DeleteObject(bitmap);
    ReleaseDC(NULL, screen);
    if (waits) {
        char line[16];
        printf("==%s\n", name);
        fflush(stdout);
        if (!fgets(line, sizeof line, stdin)) ExitProcess(1);
    }
}

int main(int argc, char **argv) {
    WNDCLASSA class = {.lpfnWndProc = proc, .hInstance = GetModuleHandleA(NULL), .lpszClassName = "childview"};
    struct view a, deep;
    HWND cover;
    HRESULT hr;
    char again[64];
    int i;
    waits = argc > 1 && !strcmp(argv[1], "wait");
    SetProcessDPIAware();
    RegisterClassA(&class);
    hr = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0,
                           D3D11_SDK_VERSION, &device, NULL, &context);
    if (FAILED(hr))
        hr = D3D11CreateDevice(NULL, D3D_DRIVER_TYPE_WARP, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0,
                               D3D11_SDK_VERSION, &device, NULL, &context);
    if (FAILED(hr) || FAILED(CreateDXGIFactory(&IID_IDXGIFactory, (void **)&factory))) {
        printf("没有 D3D11 %08lx\n", (unsigned long)hr);
        return 1;
    }
    top = make(NULL, 100, 100, WIDE, HIGH, RGB(255, 0, 0));
    a = view(top, 40, 40, 200, 120, 0, 1, 0);
    say("建", &a, NULL);

    cover = make(top, 160, 80, 120, 120, RGB(0, 0, 255));
    SetWindowPos(cover, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    say("盖住一角", &a, NULL);
    SetWindowPos(a.hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    say("提到上面", &a, NULL);
    DestroyWindow(cover);
    say("盖的没了", &a, NULL);

    SetWindowPos(a.hwnd, NULL, 160, 120, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    say("挪", &a, NULL);
    SetWindowPos(a.hwnd, NULL, 0, 0, 320, 160, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    IDXGISwapChain_ResizeBuffers(a.chain, 0, 0, 0, DXGI_FORMAT_UNKNOWN, 0);
    say("改大出了边", &a, NULL);
    SetWindowPos(a.hwnd, NULL, -40, -40, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    say("左上出了边", &a, NULL);
    SetWindowPos(top, NULL, 160, 140, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    say("挪顶层的", &a, NULL);

    ShowWindow(a.hwnd, SW_HIDE);
    say("藏", NULL, NULL);
    ShowWindow(a.hwnd, SW_SHOWNOACTIVATE);
    say("露", &a, NULL);

    SetWindowLongA(a.hwnd, GWL_STYLE, GetWindowLongA(a.hwnd, GWL_STYLE) | WS_CLIPCHILDREN);
    deep = view(a.hwnd, 120, 80, 80, 80, 1, 1, 0);
    say("里头再套一个", &a, &deep);
    SetWindowPos(a.hwnd, NULL, 40, 40, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    say("一起挪", &a, &deep);
    IDXGISwapChain_Release(deep.chain);
    DestroyWindow(deep.hwnd);
    say("里头的没了", &a, NULL);

    SetWindowRgn(a.hwnd, CreateRectRgn(0, 0, 120, 160), TRUE);
    say("只剩左边一截", &a, NULL);
    SetWindowRgn(a.hwnd, NULL, TRUE);
    say("又是整块", &a, NULL);

    other = make(NULL, 560, 140, WIDE, HIGH, RGB(255, 255, 255));
    SetParent(a.hwnd, other);
    say("换到别的窗口", &a, NULL);
    SetParent(a.hwnd, top);
    say("换回来", &a, NULL);
    IDXGISwapChain_Release(a.chain);
    DestroyWindow(a.hwnd);
    say("没了", NULL, NULL);
    DestroyWindow(other);
    DestroyWindow(top);
    other = NULL;

    /* D3D 画在顶层窗口自己上，上面有普通的子窗口：交换链两种换法、带不带 WS_CLIPCHILDREN */
    for (i = 0; i < 4; i++) {
        static const char *const names[] = {"自己画 裁", "自己画 不裁", "自己画 翻 裁", "自己画 翻 不裁"};
        effect = i < 2 ? DXGI_SWAP_EFFECT_DISCARD : DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
        top_style = i % 2 ? WS_POPUP : WS_POPUP | WS_CLIPCHILDREN;
        a = view(NULL, 100, 100, WIDE, HIGH, 0, 1, 0);
        top = a.hwnd;
        cover = make(top, 80, 80, 120, 80, RGB(0, 0, 255));
        say(names[i], &a, NULL);
        RedrawWindow(cover, NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW);
        snprintf(again, sizeof again, "%s 子窗口又画", names[i]);
        say(again, NULL, NULL);
        IDXGISwapChain_Release(a.chain);
        DestroyWindow(top);
    }
    /* 子窗口上用翻的那种，兄弟盖着一角 */
    top_style = WS_POPUP | WS_CLIPCHILDREN;
    top = make(NULL, 100, 100, WIDE, HIGH, RGB(255, 0, 0));
    a = view(top, 40, 40, 200, 120, 0, 1, 0);
    cover = make(top, 160, 80, 120, 120, RGB(0, 0, 255));
    SetWindowPos(cover, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    say("翻的 盖住一角", &a, NULL);
    return 0;
}
