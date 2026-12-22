// SPDX-License-Identifier: MIT
// 一条列表里接连画很多次，每次只改一两样（v5-70）：没改的都该留着上一次的，改了的都该用新的。
// 两份顶点着色器、两份像素着色器要的资源不一样，混着换管线：寄存器相同、在 Metal 那边排的号不同，留着旧的就会读错。
//   vs_keep 位置照根常量里的格子号，颜色的一份从顶点常量缓冲来；vs_carry 的那一份从顶点属性来（没有常量缓冲）
//   ps_keep 读像素常量缓冲和贴图；ps_carry 读类型缓冲和根常量
// 用 dxc 编：-T vs_6_0、ps_6_0 -E 各入口
#define RS "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT), RootConstants(num32BitConstants = 4, b0), " \
           "CBV(b1, visibility = SHADER_VISIBILITY_VERTEX), CBV(b1, space = 1, visibility = SHADER_VISIBILITY_PIXEL), " \
           "DescriptorTable(SRV(t0, numDescriptors = 2)), " \
           "StaticSampler(s0, filter = FILTER_MIN_MAG_MIP_POINT, addressU = TEXTURE_ADDRESS_CLAMP, addressV = TEXTURE_ADDRESS_CLAMP)"

cbuffer Both : register(b0) { uint cell, red, pick, shade; };
cbuffer Vertex : register(b1) { uint4 tint; };
cbuffer Pixel : register(b1, space1) { uint4 paint; };
Texture2D<uint4> picture : register(t0);
Buffer<uint> numbers : register(t1);

struct Seen { float4 at : SV_Position; nointerpolation uint4 value : VALUE; };

// 第 cell 格（一行 16 格）盖满的方块，四个顶点一条带
float4 place(uint v)
{
    float2 corner = float2(cell % 16 + (v & 1), cell / 16 + (v >> 1));
    return float4(corner.x / 8 - 1, 1 - corner.y / 8, 0, 1);
}

[RootSignature(RS)]
Seen vs_keep(uint v : SV_VertexID) { Seen o; o.at = place(v); o.value = tint; return o; }

[RootSignature(RS)]
Seen vs_carry(uint v : SV_VertexID, uint4 a : A) { Seen o; o.at = place(v); o.value = a; return o; }

[RootSignature(RS)]
float4 ps_keep(Seen i) : SV_Target
{
    uint4 p = picture.Load(int3(pick % 4, 0, 0));
    return float4((i.value.x + paint.x) & 255, (p.x + paint.y) & 255, (red + i.value.y) & 255, 255) / 255;
}

[RootSignature(RS)]
float4 ps_carry(Seen i) : SV_Target
{
    uint n = numbers[pick % 8];
    return float4((n + i.value.x) & 255, (n >> 8) & 255, (shade + i.value.y) & 255, 255) / 255;
}
