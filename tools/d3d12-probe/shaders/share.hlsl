// SPDX-License-Identifier: MIT
// 我们这边几样东西共用一个绑定位置的情形（v5-70）：D3D12 里它们各是各的，谁也不该顶掉谁。用 dxc 编：
//   vs_crowd   17 个缓冲加根常量，不要顶点输入：缓冲多到排进了我们放顶点缓冲的位置
//   vs_plain   两个顶点缓冲各给一个数：和上面那条交替画，两边都不重设
//   ps_share   把数写成颜色
//   cs_buffer  声明了结构缓冲 t0 但不读，表里放的是纹理；往可读写纹理里写
//   cs_texture 声明了纹理 t0 但不读，表里放的是缓冲；写进去的数从常量缓冲来
#ifdef COMPUTE
#define RS "CBV(b0), RootConstants(num32BitConstants = 4, b1), DescriptorTable(SRV(t0, flags = DESCRIPTORS_VOLATILE)), DescriptorTable(UAV(u0))"
cbuffer Paint : register(b0) { uint4 paint; };
cbuffer Which : register(b1) { uint cell, touch, unused0, unused1; };
#ifdef BUFFER
StructuredBuffer<uint> other : register(t0);
#else
Texture2D<uint> other : register(t0);
#endif
RWTexture2D<uint> canvas : register(u0);

[RootSignature(RS)]
[numthreads(1, 1, 1)]
void cs_share()
{
    uint value = paint.x + cell * 256;
    if (touch) // 总是 0：不读
#ifdef BUFFER
        value = other[cell];
#else
        value = other.Load(int3(cell, 0, 0));
#endif
    canvas[uint2(cell, 0)] = value;
}
#else
#define RS "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT), RootConstants(num32BitConstants = 4, b0), DescriptorTable(SRV(t0, numDescriptors = 17))"
cbuffer Both : register(b0) { uint cell, at, unused0, unused1; };
#define ONE(n) StructuredBuffer<uint> many##n : register(t##n);
ONE(0) ONE(1) ONE(2) ONE(3) ONE(4) ONE(5) ONE(6) ONE(7) ONE(8) ONE(9) ONE(10) ONE(11) ONE(12) ONE(13) ONE(14) ONE(15) ONE(16)

struct Seen { float4 at : SV_Position; nointerpolation uint3 value : VALUE; };

float4 place(uint v) // 第 cell 格（一行 16 格）盖满的方块
{
    float2 corner = float2(cell % 16 + (v & 1), cell / 16 + (v >> 1));
    return float4(corner.x / 8 - 1, 1 - corner.y / 8, 0, 1);
}

[RootSignature(RS)]
Seen vs_crowd(uint v : SV_VertexID)
{
    Seen o;
    o.at = place(v);
    uint early = many0[at] + many1[at] + many2[at] + many3[at] + many4[at] + many5[at] + many6[at] + many7[at];
    uint late = many8[at] + many9[at] + many10[at] + many11[at] + many12[at] + many13[at] + many14[at] + many15[at];
    o.value = uint3(early, late, many16[at]);
    return o;
}

[RootSignature(RS)]
Seen vs_plain(uint v : SV_VertexID, uint a : A, uint b : B) { Seen o; o.at = place(v); o.value = uint3(a, b, at); return o; }

[RootSignature(RS)]
float4 ps_share(Seen i) : SV_Target { return float4(i.value & 255, 255) / 255; }
#endif
