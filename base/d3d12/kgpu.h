/* SPDX-License-Identifier: MIT */
/* Keainie 自己写的 D3D12 → Metal（里程碑 M7b）：Windows 那一半（dxgi.dll、d3d12.dll）和 Mac 那一半（同名的 .so）之间的约定。
 * 两边都是 64 位、同一个进程；每次过桥带一个编号和一个参数块的地址，参数块里只放定宽的数。
 * 句柄（texture、buffer…）是 Mac 那一半给的 64 位数，Windows 那一半只存、只传，不解。
 * 画图不是一次调用过一次桥：命令列表先在 Windows 那一半录成一串命令（下面的 KGPU_OP_*），交的时候整串过桥一次。 */
#ifndef KGPU_H
#define KGPU_H
#include <stdint.h>

enum kgpu_call {
    KGPU_DEVICE_INFO = 0,   /* struct kgpu_device_info */
    KGPU_TEXTURE_CREATE,    /* struct kgpu_texture_create */
    KGPU_BUFFER_CREATE,     /* struct kgpu_buffer_create */
    KGPU_RELEASE,           /* struct kgpu_release */
    KGPU_EXECUTE,           /* struct kgpu_execute */
    KGPU_WAIT_IDLE,         /* 没有参数：等交出去的都画完；给 struct kgpu_wait：等到那一号做完 */
    KGPU_PIPELINE_CREATE,   /* struct kgpu_pipeline_create */
    KGPU_ROOT_CREATE,       /* struct kgpu_root_create */
    KGPU_SAMPLER_CREATE,    /* struct kgpu_sampler_create */
    KGPU_HEAP_CREATE,       /* struct kgpu_heap_create */
    KGPU_ALLOCATION_INFO,   /* struct kgpu_allocation_info */
    KGPU_TEXTURE_VIEW,      /* struct kgpu_texture_view */
    KGPU_QUERY_HEAP_CREATE, /* struct kgpu_query_heap_create */
    KGPU_CLOCK,             /* struct kgpu_clock */
    KGPU_WINDOW_ATTACH,     /* struct kgpu_window_attach */
    KGPU_DESCRIBE,          /* struct kgpu_describe */
    KGPU_HEAP_MEMORY,       /* struct kgpu_heap_memory */
    KGPU_TEXTURE_BYTES,     /* struct kgpu_texture_bytes */
    KGPU_TEXTURE_SHARED,    /* struct kgpu_texture_shared */
    KGPU_EVENT,             /* struct kgpu_event */
    KGPU_CALL_COUNT
};

struct kgpu_device_info {
    uint16_t name[128];         /* 出：显卡的名字，UTF-16，0 结尾 */
    uint64_t recommended_bytes; /* 出：系统建议这块显卡最多用多少内存（MTLDevice 的 recommendedMaxWorkingSetSize） */
    uint64_t registry_id;       /* 出：MTLDevice 的 registryID */
    uint32_t unified_memory;    /* 出：显存和内存是不是同一块 */
    uint32_t argument_buffers;  /* 出：参数缓冲的档（MTLArgumentBuffersTier，0 起） */
    uint32_t found;             /* 出：有没有显卡 */
    uint32_t simd_width;        /* 出：一个 SIMD 组几个线程（计算管线的 threadExecutionWidth），D3D12 叫一个波几条道 */
    uint64_t allocated_bytes;   /* 出：这个进程现在在这块显卡上用了多少（MTLDevice 的 currentAllocatedSize） */
    uint32_t read_write_textures; /* 出：着色器能对哪些格式的纹理又读又写（MTLReadWriteTextureTier 的档） */
    uint32_t wide_texture_atomics; /* 出：纹理上能不能做 64 位的取大、取小（苹果第 8 代显卡起，M2；MTLGPUFamilyApple8） */
    uint32_t sample_counts;       /* 出：多重采样行几倍，一位一种：第 n 位是 n 倍（supportsTextureSampleCount） */
};

/* 纹理的用途，可以叠 */
#define KGPU_USE_RENDER_TARGET 1u
#define KGPU_USE_SHADER_READ 2u
#define KGPU_USE_SHADER_WRITE 4u
#define KGPU_USE_DEPTH_STENCIL 8u
#define KGPU_USE_CPU 16u /* CPU 直接读写（KGPU_TEXTURE_BYTES）：放在两边都看得见的内存里 */

struct kgpu_texture_create {
    uint32_t dxgi_format; /* DXGI_FORMAT 的数 */
    uint32_t width, height, depth_or_layers, mips, samples;
    uint32_t dimension;   /* 1、2、3 维 */
    uint32_t use;
    uint64_t texture;     /* 出：句柄，0 是没建成 */
    uint64_t heap, offset; /* 放进堆：堆的句柄和从哪个字节起；heap 为 0 是单独建 */
    uint32_t zeroed, reserved; /* 1：单独建的，里头要是 0（没说 CREATE_NOT_ZEROED）。放进堆的看堆 */
};

/* 几个设备、几个进程共用的纹理。一张、一级、不多重采样、不是深度、不压缩的二维纹理放在 IOSurface 上，别的进程凭号也拿得到；
 * 别的几种只在这个进程里共用，凭 Metal 对象拿 */
struct kgpu_texture_shared {
    struct kgpu_texture_create texture; /* 照它建；heap 不看 */
    uint64_t object;  /* 进：这个进程里别人建好的 MTLTexture，0 是没有；出：这一张是哪个 Metal 对象（不带引用） */
    uint32_t surface; /* 进：第几号 IOSurface，0 是新建；出：底下是第几号，0 是没用 IOSurface */
    uint32_t reserved;
};

/* 共用的围栏底下是一个 MTLSharedEvent。别的接口（Direct3D 11）在显卡上推它，这一头开一条线程等着 */
enum kgpu_event_what { KGPU_EVENT_NEW, KGPU_EVENT_SIGNAL, KGPU_EVENT_WAIT, KGPU_EVENT_STOP };
struct kgpu_event {
    uint32_t what, reserved;
    uint64_t event;  /* NEW 出：句柄；别的进：句柄 */
    uint64_t object; /* NEW 进：别人建好的 MTLSharedEvent，0 是新建；出：是哪个 Metal 对象（不带引用） */
    uint64_t value;  /* NEW 新建时进、SIGNAL 进：值；WAIT 进：等到比它大，出：到了多少（STOP 以后答原样） */
};

/* CPU 直接读写一级 mip 的一块（WriteToSubresource、ReadFromSubresource）。纹理得是带 KGPU_USE_CPU 建的，或者放在 CPU 看得见的堆里 */
struct kgpu_texture_bytes {
    uint64_t texture, data;
    uint32_t row_pitch, slice_pitch;
    uint32_t mip, layer, x, y, z, width, height, depth;
    uint32_t write, reserved; /* 1 是写进纹理，0 是读出来 */
};

/* 换格式的视图：无类型纹理按视图的格式读写（文档「Format casting」）。视图跟着纹理活，句柄不用另外放；
 * 格式和纹理一样、或者深度格式时答纹理自己 */
/* 填描述符那一格给 GPU 读的部分（gpu、shift），照它的 kind、object、offset、size、format */
struct kgpu_describe {
    uint64_t slot; /* struct kgpu_descriptor 的地址 */
};

/* 着色器看得见的描述符堆：把那块内存（按页对齐、整页）包成 Metal 缓冲，不拷，着色器按下标直接读 */
struct kgpu_heap_memory {
    uint64_t memory, bytes;
    uint64_t buffer; /* 出：句柄，用完 KGPU_RELEASE */
};

/* 纹理的视图：换格式、换形状（二维数组当立方体看之类）、只看几级 mip 或几层。和纹理本身一样的答原来的纹理 */
enum kgpu_view_shape {
    KGPU_SHAPE_SAME = 0, /* 跟纹理一样 */
    KGPU_SHAPE_1D,
    KGPU_SHAPE_1D_ARRAY,
    KGPU_SHAPE_2D,
    KGPU_SHAPE_2D_ARRAY,
    KGPU_SHAPE_2D_MS,
    KGPU_SHAPE_2D_MS_ARRAY,
    KGPU_SHAPE_3D,
    KGPU_SHAPE_CUBE,
    KGPU_SHAPE_CUBE_ARRAY,
};
#define KGPU_ALL 0xffffffffu /* mips、layers：从起点到最后 */
struct kgpu_texture_view {
    uint64_t texture;
    uint32_t dxgi_format, shape;
    uint32_t first_mip, mips;
    uint32_t first_layer, layers;
    uint32_t mapping; /* 读的时候换分量：D3D12 的 Shader4ComponentMapping，0 是不换 */
    uint32_t unused;
    uint64_t view; /* 出 */
};

/* 查询堆：遮挡（数过了深度测试的像素，二值遮挡也用它，解析时折成 0、1）、时间戳（纳秒，GPU 和 CPU 同一把尺）、
 * 管线统计（还没做，解析出来全 0） */
enum { KGPU_QUERY_OCCLUSION = 0, KGPU_QUERY_TIMESTAMP, KGPU_QUERY_STATISTICS };
struct kgpu_query_heap_create {
    uint32_t type, count;
    uint64_t heap; /* 出 */
};

/* GPU 现在的时间戳（纳秒）：校准时钟用 */
struct kgpu_clock {
    uint64_t gpu;
};

struct kgpu_buffer_create {
    uint64_t bytes;
    uint32_t cpu_visible; /* 上传堆、回读堆：程序要直接读写 */
    uint32_t reserved;
    uint64_t buffer;      /* 出：句柄 */
    uint64_t contents;    /* 出：cpu_visible 时内容在这个进程里的地址 */
    uint64_t gpu_address; /* 出：显卡看到的地址（MTLBuffer 的 gpuAddress），当 D3D12 的 GPU 虚拟地址用；画图命令带它，Mac 那一半认回是哪个缓冲 */
    uint64_t heap, offset; /* 放进堆：堆的句柄和从哪个字节起；heap 为 0 是单独建 */
};

/* 堆（ID3D12Heap）：一块显存，资源按偏移放进去，放在同一处的资源共用内存（D3D12 的「放置资源」） */
struct kgpu_heap_create {
    uint64_t bytes;
    uint32_t cpu_visible; /* 上传堆、回读堆 */
    uint32_t zeroed;      /* 1：里头要是 0（没说 CREATE_NOT_ZEROED）：头一回占到哪一段的贴图，那一段清 0 */
    uint64_t heap;        /* 出：句柄 */
};

/* 一个纹理放进堆要占多大、多齐（Metal 自己算的，Windows 那一半再凑到 D3D12 的 64K） */
struct kgpu_allocation_info {
    struct kgpu_texture_create texture; /* 只看描述，不建 */
    uint64_t bytes, alignment;          /* 出：0 是这种纹理建不了 */
};

/* 管线状态。着色器是 DXIL 原样（Mac 那一半翻成 Metal 着色语言再编），输入布局一项一个 kgpu_input_element */
struct kgpu_input_element {
    uint64_t semantic;           /* 语义名（char *，0 结尾），和顶点着色器输入签名里的按名字、编号对 */
    uint32_t semantic_index;
    uint32_t dxgi_format;
    uint32_t slot;               /* 输入槽 */
    uint32_t offset;             /* 0xffffffff 是紧接着同一槽的上一项（D3D12_APPEND_ALIGNED_ELEMENT） */
    uint32_t per_instance;
    uint32_t step_rate;
};

#define KGPU_MAX_TARGETS 8
/* 顶点缓冲在 Metal 里放的位置：从这一号往后找空着的（前面的多半是着色器的资源占着） */
#define KGPU_VERTEX_BUFFER_BASE 16u
#define KGPU_INPUT_SLOTS 32u      // D3D12 的输入槽数（D3D12_IA_VERTEX_INPUT_RESOURCE_SLOT_COUNT）

/* 每个渲染目标的混合：照 D3D12_RENDER_TARGET_BLEND_DESC，因子是 D3D12_BLEND 的数、做法是 D3D12_BLEND_OP 的数 */
struct kgpu_blend {
    uint32_t enable, src, dst, op, src_alpha, dst_alpha, op_alpha, reserved;
};

struct kgpu_pipeline_create {
    uint64_t vs, vs_bytes, ps, ps_bytes; /* DXIL 容器的地址和大小；ps 可以没有 */
    uint64_t gs, gs_bytes;               /* 几何着色器，可以没有 */
    uint64_t hs, hs_bytes, ds, ds_bytes; /* 外壳、域着色器：要么都有，要么都没有 */
    uint64_t cs, cs_bytes;               /* 给了就是计算管线，别的都不看 */
    uint64_t elements;                   /* struct kgpu_input_element 数组 */
    uint32_t element_count;
    uint32_t topology_type;              /* D3D12_PRIMITIVE_TOPOLOGY_TYPE */
    uint32_t strip_cut;                  /* D3D12_INDEX_BUFFER_STRIP_CUT_VALUE：0 不断开，1 是 0xffff，2 是 0xffffffff */
    uint32_t target_formats[KGPU_MAX_TARGETS]; /* DXGI_FORMAT */
    uint32_t write_masks[KGPU_MAX_TARGETS];    /* D3D12_COLOR_WRITE_ENABLE：红 1 绿 2 蓝 4 透明 8 */
    uint32_t target_count;
    uint32_t sample_count;
    uint32_t cull_mode;                  /* D3D12_CULL_MODE：1 不剔 2 剔正面 3 剔背面 */
    uint32_t front_counter_clockwise;
    uint32_t wireframe;
    uint32_t depth_clip;
    /* 深度模板：照 D3D12_DEPTH_STENCIL_DESC 原样（比较函数、模板操作都是 D3D12 的数） */
    uint32_t depth_format;               /* DXGI_FORMAT，0 是没有深度模板 */
    uint32_t depth_enable, depth_write, depth_func;
    uint32_t stencil_enable, stencil_read_mask, stencil_write_mask;
    uint32_t front_fail, front_depth_fail, front_pass, front_func;
    uint32_t back_fail, back_depth_fail, back_pass, back_func;
    int32_t depth_bias;
    float depth_bias_clamp, slope_scaled_depth_bias;
    uint32_t alpha_to_coverage;
    uint32_t sample_mask;                /* D3D12_GRAPHICS_PIPELINE_STATE_DESC 的 SampleMask：每一位管一个采样点画不画 */
    uint32_t forced_samples;             /* D3D12_RASTERIZER_DESC 的 ForcedSampleCount：目标不管几个采样点，都按这么多个光栅化；0 是照目标的 */
    struct kgpu_blend blends[KGPU_MAX_TARGETS];
    uint64_t pipeline;                   /* 出：句柄，0 是没建成 */
    char error[512];                     /* 出：没建成时说为什么（UTF-8） */
};

struct kgpu_release {
    uint64_t object;
};

/* 交换链挂到窗口上：Mac 那一半在 HWND 的客户区挂一个 Metal 层。拿不到（不在 Wine 的 Mac 驱动上跑）window 答 0，交换链就只在屏幕外转。
 * 放的时候用 KGPU_RELEASE */
struct kgpu_window_attach {
    uint64_t hwnd;
    uint64_t window; /* 出 */
};

struct kgpu_execute {
    uint64_t stream; /* 命令串的地址 */
    uint64_t bytes;
    uint32_t error;  /* 出：0 是都认得 */
    uint32_t failed; /* 出：到这一次为止，GPU 没做成的命令缓冲一共几个（做完才知道，所以说的是以前交的） */
    uint64_t ticket; /* 出：这一次交的号码，按交的先后从 1 起；0 是这一串没有要 GPU 做的（空的列表），没交 */
    char why[96];    /* 出：最近一次没做成的原因，failed 不是 0 才有 */
    uint32_t errors; /* 出：没做的命令几条（画、算缺管线、资源找不到这些；换了线程编的，下一次交的时候才答）；error 是最后一条的命令号 */
    char error_why[160]; /* 出：最后一条没做的原因 */
    uint32_t hung;       /* 出：1 是 GPU 卡住了（交出去的命令太久没做完）：这一次没交，以后也不交，Windows 那一半报设备挂起 */
    uint32_t reserved;
    uint64_t after;      /* 这一条该排在哪一号后面：自己队列的上一条，和等过的围栏推它的那一号（没做完也先交，见 unix 那一半的 wait_after）；0 是没有 */
};

/* 等到某一号交的做完（连同做完以后在 CPU 上解析的时间戳） */
struct kgpu_wait {
    uint64_t ticket;
    uint32_t hung, reserved; /* 出：1 是没等到，GPU 卡住了 */
};

/* 描述符堆里的一格（32 字节，和真 Windows 答的 GetDescriptorHandleIncrementSize 一样大）。Windows 那一半建视图时写，
 * Mac 那一半交命令时照描述符表给的地址直接读（同一个进程）。CPU 句柄、GPU 句柄都就是这一格的地址 */
enum {
    KGPU_DESCRIPTOR_NONE = 0,
    KGPU_DESCRIPTOR_RENDER_TARGET, /* object 是纹理，mip、layer */
    KGPU_DESCRIPTOR_TEXTURE,       /* 着色器读的纹理（SRV） */
    KGPU_DESCRIPTOR_BUFFER,        /* 着色器读的缓冲（SRV），object 是缓冲，offset 是字节偏移 */
    KGPU_DESCRIPTOR_RW_BUFFER,     /* 着色器读写的缓冲（UAV） */
    KGPU_DESCRIPTOR_RW_TEXTURE,    /* 着色器读写的纹理（UAV） */
    KGPU_DESCRIPTOR_CONSTANTS,     /* 常量缓冲（CBV），offset 是 GPU 虚拟地址 */
    KGPU_DESCRIPTOR_SAMPLER,       /* object 是采样器；size 是细节层偏移、offset 是细节层的下限和上限（都是 float 的位，着色器自己加、自己夹） */
    KGPU_DESCRIPTOR_DEPTH_STENCIL, /* object 是纹理，mip、layer；size 的第 0 位只读深度、第 1 位只读模板 */
    KGPU_DESCRIPTOR_COUNTED_BUFFER, /* 着色器读写的、带计数器的缓冲（UAV）：offset 放计数器的 GPU 地址（着色器从堆里取时要用），缓冲从哪儿起只看 gpu */
};
/* 纹理的格子里有两个句柄：gpu 是单张的样子（二维、立方体、三维），offset 是数组的样子；shift 放视图是哪种形状（DXIL 的 ResourceKind，一维的并进二维）。
 * 程序会拿「只看一层的数组」视图给 Texture2D 用，真 Windows 答那一层（探针 shape_*），Metal 要形状对得上才读得到：数组视图顺手把头一层的二维样子也备好。
 * 反过来（二维视图给数组用）从堆里取的没备，offset 和 gpu 一样；直接绑的那条路两边都按着色器声明的换（gpu.mm 的 reshaped） */
/* 一格 32 字节。开头 8 字节给 GPU 读（着色器模型 6.6 的无绑定：着色器按下标直接读堆，见 dxil.h 的 HeapView）：
 * 纹理、采样器是 Metal 的 gpuResourceID，类型缓冲是盖着整块缓冲的视图的 gpuResourceID，别的缓冲是 GPU 地址（已加偏移）。
 * 建视图时由 Mac 那一半填（KGPU_DESCRIBE）；渲染目标、深度模板着色器看不见，那 8 字节放层号 */
struct kgpu_descriptor {
    union {
        uint64_t gpu;
        uint64_t layer;
    };
    uint64_t offset;
    uint64_t object;
    uint32_t size;
    uint8_t kind;
    uint8_t format; /* DXGI_FORMAT（都小于 256） */
    uint8_t mip;
    uint8_t shift;  /* 类型缓冲：一个元素是 2 的几次方个字节（KGPU_DESCRIBE 填）。offset、size 照字节数，着色器自己换成第几个、几个 */
};

/* 根签名：把序列化的 RTS0 段原样给 Mac 那一半，它自己读（摆法见 pe/d3d12.cpp 的序列化），建好静态采样器 */
struct kgpu_root_create {
    uint64_t bytes, size; /* RTS0 段的内容 */
    uint64_t root;        /* 出：句柄 */
};

/* 采样器：D3D12_SAMPLER_DESC 的各项原样 */
struct kgpu_sampler_create {
    uint32_t filter, address_u, address_v, address_w;
    float mip_bias;
    uint32_t max_anisotropy, comparison;
    float border[4];
    float min_lod, max_lod;
    uint32_t reserved;
    uint64_t sampler; /* 出：句柄 */
};

/* 命令串：一条条紧挨着，每条开头是这个头，bytes 是连头带内容的长度（8 的倍数） */
struct kgpu_op {
    uint32_t op;
    uint32_t bytes;
};

enum {
    KGPU_OP_CLEAR_COLOR = 1,     /* struct kgpu_op_clear_color，后面跟着 rect_count 个矩形 */
    KGPU_OP_COPY_TEXTURE_TO_BUFFER, /* struct kgpu_op_copy_texture_to_buffer */
    KGPU_OP_COPY_BUFFER_TO_TEXTURE, /* 同一个结构，方向反过来 */
    KGPU_OP_SET_TARGETS,         /* struct kgpu_op_set_targets */
    KGPU_OP_SET_PIPELINE,        /* struct kgpu_op_set_pipeline */
    KGPU_OP_VIEWPORT,            /* struct kgpu_op_viewport */
    KGPU_OP_SCISSOR,             /* struct kgpu_op_scissor */
    KGPU_OP_VERTEX_BUFFER,       /* struct kgpu_op_vertex_buffer */
    KGPU_OP_DRAW,                /* struct kgpu_op_draw */
    KGPU_OP_SET_ROOT,            /* struct kgpu_op_set_root */
    KGPU_OP_ROOT_CONSTANTS,      /* struct kgpu_op_root_constants，后面跟着 count 个 32 位数 */
    KGPU_OP_ROOT_VIEW,           /* struct kgpu_op_root_value：根描述符，value 是 GPU 虚拟地址 */
    KGPU_OP_ROOT_TABLE,          /* struct kgpu_op_root_value：描述符表，value 是表头那一格的地址 */
    KGPU_OP_DISPATCH,            /* struct kgpu_op_dispatch */
    KGPU_OP_COPY_BUFFER,         /* struct kgpu_op_copy_buffer */
    KGPU_OP_CLEAR_DEPTH,         /* struct kgpu_op_clear_depth，后面跟着 rect_count 个矩形 */
    KGPU_OP_STENCIL_REF,         /* struct kgpu_op_stencil_ref */
    KGPU_OP_INDEX_BUFFER,        /* struct kgpu_op_index_buffer */
    KGPU_OP_DRAW_INDEXED,        /* struct kgpu_op_draw_indexed */
    KGPU_OP_INDIRECT,            /* struct kgpu_op_indirect */
    KGPU_OP_COPY_TEXTURE,        /* struct kgpu_op_copy_texture */
    KGPU_OP_QUERY,               /* struct kgpu_op_query */
    KGPU_OP_RESOLVE_QUERY,       /* struct kgpu_op_resolve_query */
    KGPU_OP_PRESENT,             /* struct kgpu_op_present */
    KGPU_OP_BLEND_FACTOR,        /* struct kgpu_op_blend_factor */
    KGPU_OP_DESCRIPTOR_HEAPS,    /* struct kgpu_op_descriptor_heaps */
    KGPU_OP_CLEAR_VIEW,          /* struct kgpu_op_clear_view，后面跟着 rect_count 个矩形（每个 4 个 int32：左、上、右、下） */
    KGPU_OP_BARRIER,             /* struct kgpu_op_barrier */
    KGPU_OP_RESOLVE,             /* struct kgpu_op_resolve */
    KGPU_OP_PREDICATION,         /* struct kgpu_op_predication */
};

/* 多重采样的解析成一倍的（ResolveSubresource、ResolveSubresourceRegion）。width 是 0 就是整张；from、to 已经按给的格式换过视图 */
struct kgpu_op_resolve {
    struct kgpu_op head;
    uint64_t to, from;
    uint32_t to_mip, to_layer, to_x, to_y;
    uint32_t from_layer, from_x, from_y, width, height;
    uint32_t mode; /* D3D12_RESOLVE_MODE：1 最小、2 最大、3 平均 */
    uint32_t from_plane, to_plane; /* enum kgpu_plane：深度带模板的是哪一面 */
};

/* 条件（SetPredication）：缓冲里那 8 个字节合了条件，后面的画、算、清、拷、解析都不做；buffer 是 0 就是撤掉 */
struct kgpu_op_predication {
    struct kgpu_op head;
    uint64_t buffer, offset;
    uint32_t skip_when_not_zero; /* 0：全是 0 就不做；1：不全是 0 就不做 */
    uint32_t cpu_wrote; /* 1：上传堆里的，只有 CPU 写得进，当场就读得到 */
};

/* 程序放的屏障（文档「ResourceBarrier」），一次调用一条，各种有几道。并排的计算照它排先后，别的由 Metal 管 */
struct kgpu_op_barrier {
    struct kgpu_op head;
    uint32_t transitions, writes, aliases; /* 转换、可读写（UAV）、别名 */
    uint32_t arguments; /* 转换里有几道，之后能当间接参数读 */
    uint32_t drawn, pad; /* 转换里有几道，之前是渲染目标、可写的深度 */
};

/* ClearUnorderedAccessViewUint、ClearUnorderedAccessViewFloat：把可读写视图看到的那一段缓冲、那一级纹理填成一个数。
 * 整数的清法不换格式，照各分量的位数取低位；浮点的清法照格式换（真 Windows 的答案在探针 uavclear_*）。
 * 缓冲：object 是缓冲，从 offset 起 bytes 字节，format 是视图的格式（0 和无类型的只用头一个数，4 字节一格）。
 * 纹理：object 是视图（只有那一级 mip、那几层），三维纹理从第 first_slice 片起 slices 片（0 或全 1 是到最后） */
struct kgpu_op_clear_view {
    struct kgpu_op head;
    uint64_t object;
    uint64_t offset, bytes;
    uint32_t values[4]; /* 整数的清法：原数；浮点的清法：四个 float 的位 */
    uint32_t first_slice, slices;
    uint8_t is_float, is_buffer, format, reserved;
    uint32_t rect_count;
};

/* SetDescriptorHeaps：着色器从堆里按下标取资源时读的那两块（KGPU_HEAP_MEMORY 给的句柄；0 是没有） */
struct kgpu_op_descriptor_heaps {
    struct kgpu_op head;
    uint64_t resources, samplers;
};

/* OMSetBlendFactor：混合因子 BLEND_FACTOR、ALPHA_FACTOR 用的那四个数，跨渲染过程一直有效 */
struct kgpu_op_blend_factor {
    struct kgpu_op head;
    float rgba[4];
};

/* 把后备缓冲交到窗口上（交换链的 Present）：照队列的次序，前面交的画完了才交 */
struct kgpu_op_present {
    struct kgpu_op head;
    uint64_t window;  /* KGPU_WINDOW_ATTACH 给的；0 是没有窗口，什么都不做 */
    uint64_t texture;
    uint32_t sync;    /* 等几次垂直同步（0 是不等） */
    uint32_t reserved;
};

struct kgpu_op_clear_color {
    struct kgpu_op head;
    uint64_t texture;
    uint32_t mip, layer;
    float rgba[4];
    uint32_t layers;     /* 视图看几层（三维纹理是几片）：这几层都清 */
    uint32_t rect_count; /* 只清几块：后面跟着这么多个矩形（每个 4 个 int32：左、上、右、下）；0 是整张 */
};

/* 深度带模板的纹理有两面，拷的时候一次一面；0 是不分面的（别的格式，或者两面一起） */
enum kgpu_plane { KGPU_PLANE_ALL = 0, KGPU_PLANE_DEPTH, KGPU_PLANE_STENCIL,
                  KGPU_PLANE_DEPTH24 }; /* 和缓冲互拷的深度那一面，缓冲里是 24 位整数（高 8 位不用、写 0），纹理里是 32 位小数 */

/* 纹理和缓冲之间拷一块：纹理那边从 (x, y, z) 起拷 width x height x depth 个像素（三维的 z 是片，数组的是 layer）；
 * 缓冲那边从 buffer_offset 起，一行（块压缩是一行块）row_pitch 字节、一片 image_bytes 字节。
 * 块压缩格式的宽高按块凑整给，Mac 那一半拷的时候夹到这一级 mip 的边上 */
struct kgpu_op_copy_texture_to_buffer {
    struct kgpu_op head;
    uint64_t texture, buffer;
    uint64_t buffer_offset, image_bytes;
    uint32_t mip, layer;
    uint32_t x, y, z, width, height, depth;
    uint32_t row_pitch, plane; /* 哪一面（enum kgpu_plane） */
};

/* 查询开始、结束（begin 为 1 是开始；时间戳只有结束） */
struct kgpu_op_query {
    struct kgpu_op head;
    uint64_t heap;
    uint32_t begin, index;
};

/* 把查询堆里 first 起 count 个结果写进缓冲 offset 处（一个 8 字节，管线统计一个 88 字节）；binary 为 1 是二值遮挡 */
struct kgpu_op_resolve_query {
    struct kgpu_op head;
    uint64_t heap, buffer, offset;
    uint32_t first, count, binary, reserved;
};

/* 纹理拷到纹理：宽高深为 0 是从起点拷到这一级 mip 的边 */
struct kgpu_op_copy_texture {
    struct kgpu_op head;
    uint64_t to, from;
    uint32_t to_mip, to_layer, to_x, to_y, to_z;
    uint32_t from_mip, from_layer, from_x, from_y, from_z;
    uint32_t width, height, depth;
    uint32_t from_plane, to_plane, reserved; /* 哪一面（enum kgpu_plane） */
};

/* 渲染目标：CPU 描述符在录命令的那一刻读出来，所以这里直接带纹理 */
struct kgpu_op_set_targets {
    struct kgpu_op head;
    uint64_t textures[KGPU_MAX_TARGETS];
    uint32_t mips[KGPU_MAX_TARGETS];
    uint32_t layers[KGPU_MAX_TARGETS];
    uint32_t layer_counts[KGPU_MAX_TARGETS]; /* 视图看几层（几何着色器按层号画到哪一层；1 是只有一层） */
    uint32_t count, depth_layer_count; /* 深度视图看几层 */
    uint64_t depth; /* 深度模板纹理，0 是没有 */
    uint32_t depth_mip, depth_layer;
};

struct kgpu_op_set_pipeline {
    struct kgpu_op head;
    uint64_t pipeline;
};

#define KGPU_MAX_VIEWPORTS 16u // D3D12_VIEWPORT_AND_SCISSORRECT_OBJECT_COUNT_PER_PIPELINE
struct kgpu_viewport {
    float x, y, width, height, min_depth, max_depth;
};
struct kgpu_op_viewport { /* 后面跟着 count 个 kgpu_viewport */
    struct kgpu_op head;
    uint32_t count, reserved;
};

struct kgpu_scissor {
    int32_t left, top, right, bottom;
};
struct kgpu_op_scissor { /* 后面跟着 count 个 kgpu_scissor */
    struct kgpu_op head;
    uint32_t count, reserved;
};

struct kgpu_op_vertex_buffer {
    struct kgpu_op head;
    uint64_t address; /* GPU 虚拟地址；0 是解开这一槽 */
    uint32_t slot, stride;
    uint32_t size, reserved;
};

struct kgpu_op_draw {
    struct kgpu_op head;
    uint32_t vertex_count, instance_count, start_vertex, start_instance;
    uint32_t topology; /* D3D_PRIMITIVE_TOPOLOGY */
    uint32_t reserved;
};

/* 图形和计算各有一套根签名和根参数（compute 为 1 是计算的） */
struct kgpu_op_set_root {
    struct kgpu_op head;
    uint64_t root;
    uint32_t compute, reserved;
};

struct kgpu_op_root_constants {
    struct kgpu_op head;
    uint32_t compute, parameter, offset, count; /* 从第 offset 个 32 位数起写 count 个 */
};

struct kgpu_op_root_value {
    struct kgpu_op head;
    uint32_t compute, parameter;
    uint64_t value;
};

struct kgpu_op_dispatch {
    struct kgpu_op head;
    uint32_t x, y, z, reserved;
};

struct kgpu_op_copy_buffer {
    struct kgpu_op head;
    uint64_t to, from;
    uint64_t to_offset, from_offset, bytes;
};

/* 清深度模板：flags 第 0 位清深度、第 1 位清模板（D3D12_CLEAR_FLAGS） */
struct kgpu_op_clear_depth {
    struct kgpu_op head;
    uint64_t texture;
    uint32_t mip, layer;
    uint32_t flags;
    float depth;
    uint32_t stencil, layers; /* 视图看几层：这几层都清 */
    uint32_t rect_count, reserved; /* 同 kgpu_op_clear_color */
};

struct kgpu_op_stencil_ref {
    struct kgpu_op head;
    uint32_t value, reserved;
};

struct kgpu_op_index_buffer {
    struct kgpu_op head;
    uint64_t address;        /* GPU 虚拟地址；0 是解开 */
    uint32_t size, index_bytes; /* 一个索引 2 或 4 字节 */
};

struct kgpu_op_draw_indexed {
    struct kgpu_op head;
    uint32_t index_count, instance_count, start_index;
    int32_t base_vertex;
    uint32_t start_instance, topology;
};

/* ExecuteIndirect：参数从缓冲里读。参数的摆法 D3D12 和 Metal 一样（画 16 字节、带索引画 20 字节、算 12 字节），
 * 所以照步长一条条交给 Metal 的间接画、间接算；带计数缓冲时先把超出计数的那几条清零再画 */
enum { KGPU_INDIRECT_DRAW = 1, KGPU_INDIRECT_DRAW_INDEXED, KGPU_INDIRECT_DISPATCH };
struct kgpu_op_indirect {
    struct kgpu_op head;
    uint32_t kind, stride, max_count, topology;
    uint64_t arguments, arguments_offset; /* 缓冲的句柄、从哪个字节起 */
    uint64_t count, count_offset;         /* 计数缓冲；句柄为 0 是没有，照 max_count 画 */
    uint32_t extra;                       /* 画、算前面还有几样要换的，后面跟着 extra 个 kgpu_indirect_extra */
    uint32_t cpu_wrote;                   /* 1：参数和计数都在上传堆里，只有 CPU 写得进，当场就读得到 */
};
/* 命令签名里画、算前面的一样，在一条参数里按这个次序挨着排 */
enum { KGPU_EXTRA_CONSTANTS = 1, KGPU_EXTRA_VIEW, KGPU_EXTRA_VERTEX_BUFFER, KGPU_EXTRA_INDEX_BUFFER };
struct kgpu_indirect_extra {
    uint32_t type, index;   /* 第几个根参数，或者顶点缓冲的槽号 */
    uint32_t offset, count; /* 根常量：从第几个 32 位数起、几个 */
};

#endif
