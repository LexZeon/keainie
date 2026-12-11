/* 全屏探针（B80）：游戏常用的几种「全屏」在 Keainie 里是什么样。MIT。
 *
 *   fullscreen-probe outputs              不开窗口：列出 DXGI 报给游戏的显示器和显示模式、Windows 报的屏幕大小和工作区
 *   fullscreen-probe windowed-native [秒] 带标题栏、不能调大小、画面和屏幕一样大的窗口（CS2 第一次启动时就是这样）
 *   fullscreen-probe borderless [秒]      无边框、盖满主屏的窗口（游戏里的「全屏窗口」「无边框」）
 *   fullscreen-probe exclusive [秒]       DXGI 独占全屏（SetFullscreenState(TRUE)，游戏里的「全屏」）
 *
 * 最后加一个参数 aware：先声明「按显示器感知 DPI」（现代游戏大多这样），不加就是老程序那样不感知 DPI，
 * Retina 开着时 Wine 会把它放大（ADR 0033）。
 *
 * 开窗口的几种每秒 Present 一帧纯色，打印窗口位置、大小和全屏状态，最后一行 RESULT ok/bad。
 * Mac 那边窗口实际摆在哪、在不在菜单栏和 Dock 上面，用 CGWindowList 在外面看（BACKLOG 的 B80）。 */
#define COBJMACROS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d11.h>
#include <dxgi.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int fail(const char *what, HRESULT hr)
{
    printf("FAIL %s hr=0x%08lx\nRESULT bad\n", what, (unsigned long)hr);
    return 1;
}

static void print_rect(const char *name, RECT r)
{
    printf("%s=(%ld,%ld)-(%ld,%ld) %ldx%ld\n", name, r.left, r.top, r.right, r.bottom, r.right - r.left,
           r.bottom - r.top);
}

static void print_screen(void)
{
    printf("screen=%dx%d virtual=(%d,%d) %dx%d monitors=%d\n", GetSystemMetrics(SM_CXSCREEN),
           GetSystemMetrics(SM_CYSCREEN), GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN),
           GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN),
           GetSystemMetrics(SM_CMONITORS));
    RECT work;
    if (SystemParametersInfoW(SPI_GETWORKAREA, 0, &work, 0))
        print_rect("workarea", work);
    DEVMODEW dm = {0};
    dm.dmSize = sizeof(dm);
    if (EnumDisplaySettingsW(NULL, ENUM_CURRENT_SETTINGS, &dm))
        printf("current_mode=%lux%lu@%luHz\n", dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency);
}

static int outputs(void)
{
    print_screen();
    IDXGIFactory1 *f;
    HRESULT hr = CreateDXGIFactory1(&IID_IDXGIFactory1, (void **)&f);
    if (FAILED(hr))
        return fail("CreateDXGIFactory1", hr);
    IDXGIAdapter1 *ad;
    for (UINT a = 0; IDXGIFactory1_EnumAdapters1(f, a, &ad) == S_OK; a++) {
        DXGI_ADAPTER_DESC1 ades;
        char name[128] = "?";
        if (SUCCEEDED(IDXGIAdapter1_GetDesc1(ad, &ades)))
            WideCharToMultiByte(CP_UTF8, 0, ades.Description, -1, name, sizeof(name), NULL, NULL);
        printf("adapter %u: %s\n", a, name);
        IDXGIOutput *out;
        for (UINT o = 0; IDXGIAdapter1_EnumOutputs(ad, o, &out) == S_OK; o++) {
            DXGI_OUTPUT_DESC od;
            char dev[64] = "?";
            if (SUCCEEDED(IDXGIOutput_GetDesc(out, &od))) {
                WideCharToMultiByte(CP_UTF8, 0, od.DeviceName, -1, dev, sizeof(dev), NULL, NULL);
                printf("  output %u: %s attached=%d rotation=%d ", o, dev, od.AttachedToDesktop, od.Rotation);
                print_rect("desktop", od.DesktopCoordinates);
            }
            UINT n = 0;
            hr = IDXGIOutput_GetDisplayModeList(out, DXGI_FORMAT_R8G8B8A8_UNORM, 0, &n, NULL);
            DXGI_MODE_DESC *modes = n ? calloc(n, sizeof(*modes)) : NULL;
            if (SUCCEEDED(hr) && n)
                hr = IDXGIOutput_GetDisplayModeList(out, DXGI_FORMAT_R8G8B8A8_UNORM, 0, &n, modes);
            UINT dw = od.DesktopCoordinates.right - od.DesktopCoordinates.left;
            UINT dh = od.DesktopCoordinates.bottom - od.DesktopCoordinates.top;
            int has_desktop = 0;
            UINT maxw = 0, maxh = 0;
            for (UINT i = 0; SUCCEEDED(hr) && i < n; i++) {
                if (modes[i].Width == dw && modes[i].Height == dh)
                    has_desktop = 1;
                if (modes[i].Width * modes[i].Height > maxw * maxh) {
                    maxw = modes[i].Width;
                    maxh = modes[i].Height;
                }
            }
            printf("    modes hr=0x%08lx count=%u largest=%ux%u has_desktop_size=%d\n", (unsigned long)hr, n, maxw,
                   maxh, has_desktop);
            DXGI_MODE_DESC want = {dw, dh, {0, 0}, DXGI_FORMAT_R8G8B8A8_UNORM, 0, 0}, got = {0};
            hr = IDXGIOutput_FindClosestMatchingMode(out, &want, &got, NULL);
            printf("    closest_to_desktop hr=0x%08lx %ux%u@%u/%u\n", (unsigned long)hr, got.Width, got.Height,
                   got.RefreshRate.Numerator, got.RefreshRate.Denominator);
            free(modes);
            IDXGIOutput_Release(out);
        }
        IDXGIAdapter1_Release(ad);
    }
    IDXGIFactory1_Release(f);
    printf("dxgi=%s winemetal=%s\n", GetModuleHandleA("dxgi.dll") ? "loaded" : "no",
           GetModuleHandleA("winemetal.dll") ? "loaded" : "no");
    printf("RESULT ok\n");
    return 0;
}

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && !strcmp(argv[argc - 1], "aware")) {
        BOOL(WINAPI * set_ctx)(HANDLE) =
            (void *)GetProcAddress(GetModuleHandleA("user32.dll"), "SetProcessDpiAwarenessContext");
        printf("dpi_awareness=per_monitor_v2 set=%d\n", set_ctx && set_ctx((HANDLE)-4));
        argc--;
    } else {
        printf("dpi_awareness=unaware\n");
    }
    const char *mode = argc > 1 ? argv[1] : "outputs";
    double seconds = argc > 2 ? atof(argv[2]) : 6.0;
    if (!strcmp(mode, "outputs"))
        return outputs();
    int native = !strcmp(mode, "windowed-native"), borderless = !strcmp(mode, "borderless"),
        exclusive = !strcmp(mode, "exclusive");
    if (!native && !borderless && !exclusive) {
        printf("用法：fullscreen-probe outputs|windowed-native|borderless|exclusive [秒]\n");
        return 2;
    }
    print_screen();

    HINSTANCE inst = GetModuleHandleW(NULL);
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = DefWindowProcW;
    wc.hInstance = inst;
    wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
    wc.lpszClassName = L"keainie-fullscreen-probe";
    RegisterClassW(&wc);
    int sw = GetSystemMetrics(SM_CXSCREEN), sh = GetSystemMetrics(SM_CYSCREEN);
    DWORD style = borderless ? WS_POPUP : WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    RECT want = {0, 0, sw, sh};
    AdjustWindowRect(&want, style, FALSE);
    int x = borderless ? 0 : CW_USEDEFAULT, y = borderless ? 0 : CW_USEDEFAULT;
    HWND hwnd = CreateWindowW(L"keainie-fullscreen-probe", L"Keainie fullscreen probe", style | WS_VISIBLE, x, y,
                              want.right - want.left, want.bottom - want.top, NULL, NULL, inst, NULL);
    if (!hwnd)
        return fail("CreateWindow", HRESULT_FROM_WIN32(GetLastError()));

    DXGI_SWAP_CHAIN_DESC sd = {0};
    sd.BufferCount = 2;
    sd.BufferDesc.Width = sw;
    sd.BufferDesc.Height = sh;
    sd.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    sd.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    sd.OutputWindow = hwnd;
    sd.SampleDesc.Count = 1;
    sd.Windowed = TRUE;
    sd.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    sd.Flags = DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH;
    IDXGISwapChain *sc;
    ID3D11Device *dev;
    ID3D11DeviceContext *ctx;
    HRESULT hr = D3D11CreateDeviceAndSwapChain(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &sd,
                                               &sc, &dev, NULL, &ctx);
    if (FAILED(hr))
        return fail("D3D11CreateDeviceAndSwapChain", hr);
    if (exclusive) {
        hr = IDXGISwapChain_SetFullscreenState(sc, TRUE, NULL);
        printf("SetFullscreenState(TRUE) hr=0x%08lx\n", (unsigned long)hr);
        HRESULT rh = IDXGISwapChain_ResizeBuffers(sc, 0, 0, 0, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH);
        printf("ResizeBuffers hr=0x%08lx\n", (unsigned long)rh);
    }

    LARGE_INTEGER freq, t0, t;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&t0);
    unsigned frames = 0;
    double elapsed = 0;
    MSG msg;
    for (;;) {
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        QueryPerformanceCounter(&t);
        elapsed = (double)(t.QuadPart - t0.QuadPart) / (double)freq.QuadPart;
        if (elapsed >= seconds)
            break;
        ID3D11Texture2D *bb;
        ID3D11RenderTargetView *rtv;
        if (FAILED(hr = IDXGISwapChain_GetBuffer(sc, 0, &IID_ID3D11Texture2D, (void **)&bb)))
            return fail("GetBuffer", hr);
        if (FAILED(hr = ID3D11Device_CreateRenderTargetView(dev, (ID3D11Resource *)bb, NULL, &rtv)))
            return fail("CreateRenderTargetView", hr);
        const float color[4] = {0.1f, 0.2f + 0.1f * (frames % 2), 0.3f, 1.0f};
        ID3D11DeviceContext_ClearRenderTargetView(ctx, rtv, color);
        ID3D11RenderTargetView_Release(rtv);
        ID3D11Texture2D_Release(bb);
        if (FAILED(hr = IDXGISwapChain_Present(sc, 1, 0)))
            return fail("Present", hr);
        if (frames++ == 30) {
            /* 摆好以后报一次位置：Mac 那边这时候去看窗口 */
            RECT wr, cr;
            GetWindowRect(hwnd, &wr);
            GetClientRect(hwnd, &cr);
            print_rect("window", wr);
            print_rect("client", cr);
            BOOL fs = FALSE;
            IDXGISwapChain_GetFullscreenState(sc, &fs, NULL);
            printf("fullscreen_state=%d foreground=%d\n", fs, GetForegroundWindow() == hwnd);
        }
    }
    printf("frames=%u seconds=%.2f fps=%.1f\n", frames, elapsed, elapsed > 0 ? frames / elapsed : 0.0);
    if (exclusive)
        IDXGISwapChain_SetFullscreenState(sc, FALSE, NULL);
    IDXGISwapChain_Release(sc);
    DestroyWindow(hwnd);
    printf("RESULT %s\n", frames > 30 ? "ok" : "bad");
    return frames > 30 ? 0 : 1;
}
