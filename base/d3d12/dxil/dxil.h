// SPDX-License-Identifier: MIT
// DXIL → Metal 着色语言（里程碑 M7b）。读 DXBC 容器里的 DXIL 段（LLVM 3.7 的位码），出一份 Metal 着色语言的源码和输入输出的样子。
// 依据只有公开文档：LLVM 的「LLVM Bitcode File Format」「LLVM Language Reference」，DirectXShaderCompiler 仓库里公开的 DXIL 说明（docs/DXIL.rst）。
// 不看微软的实现源码。放在 Mac 那一半：在 Mac 上直接编、直接测，不经 Wine；以后 Mac 那一半搬进原生进程，翻译也跟着原生。
#pragma once
#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

namespace kdxil {

enum Stage { STAGE_PIXEL = 0, STAGE_VERTEX = 1, STAGE_GEOMETRY = 2, STAGE_HULL = 3, STAGE_DOMAIN = 4, STAGE_COMPUTE = 5 };

// 签名里的一项（DXIL 说明「Signature Element」）
struct Element {
    unsigned id = 0;
    std::string semantic;          // 原样（D3D 按不分大小写比）
    std::vector<unsigned> indices; // 语义编号，几行就几个
    unsigned component_type = 0;   // 9 是 32 位浮点、4 是 32 位有符号、5 是 32 位无符号……（DXIL 的 ComponentType）
    unsigned system_value = 0;     // 0 是普通的、3 是 SV_Position、16 是 SV_Target……（DXIL 的 SemanticKind）
    unsigned interpolation = 0;    // 2 线性、4 线性不带透视……（DXIL 的 InterpolationMode）
    unsigned rows = 1, columns = 4, start_row = 0, start_column = 0;
};

// 着色器用到的一种资源（DXIL 说明「Resource Metadata」，`!dx.resources` 里的一项），和翻出来的 Metal 里放在第几号
enum ResourceClass { CLASS_SRV = 0, CLASS_UAV = 1, CLASS_CBV = 2, CLASS_SAMPLER = 3 };
// 着色器要知道、Metal 的绑定上又没有的数：都经 FACTS_SLOT 那个 uint 数组给。用到哪个排哪个，一个挨一个（以前按槽号分段排，槽多了几段就撞）
enum FactKind : uint8_t {
    FACT_FIRST,   // 类型缓冲：从第几个元素起。绑上去的 Metal 视图总是盖着整块缓冲（gpu.mm 的 typed_view），D3D12 的视图从哪起、多长由着色器自己算
    FACT_COUNT,   // 类型缓冲：看几个元素
    FACT_BYTES,   // 缓冲：视图几个字节；计数器：有没有，没有是 0
    FACT_BIAS,    // 采样器：细节层偏移（小数）。Metal 的采样器 Apple10（M5）起才有这一项，只能自己加（探针 usual_mip）
    FACT_LOD_MIN, // 采样器：细节层的下限、上限（小数）
    FACT_LOD_MAX,
    FACT_START,   // 资源数组：从描述符堆里第几格起
    FACT_UNORM,   // 被比较的深度纹理：视图是不是定点格式，是的话比较值先夹到 0 到 1（探针 usual_compare_over）
};
struct Fact {
    FactKind kind = FACT_FIRST;
    unsigned place = 0; // 数组里第几个
};
struct Resource {
    ResourceClass cls = CLASS_SRV;
    unsigned id = 0;           // 同一类里的第几个（CreateHandle 的 rangeId）
    unsigned space = 0, lower = 0, count = 1; // 寄存器空间、起始寄存器、几个（0xffffffff 是不限）
    unsigned shape = 0;        // DXIL 的 ResourceKind：2 是二维纹理、11 是原始缓冲、12 是结构缓冲、13 是常量缓冲……
    unsigned element = 0;      // 纹理、类型缓冲里一个元素的分量类型（同 Element::component_type）
    unsigned stride = 0;       // 结构缓冲一项几个字节；常量缓冲是总字节数
    bool buffer = false;       // 在 Metal 里是缓冲（[[buffer]]），否则是纹理（[[texture]]）或采样器（[[sampler]]）
    unsigned slot = 0;         // Metal 里的号：缓冲、纹理、采样器各自从 0 数
    std::vector<Fact> facts;   // 绑的时候要往 FACTS_SLOT 那个数组里填哪几个数
    std::string heap;          // 着色器模型 6.6 从描述符堆里按下标取的（ResourceDescriptorHeap[i]）：描述符那一格的写法；不绑，经堆读
    bool depth = false;        // 被比较采样（SampleCmp）过：声明成 Metal 的深度纹理，只有深度纹理有 sample_compare；读出来只有一个分量
    int more = -1;             // 不直接绑、放进参数缓冲（MORE_SLOT）的第几项：第 16 个起的采样器、第 9 张起的可读写纹理；-1 是直接绑
    bool part = false;         // 资源数组里用常量下标点名的那一个：lower 是它自己的寄存器，照单个的绑
    bool picked = false;       // 资源数组按算出来的下标挑：不绑，表里的格子当描述符堆读（heap_views），这一排从堆里第几格起是 FACT_START
    bool counter = false;      // 不是缓冲本身，是它带的计数器（视图里的 pCounterResource）
    bool shared = false;       // 可读写的写明了全局一致（HLSL 的 globallycoherent）：别的线程组写的也要读得到
    bool single() const { return count == 1 || part; }
};

// 无绑定（着色器模型 6.6）：描述符堆在 GPU 上是一串 32 字节的格子（kgpu.h 的 kgpu_descriptor），开头 8 字节是纹理、采样器的
// gpuResourceID 或缓冲的 GPU 地址，第 24 字节起是视图的字节数，第 28 字节起是种类、格式、mip、类型缓冲凑整多出来的元素数。
// 着色器按资源的样子用几种视角读同一块堆，每种视角占一个缓冲槽，接在着色器自己的缓冲后面；顶点着色器到 HEAP_SLOT_VERTEX_END 为止（后面是顶点缓冲），
// 像素、计算着色器到 HEAP_SLOT_END 为止
constexpr unsigned HEAP_SLOT_VERTEX_END = 16, HEAP_SLOT_END = 29;
struct HeapView {
    unsigned slot = 0;
    bool samplers = false; // 采样器堆，否则是资源堆（CBV、SRV、UAV）
};

// FactKind 那些数放在这个缓冲槽（一个 uint 数组，MAX_FACTS 是 setBytes 的上限 4096 字节）
constexpr unsigned FACTS_SLOT = 30, MAX_FACTS = 1024;
// 类型缓冲的 Metal 视图从 2 的 27 次方个元素的整数倍起、最宽是它的两倍减 1（Metal 的上限是 2 的 28 次方）。
// D3D12 的视图最多就 2 的 27 次方个元素（D3D12_REQ_BUFFER_RESOURCE_TEXEL_COUNT_2_TO_EXP），所以从哪起都整个落在一个里头
constexpr unsigned TYPED_WINDOW = 1u << 27;
// 描述符格子里 meta 的低 8 位是种类：带计数器的缓冲是这个数（kgpu.h 的 KGPU_DESCRIPTOR_COUNTED_BUFFER）
constexpr unsigned COUNTED_BUFFER = 9;
// Metal 一个阶段只能直接绑 16 个采样器、一个函数只能直接绑 8 张可读写纹理（D3D12 都能多得多）：多出来的放进参数缓冲
// （一个接一个的 gpuResourceID，每项 8 字节，按 Resource::more 排；参数缓冲里的没有这么小的上限），像素、计算着色器用这个缓冲槽（顶点缓冲只绑在顶点阶段）
constexpr unsigned DIRECT_SAMPLERS = 16;
constexpr unsigned DIRECT_READ_WRITE_TEXTURES = 8;
constexpr unsigned MORE_SAMPLERS_SLOT = 29;
// 顶点着色器自己说画到第几层的，这个槽给它这一趟一共几层（一个 uint）：过了界的层号写进去会把显卡卡死，得在着色器里当 0
constexpr unsigned LAYERS_SLOT = 29;
constexpr unsigned MAX_VIEWPORTS = 16;

struct Shader {
    Stage stage = STAGE_PIXEL;
    unsigned major = 6, minor = 0;
    std::string entry;            // 着色器里的函数名
    std::vector<Element> inputs, outputs;
    std::vector<Element> constants; // 外壳着色器给每块面算的那些数（SV_TessFactor 和程序自己的），域着色器读的也是它
    std::vector<Resource> resources; // 翻出来的 Metal 函数按 slot 收这些资源
    unsigned threads[3] = { 1, 1, 1 }; // 计算着色器一组几个线程
    std::string msl;              // Metal 着色语言源码，入口函数叫 keainie_main
    std::vector<std::string> missing; // 还不会翻的东西，一样一行；不空就别用 msl
    std::vector<std::string> notes;   // 翻出来了，可是有一点保证不了的：日志里说一声
    std::vector<HeapView> heap_views; // 着色器从描述符堆里取资源：这几个缓冲槽绑上当前的堆
    unsigned facts = 0; // 一共要几个 FactKind 那样的数
    // 至少要哪一版 Metal 着色语言（大版本 * 10 + 小版本）。编译时照这个设，不用系统默认的最新版：
    // 每声明一种贴图类型（维数、分量类型、读写方式各算一种）都要付一笔固定开销，读不读、着色器多短都一样，新版更贵：M2 Max 上一种
    // 2.4 版 11 毫秒，3.0 版 15，3.1 版 28，3.2 版 50（v5-90）。所以默认给低的，用到新东西的地方各自往上报：
    // 3.0 网格着色器，3.1 纹理上的原子和 64 位纹理，3.2 带内存序和范围的 atomic_thread_fence、memory_coherence
    unsigned msl_version = 24;
    // 编译时不许当作「没有 NaN、没有无穷」：老字节码（着色器模型 4、5）问是不是 NaN 就是拿它和自己比，前面算出来的数一旦标了「不会是 NaN」，
    // 编译器会把这种比较折掉。DXIL 有单独的指令问（IsNaN、IsInf），不用
    bool keeps_nan = false;
    bool writes = false; // 往可读写资源里写（普通的写、原子、计数器）
    // 往资源里写的全是同一种原子操作（0 加、1 与、2 或、3 异或、4 到 7 取小取大）、又不看原值：这里是那一种的号加 1（64 位的再加 16：和 32 位的碰同一格时不能换），几次换着次序做，做完都一样。
    // 别的写法（普通的写、比较交换、换、计数器、几种混着）、不写资源的是 0。也读可读写资源的是 0，只有一种读不碍事：取小取大之前先看一眼
    // 要写的那一格，拿它和要写进去的数比，比不过就不写（看到旧的顶多白写一次）
    unsigned commutes = 0;
    bool early = false; // 像素着色器带 [earlydepthstencil]：先测深度模板再跑
    // 几何着色器（DXIL 说明「Geometry Shader」那一串属性）
    unsigned gs_input = 0;        // 输入图元：1 点、2 线、3 三角形（DXIL 的 InputPrimitive；带邻接的还不会）
    unsigned gs_max_vertices = 0; // 最多出几个顶点
    unsigned gs_topology = 0;     // 出什么：1 点列表、3 线条带、5 三角形条带（D3D_PRIMITIVE_TOPOLOGY 的数）
    unsigned gs_instances = 1;    // [instance(n)]：每个图元跑几遍
    // 外壳、域着色器（DXIL 说明的 kDxilHSStateTag、kDxilDSStateTag；老字节码 hs_decls 那几条，数是一样的）
    unsigned points_in = 0, points_out = 0; // 一块面几个控制点进（域着色器：外壳给几个）、几个出
    unsigned domain = 0; // 1 等值线、2 三角形、3 四边形
    unsigned way = 0;    // 怎么切：1 整数、2 二的幂、3 奇数带小数、4 偶数带小数
    unsigned shape = 0;  // 铺成什么：1 点、2 线、3 顺时针的三角形、4 逆时针的
    unsigned parts = 0;  // 外壳着色器分几段翻（Options::part）：第 0 段是一个控制点跑一遍的，后面的给整块面算数，DXIL 就一段，老字节码 fork、join 各一段
    unsigned times = 1;  // 这一段跑几遍（老字节码的 fork、join）
    bool copies = false; // 没有控制点那一段：进来什么出去什么
    std::string structs; // 域着色器收的控制点、整块面的数长什么样（在它的命名空间里）：前面的着色器照这个样子填
    // 翻成普通函数（mesh_entry 用）：放进 name_space 里，入口要的资源参数（带 [[...]]）记在 params，函数本身的参数去掉 [[...]]
    bool as_function = false;
    unsigned layer_from = 0, view_from = 0; // 见 Options
    std::string name_space;
    std::vector<std::string> params;
};

struct Options {
    bool function = false;  // 翻成普通函数，不是入口（顶点、几何着色器拼成网格着色器时用）
    std::string name_space; // 放进哪个命名空间
    unsigned first_buffer = 0, first_texture = 0, first_sampler = 0, first_fact = 0; // 资源的 Metal 号从这里数起（两个着色器拼在一起时不重号）
    // 像素着色器读的层号、视口号（SV_RenderTargetArrayIndex、SV_ViewportArrayIndex）从哪拿：0 是光栅化用的那个，
    // 1 是网格着色器每个图元带来的 klayer、kview，2 是顶点着色器带来的。D3D 里过了界的画到第 0 层、第 0 个视口，
    // 像素着色器读到的还是原来写的数（探针 layers_over、layers_volume_view、views_*_index_*）
    unsigned layer_from = 0, view_from = 0;
    bool wide_texture_atomics = true; // 这块显卡的纹理上能不能做 64 位的取大、取小
    bool level_queries = true;        // 这块显卡能不能问采样会落在哪一级（supportsQueryTextureLOD）
    unsigned part = 0;      // 外壳着色器翻哪一段（Shader::parts）
    bool points = false;    // 域着色器后面画的是点：Metal 要写明点多大
    bool primitive = false; // 域着色器后面的像素着色器要图元号：这块面是第几块
    // 像素着色器：管线的 SampleMask 不是全开时，只许画这几个采样点。Metal 的管线上没有这一项，只能让着色器自己输出
    bool masked = false;
    unsigned sample_mask = 0xffffffff;
    // 像素着色器：目标是多重采样的。里面有原子操作的，苹果的显卡一个采样点跑一回，D3D 一个像素只算一回（探针 mask_count）
    bool many = false;
    bool alpha_mask = false; // 像素着色器：管线开着透明度换掩码
    // 像素着色器：画布要的类型和签名里写的对不上时，这个画布按哪一种出（每个画布两位：0 照签名，1 小数，2 无符号，3 有符号）。
    // D3D 照样建得成，位原样写进去；Metal 不让建（探针 cross_）
    unsigned targets = 0;
};

// 翻成功答 true；读坏了（不是 DXIL、位码对不上）答 false，error 说为什么
bool translate(const void *bytes, size_t size, Shader &shader, std::string &error, const Options &options = Options());

// 像素着色器往每个画布出的是哪一种数，只看容器里的输出签名，不翻：每个画布两位，0 不出，1 小数，2 无符号，3 有符号（和 Options::targets 一样）
unsigned target_types(const void *bytes, size_t size);

// 带几何着色器的管线：Metal 没有几何着色器，拿网格着色器做（一个线程组管一个输入图元乘一个几何实例）：
// 线程组里自己按索引从顶点缓冲读顶点（输入布局在建管线时才知道）、调顶点着色器、再调几何着色器，出的三角形条带拆成三角形交给光栅化。
// vs、gs 是按 Options::function 翻的（命名空间 kvs、kgs，gs 的资源号接在 vs 后面）。不会的写进 missing
struct MeshInput {
    std::string semantic;
    unsigned index = 0, format = 0, slot = 0, offset = 0; // 语义编号、DXGI_FORMAT、第几个顶点缓冲（Metal 那边排过的号）、字节
    bool per_instance = false;
    unsigned step = 0;
};
std::string mesh_entry(const Shader &vs, const Shader &gs, const std::vector<MeshInput> &inputs, std::vector<std::string> &missing);
// 带外壳、域着色器的管线（曲面细分）：Metal 自带的细分器铺的点和连法跟 D3D 的不一样，也没有控制点函数，所以也走网格那条路。
// 一块面一个物体（object）线程组：一条线程一个控制点，跑顶点着色器、外壳着色器，头一条再算整块面的数、定要几个网格线程组；
// 每个网格线程组铺这块面的一部分，一个点跑一遍域着色器（细分器见 tess.h）。
// vs、hull、ds 是按 Options::function 翻的，命名空间 kvs、khs（后面几段是 kc1、kc2……）、kds。不会的写进 missing
struct PatchEntry {
    std::string object, mesh;                // 两份源码，入口都叫 keainie_main
    unsigned object_threads = 1, mesh_threads = 1; // 一组几条线程
    unsigned payload = 0;                    // 物体交给网格的数据几个字节
    bool fits = true;                        // 外壳、域着色器说的对得上；对不上的别的都没填
};
bool reads_primitive(const void *bytes, size_t size); // 像素着色器要不要图元号（看输入签名）
PatchEntry patch_entry(const Shader &vs, const std::vector<Shader> &hull, const Shader &ds, const std::vector<MeshInput> &inputs, std::vector<std::string> &missing);
// 网格着色器读顶点缓冲、索引缓冲、画的参数用的缓冲槽（资源用 0 到 15）
constexpr unsigned MESH_VERTEX_SLOT = 16, MESH_VERTEX_SLOTS = 12, MESH_INDEX_SLOT = 28, MESH_DRAW_SLOT = 29;
// 画的时候经 MESH_DRAW_SLOT 交给网格着色器的参数（和 mesh_entry 写出来的 KeainieDraw 一样摆）
struct MeshDraw {
    uint32_t prims, instances, first_instance, indexed; // 一个实例几个输入图元、几个实例
    uint32_t first, index32, strip, layers;             // layers：这个渲染过程一共几层（层号过界当 0，D3D 的规矩；Metal 不管，写出界会把 GPU 卡死）
    int32_t base_vertex;
    uint32_t index_offset;                              // 索引缓冲从第几个字节起
    uint32_t index_size, viewports;                     // 索引缓冲视图几个字节；设了几个视口（视口号过界当 0）
    uint32_t count, cut;                                // 一共几个索引；断开值，0 是不断开（断开值也管成列表的图元，D3D11.3 规格 8.12）
    uint32_t strides[MESH_VERTEX_SLOTS], offsets[MESH_VERTEX_SLOTS];
    uint32_t sizes[MESH_VERTEX_SLOTS];                  // 顶点缓冲视图几个字节：读过了界答 0（D3D 的输入装配就是这样）
    uint32_t blocks, spare;                             // 断开值的表有几块（一块 CUT_BLOCK 个索引），0 是没有表
    uint64_t cuts;                                      // 表在显卡上的地址：头一格是一共凑成几个图元、有没有断开的，后面一块一格
};
// 开了断开值、索引又多的画：每个图元都从头数一遍是平方，所以画以前先列一张表。cut_entries 写出列表用的物体着色器（什么都不画），一条画跑两遍：
// 头一遍（CUT_PASS_SLOT 的 x 是 0）一组数一块，第二遍（x 是 1）一条线程顺着加起来。CUT_TABLE_SLOT 上的缓冲：前面一块 16 字节是头一遍的，
// 接着每格 8 字节，共 blocks + 1 格，是表
constexpr unsigned CUT_BLOCK = 128, CUT_TABLE_SLOT = MESH_VERTEX_SLOT, CUT_PASS_SLOT = MESH_VERTEX_SLOT + 1;
void cut_entries(std::string &object, std::string &mesh);

} // namespace kdxil
