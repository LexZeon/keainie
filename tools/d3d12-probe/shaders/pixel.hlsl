// SPDX-License-Identifier: MIT
// 顶点、像素着色器（着色器模型 6.0）：剪裁距离、正反面、丢弃像素、像素着色器写深度、带偏移的采样、粗细导数。
// 顶点颜色的蓝色当成像素着色器写的深度，透明度小于 0.5 的整个丢掉。用 dxc 编：dxc -T vs_6_0 -E vs_main、dxc -T ps_6_0 -E ps_main
#define RS "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT), DescriptorTable(SRV(t0)), StaticSampler(s0, filter = FILTER_MIN_MAG_MIP_POINT)"
struct VsIn {
    float3 position : POSITION;
    float4 colour : COLOR;
};
struct VsOut {
    float4 position : SV_Position;
    float4 colour : COLOR;
    float clip : SV_ClipDistance0;
};
[RootSignature(RS)]
VsOut vs_main(VsIn input)
{
    VsOut output;
    output.position = float4(input.position, 1.0);
    output.colour = input.colour;
    output.clip = input.position.x + 0.75; // 最左边八分之一剪掉
    return output;
}

Texture2D picture : register(t0); // 16x16，五级 mip，第 k 级每个像素都是 (k * 50, …)
SamplerState nearest : register(s0);
struct PsOut {
    float4 colour : SV_Target;
    float depth : SV_Depth;
};
[RootSignature(RS)]
PsOut ps_main(VsOut input, bool front : SV_IsFrontFace)
{
    if (input.colour.a < 0.5) discard;
    PsOut output;
    float2 uv = input.position.xy / 64.0; // 64x64 的目标上采 16x16 的纹理：细节层 -2，夹到 0；偏 3 就是第 1 级
    float4 sampled = picture.SampleBias(nearest, uv, 3.0);
    float across = ddx_coarse(input.position.x), down = ddy_fine(input.position.y * 2.0);
    output.colour = float4(front ? 1.0 : 0.5, sampled.r, across * 0.25, down * 0.125);
    output.depth = input.colour.b;
    return output;
}
