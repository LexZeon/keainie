/* SPDX-License-Identifier: MIT
 * 显卡画的窗口（OpenGL、Direct3D 11 的两种交换链、Direct3D 9）要「模糊背后」或者整扇玻璃时，画布上带透明度的地方看见什么。
 * 一次清成一种颜色、换上来、在屏幕上读一点。带透明度的画布：GLFW 的 GLFW_TRANSPARENT_FRAMEBUFFER、SDL、GTK 4 都这么开。
 * 编译：x86_64-w64-mingw32-gcc -O1 -static glasspaint.c -ldwmapi -lgdi32 -luser32 -lopengl32 -ld3d11 -ld3d9 -ldxguid -luuid */
#define COBJMACROS
#define WINVER 0x0A00
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <dwmapi.h>
#include <d3d11.h>
#include <dxgi1_3.h>
#include <d3d9.h>
#include <GL/gl.h>
#include <stdio.h>
#include <string.h>

static HWND under;
static BOOL whole;
static COLORREF back = RGB(0x20, 0x40, 0x60);

static LRESULT CALLBACK plain(HWND w, UINT m, WPARAM wp, LPARAM lp)
{
    if (m == WM_PAINT) { PAINTSTRUCT p; HDC d = BeginPaint(w, &p); if (w == under) { RECT r = {0, 0, 600, 600}; HBRUSH b = CreateSolidBrush(back); FillRect(d, &r, b); DeleteObject(b); } EndPaint(w, &p); return 0; }
    if (m == WM_ERASEBKGND && w != under) return 1;
    if (m == WM_NCCALCSIZE && whole && w != under) return 0;
    return DefWindowProcW(w, m, wp, lp);
}
static void pump(int ms) { DWORD end = GetTickCount() + ms; MSG m; do { while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m); Sleep(5); } while (GetTickCount() < end); }
static unsigned long pixel(int x, int y) { HDC d = GetDC(NULL); COLORREF c = GetPixel(d, x, y); ReleaseDC(NULL, d); return (unsigned long)c; }
static unsigned long at(HWND w, int x, int y)
{
    POINT p = {x, y}; unsigned long a, b = 0; int i;
    ClientToScreen(w, &p);
    for (i = 0; i < 20; i++) { a = pixel(p.x, p.y); pump(40); b = pixel(p.x, p.y); if (a == b && i > 1) break; }
    return b;
}
static const char *who(HWND w, int x, int y) { POINT p = {x, y}; HWND h; ClientToScreen(w, &p); h = WindowFromPoint(p); return h == w ? "me" : h == under ? "under" : h ? "other" : "none"; }
static HWND make(DWORD ex, DWORD style, int cx, int cy)
{
    HWND w = CreateWindowExW(ex | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, L"KeainieGlass", L"g", style, 120, 120, cx, cy, NULL, NULL, GetModuleHandleW(NULL), NULL);
    ShowWindow(w, SW_SHOWNOACTIVATE); pump(400); return w; /* 等打开的动画放完 */
}
static HRESULT sheet(HWND w, int l, int r, int t, int b) { MARGINS m = {l, r, t, b}; return DwmExtendFrameIntoClientArea(w, &m); }
static void set_back(COLORREF c) { back = c; InvalidateRect(under, NULL, FALSE); UpdateWindow(under); pump(80); }


static HRESULT blur(HWND w, BOOL on)
{
    DWM_BLURBEHIND bb = {.dwFlags = DWM_BB_ENABLE | DWM_BB_BLURREGION, .fEnable = on, .hRgnBlur = CreateRectRgn(0, 0, -1, -1)};
    HRESULT hr = DwmEnableBlurBehindWindow(w, &bb);
    DeleteObject(bb.hRgnBlur);
    return hr;
}


/* 预乘的：全透明，半透明的红，不透明的绿，颜色比透明度大的，几乎透明的黑 */
static const float COLORS[5][4] = {{0, 0, 0, 0}, {0.5f, 0, 0, 0.5f}, {0, 1, 0, 1}, {1, 1, 1, 0.25f}, {0, 0, 0, 0.25f}};

static void look(const char *how, const char *glass, HWND w, void (*show)(const float *))
{
    printf("%s_%s\t", how, glass);
    for (int i = 0; i < 5; i++) {
        for (int n = 0; n < 4; n++) { show(COLORS[i]); pump(20); }
        printf("%s%06lX", i ? " " : "", at(w, 40, 40));
    }
    printf(" point=%s\n", who(w, 40, 40));
}
static BOOL only_sheet; /* 一直没要过模糊的 */
static void glasses(const char *how, HWND w, void (*show)(const float *))
{
    look(how, "plain", w, show);
    if (only_sheet) {
        sheet(w, -1, -1, -1, -1); look(how, "sheet", w, show);
        sheet(w, 0, 0, 20, 0); look(how, "above", w, show);
        sheet(w, 0, 0, 0, 0); look(how, "none", w, show);
        return;
    }
    blur(w, TRUE); look(how, "blur", w, show);
    blur(w, FALSE); look(how, "refused", w, show);
    DwmEnableBlurBehindWindow(w, &(DWM_BLURBEHIND){.dwFlags = DWM_BB_ENABLE}); look(how, "off", w, show);
}

static HDC gl_dc;
static void gl_show(const float *c) { glClearColor(c[0], c[1], c[2], c[3]); glClear(GL_COLOR_BUFFER_BIT); SwapBuffers(gl_dc); }
static void gl(HWND w, int alpha)
{
    PIXELFORMATDESCRIPTOR p = {.nSize = sizeof p, .nVersion = 1, .dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER, .iPixelType = PFD_TYPE_RGBA, .cColorBits = 32, .cAlphaBits = alpha};
    HGLRC rc;
    gl_dc = GetDC(w);
    SetPixelFormat(gl_dc, ChoosePixelFormat(gl_dc, &p), &p);
    rc = wglCreateContext(gl_dc); wglMakeCurrent(gl_dc, rc);
    glasses(alpha ? "gl" : "glbare", w, gl_show);
    wglMakeCurrent(NULL, NULL); wglDeleteContext(rc);
}

static IDXGISwapChain *chain; static ID3D11Device *dev; static ID3D11DeviceContext *ctx;
static void d3d_show(const float *c)
{
    ID3D11Texture2D *t; ID3D11RenderTargetView *v;
    IDXGISwapChain_GetBuffer(chain, 0, &IID_ID3D11Texture2D, (void **)&t);
    ID3D11Device_CreateRenderTargetView(dev, (ID3D11Resource *)t, NULL, &v);
    ID3D11DeviceContext_ClearRenderTargetView(ctx, v, c);
    ID3D11RenderTargetView_Release(v); ID3D11Texture2D_Release(t);
    IDXGISwapChain_Present(chain, 0, 0);
}
static void d3d(HWND w, const char *how, DXGI_SWAP_EFFECT effect, int count)
{
    DXGI_SWAP_CHAIN_DESC d = {.BufferDesc = {.Format = DXGI_FORMAT_B8G8R8A8_UNORM}, .SampleDesc = {1, 0}, .BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT, .BufferCount = count, .OutputWindow = w, .Windowed = TRUE, .SwapEffect = effect};
    HRESULT hr = D3D11CreateDeviceAndSwapChain(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &d, &chain, &dev, NULL, &ctx);
    if (FAILED(hr)) hr = D3D11CreateDeviceAndSwapChain(NULL, D3D_DRIVER_TYPE_WARP, NULL, D3D11_CREATE_DEVICE_BGRA_SUPPORT, NULL, 0, D3D11_SDK_VERSION, &d, &chain, &dev, NULL, &ctx);
    if (FAILED(hr)) { printf("%s\t%08lx\n", how, hr); return; }
    glasses(how, w, d3d_show);
}

static IDirect3DDevice9 *nine;
static void nine_show(const float *c)
{
    IDirect3DDevice9_Clear(nine, 0, NULL, D3DCLEAR_TARGET, D3DCOLOR_COLORVALUE(c[0], c[1], c[2], c[3]), 1, 0);
    IDirect3DDevice9_Present(nine, NULL, NULL, NULL, NULL);
}
static void d3d9(HWND w, const char *how, D3DFORMAT format)
{
    IDirect3D9 *d = Direct3DCreate9(D3D_SDK_VERSION);
    D3DPRESENT_PARAMETERS p = {.BackBufferFormat = format, .BackBufferCount = 1, .SwapEffect = D3DSWAPEFFECT_DISCARD, .hDeviceWindow = w, .Windowed = TRUE, .PresentationInterval = D3DPRESENT_INTERVAL_IMMEDIATE};
    HRESULT hr = IDirect3D9_CreateDevice(d, 0, D3DDEVTYPE_HAL, w, D3DCREATE_SOFTWARE_VERTEXPROCESSING, &p, &nine);
    if (FAILED(hr)) { printf("%s\t%08lx\n", how, hr); return; }
    glasses(how, w, nine_show);
}

int main(int argc, char **argv)
{
    const char *what = argc > 1 ? argv[1] : "gl";
    DWORD style = strstr(what, "-framed") ? WS_OVERLAPPEDWINDOW : WS_POPUP;
    only_sheet = strstr(what, "-sheet") != NULL;
    WNDCLASSW c = {.lpfnWndProc = plain, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"KeainieGlass", .style = CS_OWNDC};
    HWND w;
    setvbuf(stdout, NULL, _IONBF, 0);
    c.hCursor = LoadCursorW(NULL, (WCHAR *)IDC_ARROW);
    RegisterClassW(&c);
    under = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, L"KeainieGlass", L"u", WS_POPUP, 80, 80, 500, 400, NULL, NULL, c.hInstance, NULL);
    ShowWindow(under, SW_SHOWNOACTIVATE); pump(200);
    w = make(0, style, 260, 160);
    if (!strncmp(what, "glbare", 6)) gl(w, 0);
    else if (!strncmp(what, "gl", 2)) gl(w, 8);
    else if (!strncmp(what, "blt", 3)) d3d(w, "blt", DXGI_SWAP_EFFECT_DISCARD, 1);
    else if (!strncmp(what, "flip", 4)) d3d(w, "flip", DXGI_SWAP_EFFECT_FLIP_DISCARD, 2);
    else if (!strncmp(what, "ninex", 5)) d3d9(w, "ninex", D3DFMT_X8R8G8B8);
    else if (!strncmp(what, "nine", 4)) d3d9(w, "nine", D3DFMT_A8R8G8B8);
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
