/* SPDX-License-Identifier: MIT
 * 现做一个给 32 位程序的小 dll（文档「PE Format」）：没有入口、不导入东西；0x1000 处的函数答 0x1010 那一格的地址，
 * 那个地址写在代码里、列在重定位表里，搬了家没改对就答错。big 是映像一共多大；flags 是 DllCharacteristics。 */
#include <stdio.h>
#include <string.h>
static int make_dll(const char *path, unsigned base, unsigned big, unsigned short flags, int relocs)
{
    static unsigned char f[0x800]; memset(f, 0, sizeof f);
#define P16(at, v) (*(unsigned short *)(f + (at)) = (unsigned short)(v))
#define P32(at, v) (*(unsigned *)(f + (at)) = (unsigned)(v))
    unsigned o = 0x98, s = o + 0xe0; memcpy(f, "MZ", 2); P32(0x3c, 0x80); memcpy(f + 0x80, "PE\0\0", 4);
    P16(0x84, 0x14c); P16(0x86, 3); P16(0x94, 0xe0); P16(0x96, 0x2102 | (relocs ? 0 : 1));
    P16(o, 0x10b); P32(o + 4, 0x200); P32(o + 20, 0x1000); P32(o + 28, base); P32(o + 32, 0x1000); P32(o + 36, 0x200);
    P16(o + 40, 6); P16(o + 48, 6); P32(o + 56, big); P32(o + 60, 0x400); P16(o + 68, 2); P16(o + 70, flags);
    P32(o + 72, 0x100000); P32(o + 76, 0x1000); P32(o + 80, 0x100000); P32(o + 84, 0x1000); P32(o + 92, 16);
    if (relocs) { P32(o + 96 + 5 * 8, 0x2000); P32(o + 96 + 5 * 8 + 4, 12); }
    memcpy(f + s, ".text", 5); P32(s + 8, 0x20); P32(s + 12, 0x1000); P32(s + 16, 0x200); P32(s + 20, 0x400); P32(s + 36, 0x60000020);
    s += 40; memcpy(f + s, ".reloc", 6); P32(s + 8, 12); P32(s + 12, 0x2000); P32(s + 16, 0x200); P32(s + 20, 0x600); P32(s + 36, 0x42000040);
    s += 40; memcpy(f + s, ".data", 5); P32(s + 8, big - 0x3000); P32(s + 12, 0x3000); P32(s + 36, 0xc0000080);
    f[0x400] = 0xb8; P32(0x401, base + 0x1010); f[0x405] = 0xc3; /* mov eax, 地址; ret */
    P32(0x600, 0x1000); P32(0x604, 12); P16(0x608, 0x3001); P16(0x60a, 0);
    FILE *out = fopen(path, "wb"); if (!out) return 0; fwrite(f, 1, sizeof f, out); fclose(out); return 1;
}
