/* d3d9-probe：Keainie 的 D3D9 冒烟测试和帧率探针（MIT）。输出格式和 d3d11-probe 一致。
 *
 * 开一个窗口（默认 1280x720，可以用第 2、3 个参数指定宽高），用固定管线画旋转三角形若干秒（默认 5 秒，不等垂直同步），然后输出：
 *   adapter=… vs=… ps=…   显卡和设备报告的最高着色器版本
 *   frames= seconds= fps=
 *   center= corner=        画一帧（角度 0）后读回后台缓冲：角落应是清屏色 26,51,77，中心应是三角形的颜色
 *   wined3d= winevulkan=   进程里加载了哪条路线（wined3d 走 OpenGL；DXVK 会加载 winevulkan）
 *   RESULT ok|bad
 * 用法：d3d9-probe.exe [秒数 [宽 高]]
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d9.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

struct vtx {
    float x, y, z, rhw;
    DWORD color;
};
#define VTX_FVF (D3DFVF_XYZRHW | D3DFVF_DIFFUSE)

static int fail(const char *what, HRESULT hr)
{
    printf("FAIL %s hr=0x%08lx\nRESULT bad\n", what, (unsigned long)hr);
    return 2;
}

/* 和 d3d11-probe 同一个三角形，换算成屏幕坐标（预变换顶点，不经过顶点着色器）。 */
static void triangle(struct vtx *v, float angle, UINT w, UINT h)
{
    static const float px[3] = {0.0f, 0.6f, -0.6f}, py[3] = {0.7f, -0.5f, -0.5f};
    static const DWORD col[3] = {0xffff0000, 0xff00ff00, 0xff0000ff};
    float s = sinf(angle), k = cosf(angle);
    for (int i = 0; i < 3; i++) {
        float x = px[i] * k - py[i] * s, y = px[i] * s + py[i] * k;
        v[i].x = (x * 0.5f + 0.5f) * (float)w;
        v[i].y = (0.5f - y * 0.5f) * (float)h;
        v[i].z = 0.5f;
        v[i].rhw = 1.0f;
        v[i].color = col[i];
    }
}

static HRESULT draw(IDirect3DDevice9 *dev, float angle, UINT w, UINT h)
{
    struct vtx v[3];
    triangle(v, angle, w, h);
    IDirect3DDevice9_Clear(dev, 0, NULL, D3DCLEAR_TARGET, D3DCOLOR_XRGB(26, 51, 77), 1.0f, 0);
    HRESULT hr = IDirect3DDevice9_BeginScene(dev);
    if (FAILED(hr))
        return hr;
    IDirect3DDevice9_SetFVF(dev, VTX_FVF);
    IDirect3DDevice9_DrawPrimitiveUP(dev, D3DPT_TRIANGLELIST, 1, v, sizeof(struct vtx));
    return IDirect3DDevice9_EndScene(dev);
}

int main(int argc, char **argv)
{
    double seconds = argc > 1 ? atof(argv[1]) : 5.0;
    setvbuf(stdout, NULL, _IONBF, 0); /* 卡住时也能看到已经走到哪一步 */
    HINSTANCE inst = GetModuleHandleW(NULL);
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = DefWindowProcW;
    wc.hInstance = inst;
    wc.lpszClassName = L"keainie-probe9";
    RegisterClassW(&wc);
    LONG want_w = argc > 3 ? atol(argv[2]) : 1280, want_h = argc > 3 ? atol(argv[3]) : 720;
    RECT want = {0, 0, want_w, want_h};
    AdjustWindowRect(&want, WS_OVERLAPPEDWINDOW, FALSE);
    HWND hwnd = CreateWindowW(L"keainie-probe9", L"Keainie D3D9 probe", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 80, 80,
                              want.right - want.left, want.bottom - want.top, NULL, NULL, inst, NULL);
    RECT rc;
    GetClientRect(hwnd, &rc);
    UINT w = rc.right - rc.left, h = rc.bottom - rc.top;

    IDirect3D9 *d3d = Direct3DCreate9(D3D_SDK_VERSION);
    if (!d3d)
        return fail("Direct3DCreate9", E_FAIL);
    D3DADAPTER_IDENTIFIER9 id;
    D3DCAPS9 caps;
    if (FAILED(IDirect3D9_GetAdapterIdentifier(d3d, D3DADAPTER_DEFAULT, 0, &id)))
        lstrcpyA(id.Description, "?");
    HRESULT hr = IDirect3D9_GetDeviceCaps(d3d, D3DADAPTER_DEFAULT, D3DDEVTYPE_HAL, &caps);
    if (FAILED(hr))
        return fail("GetDeviceCaps", hr);
    printf("adapter=%s vs=%lu.%lu ps=%lu.%lu size=%ux%u\n", id.Description,
           (unsigned long)D3DSHADER_VERSION_MAJOR(caps.VertexShaderVersion),
           (unsigned long)D3DSHADER_VERSION_MINOR(caps.VertexShaderVersion),
           (unsigned long)D3DSHADER_VERSION_MAJOR(caps.PixelShaderVersion),
           (unsigned long)D3DSHADER_VERSION_MINOR(caps.PixelShaderVersion), w, h);

    D3DPRESENT_PARAMETERS pp = {0};
    pp.BackBufferWidth = w;
    pp.BackBufferHeight = h;
    pp.BackBufferFormat = D3DFMT_X8R8G8B8;
    pp.BackBufferCount = 1;
    pp.SwapEffect = D3DSWAPEFFECT_DISCARD;
    pp.hDeviceWindow = hwnd;
    pp.Windowed = TRUE;
    pp.PresentationInterval = D3DPRESENT_INTERVAL_IMMEDIATE;
    IDirect3DDevice9 *dev;
    hr = IDirect3D9_CreateDevice(d3d, D3DADAPTER_DEFAULT, D3DDEVTYPE_HAL, hwnd, D3DCREATE_HARDWARE_VERTEXPROCESSING, &pp,
                                 &dev);
    if (FAILED(hr))
        return fail("CreateDevice", hr);
    IDirect3DDevice9_SetRenderState(dev, D3DRS_CULLMODE, D3DCULL_NONE);
    IDirect3DDevice9_SetRenderState(dev, D3DRS_LIGHTING, FALSE);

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
        if (FAILED(hr = draw(dev, (float)elapsed, w, h)))
            return fail("draw", hr);
        if (FAILED(hr = IDirect3DDevice9_Present(dev, NULL, NULL, NULL, NULL)))
            return fail("Present", hr);
        frames++;
    }
    printf("frames=%u seconds=%.2f fps=%.1f\n", frames, elapsed, elapsed > 0 ? frames / elapsed : 0.0);

    /* 画一帧（角度 0）不呈现，把后台缓冲拷到内存里的表面读回像素。 */
    if (FAILED(hr = draw(dev, 0.0f, w, h)))
        return fail("draw(readback)", hr);
    IDirect3DSurface9 *bb, *sys;
    if (FAILED(hr = IDirect3DDevice9_GetBackBuffer(dev, 0, 0, D3DBACKBUFFER_TYPE_MONO, &bb)))
        return fail("GetBackBuffer", hr);
    if (FAILED(hr = IDirect3DDevice9_CreateOffscreenPlainSurface(dev, w, h, D3DFMT_X8R8G8B8, D3DPOOL_SYSTEMMEM, &sys,
                                                                 NULL)))
        return fail("CreateOffscreenPlainSurface", hr);
    if (FAILED(hr = IDirect3DDevice9_GetRenderTargetData(dev, bb, sys)))
        return fail("GetRenderTargetData", hr);
    D3DLOCKED_RECT lr;
    if (FAILED(hr = IDirect3DSurface9_LockRect(sys, &lr, NULL, D3DLOCK_READONLY)))
        return fail("LockRect", hr);
    /* X8R8G8B8 在内存里是 B、G、R、X。 */
    const unsigned char *center = (const unsigned char *)lr.pBits + (h / 2) * lr.Pitch + (w / 2) * 4;
    const unsigned char *corner = (const unsigned char *)lr.pBits + 2 * lr.Pitch + 2 * 4;
    printf("center=%u,%u,%u corner=%u,%u,%u\n", center[2], center[1], center[0], corner[2], corner[1], corner[0]);
    int corner_ok = abs(corner[2] - 26) <= 1 && abs(corner[1] - 51) <= 1 && abs(corner[0] - 77) <= 1;
    int center_ok = !(abs(center[2] - 26) <= 1 && abs(center[1] - 51) <= 1 && abs(center[0] - 77) <= 1);
    IDirect3DSurface9_UnlockRect(sys);

    printf("wined3d=%s winevulkan=%s\n", GetModuleHandleA("wined3d.dll") ? "loaded" : "no",
           GetModuleHandleA("winevulkan.dll") ? "loaded" : "no");
    int ok = corner_ok && center_ok && frames > 0;
    printf("RESULT %s\n", ok ? "ok" : "bad");
    fflush(stdout);
    DestroyWindow(hwnd);
    return ok ? 0 : 1;
}
