/* SPDX-License-Identifier: MIT
 * 「WM_PAINT」「GetUpdateRect」「IDXGISwapChain::ResizeBuffers」。
 * 一秒内超过九次就报错。无参数不声明，aware 为系统感知，mixed 只切建窗线程。
 * 第二个参数 gpu 另查真设备的交换链。 */
#define COBJMACROS
#include <windows.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <stdio.h>
static int paints, empties, failed;
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_PAINT) {
        RECT r;
        paints++;
        if (!GetUpdateRect(w, &r, FALSE)) empties++;
        ValidateRect(w, NULL);
        return 0;
    }
    return DefWindowProcW(w, m, a, b);
}
static void turn(const char *what, HWND w)
{
    DWORD t = GetTickCount(); MSG m; int all = 0;
    paints = empties = 0;
    while (GetTickCount() - t < 1000) {
        if (PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) { all++; DispatchMessageW(&m); } else Sleep(1);
    }
    RECT r, c; GetWindowRect(w, &r); GetClientRect(w, &c);
    printf("%s\tpaint=%d empty=%d msgs=%d win=%ld,%ld,%ld,%ld client=%ld,%ld\n", what, paints, empties, all, r.left, r.top, r.right, r.bottom, c.right, c.bottom);
    if (!w || paints > 9) failed = 1;
    fflush(stdout);
}
int main(int argc, char **argv)
{
    WNDCLASSW k = {0}; k.style = CS_OWNDC; k.lpfnWndProc = proc; k.lpszClassName = L"pl"; k.hInstance = GetModuleHandleW(0);
    if (argc > 1 && !strcmp(argv[1], "aware") && !SetProcessDPIAware()) return 2;
    if (argc > 1 && !strcmp(argv[1], "mixed") &&
        !SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) return 2;
    RegisterClassW(&k);
    printf("dpi\t%u screen=%d,%d\n", GetDpiForSystem(), GetSystemMetrics(0), GetSystemMetrics(1));
    HWND a = CreateWindowExW(0, L"pl", L"a", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 600, 400, 0, 0, 0, 0); turn("overlapped", a); DestroyWindow(a);
    a = CreateWindowExW(0, L"pl", L"b", WS_POPUP | WS_VISIBLE, 611, 321, 701, 441, 0, 0, 0, 0); turn("popup-odd", a);
    HRGN g = CreateRoundRectRgn(0, 0, 701, 441, 9, 9); SetWindowRgn(a, g, TRUE); turn("region", a);
    SetWindowPos(a, 0, 50, 51, 333, 222, SWP_NOZORDER); turn("moved", a);
    InvalidateRect(a, 0, TRUE); turn("invalid", a); DestroyWindow(a);
    a = CreateWindowExW(WS_EX_LAYERED, L"pl", L"c", WS_POPUP | WS_VISIBLE, 611, 321, 700, 440, 0, 0, 0, 0); SetLayeredWindowAttributes(a, 0, 200, LWA_ALPHA); turn("layered", a); DestroyWindow(a);
    if (argc < 3 || strcmp(argv[2], "gpu")) return failed;
    /* 只量 USER 时不装图形驱动。 */
    HMODULE d3d = LoadLibraryW(L"d3d11.dll");
    PFN_D3D11_CREATE_DEVICE_AND_SWAP_CHAIN create = d3d ?
        (void *)GetProcAddress(d3d, "D3D11CreateDeviceAndSwapChain") : NULL;
    if (!create) return 3;
    a = CreateWindowExW(0, L"pl", L"d", WS_POPUP | WS_VISIBLE, 610, 320, 700, 440, 0, 0, 0, 0);
    DXGI_SWAP_CHAIN_DESC d = {0}; d.BufferCount = 2; d.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM; d.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT; d.OutputWindow = a; d.SampleDesc.Count = 1; d.Windowed = TRUE; d.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
    IDXGISwapChain *s = 0; ID3D11Device *v = 0; ID3D11DeviceContext *x = 0;
    HRESULT h = create(0, D3D_DRIVER_TYPE_HARDWARE, 0, 0, 0, 0, D3D11_SDK_VERSION, &d, &s, &v, 0, &x);
    printf("d3d\t%08lx\n", h); turn("chain", a);
    if (FAILED(h) || !s) return 3;
    for (int pass = 0; pass < 2; pass++) {
        if (pass) {
            SetWindowPos(a, 0, 610, 320, 640, 400, SWP_NOZORDER);
            if (FAILED(IDXGISwapChain_ResizeBuffers(s, 0, 0, 0, 0, 0))) return 4;
        }
        RECT c;
        if (!GetClientRect(a, &c) || FAILED(IDXGISwapChain_GetDesc(s, &d))) return 5;
        printf("back\t%u,%u client=%ld,%ld\n", d.BufferDesc.Width, d.BufferDesc.Height, c.right, c.bottom);
        if (d.BufferDesc.Width != (UINT)c.right || d.BufferDesc.Height != (UINT)c.bottom) failed = 1;
        for (int i = 0; i < 5; i++) if (FAILED(IDXGISwapChain_Present(s, 1, 0))) return 6;
        turn(pass ? "resized" : "presented", a);
    }
    IDXGISwapChain_Release(s);
    ID3D11DeviceContext_Release(x);
    ID3D11Device_Release(v);
    DestroyWindow(a);
    FreeLibrary(d3d);
    return failed;
}
