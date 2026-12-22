// SPDX-License-Identifier: MIT
// 深度测试在像素着色器前面还是后面（v5-69）。三角形盖住整个 4x4 的目标，深度从根常量来：
//   ps_early 带 [earlydepthstencil]：没过测试的像素不该跑、不该往 u0 计数；先测先写深度，丢弃（discard）收不回去
//   ps_late  不带：丢弃的像素不写深度
//   ps_early_depth 带标志又自己写 SV_Depth：写的深度不算数
//   ps_after 先丢弃再计数：丢弃以后的写不算数
//   ps_less、ps_greater 保守深度（SV_DepthLessEqual、SV_DepthGreaterEqual）
// 用 dxc 编：-T vs_6_0 -E vs_main；-T ps_6_0 -E ps_early、ps_late、ps_early_depth、ps_less、ps_greater、ps_after
#define RS "RootConstants(num32BitConstants=4, b0), UAV(u0)"

cbuffer K : register(b0)
{
    float z;      // 三角形的深度
    float own;    // 着色器自己写的深度
    uint half_of; // 1：第 0、1 列丢弃
    uint colour;  // 写进目标的数
};
RWByteAddressBuffer count : register(u0);

[RootSignature(RS)]
float4 vs_main(uint id : SV_VertexID) : SV_Position
{
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), z, 1);
}

uint work(float4 at)
{
    count.InterlockedAdd(0, 1);
    if (half_of && at.x < 2) discard;
    return colour;
}

[earlydepthstencil]
uint ps_early(float4 at : SV_Position) : SV_Target { return work(at); }

uint ps_late(float4 at : SV_Position) : SV_Target { return work(at); }

uint ps_after(float4 at : SV_Position) : SV_Target
{
    if (half_of && at.x < 2) discard;
    count.InterlockedAdd(0, 1);
    return colour;
}

[earlydepthstencil]
uint ps_early_depth(float4 at : SV_Position, out float depth : SV_Depth) : SV_Target
{
    depth = own;
    return work(at);
}

uint ps_less(linear noperspective centroid float4 at : SV_Position, out float depth : SV_DepthLessEqual) : SV_Target
{
    depth = own;
    return colour;
}

uint ps_greater(linear noperspective centroid float4 at : SV_Position, out float depth : SV_DepthGreaterEqual) : SV_Target
{
    depth = own;
    return colour;
}
