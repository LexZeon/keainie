// SPDX-License-Identifier: LGPL-2.1-or-later
// 把一个字体乱改几个字节交给 DirectWrite，一千份，一份也不许崩：建字体、认名字、问字形、排字、取图、画。
// 最后拿没改过的排几行字（换字形、连字、挪位置的规则都用上），字形号、宽、挪多少和真 Windows 比；前头崩了这几行就没有。
// 问真 Windows 时参数给 "- 0 0"，只排字：它自己的 TextShaping.dll 也会被写坏的字体弄崩（2025 上第一百来份）。
// 读出来的每一段都放在一页的末尾，紧跟着一页不许碰的内存，多读一个字节当场就崩，不靠运气。
// broken.exe [字体文件|-] [从第几份] [几份]：不给文件（或 -）用自己造的、表最全的小字体（broken-font.py）；崩了看标准错误最后一行是第几份。
// 库：-ldwrite -luuid
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <initguid.h>
#include <dwrite_3.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define FONT_SIZE 3984
static const DWORD font_bytes[] = {
    0x00000100, 0x00011600, 0x60000400, 0x54444243, 0xb285b129, 0xf0070000, 0xac000000, 0x434c4243,
    0x9c736356, 0x9c080000, 0xa0000000, 0x524c4f43, 0x6a000b00, 0x3c090000, 0x2a000000, 0x4c415043,
    0x95010201, 0x68090000, 0x20000000, 0x46454447, 0x4300d502, 0x88090000, 0x42000000, 0x534f5047,
    0x26b00d90, 0xcc090000, 0xee010000, 0x42555347, 0x13ee71da, 0xbc0b0000, 0x0e020000, 0x322f534f,
    0x504622e5, 0xe8010000, 0x60000000, 0x584d4456, 0x3b014d0f, 0x94020000, 0x28000000, 0x70616d63,
    0x6208c96f, 0xbc020000, 0xd2010000, 0x70736167, 0x13000800, 0xe4070000, 0x0c000000, 0x66796c67,
    0xe60eae88, 0xb8040000, 0xa0010000, 0x64616568, 0x9c439461, 0x6c010000, 0x36000000, 0x61656868,
    0x64004905, 0xa4010000, 0x24000000, 0x78746d68, 0xb6037030, 0x48020000, 0x4c000000, 0x6e72656b,
    0x84ffd2ff, 0x58060000, 0x24000000, 0x61636f6c, 0x6b04f603, 0x90040000, 0x28000000, 0x7078616d,
    0x06001500, 0xc8010000, 0x20000000, 0x6174656d, 0x81b02906, 0xcc0d0000, 0x42000000, 0x656d616e,
    0x599a9b3b, 0x7c060000, 0xe4000000, 0x74736f70, 0x003f162a, 0x60070000, 0x83000000, 0x78696273,
    0x442243e3, 0x100e0000, 0x80010000, 0x00000100, 0x00000100, 0x73124e2d, 0xf53c0f5f, 0xe8030100,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00003200, 0xbc024e02, 0x03000000, 0x00000200,
    0x00000000, 0x00000100, 0x38ff2003, 0x0c030000, 0x0cfe3200, 0x0100f401, 0x00000000, 0x00000000,
    0x00000000, 0x13000000, 0x00000100, 0x04001300, 0x00000100, 0x02000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0xb1020300, 0x05009001, 0x00000400, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00024320, 0x00000080, 0x00000000,
    0x3f3f0000, 0x00003f3f, 0x00000000, 0x38ff2003, 0x20030000, 0x0000c800, 0x00000000, 0x00000000,
    0x00000000, 0x03002000, 0x32005802, 0x32006202, 0x32006c02, 0x32007602, 0x32008002, 0x32008a02,
    0x32009402, 0x32009e02, 0x3200a802, 0x3200b202, 0x3200bc02, 0x32000000, 0x3200d002, 0x3200da02,
    0x3200e402, 0x3200ee02, 0x3200f802, 0x32000203, 0x32000c03, 0x01000000, 0x01010200, 0x00000101,
    0x12000000, 0x03001200, 0x0e00100e, 0xfdff0c00, 0x0d000f00, 0x1000fdff, 0xfcff0e00, 0x02000000,
    0x00000100, 0x14000000, 0x0a000300, 0x1a010000, 0x06010000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00010000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x02000000, 0x00000003, 0x00000000,
    0x00000000, 0x00000000, 0x00050000, 0x00000004, 0x00000000, 0x00000000, 0x00000000, 0x08000007,
    0x00000000, 0x00000600, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x0a000000,
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x0c000000, 0x00000000, 0x0000b800,
    0x00000000, 0x00000e00, 0x00002000, 0x00002000, 0x00000100, 0x00004100, 0x00004100, 0x00000200,
    0x00004200, 0x00004200, 0x00000300, 0x00005400, 0x00005400, 0x00000500, 0x00005600, 0x00005600,
    0x00000400, 0x00006600, 0x00006600, 0x00000700, 0x00006900, 0x00006900, 0x00000800, 0x00006f00,
    0x00006f00, 0x00000600, 0x0000e900, 0x0000e900, 0x00000a00, 0x00000103, 0x00000103, 0x00000b00,
    0x00002706, 0x00002706, 0x00000d00, 0x00004406, 0x00004406, 0x00000c00, 0x00006427, 0x00006427,
    0x01000f00, 0x010000f6, 0x000000f6, 0x00001000, 0x0d000000, 0x1a000d00, 0x34002700, 0x4e004100,
    0x68005b00, 0x82007500, 0x9c008f00, 0xb600a900, 0xb600b600, 0xd000c300, 0x32000100, 0xf4010000,
    0x0300bc02, 0x11330000, 0x01321121, 0xfdbc02c2, 0x01000044, 0x00003c00, 0xa802fe01, 0x00000300,
    0x11211133, 0x02c2013c, 0x0058fda8, 0x41000100, 0x03020000, 0x03009e02, 0x11330000, 0x01411121,
    0xfd9e02c2, 0x01000062, 0x00004600, 0x94020802, 0x00000300, 0x11211133, 0x02c20146, 0x006cfd94,
    0x4b000100, 0x0d020000, 0x03008a02, 0x11330000, 0x014b1121, 0xfd8a02c2, 0x01000076, 0x00005000,
    0x80021202, 0x00000300, 0x11211133, 0x02c20150, 0x0080fd80, 0x55000100, 0x17020000, 0x03007602,
    0x11330000, 0x01551121, 0xfd7602c2, 0x0100008a, 0x00005a00, 0x6c021c02, 0x00000300, 0x11211133,
    0x02c2015a, 0x0094fd6c, 0x5f000100, 0x21020000, 0x03006202, 0x11330000, 0x015f1121, 0xfd6202c2,
    0x0100009e, 0x00006400, 0x58022602, 0x00000300, 0x11211133, 0x02c20164, 0x00a8fd58, 0x69000100,
    0x2b020000, 0x03004e02, 0x11330000, 0x01691121, 0xfd4e02c2, 0x010000b2, 0x00006e00, 0x44023002,
    0x00000300, 0x11211133, 0x02c2016e, 0x00bcfd44, 0x73000100, 0x35020000, 0x03003a02, 0x11330000,
    0x01731121, 0xfd3a02c2, 0x010000c6, 0x00007800, 0x30023a02, 0x00000300, 0x11211133, 0x02c20178,
    0x00d0fd30, 0x87000100, 0x49020000, 0x03001202, 0x11330000, 0x01871121, 0xfd1202c2, 0x010000ee,
    0x00008c00, 0x08024e02, 0x00000300, 0x11211133, 0x02c2018c, 0x00f8fd08, 0x01000000, 0x20000000,
    0x03000100, 0x01000c00, 0x02000600, 0xb0ff0400, 0x02000400, 0x0500b0ff, 0xa6ff0600, 0x0c000000,
    0x01009600, 0x00000000, 0x08000100, 0x01000000, 0x00000000, 0x07000200, 0x01000800, 0x00000000,
    0x08000300, 0x01000000, 0x00000000, 0x08000400, 0x01000000, 0x00000000, 0x0b000500, 0x01000f00,
    0x00000000, 0x08000600, 0x03000000, 0x09040100, 0x10000100, 0x03001a00, 0x09040100, 0x0e000200,
    0x03002a00, 0x09040100, 0x10000300, 0x03001a00, 0x09040100, 0x10000400, 0x03001a00, 0x09040100,
    0x16000500, 0x03003800, 0x09040100, 0x10000600, 0x514b1a00, 0x6b6f7262, 0x65526e65, 0x616c7567,
    0x72655672, 0x6e6f6973, 0x302e3120, 0x51004b00, 0x72006200, 0x6b006f00, 0x6e006500, 0x65005200,
    0x75006700, 0x61006c00, 0x56007200, 0x72006500, 0x69007300, 0x6e006f00, 0x31002000, 0x30002e00,
    0x00000200, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000,
    0x00001300, 0x24000300, 0x39002500, 0x52003700, 0x4c004900, 0x70000201, 0x04010301, 0x06010501,
    0x08010701, 0x0a010901, 0x665f6605, 0x6109695f, 0x65747563, 0x626d6f63, 0x6d616c03, 0x656c6104,
    0x616c0866, 0x6e692e6d, 0x68057469, 0x74726165, 0x63616604, 0x616c0665, 0x31726579, 0x79616c06,
    0x00327265, 0x02000100, 0x02000800, 0x0f00ffff, 0x00000300, 0x0a000c0c, 0x0000000c, 0x4e50894b,
    0x1a0a0d47, 0x0000000a, 0x4448490d, 0x00000052, 0x0000000c, 0x0002080c, 0x17d90000, 0x0000b0cb,
    0x44491200, 0xda785441, 0xc1386063, 0x2a8d1840, 0x008a8c1a, 0x81706b96, 0xbc93d38f, 0x00000000,
    0x444e4549, 0x826042ae, 0x0a000c0c, 0x0000000c, 0x4e50894b, 0x1a0a0d47, 0x0000000a, 0x4448490d,
    0x00000052, 0x0000000c, 0x0002080c, 0x17d90000, 0x0000b0cb, 0x44491200, 0xda785441, 0xc1386063,
    0x2a8d1840, 0x008a8c1a, 0x81706b96, 0xbc93d38f, 0x00000000, 0x444e4549, 0x826042ae, 0x00000300,
    0x02000000, 0x68000000, 0x1c000000, 0x01000000, 0x00000000, 0x000cfe0a, 0x00000000, 0x00000000,
    0x000cfe0a, 0x00000000, 0x00000000, 0x10000f00, 0x01200c0c, 0x84000000, 0x1c000000, 0x01000000,
    0x00000000, 0x000cfe0a, 0x00000000, 0x00000000, 0x000cfe0a, 0x00000000, 0x00000000, 0x10000f00,
    0x01201e1e, 0x10000f00, 0x08000000, 0x11000100, 0x04000000, 0x00000000, 0x54000000, 0xa8000000,
    0x10000f00, 0x08000000, 0x11000100, 0x04000000, 0x00000000, 0x54000000, 0xa8000000, 0x02000000,
    0x0e000000, 0x1a000000, 0x03000400, 0x03000000, 0x03000500, 0x11000100, 0x12000000, 0x02000100,
    0x1200ffff, 0x00000100, 0x02000000, 0x04000200, 0x10000000, 0x02000000, 0xffff0000, 0x8000ff00,
    0xff0000ff, 0xffffff00, 0x00000100, 0x00000c00, 0x00002800, 0x04000200, 0x06000200, 0x09000100,
    0x02000900, 0x0b000b00, 0x0d000300, 0x03000d00, 0x01000600, 0x01000c00, 0x09000100, 0x06000200,
    0x01000a00, 0x0100c800, 0x00009001, 0x00000100, 0x4e000a00, 0x03008e00, 0x544c4644, 0x72611400,
    0x18006261, 0x6e74616c, 0x22002c00, 0x04000000, 0x00000000, 0x0500ffff, 0x01000000, 0x03000200,
    0x0a000400, 0x52540100, 0x0a00204b, 0xffff0000, 0x00000400, 0x03000200, 0x05000400, 0x70737063,
    0x75632000, 0x26007372, 0x6e72656b, 0x616d2c00, 0x32006b72, 0x6b6d6b6d, 0x00003a00, 0x01000100,
    0x01000000, 0x00000500, 0x00000100, 0x02000000, 0x03000200, 0x01000000, 0x06000400, 0x6e000e00,
    0xb0008a00, 0x2a01e800, 0x00000200, 0x0a000200, 0x01003a00, 0x04001200, 0x04000000, 0x24001e00,
    0x2a002a00, 0x04000100, 0x05000200, 0x08000700, 0x04000100, 0x0100b0ff, 0xa6ff0600, 0x02000100,
    0x02001400, 0x04003800, 0x14000000, 0x01001800, 0x00000200, 0x0200d8ff, 0x01000000, 0x04000200,
    0x00000100, 0x01000100, 0x00000100, 0x08000100, 0x0a000100, 0x05000500, 0x01000a00, 0x02000300,
    0x05000400, 0x00000400, 0x08000100, 0x6a000100, 0x01000c00, 0x16007800, 0x03000100, 0x04000200,
    0x03000600, 0x3a003a00, 0x05003a00, 0x01000000, 0x01000800, 0x0c004400, 0x52000100, 0x01001200,
    0x09000100, 0x04000100, 0x08000300, 0x14000e00, 0x64000100, 0x0100bc02, 0xbc02c800, 0x2c010100,
    0x0600bc02, 0x01000000, 0x01000800, 0x14000c00, 0x1a000100, 0x01003000, 0x0b000200, 0x01000d00,
    0x0b000100, 0x00000200, 0x00000a00, 0x01001000, 0x5802fa00, 0xc8000100, 0x01008a02, 0x01000400,
    0x8403fa00, 0x00000300, 0x08000100, 0x0e000100, 0x16000200, 0x22001c00, 0x01002800, 0x0c000200,
    0x01000e00, 0x64000000, 0xf4010100, 0x01007800, 0x64000a00, 0x08020100, 0x00008200, 0x00000100,
    0x52000a00, 0x03009e00, 0x544c4644, 0x72611400, 0x18006261, 0x6e74616c, 0x24002e00, 0x04000000,
    0x00000000, 0x0600ffff, 0x01000000, 0x03000200, 0x05000400, 0x01000a00, 0x204b5254, 0x00000a00,
    0x0500ffff, 0x01000000, 0x03000200, 0x06000500, 0x746c6161, 0x61632600, 0x2c00746c, 0x706d6363,
    0x6c633400, 0x3a006769, 0x74696e69, 0x696c4000, 0x46006167, 0x01000000, 0x00000000, 0x05000200,
    0x00000700, 0x03000100, 0x01000000, 0x00000800, 0x09000100, 0x01000000, 0x0a000400, 0x2e001600,
    0x4a003c00, 0x82006600, 0x0c01f200, 0x5c012e01, 0x00000300, 0x08000100, 0x20010100, 0x08000100,
    0x03000300, 0x05000400, 0x00000100, 0x08000100, 0x08010100, 0x01000100, 0x01000000, 0x01000800,
    0x0100e400, 0x00000200, 0x08000100, 0x08000100, 0x0e000100, 0x01000100, 0x02000a00, 0x0b000600,
    0x00000400, 0x08000100, 0x52000100, 0x08000100, 0x04000100, 0x03000900, 0x08000700, 0x00000600,
    0x0e000400, 0x4a002200, 0x03005800, 0x01000000, 0x0200ae00, 0xae009800, 0x00000100, 0x03000100,
    0x14000100, 0x1c000100, 0x22000100, 0x00000100, 0x01000600, 0x05000200, 0x01000600, 0x07000100,
    0x01000100, 0x03000800, 0x20000100, 0x72000100, 0x00000000, 0x01000300, 0x01001200, 0x00006400,
    0x00000100, 0x01000600, 0x03000100, 0x00000100, 0x08000100, 0x0a000200, 0x04000200, 0x01000800,
    0x02000200, 0x08000700, 0x01000000, 0x01000800, 0x01000e00, 0x00001400, 0x02000100, 0x01000100,
    0x01000500, 0x04000100, 0x00000600, 0x08000100, 0x08000100, 0x0e000100, 0x01000100, 0x01000200,
    0x00000400, 0x04000200, 0x06000100, 0x00000200, 0x01000100, 0x01000200, 0x01000000, 0x01000800,
    0x02000600, 0x01000100, 0x00000c00, 0x01000000, 0x00000000, 0x00000000, 0x02000000, 0x676e6c64,
    0x28000000, 0x0a000000, 0x676e6c73, 0x32000000, 0x10000000, 0x6e74614c, 0x7241202c, 0x614c6261,
    0x202c6e74, 0x62617241, 0x7943202c, 0x00006c72, 0x01000100, 0x02000000, 0x10000000, 0xc2000000,
    0x48000a00, 0x54000000, 0x54000000, 0x54000000, 0x54000000, 0x54000000, 0x54000000, 0x54000000,
    0x54000000, 0x54000000, 0x54000000, 0x54000000, 0x54000000, 0x54000000, 0x54000000, 0x54000000,
    0x54000000, 0xa8000000, 0xb2000000, 0xb2000000, 0xb2000000, 0x02000100, 0x20676e70, 0x474e5089,
    0x0a1a0a0d, 0x0d000000, 0x52444849, 0x0a000000, 0x0a000000, 0x00000208, 0x58500200, 0x000000ea,
    0x41444912, 0x63da7854, 0x80c0c678, 0x4a8c3107, 0xc4004363, 0x87d95900, 0x009ba7ae, 0x49000000,
    0xae444e45, 0x00826042, 0x00000000, 0x65707564, 0x18000f00, 0x00004800, 0x00005400, 0x00005400,
    0x00005400, 0x00005400, 0x00005400, 0x00005400, 0x00005400, 0x00005400, 0x00005400, 0x00005400,
    0x00005400, 0x00005400, 0x00005400, 0x00005400, 0x00005400, 0x00005400, 0x0000b400, 0x0000be00,
    0x0000be00, 0x0100be00, 0x6e700200, 0x50892067, 0x0a0d474e, 0x00000a1a, 0x48490d00, 0x00005244,
    0x00001800, 0x02081800, 0x6f000000, 0x00afaa15, 0x491f0000, 0x78544144, 0xc67863da, 0xc41540c0,
    0xa8d06a30, 0x8d06a341, 0xd06a341a, 0x6f0341a8, 0x3b460010, 0x37ab9f05, 0x00009741, 0x45490000,
    0x42ae444e, 0x00008260, 0x75640000, 0x0f006570,
};

static BYTE *font, *good;
static DWORD font_size, good_size;
static UINT64 state;

static UINT32 next(void)
{
    state = state * 6364136223846793005ull + 1442695040888963407ull;
    return (UINT32)(state >> 33);
}
static UINT32 be32(const BYTE *p) { return (UINT32)p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3]; }

// 照第几份改：改的都是同样几处，哪台机器上都一样
static void damage(UINT32 seed)
{
    static const UINT32 odd[] = {0, 1, 2, 0x7f, 0xff, 0x7fff, 0x8000, 0xffff, 0x10000, 0x15555556, 0x20000001, 0x40000000, 0x7fffffff, 0x80000000, 0xfffffffe, 0xffffffff};
    UINT32 start = 0, tables, i, k;

    state = seed * 0x9e3779b97f4a7c15ull + 77;
    for (i = 0; i < 3; ++i) next();
    memcpy(font, good, good_size);
    font_size = good_size;
    if (!memcmp(good, "ttcf", 4)) start = be32(good + 12);
    tables = good[start + 4] << 8 | good[start + 5];
    for (k = 1 + next() % 4; k; --k)
    {
        UINT32 at, size, value = next() % 4 ? odd[next() % (sizeof odd / sizeof *odd)] : next() << 1;
        const BYTE *one = good + start + 12 + next() % tables * 16;
        UINT32 offset = be32(one + 8), length = be32(one + 12);

        size = 1 << next() % 3;
        switch (next() % 8)
        {
        case 0: // 表目录
            at = (UINT32)(one - good) + 8 + next() % 8;
            break;
        case 1: // 文件不全
            if (next() % 4) continue;
            font_size = 12 + next() % (good_size - 12);
            continue;
        case 2: // 表里哪儿都行
            at = offset + next() % max(length, 1);
            break;
        default: // 表头：个数、偏移多半在这儿
            at = offset + next() % max(min(length, 48), 1);
        }
        for (i = 0; i < size; ++i)
            if (at + i < good_size) font[at + i] = (BYTE)(value >> (size - 1 - i) * 8);
    }
}

// 一段字节：末尾贴着一页不许碰的
static void *fenced(const BYTE *from, SIZE_T size, void **whole)
{
    SIZE_T room = (size + 0xfff) & ~(SIZE_T)0xfff;
    DWORD old;
    BYTE *p = VirtualAlloc(NULL, room + 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!p) return NULL;
    VirtualProtect(p + room, 0x1000, PAGE_NOACCESS, &old);
    memcpy(p + room - size, from, size);
    *whole = p;
    return p + room - size;
}

static ULONG WINAPI one_ref(void *t) { return 1; }
static HRESULT WINAPI stream_qi(IDWriteFontFileStream *t, REFIID i, void **o)
{
    *o = IsEqualIID(i, &IID_IUnknown) || IsEqualIID(i, &IID_IDWriteFontFileStream) ? t : NULL;
    return *o ? S_OK : E_NOINTERFACE;
}
static HRESULT WINAPI stream_read(IDWriteFontFileStream *t, const void **start, UINT64 at, UINT64 size, void **context)
{
    *start = *context = NULL;
    if (at > font_size || size > font_size - at) return E_FAIL;
    return (*start = fenced(font + at, (SIZE_T)size, context)) ? S_OK : E_OUTOFMEMORY;
}
static void WINAPI stream_release(IDWriteFontFileStream *t, void *context) { if (context) VirtualFree(context, 0, MEM_RELEASE); }
static HRESULT WINAPI stream_size(IDWriteFontFileStream *t, UINT64 *size) { *size = font_size; return S_OK; }
static HRESULT WINAPI stream_time(IDWriteFontFileStream *t, UINT64 *time) { *time = 0; return E_NOTIMPL; }
static IDWriteFontFileStreamVtbl stream_vtbl = {stream_qi, (void *)one_ref, (void *)one_ref, stream_read, stream_release, stream_size, stream_time};
static IDWriteFontFileStream stream = {&stream_vtbl};

static HRESULT WINAPI loader_qi(IDWriteFontFileLoader *t, REFIID i, void **o)
{
    *o = IsEqualIID(i, &IID_IUnknown) || IsEqualIID(i, &IID_IDWriteFontFileLoader) ? t : NULL;
    return *o ? S_OK : E_NOINTERFACE;
}
static HRESULT WINAPI loader_stream(IDWriteFontFileLoader *t, const void *key, UINT32 size, IDWriteFontFileStream **out) { *out = &stream; return S_OK; }
static IDWriteFontFileLoaderVtbl loader_vtbl = {loader_qi, (void *)one_ref, (void *)one_ref, loader_stream};
static IDWriteFontFileLoader loader = {&loader_vtbl};

static HRESULT WINAPI sink_qi(void *t, REFIID i, void **o) { *o = t; return S_OK; }
static void WINAPI sink_mode(void *t, int m) {}
static void WINAPI sink_begin(void *t, D2D1_POINT_2F p, int b) {}
static void WINAPI sink_add(void *t, const void *p, UINT32 n) {}
static HRESULT WINAPI sink_close(void *t) { return S_OK; }
static void *sink_vtbl[] = {sink_qi, one_ref, one_ref, sink_mode, sink_mode, sink_begin, sink_add, sink_add, sink_mode, sink_close};
static struct { void **vtbl; } sink = {sink_vtbl};

static IDWriteFactory5 *factory;

static void use(IDWriteFontFace *face)
{
    static const UINT32 codes[] = {' ', 'A', 'B', 'f', 'i', 0xe9, 0x301, 0x627, 0x644, 0x2764, 0x1f600, 0xf041, 0x10ffff};
    enum { N = sizeof codes / sizeof *codes };
    static const WCHAR text[] = L"AVAToffi \x0644\x0627\x0301";
    static const DWRITE_MATRIX lean = {0.7f, 0.7f, -0.7f, 0.7f, 3, 4};
    DWRITE_RENDERING_MODE modes[] = {DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, DWRITE_RENDERING_MODE_ALIASED};
    DWRITE_GLYPH_METRICS design[N + 8];
    UINT16 glyphs[N + 8];
    FLOAT steps[N + 8];
    DWRITE_FONT_METRICS metrics;
    IDWriteFontFace4 *face4 = NULL;
    IDWriteTextAnalyzer *analyzer;
    DWRITE_GLYPH_RUN run = {face, 24, 0, glyphs, steps, NULL, FALSE, 0};
    int i, k;

    IDWriteFontFace_GetMetrics(face, &metrics);
    IDWriteFontFace_GetGdiCompatibleMetrics(face, 16, 1, NULL, &metrics);
    IDWriteFontFace_GetGlyphIndices(face, codes, N, glyphs);
    for (i = 0; i < 8; ++i) glyphs[N + i] = (UINT16)(i < 6 ? i : IDWriteFontFace_GetGlyphCount(face) - 7 + i);
    for (i = 0; i < N + 8; ++i) steps[i] = 20;
    IDWriteFontFace_GetDesignGlyphMetrics(face, glyphs, N + 8, design, FALSE);
    IDWriteFontFace_GetGdiCompatibleGlyphMetrics(face, 16, 1, NULL, FALSE, glyphs, N + 8, design, FALSE);
    IDWriteFontFace_GetRecommendedRenderingMode(face, 16, 1, DWRITE_MEASURING_MODE_GDI_CLASSIC, NULL, modes);
    modes[0] = DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC;
    IDWriteFontFace_GetGlyphRunOutline(face, 24, glyphs, steps, NULL, N + 8, FALSE, FALSE, (void *)&sink);
    run.glyphCount = N + 8;
    for (i = 0; i < 4; ++i)
    {
        IDWriteGlyphRunAnalysis *analysis;
        DWRITE_TEXTURE_TYPE type = i & 1 ? DWRITE_TEXTURE_ALIASED_1x1 : DWRITE_TEXTURE_CLEARTYPE_3x1;
        RECT box = {0};
        if (FAILED(IDWriteFactory_CreateGlyphRunAnalysis((IDWriteFactory *)factory, &run, 1, i & 2 ? &lean : NULL, modes[i & 1], DWRITE_MEASURING_MODE_NATURAL, 5, 30, &analysis))) continue;
        IDWriteGlyphRunAnalysis_GetAlphaTextureBounds(analysis, type, &box);
        if (box.right > box.left && box.bottom > box.top)
        {
            RECT part = {max(box.left, -200), max(box.top, -200), min(box.right, 1000), min(box.bottom, 1000)};
            if (part.right > part.left && part.bottom > part.top)
            {
                UINT32 size = (part.right - part.left) * (part.bottom - part.top) * (i & 1 ? 1 : 3);
                BYTE *cover = malloc(size);
                IDWriteGlyphRunAnalysis_CreateAlphaTexture(analysis, type, &part, cover, size);
                free(cover);
            }
        }
        IDWriteGlyphRunAnalysis_Release(analysis);
    }
    if (SUCCEEDED(IDWriteFontFace_QueryInterface(face, &IID_IDWriteFontFace4, (void **)&face4)))
    {
        DWRITE_COLOR_F colors[4];
        DWRITE_UNICODE_RANGE ranges[8];
        IDWriteColorGlyphRunEnumerator1 *runs;
        D2D1_POINT_2F at = {0, 0};
        INT32 kerning[N + 8];
        UINT32 count;
        BOOL more;
        IDWriteFontFace4_IsColorFont(face4);
        IDWriteFontFace4_GetGlyphImageFormats(face4);
        IDWriteFontFace4_GetPaletteEntries(face4, 0, 0, 1, colors);
        IDWriteFontFace4_GetPaletteEntries(face4, IDWriteFontFace4_GetColorPaletteCount(face4) - 1, IDWriteFontFace4_GetPaletteEntryCount(face4) - 2, 2, colors);
        IDWriteFontFace4_GetUnicodeRanges(face4, 8, ranges, &count);
        IDWriteFontFace4_GetKerningPairAdjustments(face4, N, glyphs, kerning);
        for (i = 0; i < N + 8; ++i)
            for (k = 0; k < 3; ++k)
            {
                DWRITE_GLYPH_IMAGE_FORMATS formats;
                DWRITE_GLYPH_IMAGE_DATA data;
                void *context = NULL;
                IDWriteFontFace4_GetGlyphImageFormats_(face4, glyphs[i], 0, 1000, &formats);
                if (SUCCEEDED(IDWriteFontFace4_GetGlyphImageData(face4, glyphs[i], 16 << k, DWRITE_GLYPH_IMAGE_FORMATS_PNG, &data, &context)))
                {
                    volatile BYTE last = 0;
                    if (data.imageData && data.imageDataSize) last = ((const BYTE *)data.imageData)[data.imageDataSize - 1];
                    (void)last;
                    IDWriteFontFace4_ReleaseGlyphImageData(face4, context);
                }
            }
        if (SUCCEEDED(IDWriteFactory4_TranslateColorGlyphRun((IDWriteFactory4 *)factory, at, &run, NULL, 0xff, DWRITE_MEASURING_MODE_NATURAL, NULL, 0, &runs)))
        {
            for (i = 0; i < 200 && SUCCEEDED(IDWriteColorGlyphRunEnumerator1_MoveNext(runs, &more)) && more; ++i)
            {
                const DWRITE_COLOR_GLYPH_RUN1 *one;
                IDWriteColorGlyphRunEnumerator1_GetCurrentRun(runs, &one);
            }
            IDWriteColorGlyphRunEnumerator1_Release(runs);
        }
        IDWriteFontFace4_Release(face4);
    }
    IDWriteFactory5_CreateTextAnalyzer(factory, &analyzer);
    for (k = 0; k < 4; ++k)
    {
        static const UINT16 scripts[] = {49, 3, 0, 60}; // 拉丁、阿拉伯这些的号是 dwrite 自己的，乱给几个也不许崩
        DWRITE_SCRIPT_ANALYSIS script = {scripts[k], DWRITE_SCRIPT_SHAPES_DEFAULT};
        DWRITE_SHAPING_TEXT_PROPERTIES props[64];
        DWRITE_SHAPING_GLYPH_PROPERTIES shapes[64];
        DWRITE_GLYPH_OFFSET offsets[64];
        UINT16 clusters[64], got[64];
        FLOAT advances[64];
        UINT32 length = lstrlenW(text), count = 0;
        if (SUCCEEDED(IDWriteTextAnalyzer_GetGlyphs(analyzer, text, length, face, FALSE, k == 1, &script, L"en-US", NULL, NULL, NULL, 0, 64, clusters, props, got, shapes, &count)))
            IDWriteTextAnalyzer_GetGlyphPlacements(analyzer, text, clusters, props, length, got, shapes, count, face, 24, FALSE, k == 1, &script, L"en-US", NULL, NULL, 0, advances, offsets);
    }
    IDWriteTextAnalyzer_Release(analyzer);
}

// 没改过的字体：照整行排，每段的字形号、宽、挪多少
static HRESULT WINAPI draw(IDWriteTextRenderer *t, void *c, FLOAT x, FLOAT y, DWRITE_MEASURING_MODE mode, const DWRITE_GLYPH_RUN *run,
                           const DWRITE_GLYPH_RUN_DESCRIPTION *d, IUnknown *e)
{
    UINT32 i;
    printf(" [%s", run->bidiLevel & 1 ? "右 " : "");
    for (i = 0; i < run->glyphCount; ++i)
    {
        printf("%s%u:%.1f", i ? " " : "", run->glyphIndices[i], run->glyphAdvances[i]);
        if (run->glyphOffsets && (run->glyphOffsets[i].advanceOffset || run->glyphOffsets[i].ascenderOffset))
            printf("(%.1f,%.1f)", run->glyphOffsets[i].advanceOffset, run->glyphOffsets[i].ascenderOffset);
    }
    printf("]");
    return S_OK;
}
static HRESULT WINAPI qi(IDWriteTextRenderer *t, REFIID i, void **o)
{
    if (IsEqualIID(i, &IID_IUnknown) || IsEqualIID(i, &IID_IDWritePixelSnapping) || IsEqualIID(i, &IID_IDWriteTextRenderer)) { *o = t; return S_OK; }
    *o = NULL; return E_NOINTERFACE;
}
static HRESULT WINAPI snap(IDWriteTextRenderer *t, void *c, BOOL *off) { *off = TRUE; return S_OK; }
static HRESULT WINAPI matrix(IDWriteTextRenderer *t, void *c, DWRITE_MATRIX *m) { DWRITE_MATRIX one = {1, 0, 0, 1, 0, 0}; *m = one; return S_OK; }
static HRESULT WINAPI ppd(IDWriteTextRenderer *t, void *c, FLOAT *p) { *p = 1; return S_OK; }
static HRESULT WINAPI under(IDWriteTextRenderer *t, void *c, FLOAT x, FLOAT y, const DWRITE_UNDERLINE *u, IUnknown *e) { return S_OK; }
static HRESULT WINAPI strike(IDWriteTextRenderer *t, void *c, FLOAT x, FLOAT y, const DWRITE_STRIKETHROUGH *u, IUnknown *e) { return S_OK; }
static HRESULT WINAPI object(IDWriteTextRenderer *t, void *c, FLOAT x, FLOAT y, IDWriteInlineObject *o, BOOL s, BOOL r, IUnknown *e) { return S_OK; }
static IDWriteTextRendererVtbl vtbl = {qi, (void *)one_ref, (void *)one_ref, snap, matrix, ppd, draw, under, strike, object};
static IDWriteTextRenderer renderer = {&vtbl};

static void lines(IDWriteFontCollection1 *collection)
{
    static const WCHAR *const texts[] = {L"AVo", L"VA", L"To", L"AV", L"fA", L"ffi", L"\x00e9", L"A\x0301", L"o\x0301\x0301", L"ffi\x0301", L"Tfi", L"BAV",
        L"\x0644\x0644", L"\x0644\x0627", L"\x2764 A", L"AAVoAVo"};
    IDWriteTextFormat *format;
    UINT32 i;

    if (FAILED(IDWriteFactory5_CreateTextFormat(factory, L"KQbroken", (IDWriteFontCollection *)collection, DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 100, L"en-US", &format))) return;
    for (i = 0; i < sizeof texts / sizeof *texts; ++i)
    {
        IDWriteTextLayout *layout;
        if (FAILED(IDWriteFactory5_CreateTextLayout(factory, texts[i], lstrlenW(texts[i]), format, 5000, 500, &layout))) continue;
        printf("broken_line_%u\t", i);
        IDWriteTextLayout_Draw(layout, NULL, &renderer, 0, 0);
        printf("\n");
        IDWriteTextLayout_Release(layout);
    }
    IDWriteTextFormat_Release(format);
}

static void names(IDWriteFontFile *file, BOOL whole)
{
    IDWriteFontSetBuilder1 *builder;
    IDWriteFontCollection1 *collection;
    IDWriteFontFamily1 *family;
    IDWriteFontSet *set;
    IDWriteFont3 *font3;
    UINT32 f, i;
    BOOL exists;

    if (FAILED(IDWriteFactory5_CreateFontSetBuilder(factory, &builder))) return;
    if (SUCCEEDED(IDWriteFontSetBuilder1_AddFontFile(builder, file)) && SUCCEEDED(IDWriteFontSetBuilder1_CreateFontSet(builder, &set)))
    {
        if (SUCCEEDED(IDWriteFactory5_CreateFontCollectionFromFontSet(factory, set, &collection)))
        {
            for (f = 0; f < min(IDWriteFontCollection1_GetFontFamilyCount(collection), 4); ++f)
            {
                if (FAILED(IDWriteFontCollection1_GetFontFamily(collection, f, &family))) continue;
                if (SUCCEEDED(IDWriteFontFamily1_GetFont(family, 0, &font3)))
                {
                    for (i = 0; i < 24; ++i)
                    {
                        IDWriteLocalizedStrings *strings = NULL;
                        IDWriteFont3_GetInformationalStrings(font3, i, &strings, &exists);
                        if (strings) IDWriteLocalizedStrings_Release(strings);
                    }
                    IDWriteFont3_HasCharacter(font3, 'A');
                    IDWriteFont3_Release(font3);
                }
                IDWriteFontFamily1_Release(family);
            }
            if (whole) lines(collection);
            IDWriteFontCollection1_Release(collection);
        }
        IDWriteFontSet_Release(set);
    }
    IDWriteFontSetBuilder1_Release(builder);
}

// 崩了先说清楚在哪个 dll 的哪一处，几层调用都写上
static LONG WINAPI fell(EXCEPTION_POINTERS *e)
{
    CONTEXT c = *e->ContextRecord;
    int i;
    fprintf(stderr, "崩了 %08lx 碰的是 %p", e->ExceptionRecord->ExceptionCode, (void *)e->ExceptionRecord->ExceptionInformation[1]);
#ifdef __x86_64__
    for (i = 0; i < 12 && c.Rip; ++i)
    {
        DWORD64 base, frame;
        void *data;
        char name[MAX_PATH] = "?";
        RUNTIME_FUNCTION *f = RtlLookupFunctionEntry(c.Rip, &base, NULL);
        HMODULE module = NULL;
        GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, (char *)c.Rip, &module);
        if (module) GetModuleFileNameA(module, name, sizeof name);
        fprintf(stderr, " %s+%llx", strrchr(name, '\\') ? strrchr(name, '\\') + 1 : name, c.Rip - (DWORD64)module);
        if (!f) break;
        RtlVirtualUnwind(UNW_FLAG_NHANDLER, base, c.Rip, f, &c, &data, &frame, NULL);
    }
#else
    fprintf(stderr, " %08lx", c.Eip);
    (void)i;
#endif
    fprintf(stderr, "\n");
    ExitProcess(5);
}

int main(int argc, char **argv)
{
    UINT32 seed = argc > 2 ? strtoul(argv[2], NULL, 0) : 0, count = argc > 3 ? strtoul(argv[3], NULL, 0) : 1000, end = seed + count, made = 0;

    good = (BYTE *)font_bytes;
    good_size = FONT_SIZE;
    if (argc > 1 && strcmp(argv[1], "-"))
    {
        FILE *f = fopen(argv[1], "rb");
        if (!f) return printf("没有 %s\n", argv[1]), 2;
        fseek(f, 0, SEEK_END);
        good = malloc(good_size = ftell(f));
        rewind(f);
        if (fread(good, 1, good_size, f) != good_size) return 2;
        fclose(f);
    }
    font = malloc(good_size + 16);
    if (FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED, &IID_IDWriteFactory5, (IUnknown **)&factory))) return printf("没有 IDWriteFactory5\n"), 2;
    IDWriteFactory5_RegisterFontFileLoader(factory, &loader);
    setvbuf(stderr, NULL, _IONBF, 0);
    SetConsoleOutputCP(CP_UTF8);
    SetUnhandledExceptionFilter(fell);
    for (; seed < end; ++seed)
    {
        DWRITE_FONT_FILE_TYPE type;
        DWRITE_FONT_FACE_TYPE kind;
        IDWriteFontFile *file;
        IDWriteFontFace *face;
        BOOL supported = FALSE;
        UINT32 faces = 0;

        fprintf(stderr, "第 %u 份\n", seed);
        damage(seed);
        // 键每份不一样，不让它拿上一份的
        if (FAILED(IDWriteFactory5_CreateCustomFontFileReference(factory, &seed, sizeof(seed), &loader, &file))) continue;
        if (SUCCEEDED(IDWriteFontFile_Analyze(file, &supported, &type, &kind, &faces)) && supported)
        {
            if (SUCCEEDED(IDWriteFactory5_CreateFontFace(factory, kind, 1, &file, 0, DWRITE_FONT_SIMULATIONS_NONE, &face)))
            {
                ++made;
                use(face);
                IDWriteFontFace_Release(face);
            }
            names(file, FALSE);
        }
        IDWriteFontFile_Release(file);
    }
    printf("info_broken_made\t%u %u\n", count, made);
    if (good == (BYTE *)font_bytes)
    {
        static const UINT32 key = ~0u;
        IDWriteFontFile *file;
        memcpy(font, good, font_size = good_size);
        if (SUCCEEDED(IDWriteFactory5_CreateCustomFontFileReference(factory, &key, sizeof(key), &loader, &file)))
        {
            names(file, TRUE);
            IDWriteFontFile_Release(file);
        }
    }
    return 0;
}
