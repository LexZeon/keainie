// SPDX-License-Identifier: MIT
// 自己写的 D3D12 里 Mac 那一半（base/d3d12/unix/gpu.mm）的小测试：直接调，不经 Windows 那一半，不用起英特尔程序，几秒跑完。
// 平时改完 gpu.mm 先跑它（native.sh），再跑整套比对（ours.sh）。要的数都是真 Windows 的回答（answers/windows-2025.tsv 里同名的行）；
// 每一处量不量得到东西，用 break.py 故意弄坏来验。
#include "gpu.mm"
#include "samples_dxil.h"
#include "many_dxil.h"
#include "poll_dxbc.h"
#include <thread>
#include "triangle_dxil.h"

struct List { // 一串命令
    std::vector<uint8_t> bytes;
    void put(const void *op, size_t size)
    {
        bytes.insert(bytes.end(), (const uint8_t *)op, (const uint8_t *)op + size);
        bytes.resize((bytes.size() + 7) & ~7ul);
    }
    template <class T> void add(uint32_t op, T t)
    {
        t.head.op = op, t.head.bytes = (uint32_t)((sizeof t + 7) & ~7ul);
        put(&t, sizeof t);
    }
    // 后面跟着矩形的（清屏）
    template <class T> void add(uint32_t op, T t, const std::vector<int32_t> &rects)
    {
        t.rect_count = (uint32_t)rects.size() / 4;
        std::vector<uint8_t> all(sizeof t + rects.size() * 4);
        t.head.op = op, t.head.bytes = (uint32_t)((all.size() + 7) & ~7ul);
        memcpy(all.data(), &t, sizeof t), memcpy(all.data() + sizeof t, rects.data(), rects.size() * 4);
        put(all.data(), all.size());
    }
};
// 只有一个的视口、裁剪框（kgpu_op_viewport、kgpu_op_scissor 后面跟着一个）
struct one_view { struct kgpu_op head; uint32_t count, reserved; struct kgpu_viewport view; };
struct one_scissor { struct kgpu_op head; uint32_t count, reserved; struct kgpu_scissor rect; };
static uint64_t last;
static int wrong;
static char text[500];
static void run(List &s)
{
    struct kgpu_execute e = {};
    e.stream = (uint64_t)s.bytes.data(), e.bytes = s.bytes.size(), e.after = last;
    execute(&e);
    if (e.error || e.hung) printf("错 没做成：命令 %u %s\n", e.error, e.error_why), wrong++;
    if (e.ticket > last) last = e.ticket;
    struct kgpu_wait w = { last, 0, 0 };
    wait_idle(&w);
}
static void check(const char *name, bool ok, const char *said) { printf("%s %s：%s\n", ok ? "对" : "错", name, said), wrong += !ok; }

// 大家用的：64x64 的画布（1 倍、4 倍）、1 倍和 4 倍的深度、读回的缓冲、两个三角形、几条管线
static struct kgpu_texture_create one = { 28, 64, 64, 1, 1, 1, 2, KGPU_USE_RENDER_TARGET | KGPU_USE_SHADER_READ, 0, 0, 0 }, four, deep_one, deep_four;
static struct kgpu_buffer_create back, verts;
enum { PLAIN, FOUR, MASK_5, EACH_SAMPLE, MASK_14, PIPES };
static uint64_t pipes[PIPES];
static bool open_scene()
{
    four = deep_one = deep_four = one;
    four.samples = deep_four.samples = 4, deep_one.dxgi_format = deep_four.dxgi_format = 40, deep_one.use = deep_four.use = KGPU_USE_DEPTH_STENCIL;
    texture_create(&one), texture_create(&four), texture_create(&deep_one), texture_create(&deep_four);
    back.bytes = 256 * 64, back.cpu_visible = 1, verts.bytes = 4096, verts.cpu_visible = 1;
    buffer_create(&back), buffer_create(&verts);
    if (!one.texture || !four.texture || !deep_one.texture || !deep_four.texture || !back.buffer || !verts.buffer) return false;
    const float data[6][7] = {
        { -0.75f, -0.75f, 0, 1, 1, 0, 1 },  { -0.0625f, -0.75f, 0, 1, 1, 0, 1 }, { -0.75f, -0.0625f, 0, 1, 1, 0, 1 },
        { 0.0625f, 0.0625f, 0, 1, 1, 0, 1 }, { 0.75f, 0.0625f, 0, 1, 1, 0, 1 },   { 0.0625f, 0.75f, 0, 1, 1, 0, 1 },
    };
    memcpy((void *)verts.contents, data, sizeof data);
    struct kgpu_input_element layout[2] = { { (uint64_t)"POSITION", 0, 6, 0, 0, 0, 0 }, { (uint64_t)"COLOR", 0, 2, 0, 12, 0, 0 } };
    for (int i = 0; i < PIPES; i++) {
        struct kgpu_pipeline_create p = {};
        p.vs = (uint64_t)triangle_vs_dxil, p.vs_bytes = sizeof triangle_vs_dxil, p.ps = (uint64_t)triangle_ps_dxil, p.ps_bytes = sizeof triangle_ps_dxil;
        p.elements = (uint64_t)layout, p.element_count = 2, p.topology_type = 3, p.target_formats[0] = 28, p.write_masks[0] = 15, p.target_count = 1;
        if (i == EACH_SAMPLE) p.ps = (uint64_t)samples_ps_dxil, p.ps_bytes = sizeof samples_ps_dxil;
        p.sample_count = i == PLAIN ? 1 : 4, p.sample_mask = i == MASK_5 ? 5 : i == MASK_14 ? 14 : 0xffffffff, p.cull_mode = 1, p.depth_clip = 1;
        pipeline_create(&p);
        if (!p.pipeline) printf("管线 %d 没建成：%s\n", i, p.error);
        if (!(pipes[i] = p.pipeline)) return false;
    }
    return true;
}
static const uint8_t *pixels() { return (const uint8_t *)back.contents; }
static void clear(List &s, uint64_t texture, uint32_t mip, uint32_t layer, uint32_t layers, float r, float g, float b, float a, const std::vector<int32_t> &rects = {})
{
    s.add(KGPU_OP_CLEAR_COLOR, (struct kgpu_op_clear_color){ {}, texture, mip, layer, { r, g, b, a }, layers, 0 }, rects);
}
static void clear_deep(List &s, uint64_t texture, uint32_t mip, uint32_t layers, uint32_t flags, float depth, uint32_t stencil, const std::vector<int32_t> &rects = {})
{
    s.add(KGPU_OP_CLEAR_DEPTH, (struct kgpu_op_clear_depth){ {}, texture, mip, 0, flags, depth, stencil, layers, 0, 0 }, rects);
}
// 设好目标、清成黑、设好管线和顶点
static void begin(List &s, uint64_t target, uint64_t pipe)
{
    struct kgpu_op_set_targets t = {};
    t.textures[0] = target, t.layer_counts[0] = 1, t.count = 1;
    s.add(KGPU_OP_VIEWPORT, (struct one_view){ {}, 1, 0, { 0, 0, 64, 64, 0, 1 } });
    s.add(KGPU_OP_SCISSOR, (struct one_scissor){ {}, 1, 0, { 0, 0, 64, 64 } });
    s.add(KGPU_OP_SET_TARGETS, t);
    clear(s, target, 0, 0, 1, 0, 0, 0, 1);
    s.add(KGPU_OP_SET_PIPELINE, (struct kgpu_op_set_pipeline){ {}, pipe });
    s.add(KGPU_OP_VERTEX_BUFFER, (struct kgpu_op_vertex_buffer){ {}, verts.gpu_address, 0, 28, 6 * 28, 0 });
}
static void draw(List &s, uint32_t first, uint32_t count) { s.add(KGPU_OP_DRAW, (struct kgpu_op_draw){ {}, count, 1, first, 0, 4, 0 }); }
static void read_back(List &s, uint64_t texture, uint32_t mip = 0, uint32_t layer = 0, uint32_t width = 64)
{
    s.add(KGPU_OP_COPY_TEXTURE_TO_BUFFER, (struct kgpu_op_copy_texture_to_buffer){ {}, texture, back.buffer, 0, 256 * width, mip, layer, 0, 0, 0, width, width, 1, 256, 0 });
}
static void resolve_all(List &s) { s.add(KGPU_OP_RESOLVE, (struct kgpu_op_resolve){ {}, one.texture, four.texture, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0 }); }
static unsigned count(uint8_t red)
{
    unsigned n = 0;
    for (int k = 0; k < 64 * 64; k++) n += pixels()[k * 4] == red;
    return n;
}

static void samples()
{
    const struct { const char *name; int pipe; bool part; unsigned want[5]; } ways[] = {
        { "samples_resolve", FOUR, false, { 3590, 0, 44, 0, 462 } },
        { "samples_mask", MASK_5, false, { 3590, 44, 462, 0, 0 } },
        { "samples_mask_other", MASK_14, false, { 3590, 0, 44, 462, 0 } },
        { "samples_region", FOUR, true, { 3843, 0, 22, 0, 231 } },
    };
    for (auto &way : ways) {
        List s;
        clear(s, one.texture, 0, 0, 1, 0, 0, 0, 1);
        begin(s, four.texture, pipes[way.pipe]);
        draw(s, 0, 6);
        struct kgpu_op_resolve r = { {}, one.texture, four.texture, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0 };
        if (way.part) r.to_y = r.from_y = r.width = r.height = 32;
        s.add(KGPU_OP_RESOLVE, r);
        read_back(s, one.texture);
        run(s);
        unsigned shades[5] = {}; // 几成的采样点画上了：0、1/4、2/4、3/4、全
        for (int i = 0; i < 64 * 64; i++) shades[(pixels()[i * 4] + 32) / 64]++;
        snprintf(text, sizeof text, "%u %u %u %u %u", shades[0], shades[1], shades[2], shades[3], shades[4]);
        check(way.name, !memcmp(shades, way.want, sizeof shades), text);
    }
    { // 一个采样点跑一次的像素着色器：四个点各出各的颜色，解析以后看平均
        List s;
        clear(s, one.texture, 0, 0, 1, 0, 0, 0, 1);
        begin(s, four.texture, pipes[EACH_SAMPLE]);
        draw(s, 0, 6), resolve_all(s), read_back(s, one.texture), run(s);
        const uint8_t *in = pixels() + 52 * 256 + 10 * 4, *out = pixels() + 2 * 256 + 2 * 4;
        snprintf(text, sizeof text, "inside=%u,%u,%u,%u outside=%u,%u,%u,%u", in[0], in[1], in[2], in[3], out[0], out[1], out[2], out[3]);
        check("samples_each", !strcmp(text, "inside=160,64,128,255 outside=0,0,0,255"), text);
    }
    { // 着色器一个采样点一个采样点地读多重采样纹理：翻出来的直接绑上跑
        List s;
        begin(s, four.texture, pipes[FOUR]);
        draw(s, 0, 6), run(s);
        kdxil::Shader cs;
        std::string why;
        NSError *error = nil;
        kdxil::translate(samples_cs_dxil, sizeof samples_cs_dxil, cs, why);
        id<MTLLibrary> library = [device() newLibraryWithSource:@(cs.msl.c_str()) options:nil error:&error];
        id<MTLFunction> function = [library newFunctionWithName:@"keainie_main"];
        id<MTLComputePipelineState> state = function ? [device() newComputePipelineStateWithFunction:function error:&error] : nil;
        id<MTLBuffer> out = [device() newBufferWithLength:64 options:MTLResourceStorageModeShared];
        if (!state) return check("samples_read", false, error.localizedDescription.UTF8String ?: why.c_str());
        id<MTLCommandBuffer> c = [[device() newCommandQueue] commandBuffer];
        id<MTLComputeCommandEncoder> e = [c computeCommandEncoder];
        [e setComputePipelineState:state];
        for (const kdxil::Resource &r : cs.resources) {
            if (r.buffer) [e setBuffer:out offset:0 atIndex:r.slot];
            else [e setTexture:borrow(four.texture) atIndex:r.slot];
        }
        [e dispatchThreadgroups:MTLSizeMake(8, 8, 1) threadsPerThreadgroup:MTLSizeMake(8, 8, 1)];
        [e endEncoding];
        [c commit];
        [c waitUntilCompleted];
        const uint32_t *v = (const uint32_t *)out.contents;
        snprintf(text, sizeof text, "hits=%u,%u,%u,%u where=%u,%u,%u,%u size=%ux%ux%u", v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], v[9], v[10]);
        check("samples_read", !strcmp(text, "hits=462,462,506,506 where=1057518,1057518,1147608,1147608 size=64x64x4"), text);
    }
    { // 深度取最大最小：清成一样的值，看搬没搬过来
        List s;
        clear_deep(s, deep_four.texture, 0, 1, 1, 0.25f, 0);
        s.add(KGPU_OP_RESOLVE, (struct kgpu_op_resolve){ {}, deep_one.texture, deep_four.texture, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2 });
        read_back(s, deep_one.texture), run(s);
        snprintf(text, sizeof text, "%g", *(const float *)pixels());
        check("深度解析", *(const float *)pixels() == 0.25f, text);
    }
}

// 只清几块矩形
static void rects()
{
    struct kgpu_texture_create deep = deep_one, whole = one, curved = one, layered = one;
    deep.dxgi_format = 20, whole.dxgi_format = 42, curved.dxgi_format = 29, layered.depth_or_layers = 3, layered.mips = 2;
    texture_create(&deep), texture_create(&whole), texture_create(&curved), texture_create(&layered);
    auto number = [](const char *name, unsigned got, unsigned want) { snprintf(text, sizeof text, "%u", got), check(name, got == want, text); };
    {
        List s;
        begin(s, one.texture, pipes[PLAIN]);
        clear(s, one.texture, 0, 0, 1, 1, 1, 0, 1, { -5, -5, 10, 10, 20, 20, 30, 40, 60, 60, 100, 100, 15, 15, 15, 30, 40, 50, 30, 60 });
        read_back(s, one.texture), run(s), number("rects_color", count(255), 316);
    }
    {
        List s;
        begin(s, one.texture, pipes[PLAIN]);
        draw(s, 0, 3), clear(s, one.texture, 0, 0, 1, 0, 0, 0, 1, { 0, 0, 20, 64 }), draw(s, 3, 3);
        read_back(s, one.texture), run(s), number("rects_between", count(255), 276);
    }
    {
        List s;
        clear(s, four.texture, 0, 0, 1, 0, 0, 0, 1), clear(s, four.texture, 0, 0, 1, 1, 1, 0, 1, { 8, 8, 24, 24 });
        resolve_all(s), read_back(s, one.texture), run(s), number("rects_samples", count(255), 256);
    }
    {
        List s;
        clear_deep(s, deep.texture, 0, 1, 3, 1, 1), clear_deep(s, deep.texture, 0, 1, 1, 0.25f, 9, { 0, 0, 10, 10 }), clear_deep(s, deep.texture, 0, 1, 2, 0.5f, 7, { 5, 5, 25, 15 });
        read_back(s, deep.texture), run(s);
        unsigned close = 0, far = 0, seven = 0, first = 0;
        for (int k = 0; k < 4096; k++) close += ((const float *)pixels())[k] == 0.25f, far += ((const float *)pixels())[k] == 1;
        List stencil;
        stencil.add(KGPU_OP_COPY_TEXTURE_TO_BUFFER, (struct kgpu_op_copy_texture_to_buffer){ {}, deep.texture, back.buffer, 0, 256 * 64, 0, 0, 0, 0, 0, 64, 64, 1, 256, KGPU_PLANE_STENCIL });
        run(stencil);
        for (int y = 0; y < 64; y++) for (int x = 0; x < 64; x++) seven += pixels()[y * 256 + x] == 7, first += pixels()[y * 256 + x] == 1;
        snprintf(text, sizeof text, "depth=%u+%u stencil=%u+%u", close, far, seven, first), check("rects_depth", !strcmp(text, "depth=100+3996 stencil=200+3896"), text);
    }
    {
        List s;
        clear(s, whole.texture, 0, 0, 1, 5, 0, 0, 0), clear(s, whole.texture, 0, 0, 1, 7, 0, 0, 0, { 8, 8, 24, 24 });
        read_back(s, whole.texture), run(s);
        unsigned five = 0, seven = 0;
        for (int k = 0; k < 4096; k++) five += ((const uint32_t *)pixels())[k] == 5, seven += ((const uint32_t *)pixels())[k] == 7;
        snprintf(text, sizeof text, "five=%u seven=%u", five, seven), check("rects_uint", five == 3840 && seven == 256, text);
    }
    {
        List s;
        clear(s, curved.texture, 0, 0, 1, 0, 0, 0, 1), clear(s, curved.texture, 0, 0, 1, 0.5f, 0.25f, 0, 0.5f, { 8, 8, 24, 24 });
        read_back(s, curved.texture), run(s);
        const uint8_t *p = pixels() + 12 * 256 + 48;
        snprintf(text, sizeof text, "%u,%u,%u,%u", p[0], p[1], p[2], p[3]), check("rects_srgb", !strcmp(text, "188,137,0,128"), text);
    }
    unsigned hit[6] = {};
    for (uint32_t i = 0; i < 6; i++) {
        const uint32_t size = i % 2 ? 32 : 64;
        List s;
        if (!i) {
            for (uint32_t k = 0; k < 6; k++) clear(s, layered.texture, k % 2, k / 2, 1, 0, 0, 0, 1);
            clear(s, layered.texture, 1, 1, 2, 1, 1, 0, 1, { 3, 4, 9, 40 });
        }
        read_back(s, layered.texture, i % 2, i / 2, size), run(s);
        for (uint32_t y = 0; y < size; y++) for (uint32_t x = 0; x < size; x++) hit[i] += pixels()[y * 256 + x * 4] == 255;
    }
    snprintf(text, sizeof text, "%u,%u,%u,%u,%u,%u", hit[0], hit[1], hit[2], hit[3], hit[4], hit[5]), check("rects_layers", !strcmp(text, "0,0,0,168,0,168"), text);
}

// 深度带模板的一次只拷一面，另一面不碰
static void planes()
{
    struct kgpu_texture_create plain = one, a = deep_one, b;
    plain.dxgi_format = 41, a.dxgi_format = 20, a.depth_or_layers = a.mips = 2, b = a;
    texture_create(&plain), texture_create(&a), texture_create(&b);
    List s;
    for (uint32_t mip = 0; mip < 2; mip++) clear_deep(s, a.texture, mip, 2, 3, 0.5f, 3), clear_deep(s, b.texture, mip, 2, 3, 0.25f, 9);
    auto face = [&](uint64_t to, uint32_t to_plane, uint32_t mip, uint32_t layer, uint64_t from, uint32_t from_plane) {
        s.add(KGPU_OP_COPY_TEXTURE, (struct kgpu_op_copy_texture){ {}, to, from, mip, layer, 0, 0, 0, mip, layer, 0, 0, 0, 0, 0, 0, from_plane, to_plane, 0 });
    };
    face(b.texture, KGPU_PLANE_STENCIL, 1, 1, a.texture, KGPU_PLANE_STENCIL);
    face(plain.texture, KGPU_PLANE_ALL, 0, 0, a.texture, KGPU_PLANE_DEPTH);
    face(a.texture, KGPU_PLANE_DEPTH, 1, 1, b.texture, KGPU_PLANE_DEPTH);
    uint32_t at = 0;
    auto pull = [&](uint64_t texture, uint32_t mip, uint32_t layer, uint32_t plane) {
        s.add(KGPU_OP_COPY_TEXTURE_TO_BUFFER, (struct kgpu_op_copy_texture_to_buffer){ {}, texture, back.buffer, at, 256, mip, layer, 0, 0, 0, 1, 1, 1, 256, plane });
        at += 256;
    };
    for (uint64_t texture : { a.texture, b.texture })
        for (uint32_t plane = 1; plane < 3; plane++)
            for (uint32_t k = 0; k < 4; k++) pull(texture, k % 2, k / 2, plane);
    pull(plain.texture, 0, 0, 0);
    run(s);
    text[0] = 0;
    for (int k = 0; k < 17; k++)
        snprintf(text + strlen(text), sizeof text - strlen(text), "%s%d", k ? "," : "", k == 16 || k % 8 < 4 ? (int)(*(const float *)(pixels() + k * 256) * 100) : pixels()[k * 256]);
    check("planar_copy", !strcmp(text, "50,50,50,25,3,3,3,3,25,25,25,25,9,9,9,3,50"), text);
}

// 条件：不成立就不画、不清。条件是 CPU 写的、显卡写的各来一遍；是 0、是 1、只有高 32 位有数，两种问法
static void conditions()
{
    struct kgpu_buffer_create seen = {}, dark = {};
    seen.bytes = dark.bytes = 64, seen.cpu_visible = 1;
    buffer_create(&seen), buffer_create(&dark);
    const uint64_t values[3] = { 0, 1, 0x100000000ull };
    memcpy((void *)seen.contents, values, sizeof values);
    const unsigned want[8] = { 231, 462, 462, 462, 231, 231, 0, 4096 };
    for (int by_gpu = 0; by_gpu < 2; by_gpu++)
        for (unsigned i = 0; i < 8; i++) { // 6、7：清屏听不听
            List s;
            if (by_gpu) s.add(KGPU_OP_COPY_BUFFER, (struct kgpu_op_copy_buffer){ {}, dark.buffer, seen.buffer, 0, 0, 64 });
            begin(s, one.texture, pipes[PLAIN]);
            s.add(KGPU_OP_PREDICATION, (struct kgpu_op_predication){ {}, by_gpu ? dark.buffer : seen.buffer, (i < 6 ? i % 3 : i - 6) * 8ull, i >= 3 && i < 6, !by_gpu });
            if (i < 6) draw(s, 0, 3);
            else clear(s, one.texture, 0, 0, 1, 1, 1, 0, 1);
            s.add(KGPU_OP_PREDICATION, (struct kgpu_op_predication){});
            if (i < 6) draw(s, 3, 3);
            read_back(s, one.texture), run(s);
            char name[60];
            snprintf(name, sizeof name, "条件 %u %s", i, by_gpu ? "显卡写的" : "CPU 写的");
            snprintf(text, sizeof text, "%u", 4096 - count(0)), check(name, 4096 - count(0) == want[i], text);
        }
}

// CPU 直接读写贴图
static void direct()
{
    struct kgpu_texture_create picture = one;
    picture.width = picture.height = 8, picture.use = KGPU_USE_SHADER_READ | KGPU_USE_CPU, picture.mips = 4;
    texture_create(&picture);
    uint32_t in[64], out[64] = {}, small[4] = { 1, 2, 3, 4 }, got[4] = {};
    for (uint32_t i = 0; i < 64; i++) in[i] = 0x01020304 * (i + 1);
    struct kgpu_texture_bytes whole = { picture.texture, (uint64_t)in, 32, 256, 0, 0, 0, 0, 0, ~0u, ~0u, ~0u, 1, 0 }, third = { picture.texture, (uint64_t)small, 8, 16, 2, 0, 0, 0, 0, ~0u, ~0u, ~0u, 1, 0 };
    const unsigned wrote = texture_bytes(&whole) | texture_bytes(&third);
    whole.data = (uint64_t)out, whole.write = 0, third.data = (uint64_t)got, third.write = 0;
    const unsigned read = texture_bytes(&whole) | texture_bytes(&third);
    snprintf(text, sizeof text, "写答 %x 读答 %x", wrote, read);
    check("CPU 直接读写（第 0 级）", !wrote && !read && !memcmp(in, out, sizeof in), text), check("CPU 直接读写（第 2 级）", !memcmp(small, got, sizeof got), text);
}

// 一个采样点一个采样点地读 (1, 1) 那个像素：把探针用的计算着色器翻出来，直接绑上跑（不经描述符堆）
static bool read_samples(const void *dxil, size_t bytes, uint64_t texture, int *out)
{
    kdxil::Shader cs;
    std::string why;
    NSError *error = nil;
    kdxil::translate(dxil, bytes, cs, why);
    id<MTLLibrary> library = [device() newLibraryWithSource:@(cs.msl.c_str()) options:nil error:&error];
    id<MTLFunction> function = [library newFunctionWithName:@"keainie_main"];
    id<MTLComputePipelineState> state = function ? [device() newComputePipelineStateWithFunction:function error:&error] : nil;
    id<MTLBuffer> answer = [device() newBufferWithLength:64 options:MTLResourceStorageModeShared];
    if (!state) return printf("错 读采样点的着色器：%s %s\n", why.c_str(), error.localizedDescription.UTF8String ?: ""), wrong++, false;
    id<MTLTexture> from = borrow(texture);
    id<MTLCommandBuffer> c = [[device() newCommandQueue] commandBuffer];
    id<MTLComputeCommandEncoder> e = [c computeCommandEncoder];
    [e setComputePipelineState:state];
    for (const kdxil::Resource &one : cs.resources) {
        if (one.buffer) [e setBuffer:answer offset:0 atIndex:one.slot];
        else if (one.lower == 0) [e setTexture:from atIndex:one.slot];
        else // 模板：D3D 放在第二个分量（格式 X32_TYPELESS_G8X24_UINT）
            [e setTexture:[from newTextureViewWithPixelFormat:MTLPixelFormatX32_Stencil8 textureType:from.textureType levels:NSMakeRange(0, 1) slices:NSMakeRange(0, 1)
                                                       swizzle:MTLTextureSwizzleChannelsMake(MTLTextureSwizzleZero, MTLTextureSwizzleRed, MTLTextureSwizzleZero, MTLTextureSwizzleOne)] atIndex:one.slot];
    }
    [e dispatchThreadgroups:MTLSizeMake(1, 1, 1) threadsPerThreadgroup:MTLSizeMake(4, 1, 1)];
    [e endEncoding];
    [c commit];
    [c waitUntilCompleted];
    memcpy(out, answer.contents, 64);
    return true;
}
#define READ(shader, texture, out) read_samples(shader##_dxil, sizeof shader##_dxil, texture, out)
static void say_samples(const int *v, int columns)
{
    text[0] = 0;
    for (int s = 0; s < 4; s++)
        for (int c = 0; c < columns; c++) snprintf(text + strlen(text), sizeof text - strlen(text), "%s%d", c ? "/" : s ? "," : "", v[s * 4 + c]);
}
// 只用顶点号的管线（many.hlsl 的 vs_whole、vs_tilt），4 倍
static uint64_t many_pipe(const void *vs, size_t vs_bytes, const void *ps, size_t ps_bytes, uint32_t format, uint32_t depth, uint32_t mask)
{
    struct kgpu_pipeline_create p = {};
    p.vs = (uint64_t)vs, p.vs_bytes = vs_bytes, p.ps = (uint64_t)ps, p.ps_bytes = ps_bytes, p.topology_type = 3;
    if (format) p.target_formats[0] = format, p.write_masks[0] = 15, p.target_count = 1;
    if (depth) p.depth_format = depth, p.depth_enable = p.depth_write = 1, p.depth_func = 8, p.stencil_enable = 1, p.stencil_read_mask = p.stencil_write_mask = 255;
    p.front_fail = p.back_fail = p.front_depth_fail = p.back_depth_fail = 1, p.front_pass = p.back_pass = 3, p.front_func = p.back_func = 8; // 留着、留着、换成参考值、总是过
    p.sample_count = 4, p.sample_mask = mask, p.cull_mode = 1, p.depth_clip = 1;
    pipeline_create(&p);
    if (!p.pipeline) printf("错 管线没建成：%s\n", p.error), wrong++;
    return p.pipeline;
}
#define CODE(name) name##_dxil, sizeof name##_dxil
static void small_view(List &s, float z0, float z1)
{
    s.add(KGPU_OP_VIEWPORT, (struct one_view){ {}, 1, 0, { 0, 0, 8, 8, z0, z1 } });
    s.add(KGPU_OP_SCISSOR, (struct one_scissor){ {}, 1, 0, { 0, 0, 8, 8 } });
}

// 像素着色器：位置带 sample、centroid 修饰的，自己写覆盖掩码的
static void shaders()
{
    const struct { const char *name; const void *vs; size_t vs_bytes; const void *ps; size_t ps_bytes; uint32_t mask, format; const char *want; } ways[] = {
        { "many_place", CODE(many_tilt), CODE(many_place), ~0u, 2, "1536/512/2080/4096,3584/1536/2112/4096,512/2560/1984/4096,2560/3584/2016/4096" },
        { "many_place_plain", CODE(many_tilt), CODE(many_place_plain), ~0u, 2, "2048/2048/2048/0,2048/2048/2048/4096,2048/2048/2048/8192,2048/2048/2048/12288" },
        { "many_place_middle", CODE(many_tilt), CODE(many_place_middle), ~0u, 2, "2048/2048/2048/4096,2048/2048/2048/4096,2048/2048/2048/4096,2048/2048/2048/4096" },
        { "many_cover", CODE(many_whole), CODE(many_cover), ~0u, 28, "0/0/0/0,4096/4096/0/4096,4096/4096/0/4096,0/0/0/0" },
        { "many_cover_masked", CODE(many_whole), CODE(many_cover), 5, 28, "0/0/0/0,0/0/0/0,4096/4096/0/4096,0/0/0/0" },
        { "many_mask_none", CODE(many_whole), CODE(many_ps), 0, 28, "0/0/0/0,0/0/0/0,0/0/0/0,0/0/0/0" },
    };
    for (auto &way : ways) {
        struct kgpu_texture_create many = one;
        many.width = many.height = 8, many.samples = 4, many.dxgi_format = way.format;
        texture_create(&many);
        const uint64_t pipe = many_pipe(way.vs, way.vs_bytes, way.ps, way.ps_bytes, way.format, 0, way.mask);
        List s;
        begin(s, many.texture, pipe), small_view(s, 0, 1);
        clear(s, many.texture, 0, 0, 1, 0, 0, 0, 0);
        draw(s, 0, 3), run(s);
        int v[16];
        if (READ(many_cs, many.texture, v)) say_samples(v, 4), check(way.name, !strcmp(text, way.want), text);
    }
}

// 四倍的深度带模板：一个采样点一个深度、一个模板；只拷一面；解析成最小、最大、平均，整张的、一块的、只解析模板的，另一面不许动；解析到不能当渲染目标的
static void depths()
{
    static const float depth_of[4] = { 0.125f, 0.5f, 0.25f, 0.875f };
    static const uint32_t stencil_of[4] = { 7, 200, 3, 90 };
    struct kgpu_texture_create a = deep_four, b, flat, plain;
    a.width = a.height = 8, a.dxgi_format = 20;
    b = flat = plain = a, flat.samples = 1, plain.samples = 1, plain.dxgi_format = 41, plain.use = KGPU_USE_SHADER_READ;
    texture_create(&a), texture_create(&b), texture_create(&flat), texture_create(&plain);
    struct kgpu_texture_create kept = flat; // 只给着色器读的深度带模板：解析到它的一面，另一面不许动
    kept.use = KGPU_USE_SHADER_READ, texture_create(&kept);
    List s;
    clear_deep(s, a.texture, 0, 1, 3, 1, 0);
    struct kgpu_op_set_targets only_depth = {};
    only_depth.depth = a.texture, only_depth.depth_layer_count = 1;
    s.add(KGPU_OP_SET_TARGETS, only_depth);
    for (int k = 0; k < 4; k++) {
        s.add(KGPU_OP_SET_PIPELINE, (struct kgpu_op_set_pipeline){ {}, many_pipe(CODE(many_whole), NULL, 0, 0, 20, 1u << k) });
        s.add(KGPU_OP_STENCIL_REF, (struct kgpu_op_stencil_ref){ {}, stencil_of[k], 0 });
        small_view(s, depth_of[k], depth_of[k]);
        draw(s, 0, 3);
    }
    run(s);
    int v[16];
    if (READ(many_deep, a.texture, v)) say_samples(v, 2), check("many_deep_d32s8", !strcmp(text, "512/7,2048/200,1024/3,3584/90"), text);
    for (uint32_t plane = 1; plane < 3; plane++) {
        List c;
        clear_deep(c, b.texture, 0, 1, 3, 0.0625f, 99);
        c.add(KGPU_OP_COPY_TEXTURE, (struct kgpu_op_copy_texture){ {}, b.texture, a.texture, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, plane, plane, 0 });
        run(c);
        if (READ(many_deep, b.texture, v))
            say_samples(v, 2), check(plane == 1 ? "many_plane_d32s8 深度" : "many_plane_d32s8 模板", !strcmp(text, plane == 1 ? "512/99,2048/99,1024/99,3584/99" : "256/7,256/200,256/3,256/90"), text);
    }
    const struct { const char *name; uint32_t plane, mode; bool part, color; const char *want; bool kept; } ways[] = {
        { "深度最小", 1, 1, false, false, "512/99 512/99" },    { "深度最大", 1, 2, false, false, "3584/99 3584/99" }, { "深度平均", 1, 3, false, false, "1792/99 1792/99" },
        { "深度最小，一块", 1, 1, true, false, "512/99 256/99" }, { "深度最大，一块", 1, 2, true, false, "3584/99 256/99" }, { "深度平均，一块", 1, 3, true, false, "1792/99 256/99" },
        { "模板最小", 2, 1, false, false, "256/3 256/3" },       { "模板最大", 2, 2, false, false, "256/200 256/200" }, { "模板最小，一块", 2, 1, true, false, "256/3 256/99" },
        { "深度最大到普通贴图", 1, 2, false, true, "3584 3584" }, { "深度平均到普通贴图", 1, 3, false, true, "1792 1792" },
        { "深度最大到只读的", 1, 2, false, false, "3584/99 3584/99", true }, { "模板最小到只读的", 2, 1, false, false, "256/3 256/3", true },
        { "深度最大到只读的，一块", 1, 2, true, false, "3584/99 256/99", true },
    };
    for (auto &way : ways) {
        List c;
        clear_deep(c, flat.texture, 0, 1, 3, 0.0625f, 99);
        const uint64_t to = way.color ? plain.texture : way.kept ? kept.texture : flat.texture;
        if (way.kept) c.add(KGPU_OP_COPY_TEXTURE, (struct kgpu_op_copy_texture){ {}, to, flat.texture, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 });
        c.add(KGPU_OP_RESOLVE, (struct kgpu_op_resolve){ {}, to, a.texture, 0, 0, 0, 0, 0, 0, 0, way.part ? 4u : 0, way.part ? 4u : 0, way.mode, way.plane, way.color ? 0 : way.plane });
        for (uint32_t k = 0; k < 4; k++)
            if (!way.color || k < 2)
                c.add(KGPU_OP_COPY_TEXTURE_TO_BUFFER, (struct kgpu_op_copy_texture_to_buffer){ {}, to, back.buffer, k * 256ull, 256, 0, 0, 1 + k % 2 * 4, 1 + k % 2 * 4, 0, 1, 1, 1, 256, way.color ? 0 : 1 + k / 2 });
        run(c);
        auto d = [](int k) { return (int)(*(const float *)(pixels() + k * 256) * 4096 + 0.5f); };
        if (way.color) snprintf(text, sizeof text, "%d %d", d(0), d(1));
        else snprintf(text, sizeof text, "%d/%u %d/%u", d(0), pixels()[2 * 256], d(1), pixels()[3 * 256]);
        check(way.name, !strcmp(text, way.want), text);
    }
}

// 颜色：取最小最大（Metal 只会平均）、整数的；格式不一样的四倍拷贝；空的多重采样视图读出来是 0
static void colors()
{
    const struct { const char *name; const void *ps; size_t bytes; uint32_t format, mode; bool bare; uint32_t want; } ways[] = {
        { "many_color_min", CODE(many_ps), 28, 1, false, 0 },
        { "many_color_max", CODE(many_ps), 28, 2, false, 0xffffffff },
        { "many_color_min_uint", CODE(many_ps_uint), 42, 1, false, 1 },
        { "many_color_max_sint", CODE(many_ps_sint), 43, 2, false, 3 },
        { "many_typeless_bare", CODE(many_ps), 29, 3, true, 0xbfe189e1 },
        { "颜色平均到不能当渲染目标的", CODE(many_ps), 28, 3, true, 0xbfbf40bf },
        { "use_resolve_41", CODE(many_ps), 41, 3, false, 0x3f400000 },
    };
    for (auto &way : ways) {
        struct kgpu_texture_create many = one, flat = one;
        many.width = many.height = flat.width = flat.height = 8, many.samples = 4, many.dxgi_format = flat.dxgi_format = way.format;
        if (way.bare) flat.use = KGPU_USE_SHADER_READ;
        texture_create(&many), texture_create(&flat);
        List s;
        begin(s, many.texture, many_pipe(CODE(many_whole), way.ps, way.bytes, way.format, 0, ~0u)), small_view(s, 0, 1);
        draw(s, 0, 3);
        s.add(KGPU_OP_RESOLVE, (struct kgpu_op_resolve){ {}, flat.texture, many.texture, 0, 0, 0, 0, 0, 0, 0, 0, 0, way.mode, 0, 0 });
        read_back(s, flat.texture, 0, 0, 8), run(s);
        const uint32_t got = *(const uint32_t *)(pixels() + 256 + 4);
        snprintf(text, sizeof text, "%08x", got), check(way.name, got == way.want, text);
    }
    { // 四倍的 RGBA8 拷成四倍的 R32_UINT：位照搬
        struct kgpu_texture_create from = one, to = one;
        from.width = from.height = to.width = to.height = 8, from.samples = to.samples = 4, to.dxgi_format = 42;
        texture_create(&from), texture_create(&to);
        List s;
        begin(s, from.texture, many_pipe(CODE(many_whole), CODE(many_ps), 28, 0, ~0u)), small_view(s, 0, 1);
        draw(s, 0, 3);
        s.add(KGPU_OP_COPY_TEXTURE, (struct kgpu_op_copy_texture){ {}, to.texture, from.texture });
        run(s);
        int v[16];
        if (READ(many_cs_uint, to.texture, v)) say_samples(v, 1), check("四倍换格式拷", !strcmp(text, "-65281,-16711681,16711935,-65536"), text);
    }
    id<MTLTexture> blank = blank_texture(KGPU_SHAPE_2D_MS, 28, false);
    int v[16];
    if (!blank) return check("many_empty", false, "空的多重采样视图建不出来");
    const uint64_t handle = give(blank, Alive::TEXTURE);
    if (READ(many_cs, handle, v)) say_samples(v, 4), check("many_empty", !strcmp(text, "0/0/0/0,0/0/0/0,0/0/0/0,0/0/0/0"), text);
}

// 两条队列：一条反复拿显卡写的条件画，一条反复把时间戳解析到显卡的缓冲里，谁也不许等死（v5-75 审查量到过停 4 秒）
static void two_queues()
{
    struct kgpu_buffer_create source = {}, dark = {}, stamps = {};
    source.bytes = dark.bytes = stamps.bytes = 64, source.cpu_visible = 1;
    buffer_create(&source), buffer_create(&dark), buffer_create(&stamps);
    ((uint64_t *)source.contents)[0] = 1;
    struct kgpu_query_heap_create heap = { 1, 4, 0 };
    query_heap_create(&heap);
    if (!heap.heap) return check("两条队列", false, "时间戳堆建不出来");
    std::atomic<int> bad{ 0 };
    auto line = [&](bool conditional) {
        uint64_t mine = 0;
        for (int k = 0; k < 60; k++) {
            List s;
            if (conditional) {
                s.add(KGPU_OP_COPY_BUFFER, (struct kgpu_op_copy_buffer){ {}, dark.buffer, source.buffer, 0, 0, 64 });
                begin(s, one.texture, pipes[PLAIN]);
                s.add(KGPU_OP_PREDICATION, (struct kgpu_op_predication){ {}, dark.buffer, 0, 0, 0 });
                draw(s, 0, 3);
            } else {
                s.add(KGPU_OP_QUERY, (struct kgpu_op_query){ {}, heap.heap, 0, 0 });
                s.add(KGPU_OP_COPY_BUFFER, (struct kgpu_op_copy_buffer){ {}, stamps.buffer, source.buffer, 32, 0, 8 });
                s.add(KGPU_OP_QUERY, (struct kgpu_op_query){ {}, heap.heap, 0, 1 });
                s.add(KGPU_OP_RESOLVE_QUERY, (struct kgpu_op_resolve_query){ {}, heap.heap, stamps.buffer, 0, 0, 2, 0, 0 });
            }
            struct kgpu_execute e = {};
            e.stream = (uint64_t)s.bytes.data(), e.bytes = s.bytes.size(), e.after = mine;
            execute(&e);
            if (e.error || e.hung) bad++;
            if (e.ticket) mine = e.ticket;
            struct kgpu_wait w = { mine, 0, 0 };
            if (k % 8 == 7) wait_idle(&w), bad += w.hung;
        }
    };
    const double from = CACurrentMediaTime();
    std::thread a(line, true), b(line, false);
    a.join(), b.join();
    const double took = CACurrentMediaTime() - from;
    snprintf(text, sizeof text, "没做成 %d 次，用了 %.2f 秒", bad.load(), took), check("两条队列", !bad && took < 2, text);
}

// 24 位深度和缓冲互拷：1677 万个数全走一遍，进去再出来一个不差；高 8 位进去是什么都行，出来是 0；模板那一面不动
static void deep24()
{
    enum { WIDE = 4096 };
    struct kgpu_texture_create deep = deep_one;
    deep.dxgi_format = 45, deep.width = deep.height = WIDE;
    struct kgpu_buffer_create in = {}, out = {}, faces = {};
    in.bytes = out.bytes = (uint64_t)WIDE * WIDE * 4 + 256, faces.bytes = (uint64_t)WIDE * WIDE, in.cpu_visible = out.cpu_visible = faces.cpu_visible = 1;
    texture_create(&deep), buffer_create(&in), buffer_create(&out), buffer_create(&faces);
    if (!deep.texture || !in.buffer || !out.buffer || !faces.buffer) return check("24 位深度来回", false, "资源建不出来");
    uint32_t *from = (uint32_t *)((id<MTLBuffer>)borrow(in.buffer)).contents + 64; // 从第 256 字节起
    for (uint32_t i = 0; i < WIDE * WIDE; i++) from[i] = i | i << 24;
    List s;
    clear_deep(s, deep.texture, 0, 1, 3, 0, 7);
    s.add(KGPU_OP_COPY_BUFFER_TO_TEXTURE, (struct kgpu_op_copy_texture_to_buffer){ {}, deep.texture, in.buffer, 256, 0, 0, 0, 0, 0, 0, WIDE, WIDE, 1, WIDE * 4, KGPU_PLANE_DEPTH24 });
    s.add(KGPU_OP_COPY_TEXTURE_TO_BUFFER, (struct kgpu_op_copy_texture_to_buffer){ {}, deep.texture, out.buffer, 256, 0, 0, 0, 0, 0, 0, WIDE, WIDE, 1, WIDE * 4, KGPU_PLANE_DEPTH24 });
    s.add(KGPU_OP_COPY_TEXTURE_TO_BUFFER, (struct kgpu_op_copy_texture_to_buffer){ {}, deep.texture, faces.buffer, 0, 0, 0, 0, 0, 0, 0, WIDE, WIDE, 1, WIDE, KGPU_PLANE_STENCIL });
    run(s);
    const uint32_t *got = (const uint32_t *)((id<MTLBuffer>)borrow(out.buffer)).contents + 64;
    const uint8_t *seven = (const uint8_t *)((id<MTLBuffer>)borrow(faces.buffer)).contents;
    uint32_t bad = 0, first = 0, lost = 0;
    for (uint32_t i = 0; i < WIDE * WIDE; i++) {
        if (got[i] != i && !bad++) first = i;
        lost += seven[i] != 7;
    }
    snprintf(text, sizeof text, "错 %u 个（头一个 %06x 答 %08x），模板变了 %u 个", bad, first, got[first], lost), check("24 位深度来回", !bad && !lost, text);
    for (uint64_t handle : { in.buffer, out.buffer, faces.buffer, deep.texture }) {
        struct kgpu_release gone = { handle };
        release_object(&gone);
    }
}

// 写明全局一致的，在循环里等别的组写（poll.hlsl）：两组来回传球，传满二十下，哪一回转满两百万圈还没等到就算没成。
// 两组是不是同时在跑，谁也不保证，所以跑十回，有一回传满了就算对；读到的要是一直是旧数，十回都传不满
static void far_poll()
{
    const struct { const char *name; const void *code; size_t bytes; } ways[] = {
        { "等别的组写缓冲", poll_raw_dxbc, sizeof poll_raw_dxbc },
        { "等别的组写缓冲，里圈看八格", poll_raw_each_dxbc, sizeof poll_raw_each_dxbc },
        { "等别的组写缓冲，转着看八格", poll_raw_ring_dxbc, sizeof poll_raw_ring_dxbc },
        { "等别的组写缓冲，等到了才看下一格", poll_raw_queue_dxbc, sizeof poll_raw_queue_dxbc },
        { "等别的组写贴图", poll_page_dxbc, sizeof poll_page_dxbc },
        { "等别的组写贴图，里圈看八格", poll_page_each_dxbc, sizeof poll_page_each_dxbc },
        { "等别的组写贴图，转着看八格", poll_page_ring_dxbc, sizeof poll_page_ring_dxbc },
        { "等别的组写贴图，等到了才看下一格", poll_page_queue_dxbc, sizeof poll_page_queue_dxbc },
    };
    id<MTLCommandQueue> queue = [device() newCommandQueue];
    for (auto &way : ways) {
        kdxil::Shader cs;
        std::string why;
        NSError *error = nil;
        kdxil::translate(way.code, way.bytes, cs, why);
        id<MTLLibrary> library = [device() newLibraryWithSource:@(cs.msl.c_str()) options:compile_options(cs.msl_version, cs.keeps_nan) error:&error];
        id<MTLFunction> function = [library newFunctionWithName:@"keainie_main"];
        id<MTLComputePipelineState> state = function ? [device() newComputePipelineStateWithFunction:function error:&error] : nil;
        if (!state) {
            check(way.name, false, error.localizedDescription.UTF8String ?: why.c_str());
            continue;
        }
        std::vector<uint32_t> facts(kdxil::MAX_FACTS, 1024); // 缓冲多大之类的，都往小里说
        MTLTextureDescriptor *flat = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:MTLPixelFormatR32Uint width:64 height:64 mipmapped:NO];
        flat.usage = MTLTextureUsageShaderRead | MTLTextureUsageShaderWrite | MTLTextureUsageShaderAtomic, flat.storageMode = MTLStorageModePrivate;
        int seen = 0;
        for (int turn = 0; turn < 10; turn++) {
            id<MTLTexture> page = [device() newTextureWithDescriptor:flat];
            id<MTLBuffer> said = [device() newBufferWithLength:4096 options:MTLResourceStorageModeShared], raw = [device() newBufferWithLength:4096 options:MTLResourceStorageModeShared];
            id<MTLBuffer> zero = [device() newBufferWithLength:64 * 64 * 4 options:MTLResourceStorageModeShared];
            id<MTLCommandBuffer> c = [queue commandBuffer];
            id<MTLBlitCommandEncoder> b = [c blitCommandEncoder];
            [b copyFromBuffer:zero sourceOffset:0 sourceBytesPerRow:256 sourceBytesPerImage:16384 sourceSize:MTLSizeMake(64, 64, 1) toTexture:page destinationSlice:0 destinationLevel:0 destinationOrigin:MTLOriginMake(0, 0, 0)];
            [b endEncoding];
            id<MTLComputeCommandEncoder> e = [c computeCommandEncoder];
            [e setComputePipelineState:state];
            [e setBytes:facts.data() length:facts.size() * 4 atIndex:kdxil::FACTS_SLOT];
            for (const kdxil::Resource &r : cs.resources) {
                if (r.buffer) [e setBuffer:r.lower ? raw : said offset:0 atIndex:r.slot];
                else [e setTexture:page atIndex:r.slot];
            }
            [e dispatchThreadgroups:MTLSizeMake(2, 1, 1) threadsPerThreadgroup:MTLSizeMake(1, 1, 1)];
            [e endEncoding];
            [c commit], [c waitUntilCompleted];
            seen += *(const uint32_t *)said.contents == 2;
        }
        snprintf(text, sizeof text, "十回里传满 %d 回", seen), check(way.name, seen > 0, text);
    }
}

// 一块缓冲里换着位置建类型视图：Metal 那边每种（格式、可写）只该有一个，缓冲放掉时一起放掉。
// 以前一个位置一个，影之刃零打半小时攒到 74 万个，系统把程序停了（gpu.mm 的 typed_view）
static void many_views()
{
    struct kgpu_buffer_create big = {};
    big.bytes = 16 << 20;
    blank_buffer(); // 空视图的替身头一回用到才建，先建好再数
    const size_t start = resident_count();
    buffer_create(&big);
    const size_t alone = resident_count();
    unsigned bad = 0;
    for (uint32_t i = 0; i < 200000; i++) {
        struct kgpu_descriptor d = {};
        d.kind = i & 1 ? KGPU_DESCRIPTOR_RW_BUFFER : KGPU_DESCRIPTOR_BUFFER, d.format = i & 2 ? 42 : 10; // R32_UINT、R16G16B16A16_FLOAT
        d.object = big.buffer, d.offset = i * 128u, d.size = 64;
        struct kgpu_describe one = { (uint64_t)(uintptr_t)&d };
        const bool inside = i * 128u < big.bytes; // 过了末尾的答没做成（PE 那边再当空视图）
        bad += describe(&one) ? inside : !inside || d.size != 64 || d.offset != i * 128u || d.shift != (i & 2 ? 2 : 3);
    }
    const size_t made = resident_count() - alone;
    struct kgpu_release gone = { big.buffer };
    release_object(&gone);
    snprintf(text, sizeof text, "二十万个位置建了 %zu 个，答错 %u 个，放掉以后剩 %zd 个", made, bad, (ssize_t)(resident_count() - start));
    check("类型缓冲的视图", made == 4 && !bad && resident_count() == start, text);
}

// 命令列表分不分出去编（EncodeLoad）：当场编的占多少时间看得准，分出去以后照字节折算；来回之间留一截，不来回跳
static void loads()
{
    EncodeLoad load;
    uint64_t now = 1;
    // 一秒：每毫秒来一条 1000 字节的，当场编要 cost 微秒
    const auto second = [&](double cost, bool inside) {
        for (int i = 0; i < 1000; i++) load.note(1000, inside ? (uint64_t)(cost * 1000) : 0, now += 1000000);
        return load.behind;
    };
    const auto rate = [&](size_t size) {
        for (int i = 0; i < 1000; i++) load.note(size, 0, now += 1000000);
        return load.behind;
    };
    check("编得过来的当场编", !second(500, true), "");
    check("没到九成的当场编", !second(850, true), "");
    check("编不过来的分出去", second(950, true), "");
    check("分出去以后一样多的活不收回来", rate(1000), "");
    check("只少一点不收回来", rate(890), "");
    check("活少了收回来", !rate(700), "");
    check("收回来以后不马上又分出去", !second(850, true), "");
}

// 读得多改得少的锁：几条线程一直查，一条一直登记、除名，查到的种类不许错，除了名的查不到
static void readers()
{
    std::atomic<bool> stop{ false };
    std::atomic<unsigned> bad{ 0 }, seen{ 0 };
    NSMutableArray *kept = [NSMutableArray new];
    for (int i = 0; i < 64; i++) [kept addObject:[NSObject new]];
    const auto handle = [&](int i) { return (uint64_t)(uintptr_t)(__bridge void *)kept[(NSUInteger)i]; };
    for (int i = 0; i < 32; i++) enlist(kept[(NSUInteger)i], i % 2 ? Alive::BUFFER : Alive::TEXTURE);
    std::vector<std::thread> threads;
    for (int t = 0; t < 6; t++)
        threads.emplace_back([&, t] {
            for (unsigned n = (unsigned)t; !stop; n++) {
                const int i = (int)(n % 32);
                void *views = &stop;
                if (from_descriptor(handle(i), i % 2 ? Alive::BUFFER : Alive::TEXTURE, &views) == nil || views) bad++;
                if (from_descriptor(handle(i), Alive::SAMPLER) != nil) bad++;
                seen++;
            }
        });
    for (int turn = 0; turn < 4000; turn++) {
        const int i = 32 + turn % 32;
        enlist(kept[(NSUInteger)i], Alive::BUFFER);
        remember_views(kept[(NSUInteger)i], &bad);
        void *views = nullptr;
        if (from_descriptor(handle(i), Alive::BUFFER, &views) == nil || views != &bad) bad++;
        strike(kept[(NSUInteger)i]);
        if (from_descriptor(handle(i), Alive::BUFFER) != nil) bad++;
    }
    stop = true;
    for (std::thread &one : threads) one.join();
    for (int i = 0; i < 32; i++) strike(kept[(NSUInteger)i]);
    check("登记表几条线程一起查、一条在改", !bad && seen > 1000, "");
}

// 着色语言的版本报低了的：退到 3.1 编得过；本来就不对的照样说编不过
static void versions()
{
    NSError *failed = nil;
    NSString *atomic = @"#include <metal_stdlib>\nusing namespace metal;\nkernel void keainie_main(texture2d<uint, access::read_write> t [[texture(0)]]) { t.atomic_fetch_add(uint2(0), uint4(1)); }\n";
    check("着色语言版本报低了的退到 3.1", library_from(atomic, 24, false, &failed) != nil, "");
    failed = nil;
    check("编不过的说编不过", library_from(@"kernel void keainie_main() { nonsense; }\n", 24, false, &failed) == nil && failed != nil, "");
}

int main()
{
    if (!open_scene()) return printf("错 准备不成\n"), 1;
    samples(), rects(), planes(), shaders(), depths(), colors(), conditions(), direct(), deep24(), two_queues(), many_views(), far_poll(), loads(), readers(), versions();
    printf(wrong ? "错 %d 处\n" : "都对\n", wrong);
    return wrong != 0;
}
