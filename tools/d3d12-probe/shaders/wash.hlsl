// SPDX-License-Identifier: MIT
// 清屏和后面那趟画的先后（v5-72）：画的是一条横跨全高的带子，颜色从根常量来，和底下的相加，所以清早了、清晚了、没清都看得出来。
//   vs_band 左右边界、深度从根常量来，四个顶点的三角形带；ps_flat 写一种颜色；ps_two 写两个目标，第二个是一半
//   ps_put 每个像素转很多圈，把算出来的数写进自己那一格；ps_get 读斜对角那一格（多半在别的图块里），对得上写绿的，对不上写红的
//   vs_spoil 一个顶点把缓冲里的一格写成 0，什么都画不出来
//   ps_deep 把 image 里同一个位置的数读出来当红的（读的是正在当深度测试用的那一张）
//   cs_look 每组读一个像素写进缓冲
// 用 dxc 编：-T vs_6_0、ps_6_0、cs_6_0 -E 各入口
#define RS "RootConstants(num32BitConstants=8, b0), UAV(u0), DescriptorTable(SRV(t0))"

cbuffer K : register(b0) { float4 colour; float left, right, depth; uint turns; };
RWByteAddressBuffer data : register(u0);
Texture2D<float4> image : register(t0);

[RootSignature(RS)]
float4 vs_band(uint i : SV_VertexID) : SV_Position { return float4(i & 1 ? right : left, i & 2 ? 1 : -1, depth, 1); }

float4 ps_flat() : SV_Target { return colour; }

struct Two { float4 a : SV_Target0, b : SV_Target1; };
Two ps_two()
{
    Two o;
    o.a = colour;
    o.b = colour * 0.5;
    return o;
}

uint spin(uint x)
{
    [loop] for (uint i = 0; i < turns; i++) x = x * 1664525 + 1013904223;
    return x ^ (x >> 15);
}
float4 ps_put(float4 at : SV_Position) : SV_Target
{
    uint i = uint(at.y) * 64 + uint(at.x);
    data.Store(i * 4, spin(i));
    return float4(0, 0, 1, 1);
}
float4 ps_get(float4 at : SV_Position) : SV_Target
{
    uint i = 4095 - (uint(at.y) * 64 + uint(at.x));
    return data.Load(i * 4) == spin(i) ? float4(0, 1, 0, 1) : float4(1, 0, 0, 1);
}

float4 vs_spoil(uint i : SV_VertexID) : SV_Position
{
    data.Store(i * 4, 0);
    return float4(-2, -2, 0, 1);
}

float4 ps_deep(float4 at : SV_Position) : SV_Target { return float4(image[uint2(at.xy)].r, 0, 0, 1); }

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_look(uint3 g : SV_GroupID)
{
    uint4 c = uint4(image[g.xy] * 255 + 0.5);
    data.Store((g.y * 16 + g.x) * 4, c.x | c.y << 8 | c.z << 16 | c.w << 24);
}
