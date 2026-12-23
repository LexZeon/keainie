// SPDX-License-Identifier: MIT
// DXBC 容器：着色器、序列化的根签名都装在里面。头 32 字节：'DXBC'、16 字节校验码、版本 1.0、总长、段数，
// 然后是每段的偏移，每段开头是四个字母的名字和长度。
// 校验码是 MD5（RFC 1321 的压缩函数）从第 20 字节起算，只是最后补位的写法不同：最后一块第一个字放位数、最后一个字放 (位数 >> 2) | 1。
// 依据：拿真 Windows 上 dxc 编的两段 DXIL 和真 Windows 序列化的三个根签名（tools/d3d12-probe/answers）对过，逐字节一样。
#pragma once
#include <stdint.h>
#include <string.h>

namespace dxbc {

inline uint32_t rotate(uint32_t x, int c) { return (x << c) | (x >> (32 - c)); }

static inline void md5_block(uint32_t h[4], const uint8_t *p)
{
    static const uint32_t K[64] = {
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1,
        0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453,
        0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942,
        0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05,
        0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d,
        0x85845dd1, 0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    };
    static const int R[64] = { 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
                               4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21 };
    uint32_t w[16];
    memcpy(w, p, 64);
    uint32_t a = h[0], b = h[1], c = h[2], d = h[3];
    for (int i = 0; i < 64; i++) {
        uint32_t f;
        int g;
        if (i < 16) f = (b & c) | (~b & d), g = i;
        else if (i < 32) f = (d & b) | (~d & c), g = (5 * i + 1) % 16;
        else if (i < 48) f = b ^ c ^ d, g = (3 * i + 5) % 16;
        else f = c ^ (b | ~d), g = (7 * i) % 16;
        uint32_t t = d;
        d = c;
        c = b;
        b = b + rotate(a + f + K[i] + w[g], R[i]);
        a = t;
    }
    h[0] += a, h[1] += b, h[2] += c, h[3] += d;
}

// 算整个容器的校验码
inline void digest(const uint8_t *file, size_t size, uint32_t h[4])
{
    const uint8_t *p = file + 20;
    size_t n = size - 20, full = n / 64 * 64, left = n - full;
    h[0] = 0x67452301, h[1] = 0xefcdab89, h[2] = 0x98badcfe, h[3] = 0x10325476;
    for (size_t i = 0; i < full; i += 64) md5_block(h, p + i);
    uint32_t bits = (uint32_t)(n * 8), tail = (bits >> 2) | 1;
    uint8_t block[64];
    memset(block, 0, sizeof block);
    if (left >= 56) {
        memcpy(block, p + full, left);
        block[left] = 0x80;
        md5_block(h, block);
        memset(block, 0, sizeof block);
        memcpy(block, &bits, 4);
    } else {
        memcpy(block, &bits, 4);
        memcpy(block + 4, p + full, left);
        block[4 + left] = 0x80;
    }
    memcpy(block + 60, &tail, 4);
    md5_block(h, block);
}
// 算好写进第 4～19 字节
inline void seal(uint8_t *file, size_t size)
{
    uint32_t h[4];
    digest(file, size, h);
    memcpy(file + 4, h, 16);
}

inline uint32_t u32(const uint8_t *at)
{
    uint32_t v;
    memcpy(&v, at, 4);
    return v;
}

// 在容器里找一段，找到给内容的地址和长度；容器不对、长度不够答 false
inline bool find(const void *data, size_t size, const char name[4], const uint8_t *&part, uint32_t &part_size)
{
    const uint8_t *file = (const uint8_t *)data;
    if (!file || size < 32 || memcmp(file, "DXBC", 4) || u32(file + 24) > size) return false;
    uint32_t parts = u32(file + 28);
    if (32 + 4ull * parts > size) return false;
    for (uint32_t i = 0; i < parts; i++) {
        uint32_t at = u32(file + 32 + 4 * i);
        if (at + 8ull > size) return false;
        if (memcmp(file + at, name, 4)) continue;
        part_size = u32(file + at + 4);
        if (at + 8ull + part_size > size) return false;
        part = file + at + 8;
        return true;
    }
    return false;
}

} // namespace dxbc
