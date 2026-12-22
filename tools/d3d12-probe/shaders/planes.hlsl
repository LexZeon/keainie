// SPDX-License-Identifier: MIT
// 从着色器读深度模板图的一面、读的时候换分量（探针的 planes_tests，手册 v5-69）：整数的整张、整数的一层、浮点的整张，各读一个像素的四个分量
#define ROOT "RootConstants(num32BitConstants = 4, b0), DescriptorTable(SRV(t0, space = 0)), DescriptorTable(SRV(t0, space = 1)), DescriptorTable(SRV(t0, space = 2)), UAV(u0)"
cbuffer Ask : register(b0)
{
    uint slot, x, y;
    float z;
};
Texture2D<uint4> whole : register(t0, space0);
Texture2DArray<uint4> layers : register(t0, space1);
Texture2D<float4> real : register(t0, space2);
RWStructuredBuffer<uint4> answer : register(u0);

[RootSignature(ROOT)]
[numthreads(1, 1, 1)]
void cs_whole()
{
    answer[slot] = whole.Load(int3(x, y, 0));
}

[RootSignature(ROOT)]
[numthreads(1, 1, 1)]
void cs_layers()
{
    answer[slot] = layers.Load(int4(x, y, 0, 0));
}

[RootSignature(ROOT)]
[numthreads(1, 1, 1)]
void cs_real()
{
    answer[slot] = asuint(real.Load(int3(x, y, 0)));
}

[RootSignature(ROOT)]
float4 vs_main(uint id : SV_VertexID) : SV_Position
{
    return float4(id == 1 ? 3 : -1, id == 2 ? 3 : -1, z, 1);
}
