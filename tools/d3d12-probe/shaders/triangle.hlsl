// SPDX-License-Identifier: MIT
// M7b 第 ② 关的第一对着色器：一个带颜色的三角形。顶点着色器把位置原样送出去、颜色往下传；像素着色器把插值后的颜色写出去。
// 用 dxc 编成 DXIL（着色器模型 6.0）：dxc -T vs_6_0 -E vs_main、dxc -T ps_6_0 -E ps_main
struct VsIn {
    float3 position : POSITION;
    float4 colour : COLOR;
};
struct VsOut {
    float4 position : SV_Position;
    float4 colour : COLOR;
};
VsOut vs_main(VsIn input)
{
    VsOut output;
    output.position = float4(input.position, 1.0);
    output.colour = input.colour;
    return output;
}
float4 ps_main(VsOut input) : SV_Target
{
    return input.colour;
}
