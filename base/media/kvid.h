/* SPDX-License-Identifier: MIT */
/* Keainie 自己写的 H.264 解码器：Windows 那一半（msmpeg2vdec.dll）和 Mac 那一半（msmpeg2vdec.so）之间的约定。
 * 两边都是 64 位、同一个进程；每次过桥带一个编号和一个参数块的地址，参数块里只放定宽的数。时间都是 100 纳秒一格，可以是负的；KVID_NONE 是没说。 */
#ifndef KVID_H
#define KVID_H
#include <stdint.h>

#define KVID_NONE INT64_MIN

enum kvid_call {
    KVID_OPEN = 0, /* struct kvid_open */
    KVID_CLOSE,    /* struct kvid_handle */
    KVID_PUSH,     /* struct kvid_push */
    KVID_DRAIN,    /* struct kvid_handle：后面没有了，攒着的都能出 */
    KVID_FLUSH,    /* struct kvid_handle：全扔掉 */
    KVID_READY,    /* struct kvid_handle：value 出 1 是有画能拿 */
    KVID_PULL,     /* struct kvid_pull */
    KVID_COPY,     /* struct kvid_copy */
    KVID_DROP,     /* struct kvid_handle：value 是画的句柄 */
    KVID_CALL_COUNT
};

struct kvid_open {
    uint64_t stream; /* 出 */
};
struct kvid_handle {
    uint64_t stream;
    uint64_t value;
};
struct kvid_push {
    uint64_t stream;
    uint64_t data; /* 地址 */
    uint32_t bytes;
    uint32_t pieces; /* 1：一段码流，单元可能切在两次中间，晚一幅出；0：给的都是整幅的画 */
    int64_t time, lasts;
};
/* 下一幅该放的画。没有时 picture 是 0。拿了要 KVID_DROP */
struct kvid_pull {
    uint64_t stream;
    uint64_t picture;
    int64_t time, lasts;
    int64_t following;   /* 收到过的时候里，比它晚的最早一个：下一幅什么时候放；没有就是 KVID_NONE */
    uint32_t wide, high; /* 没裁的大小（宏块的整数倍） */
    uint32_t left, top, shown_wide, shown_high;
    uint32_t aspect_x, aspect_y;
    uint32_t full_range, matrix; /* matrix：H.264 的 matrix_coefficients，2 是没说 */
    uint32_t clean, field; /* clean：能从它解起 */
};
enum kvid_layout { KVID_NV12 = 0, KVID_YV12, KVID_I420, KVID_YUY2 };
struct kvid_copy {
    uint64_t picture;
    uint64_t data; /* 地址 */
    uint64_t room; /* 那里有多少字节 */
    uint32_t layout;
    uint32_t stride; /* 第一面一行多少字节 */
    uint32_t bytes;  /* 出：写了多少，0 是放不下或者没画出来 */
};
#endif
