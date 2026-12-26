// SPDX-License-Identifier: MIT
// DXGI 的「复制桌面」（文档「Desktop Duplication API」）：录屏、远程桌面、投屏的软件靠它拿屏幕。先问每个调用次序不对时答什么，
// 再看拿到的帧：大小、格式、一扇自己开的窗口的颜色、哪一块变了、光标。和机器有关的（分辨率、刷新率）只打印对不对得上。
// 编：x86_64-w64-mingw32-gcc -O2 -o duplicate.exe duplicate.c -ld3d11 -ldxgi -ldxguid -luser32 -lgdi32
#define COBJMACROS
#define INITGUID
#include <stdio.h>
#include <windows.h>
#include <d3d11.h>
#include <dxgi1_5.h>

static ID3D11Device *device;
static ID3D11DeviceContext *context;
static IDXGIOutputDuplication *dup;
static COLORREF color = RGB(200, 16, 32);

static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b)
{
    if (m == WM_PAINT) {
        PAINTSTRUCT ps;
        HBRUSH brush = CreateSolidBrush(color);
        RECT r;
        GetClientRect(w, &r);
        FillRect(BeginPaint(w, &ps), &r, brush);
        EndPaint(w, &ps);
        DeleteObject(brush);
        return 0;
    }
    return DefWindowProcA(w, m, a, b);
}

static void pump(DWORD ms)
{
    DWORD until = GetTickCount() + ms;
    for (MSG m; (int)(until - GetTickCount()) > 0; MsgWaitForMultipleObjects(0, 0, FALSE, 10, QS_ALLINPUT))
        while (PeekMessageA(&m, 0, 0, 0, PM_REMOVE)) DispatchMessageA(&m);
}

static DWORD pixel(IDXGIResource *resource, int x, int y)
{
    ID3D11Texture2D *from, *to;
    D3D11_TEXTURE2D_DESC d;
    D3D11_MAPPED_SUBRESOURCE map;
    DWORD out = 0xdeadbeef;
    IDXGIResource_QueryInterface(resource, &IID_ID3D11Texture2D, (void **)&from);
    ID3D11Texture2D_GetDesc(from, &d);
    d.Usage = D3D11_USAGE_STAGING;
    d.BindFlags = d.MiscFlags = 0;
    d.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    if (SUCCEEDED(ID3D11Device_CreateTexture2D(device, &d, 0, &to))) {
        ID3D11DeviceContext_CopyResource(context, (ID3D11Resource *)to, (ID3D11Resource *)from);
        if (SUCCEEDED(ID3D11DeviceContext_Map(context, (ID3D11Resource *)to, 0, D3D11_MAP_READ, 0, &map))) {
            out = *(DWORD *)((char *)map.pData + y * map.RowPitch + x * 4) & 0xffffff;
            ID3D11DeviceContext_Unmap(context, (ID3D11Resource *)to, 0);
        }
        ID3D11Texture2D_Release(to);
    }
    ID3D11Texture2D_Release(from);
    return out;
}

// 把攒着的都收掉，直到没有新的
static HRESULT drain(void)
{
    HRESULT hr = S_OK;
    for (int i = 0; i < 100; i++) {
        DXGI_OUTDUPL_FRAME_INFO info;
        IDXGIResource *resource = 0;
        pump(20);
        hr = IDXGIOutputDuplication_AcquireNextFrame(dup, 100, &info, &resource);
        if (FAILED(hr)) break;
        IDXGIResource_Release(resource);
        IDXGIOutputDuplication_ReleaseFrame(dup);
    }
    return hr;
}

int main(void)
{
    IDXGIFactory1 *factory;
    IDXGIAdapter *adapter;
    IDXGIOutput *output = 0;
    IDXGIOutput1 *output1;
    IDXGIOutput5 *output5 = 0;
    IDXGIOutputDuplication *more[8] = {0};
    IDXGIResource *resource = 0, *again = 0;
    DXGI_OUTPUT_DESC od;
    DXGI_OUTDUPL_DESC dd = {0};
    DXGI_OUTDUPL_FRAME_INFO info;
    DXGI_OUTDUPL_POINTER_SHAPE_INFO shape;
    DXGI_MAPPED_RECT mapped;
    static BYTE bytes[1 << 20];
    UINT need;
    HRESULT hr;

    setvbuf(stdout, 0, _IONBF, 0);
    CreateDXGIFactory1(&IID_IDXGIFactory1, (void **)&factory);
    for (UINT i = 0; !output && IDXGIFactory1_EnumAdapters(factory, i, &adapter) == S_OK; i++)
        if (IDXGIAdapter_EnumOutputs(adapter, 0, &output) == S_OK) break;
    if (!output) return printf("no output\n");
    hr = D3D11CreateDevice(adapter, D3D_DRIVER_TYPE_UNKNOWN, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &device, 0, &context);
    printf("device %08lx\n", hr);
    if (FAILED(hr)) return 1;
    IDXGIOutput_GetDesc(output, &od);
    printf("output1 %08lx\n", IDXGIOutput_QueryInterface(output, &IID_IDXGIOutput1, (void **)&output1));
    dup = (void *)1;
    hr = IDXGIOutput1_DuplicateOutput(output1, 0, &dup); printf("no device %08lx %d\n", hr, dup != 0);
    dup = (void *)1;

    WNDCLASSA c = { .lpfnWndProc = proc, .hInstance = GetModuleHandleA(0), .lpszClassName = "dup" };
    RegisterClassA(&c);
    SetCursorPos(700, 500);
    HWND w = CreateWindowExA(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, "dup", "dup", WS_POPUP | WS_VISIBLE, 200, 200, 160, 120, 0, 0, c.hInstance, 0);
    UpdateWindow(w);
    pump(500);

    hr = IDXGIOutput1_DuplicateOutput(output1, (IUnknown *)device, &dup); printf("duplicate %08lx\n", hr);
    if (FAILED(hr)) return 1;
    IDXGIOutputDuplication_GetDesc(dup, &dd);
    printf("desc size %d format %d rate %d rotation %d scan %d scaling %d in memory %d\n",
           dd.ModeDesc.Width == od.DesktopCoordinates.right - od.DesktopCoordinates.left && dd.ModeDesc.Height == od.DesktopCoordinates.bottom - od.DesktopCoordinates.top,
           dd.ModeDesc.Format, dd.ModeDesc.RefreshRate.Denominator && dd.ModeDesc.RefreshRate.Numerator / dd.ModeDesc.RefreshRate.Denominator >= 20,
           dd.Rotation, dd.ModeDesc.ScanlineOrdering, dd.ModeDesc.Scaling, dd.DesktopImageInSystemMemory);
    printf("before: release %08lx", IDXGIOutputDuplication_ReleaseFrame(dup));
    need = 77; hr = IDXGIOutputDuplication_GetFrameDirtyRects(dup, sizeof bytes, (RECT *)bytes, &need); printf(" dirty %08lx %u", hr, need);
    need = 77; hr = IDXGIOutputDuplication_GetFrameMoveRects(dup, sizeof bytes, (DXGI_OUTDUPL_MOVE_RECT *)bytes, &need); printf(" move %08lx %u", hr, need);
    need = 77; hr = IDXGIOutputDuplication_GetFramePointerShape(dup, sizeof bytes, bytes, &need, &shape); printf(" shape %08lx %u", hr, need);
    hr = IDXGIOutputDuplication_MapDesktopSurface(dup, &mapped); printf(" map %08lx unmap %08lx\n", hr, IDXGIOutputDuplication_UnMapDesktopSurface(dup));
    printf("nulls %08lx", IDXGIOutputDuplication_AcquireNextFrame(dup, 0, 0, &resource)); printf(" %08lx\n", IDXGIOutputDuplication_AcquireNextFrame(dup, 0, &info, 0));

    memset(&info, 0x55, sizeof info);
    hr = IDXGIOutputDuplication_AcquireNextFrame(dup, 2000, &info, &resource);
    printf("first %08lx presented %d mouse %d frames %d coalesced %d masked %d meta %d shape %d\n", hr, info.LastPresentTime.QuadPart != 0, info.LastMouseUpdateTime.QuadPart != 0,
           info.AccumulatedFrames, info.RectsCoalesced, info.ProtectedContentMaskedOut, info.TotalMetadataBufferSize, info.PointerShapeBufferSize != 0);
    if (FAILED(hr)) return 1;
    printf("pointer visible %d at %ld %ld\n", info.PointerPosition.Visible, info.PointerPosition.Position.x, info.PointerPosition.Position.y);
    {
        ID3D11Texture2D *t;
        ID3D11Device *whose;
        D3D11_TEXTURE2D_DESC d;
        IDXGIResource_QueryInterface(resource, &IID_ID3D11Texture2D, (void **)&t);
        ID3D11Texture2D_GetDesc(t, &d);
        ID3D11Texture2D_GetDevice(t, &whose);
        printf("texture size %d format %d mips %u array %u samples %u usage %d bind %x cpu %x misc %x mine %d\n", d.Width == dd.ModeDesc.Width && d.Height == dd.ModeDesc.Height, d.Format,
               d.MipLevels, d.ArraySize, d.SampleDesc.Count, d.Usage, d.BindFlags, d.CPUAccessFlags, d.MiscFlags, whose == device);
        ID3D11Device_Release(whose);
        ID3D11Texture2D_Release(t);
    }
    printf("window %06lx\n", pixel(resource, 280, 260));
    again = (void *)1; hr = IDXGIOutputDuplication_AcquireNextFrame(dup, 0, &info, &again); printf("acquire twice %08lx %d\n", hr, again != 0);
    hr = IDXGIOutputDuplication_MapDesktopSurface(dup, &mapped); printf("map %08lx unmap %08lx\n", hr, IDXGIOutputDuplication_UnMapDesktopSurface(dup));
    need = 77; hr = IDXGIOutputDuplication_GetFrameDirtyRects(dup, sizeof bytes, (RECT *)bytes, &need);
    printf("dirty %08lx %u whole %d\n", hr, need, need == 16 && ((RECT *)bytes)->right == (LONG)dd.ModeDesc.Width && ((RECT *)bytes)->bottom == (LONG)dd.ModeDesc.Height);
    need = 77; hr = IDXGIOutputDuplication_GetFrameMoveRects(dup, sizeof bytes, (DXGI_OUTDUPL_MOVE_RECT *)bytes, &need); printf("move %08lx %u\n", hr, need);
    need = 77; hr = IDXGIOutputDuplication_GetFramePointerShape(dup, 0, 0, &need, &shape); printf("shape small %08lx need %d\n", hr, need != 0 && need != 77);
    hr = IDXGIOutputDuplication_GetFramePointerShape(dup, sizeof bytes, bytes, &need, &shape);
    printf("shape %08lx need %u type %u size %u %u pitch %u hot %ld %ld\n", hr, need, shape.Type, shape.Width, shape.Height, shape.Pitch, shape.HotSpot.x, shape.HotSpot.y);
    IDXGIResource_Release(resource);
    printf("release %08lx", IDXGIOutputDuplication_ReleaseFrame(dup)); printf(" again %08lx\n", IDXGIOutputDuplication_ReleaseFrame(dup));

    printf("quiet %08lx\n", drain());
    resource = (void *)1; memset(&info, 0x55, sizeof info);
    { DWORD t = GetTickCount(); hr = IDXGIOutputDuplication_AcquireNextFrame(dup, 300, &info, &resource); t = GetTickCount() - t; printf("nothing new %08lx %d waited %d\n", hr, resource != 0, t >= 250 && t < 900); }
    { DWORD t = GetTickCount(); hr = IDXGIOutputDuplication_AcquireNextFrame(dup, 0, &info, &resource); t = GetTickCount() - t; printf("nothing at once %08lx waited %d\n", hr, t > 100); }

    color = RGB(8, 180, 40);
    InvalidateRect(w, 0, FALSE);
    UpdateWindow(w);
    hr = IDXGIOutputDuplication_AcquireNextFrame(dup, 2000, &info, &resource);
    printf("changed %08lx presented %d mouse %d frames %d meta %d shape %u\n", hr, info.LastPresentTime.QuadPart != 0, info.LastMouseUpdateTime.QuadPart != 0, info.AccumulatedFrames > 0, info.TotalMetadataBufferSize > 0, info.PointerShapeBufferSize);
    if (hr == S_OK) {
        RECT all = {0}, mine = {200, 200, 360, 320}, both;
        printf("now %06lx\n", pixel(resource, 280, 260));
        hr = IDXGIOutputDuplication_GetFrameDirtyRects(dup, sizeof bytes, (RECT *)bytes, &need);
        for (UINT i = 0; i < need / sizeof(RECT); i++) UnionRect(&all, &all, (RECT *)bytes + i);
        printf("dirty %08lx covers it %d only it %d\n", hr, IntersectRect(&both, &all, &mine) && EqualRect(&both, &mine), EqualRect(&all, &mine));
        need = 77; hr = IDXGIOutputDuplication_GetFramePointerShape(dup, sizeof bytes, bytes, &need, &shape); printf("same shape %08lx %u\n", hr, need);
        IDXGIResource_Release(resource);
        IDXGIOutputDuplication_ReleaseFrame(dup);
    }

    drain();
    SetCursorPos(640, 470);
    hr = IDXGIOutputDuplication_AcquireNextFrame(dup, 2000, &info, &resource);
    printf("mouse %08lx presented %d mouse %d frames %u meta %u resource %d\n", hr, info.LastPresentTime.QuadPart != 0, info.LastMouseUpdateTime.QuadPart != 0, info.AccumulatedFrames, info.TotalMetadataBufferSize, resource != 0);
    if (hr == S_OK) {
        printf("pointer visible %d at %ld %ld window %06lx\n", info.PointerPosition.Visible, info.PointerPosition.Position.x, info.PointerPosition.Position.y, pixel(resource, 280, 260));
        IDXGIResource_Release(resource);
        IDXGIOutputDuplication_ReleaseFrame(dup);
    }

    for (int i = 0; i < 6; i++) { hr = IDXGIOutput1_DuplicateOutput(output1, (IUnknown *)device, &more[i]); printf("another %d %08lx\n", i, hr); if (hr != S_OK) break; }
    for (int i = 0; i < 6; i++) if (more[i]) IDXGIOutputDuplication_Release(more[i]);
    printf("last release %lu\n", IDXGIOutputDuplication_Release(dup));
    printf("output5 %08lx\n", IDXGIOutput_QueryInterface(output, &IID_IDXGIOutput5, (void **)&output5));
    if (output5) {
        static const DXGI_FORMAT formats[] = {DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM}, odd[] = {DXGI_FORMAT_BC1_UNORM};
        for (int aware = 0; aware < 2; aware++) {
            if (aware) SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            struct { const char *name; UINT flags, count; const DXGI_FORMAT *formats; } t[] = {
                {"three", 0, 3, formats}, {"bgra", 0, 1, formats + 2}, {"float", 0, 1, formats}, {"none", 0, 0, formats}, {"null", 0, 1, 0}, {"flags", 1, 1, formats + 2}, {"odd", 0, 1, odd}};
            for (int i = 0; i < 7; i++) {
                dup = 0;
                hr = IDXGIOutput5_DuplicateOutput1(output5, (IUnknown *)device, t[i].flags, t[i].count, t[i].formats, &dup);
                printf("aware %d %s %08lx", aware, t[i].name, hr);
                if (hr == S_OK) {
                    IDXGIOutputDuplication_GetDesc(dup, &dd);
                    printf(" format %d", dd.ModeDesc.Format);
                    hr = IDXGIOutputDuplication_AcquireNextFrame(dup, 2000, &info, &resource);
                    printf(" frame %08lx", hr);
                    if (hr == S_OK) IDXGIResource_Release(resource);
                    IDXGIOutputDuplication_Release(dup);
                }
                printf("\n");
            }
        }
    }
    return 0;
}
