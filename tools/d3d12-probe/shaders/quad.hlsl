// SPDX-License-Identifier: MIT
// M7b 绑资源的第一对着色器：不用顶点缓冲，按顶点号（SV_VertexID）摆一个方块；像素着色器采一张纹理、乘上根常量给的颜色。
// 根签名写在着色器里（下面的 RootSig），也问真 Windows 带根签名的着色器怎么建管线。
// 描述符表里纹理前面放一个着色器不用的 CBV 范围：纹理在表里是第 2 格，看表内偏移算没算对。
// dxc -T vs_6_0 -E vs_main、dxc -T ps_6_0 -E ps_main
#define RootSig "RootFlags(0), RootConstants(num32BitConstants=4, b0), DescriptorTable(CBV(b1), SRV(t0)), StaticSampler(s0, filter=FILTER_MIN_MAG_MIP_POINT, addressU=TEXTURE_ADDRESS_CLAMP, addressV=TEXTURE_ADDRESS_CLAMP)"
cbuffer Tint : register(b0)
{
    float4 tint;
};
Texture2D<float4> picture : register(t0);
SamplerState nearest : register(s0);
struct VsOut {
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};
[RootSignature(RootSig)]
VsOut vs_main(uint id : SV_VertexID)
{
    // 0 1 2 / 2 1 3 两个三角形，盖住 x、y 从 -0.75 到 0.75
    float2 corner = float2((id & 1) ? 1.0 : 0.0, (id & 2) ? 1.0 : 0.0);
    VsOut output;
    output.position = float4(corner * 1.5 - 0.75, 0.0, 1.0);
    output.uv = float2(corner.x, 1.0 - corner.y);
    return output;
}
[RootSignature(RootSig)]
float4 ps_main(VsOut input) : SV_Target
{
    return picture.Sample(nearest, input.uv) * tint;
}
