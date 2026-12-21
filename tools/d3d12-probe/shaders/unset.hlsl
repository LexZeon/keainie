// SPDX-License-Identifier: MIT
// 着色器声明了、程序却没给的资源，只要这一回不去碰，画和算照样做（v5-63，影之刃零主菜单每一帧都这样）：
//   u0 space999 是根描述符，程序设成 0；t0 在描述符表里，那一格从来没写过。use 是 0，两样都不碰。
// 还有没有渲染目标的画：像素着色器只往可读写缓冲里写（ps_count 数画了几个像素）。
// 用 dxc 编：dxc -T vs_6_0 -E vs_main；-T ps_6_0 -E ps_main；-T ps_6_0 -E ps_count；-T cs_6_0 -E cs_main
#define RS "RootConstants(num32BitConstants=1, b0), UAV(u0, space=999), DescriptorTable(SRV(t0)), UAV(u1)"

cbuffer Use : register(b0) { uint use; };
RWByteAddressBuffer diag : register(u0, space999); // 程序设成 0 的根描述符
Texture2D<float4> unused : register(t0);           // 表里没写过的一格
RWByteAddressBuffer result : register(u1);         // [0] 像素数，[1..4] 计算写的

// 盖住整个视口的一个大三角形
[RootSignature(RS)]
float4 vs_main(uint id : SV_VertexID) : SV_Position
{
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}

[RootSignature(RS)]
float4 ps_main(float4 p : SV_Position) : SV_Target
{
    if (use) {
        diag.Store(0, 1);
        return unused.Load(int3(0, 0, 0));
    }
    return float4(0.25, 0.5, 0.75, 1);
}

[RootSignature(RS)]
void ps_count(float4 p : SV_Position)
{
    if (use) diag.Store(0, asuint(unused.Load(int3(0, 0, 0)).x));
    uint before;
    result.InterlockedAdd(0, 1, before);
}

[RootSignature(RS)]
[numthreads(4, 1, 1)]
void cs_main(uint i : SV_DispatchThreadID)
{
    if (use) diag.Store(0, asuint(unused.Load(int3(0, 0, 0)).x));
    result.Store(4 + i * 4, 0x600d0 + i);
}
