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
    KGPU_WAIT_IDLE,         /* 没有参数：等交出去的都画完 */
    KGPU_CALL_COUNT
};

struct kgpu_device_info {
    uint16_t name[128];         /* 出：显卡的名字，UTF-16，0 结尾 */
    uint64_t recommended_bytes; /* 出：系统建议这块显卡最多用多少内存（MTLDevice 的 recommendedMaxWorkingSetSize） */
    uint64_t registry_id;       /* 出：MTLDevice 的 registryID */
    uint32_t unified_memory;    /* 出：显存和内存是不是同一块 */
    uint32_t argument_buffers;  /* 出：参数缓冲的档（MTLArgumentBuffersTier，0 起） */
    uint32_t found;             /* 出：有没有显卡 */
    uint32_t reserved;
};

/* 纹理的用途，可以叠 */
#define KGPU_USE_RENDER_TARGET 1u
#define KGPU_USE_SHADER_READ 2u
#define KGPU_USE_SHADER_WRITE 4u

struct kgpu_texture_create {
    uint32_t dxgi_format; /* DXGI_FORMAT 的数 */
    uint32_t width, height, depth_or_layers, mips, samples;
    uint32_t dimension;   /* 1、2、3 维 */
    uint32_t use;
    uint64_t texture;     /* 出：句柄，0 是没建成 */
};

struct kgpu_buffer_create {
    uint64_t bytes;
    uint32_t cpu_visible; /* 上传堆、回读堆：程序要直接读写 */
    uint32_t reserved;
    uint64_t buffer;      /* 出：句柄 */
    uint64_t contents;    /* 出：cpu_visible 时内容在这个进程里的地址 */
};

struct kgpu_release {
    uint64_t object;
};

struct kgpu_execute {
    uint64_t stream; /* 命令串的地址 */
    uint64_t bytes;
    uint32_t error;  /* 出：0 是都认得 */
    uint32_t reserved;
};

/* 命令串：一条条紧挨着，每条开头是这个头，bytes 是连头带内容的长度（8 的倍数） */
struct kgpu_op {
    uint32_t op;
    uint32_t bytes;
};

enum {
    KGPU_OP_CLEAR_COLOR = 1,     /* struct kgpu_op_clear_color */
    KGPU_OP_COPY_TEXTURE_TO_BUFFER, /* struct kgpu_op_copy_texture_to_buffer */
    KGPU_OP_COPY_BUFFER_TO_TEXTURE, /* 同一个结构，方向反过来 */
};

struct kgpu_op_clear_color {
    struct kgpu_op head;
    uint64_t texture;
    uint32_t mip, layer;
    float rgba[4];
};

struct kgpu_op_copy_texture_to_buffer {
    struct kgpu_op head;
    uint64_t texture, buffer;
    uint64_t buffer_offset;
    uint32_t mip, layer;
    uint32_t x, y, width, height;
    uint32_t row_pitch, reserved;
};

#endif
