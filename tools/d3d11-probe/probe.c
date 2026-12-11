/* d3d11-probe：Keainie 的 D3D11 冒烟测试和帧率探针（MIT）。
 *
 * 开一个窗口（默认 1280x720，可以用第 2、3 个参数指定宽高），画旋转三角形若干秒（默认 5 秒，不等垂直同步），然后输出：
 *   adapter=… feature_level=…   DXGI 报告的显卡和实际拿到的 D3D 特性级别（按级别选着色器版本）
 *   frames= seconds= fps=   窗口里出图的帧率（受显示器刷新率和系统合成器限制，见 docs/research/graphics-m2.md）
 *   offscreen_frames= offscreen_seconds= offscreen_fps=
 *                        同样的画法画进离屏纹理、不出图的吞吐量（不受上面的限制，用来前后比较翻译层的开销）
 *   center= corner=      离屏渲染一帧后读回的像素：角落应是清屏色 26,51,77，中心应是三角形的颜色
 *   winemetal= wined3d=  进程里有没有加载 DXMT 的 winemetal.dll、Wine 自带的 wined3d.dll
 *   RESULT ok|bad
 * 用法：d3d11-probe.exe [秒数 [宽 高]]；出图和离屏各跑这么多秒
 */
#define COBJMACROS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d11.h>
#include <d3dcompiler.h>
#include <stdio.h>
#include <stdlib.h>

static const char shader_src[] =
    "cbuffer C : register(b0) { float angle; float3 pad; };\n"
    "struct I { float2 pos : POSITION; float4 col : COLOR; };\n"
    "struct V { float4 col : COLOR; float4 pos : SV_Position; };\n"
    "V vs(I i) {\n"
    "  float s = sin(angle), k = cos(angle);\n"
    "  V o;\n"
    "  o.pos = float4(i.pos.x * k - i.pos.y * s, i.pos.x * s + i.pos.y * k, 0, 1);\n"
    "  o.col = i.col;\n"
    "  return o;\n"
    "}\n"
    "float4 ps(float4 col : COLOR) : SV_Target { return col; }\n";

/* 位置 xy + 颜色 rgba。特性级别 9_x 没有 SV_VertexID，所以用顶点缓冲。 */
static const float vertices[] = {
    0.0f, 0.7f, 1, 0, 0, 1,
    0.6f, -0.5f, 0, 1, 0, 1,
    -0.6f, -0.5f, 0, 0, 1, 1,
};

static const float clear_color[4] = {0.1f, 0.2f, 0.3f, 1.0f};

struct gfx {
    ID3D11Device *dev;
    ID3D11DeviceContext *ctx;
    ID3D11VertexShader *vs;
    ID3D11PixelShader *ps;
    ID3D11Buffer *cb;
    ID3D11Buffer *vb;
    ID3D11InputLayout *layout;
};

static int fail(const char *what, HRESULT hr)
{
    printf("FAIL %s hr=0x%08lx\nRESULT bad\n", what, (unsigned long)hr);
    return 2;
}

static void draw(struct gfx *g, ID3D11RenderTargetView *rtv, float angle)
{
    D3D11_MAPPED_SUBRESOURCE m;
    if (SUCCEEDED(ID3D11DeviceContext_Map(g->ctx, (ID3D11Resource *)g->cb, 0, D3D11_MAP_WRITE_DISCARD, 0, &m))) {
        ((float *)m.pData)[0] = angle;
        ID3D11DeviceContext_Unmap(g->ctx, (ID3D11Resource *)g->cb, 0);
    }
    ID3D11DeviceContext_ClearRenderTargetView(g->ctx, rtv, clear_color);
    ID3D11DeviceContext_OMSetRenderTargets(g->ctx, 1, &rtv, NULL);
    ID3D11DeviceContext_IASetPrimitiveTopology(g->ctx, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    UINT stride = 6 * sizeof(float), offset = 0;
    ID3D11DeviceContext_IASetInputLayout(g->ctx, g->layout);
    ID3D11DeviceContext_IASetVertexBuffers(g->ctx, 0, 1, &g->vb, &stride, &offset);
    ID3D11DeviceContext_VSSetShader(g->ctx, g->vs, NULL, 0);
    ID3D11DeviceContext_VSSetConstantBuffers(g->ctx, 0, 1, &g->cb);
    ID3D11DeviceContext_PSSetShader(g->ctx, g->ps, NULL, 0);
    ID3D11DeviceContext_Draw(g->ctx, 3, 0);
}

static HRESULT compile(pD3DCompile fn, const char *entry, const char *target, ID3DBlob **out)
{
    ID3DBlob *err = NULL;
    HRESULT hr = fn(shader_src, sizeof(shader_src) - 1, "probe", NULL, NULL, entry, target, 0, 0, out, &err);
    if (FAILED(hr) && err)
        printf("shader %s: %s\n", entry, (const char *)ID3D10Blob_GetBufferPointer(err));
    if (err)
        ID3D10Blob_Release(err);
    return hr;
}

int main(int argc, char **argv)
{
    double seconds = argc > 1 ? atof(argv[1]) : 5.0;
    setvbuf(stdout, NULL, _IONBF, 0); /* 卡住时也能看到已经走到哪一步 */
    HINSTANCE inst = GetModuleHandleW(NULL);
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = DefWindowProcW;
    wc.hInstance = inst;
    wc.lpszClassName = L"keainie-probe";
    RegisterClassW(&wc);
    LONG want_w = argc > 3 ? atol(argv[2]) : 1280, want_h = argc > 3 ? atol(argv[3]) : 720;
    RECT want = {0, 0, want_w, want_h};
    AdjustWindowRect(&want, WS_OVERLAPPEDWINDOW, FALSE);
    HWND hwnd = CreateWindowW(L"keainie-probe", L"Keainie D3D11 probe", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 80, 80,
                              want.right - want.left, want.bottom - want.top, NULL, NULL, inst, NULL);
    RECT rc;
    GetClientRect(hwnd, &rc);
    UINT w = rc.right - rc.left, h = rc.bottom - rc.top;

    DXGI_SWAP_CHAIN_DESC sd = {0};
    sd.BufferCount = 2;
    sd.BufferDesc.Width = w;
    sd.BufferDesc.Height = h;
    sd.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    sd.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    sd.OutputWindow = hwnd;
    sd.SampleDesc.Count = 1;
    sd.Windowed = TRUE;
    sd.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;

    struct gfx g = {0};
    IDXGISwapChain *sc;
    D3D_FEATURE_LEVEL fl;
    HRESULT hr = D3D11CreateDeviceAndSwapChain(NULL, D3D_DRIVER_TYPE_HARDWARE, NULL, 0, NULL, 0, D3D11_SDK_VERSION, &sd,
                                               &sc, &g.dev, &fl, &g.ctx);
    if (FAILED(hr))
        return fail("D3D11CreateDeviceAndSwapChain", hr);

    IDXGIDevice *xd;
    IDXGIAdapter *ad;
    DXGI_ADAPTER_DESC desc;
    char name[256] = "?";
    if (SUCCEEDED(ID3D11Device_QueryInterface(g.dev, &IID_IDXGIDevice, (void **)&xd)) &&
        SUCCEEDED(IDXGIDevice_GetAdapter(xd, &ad)) && SUCCEEDED(IDXGIAdapter_GetDesc(ad, &desc)))
        WideCharToMultiByte(CP_UTF8, 0, desc.Description, -1, name, sizeof(name), NULL, NULL);
    printf("adapter=%s feature_level=0x%x size=%ux%u\n", name, (unsigned)fl, w, h);

    pD3DCompile compile_fn = (pD3DCompile)(void *)GetProcAddress(LoadLibraryA("d3dcompiler_47.dll"), "D3DCompile");
    if (!compile_fn)
        return fail("load D3DCompile", E_FAIL);
    const char *vs_target = "vs_5_0", *ps_target = "ps_5_0";
    if (fl < D3D_FEATURE_LEVEL_10_0) {
        vs_target = "vs_4_0_level_9_3";
        ps_target = "ps_4_0_level_9_3";
    } else if (fl < D3D_FEATURE_LEVEL_11_0) {
        vs_target = "vs_4_0";
        ps_target = "ps_4_0";
    }
    printf("shader=%s\n", vs_target);
    ID3DBlob *vsb, *psb;
    if (FAILED(hr = compile(compile_fn, "vs", vs_target, &vsb)))
        return fail("compile vs", hr);
    if (FAILED(hr = compile(compile_fn, "ps", ps_target, &psb)))
        return fail("compile ps", hr);
    if (FAILED(hr = ID3D11Device_CreateVertexShader(g.dev, ID3D10Blob_GetBufferPointer(vsb),
                                                    ID3D10Blob_GetBufferSize(vsb), NULL, &g.vs)))
        return fail("CreateVertexShader", hr);
    if (FAILED(hr = ID3D11Device_CreatePixelShader(g.dev, ID3D10Blob_GetBufferPointer(psb),
                                                   ID3D10Blob_GetBufferSize(psb), NULL, &g.ps)))
        return fail("CreatePixelShader", hr);

    D3D11_INPUT_ELEMENT_DESC elems[] = {
        {"POSITION", 0, DXGI_FORMAT_R32G32_FLOAT, 0, 0, D3D11_INPUT_PER_VERTEX_DATA, 0},
        {"COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 8, D3D11_INPUT_PER_VERTEX_DATA, 0},
    };
    if (FAILED(hr = ID3D11Device_CreateInputLayout(g.dev, elems, 2, ID3D10Blob_GetBufferPointer(vsb),
                                                   ID3D10Blob_GetBufferSize(vsb), &g.layout)))
        return fail("CreateInputLayout", hr);
    D3D11_BUFFER_DESC vbd = {sizeof(vertices), D3D11_USAGE_IMMUTABLE, D3D11_BIND_VERTEX_BUFFER, 0, 0, 0};
    D3D11_SUBRESOURCE_DATA init = {vertices, 0, 0};
    if (FAILED(hr = ID3D11Device_CreateBuffer(g.dev, &vbd, &init, &g.vb)))
        return fail("CreateBuffer(vertices)", hr);
    D3D11_BUFFER_DESC bd = {16, D3D11_USAGE_DYNAMIC, D3D11_BIND_CONSTANT_BUFFER, D3D11_CPU_ACCESS_WRITE, 0, 0};
    if (FAILED(hr = ID3D11Device_CreateBuffer(g.dev, &bd, NULL, &g.cb)))
        return fail("CreateBuffer", hr);
    D3D11_VIEWPORT vp = {0, 0, (float)w, (float)h, 0, 1};
    ID3D11DeviceContext_RSSetViewports(g.ctx, 1, &vp);

    ID3D11Texture2D *bb;
    ID3D11RenderTargetView *rtv;
    if (FAILED(hr = IDXGISwapChain_GetBuffer(sc, 0, &IID_ID3D11Texture2D, (void **)&bb)))
        return fail("GetBuffer", hr);
    if (FAILED(hr = ID3D11Device_CreateRenderTargetView(g.dev, (ID3D11Resource *)bb, NULL, &rtv)))
        return fail("CreateRenderTargetView", hr);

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
        draw(&g, rtv, (float)elapsed);
        if (FAILED(hr = IDXGISwapChain_Present(sc, 0, 0)))
            return fail("Present", hr);
        frames++;
    }
    printf("frames=%u seconds=%.2f fps=%.1f\n", frames, elapsed, elapsed > 0 ? frames / elapsed : 0.0);

    /* 离屏画一帧（角度 0），读回像素，确认真的画出了东西。 */
    D3D11_TEXTURE2D_DESC td = {w, h, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM, {1, 0}, D3D11_USAGE_DEFAULT,
                               D3D11_BIND_RENDER_TARGET, 0, 0};
    ID3D11Texture2D *off, *staging;
    ID3D11RenderTargetView *off_rtv;
    if (FAILED(hr = ID3D11Device_CreateTexture2D(g.dev, &td, NULL, &off)))
        return fail("CreateTexture2D", hr);
    if (FAILED(hr = ID3D11Device_CreateRenderTargetView(g.dev, (ID3D11Resource *)off, NULL, &off_rtv)))
        return fail("CreateRenderTargetView(off)", hr);

    /* 离屏吞吐量：不调用 Present。每帧末尾放一个事件查询并 Flush，最多 3 帧在途（复用查询前先等它完成），
     * 这样 CPU 不会无限地往前排命令，测到的是 CPU 和 GPU 两边一起的稳定吞吐量。 */
    ID3D11Query *fence[3];
    D3D11_QUERY_DESC qd = {D3D11_QUERY_EVENT, 0};
    for (int i = 0; i < 3; i++)
        if (FAILED(hr = ID3D11Device_CreateQuery(g.dev, &qd, &fence[i])))
            return fail("CreateQuery", hr);
    unsigned off_frames = 0;
    double off_elapsed = 0;
    QueryPerformanceCounter(&t0);
    for (;;) {
        QueryPerformanceCounter(&t);
        off_elapsed = (double)(t.QuadPart - t0.QuadPart) / (double)freq.QuadPart;
        if (off_elapsed >= seconds)
            break;
        ID3D11Asynchronous *q = (ID3D11Asynchronous *)fence[off_frames % 3];
        if (off_frames >= 3)
            while ((hr = ID3D11DeviceContext_GetData(g.ctx, q, NULL, 0, 0)) == S_FALSE)
                ;
        if (FAILED(hr))
            return fail("GetData(event)", hr);
        draw(&g, off_rtv, (float)off_elapsed);
        ID3D11DeviceContext_End(g.ctx, q);
        ID3D11DeviceContext_Flush(g.ctx);
        off_frames++;
    }
    printf("offscreen_frames=%u offscreen_seconds=%.2f offscreen_fps=%.1f\n", off_frames, off_elapsed,
           off_elapsed > 0 ? off_frames / off_elapsed : 0.0);
    for (int i = 0; i < 3; i++)
        ID3D11Query_Release(fence[i]);

    draw(&g, off_rtv, 0.0f);
    td.Usage = D3D11_USAGE_STAGING;
    td.BindFlags = 0;
    td.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    if (FAILED(hr = ID3D11Device_CreateTexture2D(g.dev, &td, NULL, &staging)))
        return fail("CreateTexture2D(staging)", hr);
    ID3D11DeviceContext_CopyResource(g.ctx, (ID3D11Resource *)staging, (ID3D11Resource *)off);
    D3D11_MAPPED_SUBRESOURCE m;
    if (FAILED(hr = ID3D11DeviceContext_Map(g.ctx, (ID3D11Resource *)staging, 0, D3D11_MAP_READ, 0, &m)))
        return fail("Map(staging)", hr);
    const unsigned char *center = (const unsigned char *)m.pData + (h / 2) * m.RowPitch + (w / 2) * 4;
    const unsigned char *corner = (const unsigned char *)m.pData + 2 * m.RowPitch + 2 * 4;
    printf("center=%u,%u,%u corner=%u,%u,%u\n", center[0], center[1], center[2], corner[0], corner[1], corner[2]);
    int corner_ok = abs(corner[0] - 26) <= 1 && abs(corner[1] - 51) <= 1 && abs(corner[2] - 77) <= 1;
    int center_ok = !(abs(center[0] - 26) <= 1 && abs(center[1] - 51) <= 1 && abs(center[2] - 77) <= 1);
    ID3D11DeviceContext_Unmap(g.ctx, (ID3D11Resource *)staging, 0);

    printf("winemetal=%s wined3d=%s\n", GetModuleHandleA("winemetal.dll") ? "loaded" : "no",
           GetModuleHandleA("wined3d.dll") ? "loaded" : "no");
    printf("RESULT %s\n", corner_ok && center_ok && frames > 0 && off_frames > 0 ? "ok" : "bad");
    fflush(stdout);
    DestroyWindow(hwnd);
    return corner_ok && center_ok && frames > 0 && off_frames > 0 ? 0 : 1;
}
