// SPDX-License-Identifier: MIT
// 只给自己造的小题盖 DXBC 校验码。分组照 RFC 1321 第 3.4 节，末块的排法照
// vkd3d 的 checksum.c（VKD3D_MD5_DXBC），跳过头 20 字节照 dxbc.c。
#include <ctype.h>
#include <stdio.h>
#include <math.h>
#include <stdint.h>
#include <string.h>

static uint32_t word(const BYTE *p)
{
    uint32_t v;
    memcpy(&v, p, 4);
    return v;
}

static void put(BYTE *p, uint32_t v) { memcpy(p, &v, 4); }

static void block(uint32_t h[4], const BYTE *p)
{
    static const unsigned shift[4][4] = {{7,12,17,22},{5,9,14,20},{4,11,16,23},{6,10,15,21}};
    static uint32_t k[64];
    uint32_t a = h[0], b = h[1], c = h[2], d = h[3], f, x;
    unsigned i, j, s;
    if (!k[0]) for (i = 0; i < 64; i++) k[i] = (uint32_t)(fabs(sin(i+1)) * 4294967296.);
    for (i = 0; i < 64; i++) {
        switch (i / 16) {
        case 0: f = (b & c) | (~b & d); j = i; break;
        case 1: f = (b & d) | (c & ~d); j = 5*i+1; break;
        case 2: f = b ^ c ^ d; j = 3*i+5; break;
        default: f = c ^ (b | ~d); j = 7*i; break;
        }
        s = shift[i / 16][i % 4];
        x = a + f + word(p + (j % 16)*4) + k[i];
        a = d; d = c; c = b; b += (x << s) | (x >> (32-s));
    }
    h[0] += a; h[1] += b; h[2] += c; h[3] += d;
}

static void seal(BYTE *code, UINT size)
{
    uint32_t h[4] = {0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476};
    BYTE tail[64] = {0};
    UINT i, n, bytes;
    if (size < 20) return;
    bytes = size - 20;
    for (i = 20; size-i >= 64; i += 64) block(h, code+i);
    n = size-i;
    if (n >= 56) {
        memcpy(tail, code+i, n);
        tail[n] = 0x80;
        block(h, tail);
        memset(tail, 0, sizeof(tail));
    } else {
        memcpy(tail+4, code+i, n);
        tail[4+n] = 0x80;
    }
    put(tail, bytes*8);
    put(tail+60, bytes*2+1);
    block(h, tail);
    memcpy(code+4, h, 16);
}

// d3drefl 真答案的「码」行。只收十六进制字节对，坏行和空卷都让测试失败。
static int replay(const char *file, int (*run)(const char *, BYTE *, UINT))
{
    static char line[1<<20];
    static BYTE code[1<<18];
    UINT total = 0;
    FILE *f = fopen(file, "rb");
    if (!f) return 0;
    while (fgets(line, sizeof(line), f)) {
        char *tab = strstr(line, "/码\t"), *p;
        UINT size = 0, x;
        if (!tab) continue;
        *tab = 0;
        for (p = tab+strlen("/码\t"); *p > ' '; p += 2) {
            if (size >= sizeof(code) || !isxdigit((unsigned char)p[0]) || !isxdigit((unsigned char)p[1])
                    || sscanf(p, "%2x", &x) != 1) goto failed;
            code[size++] = x;
        }
        if (size < 32 || !run(line, code, size)) goto failed;
        total++;
    }
    if (ferror(f)) goto failed;
    fclose(f);
    return total != 0;
failed:
    fclose(f);
    return 0;
}
