/* SPDX-License-Identifier: MIT */
/* Keainie 自己写的 AAC 解码器：Windows 那一半（msauddecmft.dll，64 位和 32 位各一份）和 Mac 那一半（msauddecmft.so）之间的约定。
 * 每次过桥带一个编号和一个参数块的地址。参数块里只放定宽的数，地址也写成 64 位的：两种位数的程序摆得一样，Mac 那一半只有一套。 */
#ifndef KAUD_H
#define KAUD_H
#include <stdint.h>

enum kaud_call {
    KAUD_OPEN = 0, /* struct kaud_open */
    KAUD_CLOSE,    /* struct kaud_handle */
    KAUD_RESET,    /* struct kaud_handle：前面的全忘掉，后面的当从头来 */
    KAUD_DECODE,   /* struct kaud_decode */
    KAUD_SNIFF,    /* struct kaud_sniff */
    KAUD_CALL_COUNT
};

/* 核心：AAC-LC 那一层。SBR 把采样率翻一倍，PS 从一个声道变出两个 */
enum kaud_kind { KAUD_LC = 0, KAUD_SBR, KAUD_PS };

struct kaud_open {
    uint64_t stream;   /* 出；0 是开不了 */
    uint32_t rate;     /* 核心的采样率，表里的第几个（aac.h 的 rates） */
    uint32_t channels; /* 声道的摆法，1～6 */
    uint32_t kind;     /* kaud_kind；KAUD_PS 只有一个声道的能用，总是出两个声道，流里没有 PS 就两边一样 */
    uint32_t out;      /* 出：一格几个声道 */
};
struct kaud_handle {
    uint64_t stream;
};
/* 解一帧（一个 raw_data_block）。声道照 Windows 的次序，满幅是 1。bytes 是 0：当成一帧没有声音的，把前一帧剩下的半截交出来 */
struct kaud_decode {
    uint64_t stream;
    uint64_t data; /* 地址 */
    uint64_t to;   /* 地址，放得下 KAUD_MOST_FRAMES 格 */
    uint32_t bytes;
    uint32_t frames; /* 出：几格；0 是这一帧坏了 */
};
#define KAUD_MOST_FRAMES 2048
#define KAUD_MOST_CHANNELS 6
/* 这一帧里头暗含着 SBR 没有 */
struct kaud_sniff {
    uint64_t data; /* 地址 */
    uint32_t bytes;
    uint32_t rate, channels;
    uint32_t found; /* 出 */
};
#endif
