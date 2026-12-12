// Keainie 的 bgfx 帧率测试（MIT）：用 bgfx 引擎（BSD-2，github.com/bkaradzic/bgfx）画 N×N 个转动的立方体，
// 每个立方体一次绘制调用，测真实引擎走 D3D11（或其他后端）时的帧率和每帧 CPU 时间。
//
// 用法：bgfx-bench.exe <d3d11|d3d12|vulkan|opengl|noop> <window|offscreen> [秒数=5] [N=40] [宽=1280] [高=720]
//   window：画到窗口并呈现（不在前台时受 macOS 出图上限 120 fps 影响，ADR 0118，见 docs/research/graphics-m2.md）
//   noop：bgfx 的空渲染器，引擎照跑、什么都不画，只看引擎自己的代码有多快
//   offscreen：不建交换链，画到离屏帧缓冲，不受呈现上限影响
// 画面是否正确由 tools/d3d11-probe 的像素读回检查；这里核对后端类型和每帧的绘制调用数。
// 着色器从 exe 旁边的 shaders/<dxbc|spirv|glsl>/ 读取（build.sh 从 bgfx 仓库复制过来）。
// 最后一行是 RESULT ok 或 RESULT bad。
#include <bgfx/bgfx.h>
#include <bx/math.h>
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <algorithm>
#include <string>
#include <vector>

struct PosColor { float x, y, z; uint32_t abgr; };

// 立方体：8 个角按二进制位取 ±1，颜色由坐标决定；12 个三角形由 6 个面生成。
static PosColor s_cube[8];
static uint16_t s_cubeIdx[36];
static void build_cube()
{
    for (int i = 0; i < 8; ++i) {
        const int bx_ = i & 1, by = (i >> 1) & 1, bz = (i >> 2) & 1;
        s_cube[i] = {bx_ ? 1.0f : -1.0f, by ? 1.0f : -1.0f, bz ? 1.0f : -1.0f,
                     0xff000000u | uint32_t(bz * 0xe0) << 16 | uint32_t(by * 0xe0 + 0x20) << 8 | uint32_t(bx_ * 0xe0 + 0x10)};
    }
    // 每个面：固定一根轴取 0 或 1，另外两根轴按 x→y→z 的轮换顺序走一圈（四个角），拆成两个三角形。
    // 这样走，坐标小的那一面从外面看是逆时针；坐标大的那一面要反过来，外面才是逆时针（bgfx 默认剔除顺时针的面）。
    int n = 0;
    for (int axis = 0; axis < 3; ++axis) {
        for (int side = 0; side < 2; ++side) {
            const int a = 1 << ((axis + 1) % 3), b = 1 << ((axis + 2) % 3), base = side << axis;
            int quad[4] = {base, base | a, base | a | b, base | b};
            if (side == 1) { int tmp = quad[1]; quad[1] = quad[3]; quad[3] = tmp; }
            const int tri[6] = {0, 1, 2, 0, 2, 3};
            for (int k = 0; k < 6; ++k) s_cubeIdx[n++] = uint16_t(quad[tri[k]]);
        }
    }
}
static const uint32_t kClear = 0x303030ff;  // 背景色 RGBA

static std::string exe_dir()
{
    char path[MAX_PATH];
    DWORD n = GetModuleFileNameA(NULL, path, MAX_PATH);
    std::string s(path, n);
    return s.substr(0, s.find_last_of("\\/") + 1);
}

static const bgfx::Memory* load(const std::string& path)
{
    FILE* f = fopen(path.c_str(), "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long size = ftell(f);
    fseek(f, 0, SEEK_SET);
    const bgfx::Memory* mem = bgfx::alloc(uint32_t(size + 1));
    size_t got = fread(mem->data, 1, size, f);
    fclose(f);
    mem->data[size] = 0;
    return got == size_t(size) ? mem : NULL;
}

static LRESULT CALLBACK wndproc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_CLOSE) { PostQuitMessage(0); return 0; }
    return DefWindowProcW(h, m, w, l);
}

static double now_s()
{
    static LARGE_INTEGER freq;
    LARGE_INTEGER t;
    if (!freq.QuadPart) QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&t);
    return double(t.QuadPart) / double(freq.QuadPart);
}

// 整个进程（所有线程，包括 D3D 翻译层和驱动的线程）用掉的 CPU 时间（秒）
static double cpu_s()
{
    FILETIME c, e, k, u;
    if (!GetProcessTimes(GetCurrentProcess(), &c, &e, &k, &u)) return 0.0;
    const auto s = [](FILETIME f) { return (double(f.dwHighDateTime) * 4294967296.0 + f.dwLowDateTime) / 1e7; };
    return s(k) + s(u);
}

int main(int argc, char** argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc < 3) {
        printf("usage: bgfx-bench <d3d11|d3d12|vulkan|opengl|noop> <window|offscreen> [seconds] [N] [w h] [latency]\nRESULT bad\n");
        return 2;
    }
    const std::string api = argv[1], mode = argv[2];
    const double seconds = argc > 3 ? atof(argv[3]) : 5.0;
    const int grid = argc > 4 ? atoi(argv[4]) : 40;
    const uint32_t width = argc > 6 ? atoi(argv[5]) : 1280, height = argc > 6 ? atoi(argv[6]) : 720;
    // 最大帧延迟：0 是 bgfx 的默认值，它会原样传给 IDXGIDevice1::SetMaximumFrameLatency（按文档 0 表示恢复默认的 3）。
    const int latency = argc > 7 ? atoi(argv[7]) : 0;
    const bool offscreen = mode == "offscreen";

    bgfx::RendererType::Enum type;
    const char* shaderDir;
    if (api == "d3d11") { type = bgfx::RendererType::Direct3D11; shaderDir = "dxbc"; }
    else if (api == "d3d12") { type = bgfx::RendererType::Direct3D12; shaderDir = "dxbc"; }
    else if (api == "vulkan") { type = bgfx::RendererType::Vulkan; shaderDir = "spirv"; }
    else if (api == "noop") { type = bgfx::RendererType::Noop; shaderDir = "dxbc"; }
    else if (api == "opengl") { type = bgfx::RendererType::OpenGL; shaderDir = "glsl"; }
    else { printf("unknown renderer %s\nRESULT bad\n", api.c_str()); return 2; }

    build_cube();
    HWND hwnd = NULL;
    if (!offscreen) {
        WNDCLASSEXW wc = {sizeof(wc)};
        wc.lpfnWndProc = wndproc;
        wc.hInstance = GetModuleHandleW(NULL);
        wc.hCursor = LoadCursorW(NULL, (LPCWSTR)IDC_ARROW);
        wc.lpszClassName = L"keainie-bgfx-bench";
        RegisterClassExW(&wc);
        RECT r = {0, 0, LONG(width), LONG(height)};
        AdjustWindowRect(&r, WS_OVERLAPPEDWINDOW, FALSE);
        hwnd = CreateWindowExW(0, wc.lpszClassName, L"Keainie bgfx bench", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                               CW_USEDEFAULT, CW_USEDEFAULT, r.right - r.left, r.bottom - r.top, NULL, NULL,
                               wc.hInstance, NULL);
    }

    bgfx::Init init;
    init.type = type;
    init.swapChain.nwh = hwnd;  // NULL：不建交换链（无窗口）；这时 bgfx 要求后台缓冲尺寸为 0x0
    init.swapChain.width = offscreen ? 0 : width;
    init.swapChain.height = offscreen ? 0 : height;
    init.reset = BGFX_RESET_NONE;  // 不等垂直同步
    init.limits.numDrawCalls = uint32_t(grid * grid + 64);
    init.swapChain.maxFrameLatency = uint8_t(latency);
    if (!bgfx::init(init)) { printf("bgfx::init failed\nRESULT bad\n"); return 1; }
    const bgfx::Caps* caps = bgfx::getCaps();
    printf("renderer=%s requested=%s\n", bgfx::getRendererName(bgfx::getRendererType()), api.c_str());
    printf("mode=%s grid=%dx%d draws_per_frame=%d size=%ux%u latency=%d\n", mode.c_str(), grid, grid, grid * grid, width, height, latency);

    bgfx::VertexLayout layout;
    layout.begin().add(bgfx::Attrib::Position, 3, bgfx::AttribType::Float)
        .add(bgfx::Attrib::Color0, 4, bgfx::AttribType::Uint8, true).end();
    bgfx::VertexBufferHandle vbh = bgfx::createVertexBuffer(bgfx::makeRef(s_cube, sizeof(s_cube)), layout);
    bgfx::IndexBufferHandle ibh = bgfx::createIndexBuffer(bgfx::makeRef(s_cubeIdx, sizeof(s_cubeIdx)));
    const std::string dir = exe_dir() + "shaders\\" + shaderDir + "\\";
    const bgfx::Memory* vs = load(dir + "vs_cubes.bin");
    const bgfx::Memory* fs = load(dir + "fs_cubes.bin");
    if (!vs || !fs) { printf("cannot read shaders in %s\nRESULT bad\n", dir.c_str()); bgfx::shutdown(); return 1; }
    bgfx::ProgramHandle program = bgfx::createProgram(bgfx::createShader(vs), bgfx::createShader(fs), true);

    bgfx::FrameBufferHandle fb = BGFX_INVALID_HANDLE;
    if (offscreen) {
        bgfx::TextureHandle rt = bgfx::createTexture2D(uint16_t(width), uint16_t(height), false, 1, bgfx::TextureFormat::BGRA8, BGFX_TEXTURE_RT);
        bgfx::TextureHandle depth = bgfx::createTexture2D(uint16_t(width), uint16_t(height), false, 1,
                                                          bgfx::TextureFormat::D24S8, BGFX_TEXTURE_RT_WRITE_ONLY);
        bgfx::TextureHandle att[2] = {rt, depth};
        fb = bgfx::createFrameBuffer(2, att, true);
        bgfx::setViewFrameBuffer(0, fb);
    }
    bgfx::setViewClear(0, BGFX_CLEAR_COLOR | BGFX_CLEAR_DEPTH, kClear, 1.0f, 0);
    bgfx::setViewRect(0, 0, 0, uint16_t(width), uint16_t(height));

    const float span = float(grid) * 3.0f;
    const bx::Vec3 at = {0.0f, 0.0f, 0.0f}, eye = {0.0f, 0.0f, -span * 1.25f};
    float view[16], proj[16];
    bx::mtxLookAt(view, eye, at);
    bx::mtxProj(proj, 60.0f, float(width) / float(height), 0.1f, span * 4.0f, caps->homogeneousDepth);

    // 先画几帧热身（编译着色器、建管线状态），不计入。
    int frames = 0;
    double cpu_submit = 0.0, start = 0.0, t0 = now_s(), last = 0.0, cpu0 = 0.0;
    std::vector<double> times; // 每帧用时（秒）
    bool quit = false;
    for (int i = -10; !quit; ++i) {
        MSG msg;
        while (hwnd && PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) {
            if (msg.message == WM_QUIT) quit = true;
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if (i == 0) { start = last = now_s(); cpu0 = cpu_s(); }
        const float time = float(now_s() - t0);
        const double s0 = now_s();
        bgfx::setViewTransform(0, view, proj);
        bgfx::touch(0);
        for (int y = 0; y < grid; ++y) {
            for (int x = 0; x < grid; ++x) {
                float mtx[16];
                bx::mtxRotateXY(mtx, time + x * 0.21f, time + y * 0.37f);
                mtx[12] = -span / 2.0f + float(x) * 3.0f + 1.5f;
                mtx[13] = -span / 2.0f + float(y) * 3.0f + 1.5f;
                mtx[14] = 0.0f;
                bgfx::setTransform(mtx);
                bgfx::setVertexBuffer(0, vbh);
                bgfx::setIndexBuffer(ibh);
                bgfx::setState(BGFX_STATE_DEFAULT);
                bgfx::submit(0, program);
            }
        }
        if (i >= 0) cpu_submit += now_s() - s0;
        bgfx::frame();
        if (i >= 0) {
            ++frames;
            const double t = now_s();
            times.push_back(t - last);
            last = t;
            if (t - start >= seconds) break;
        }
    }
    const double elapsed = now_s() - start, cpu = cpu_s() - cpu0;
    const bgfx::Stats* st = bgfx::getStats();
    printf("frames=%d seconds=%.2f fps=%.1f\n", frames, elapsed, frames / elapsed);
    printf("process_cpu_ms_per_frame=%.3f\n", frames ? cpu * 1000.0 / frames : 0.0);
    // 最慢的 1% 帧：平均用时换算成帧率，看卡顿；平均帧率一样时它可以差很多
    std::sort(times.rbegin(), times.rend());
    const size_t slow = times.size() < 100 ? 1 : times.size() / 100;
    double slow_sum = 0.0;
    for (size_t i = 0; i < slow && i < times.size(); ++i) slow_sum += times[i];
    printf("low1_fps=%.1f\n", slow_sum > 0.0 ? double(slow) / slow_sum : 0.0);
    printf("submit_ms_per_frame=%.3f last_frame_draws=%u\n", frames ? cpu_submit * 1000.0 / frames : 0.0, st->numDraw);

    bool ok = frames > 0 && bgfx::getRendererType() == type &&
        (type == bgfx::RendererType::Noop || st->numDraw >= uint32_t(grid * grid)); // 空渲染器不报绘制数
    bgfx::destroy(program);
    bgfx::destroy(ibh);
    bgfx::destroy(vbh);
    if (offscreen) bgfx::destroy(fb);
    bgfx::shutdown();
    if (hwnd) DestroyWindow(hwnd);
    printf(ok ? "RESULT ok\n" : "RESULT bad\n");
    return ok ? 0 : 1;
}
