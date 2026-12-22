// SPDX-License-Identifier: MIT
// 一维纹理和一维纹理数组（v5-70）：带几级 mip 的按级取、按级采样、带偏移、带梯度、问大小，当可读写视图写，像素着色器里自己算细节层的采样。
// CheckFeatureSupport 对几十种格式都答「能当一维纹理、能带 mip、能当渲染目标」，这里真的用一遍。
// 纹理宽 8，四级 mip（8、4、2、1），数组两层；每个字节都是 4 的倍数，按四分之一混出来也是整数
// 用 dxc 编：-T cs_6_0 -E cs_line，-T vs_6_0 -E vs_whole，-T ps_6_0 -E ps_line
#define RS "DescriptorTable(UAV(u0, numDescriptors = 3), SRV(t0, numDescriptors = 2)), " \
           "StaticSampler(s0, filter = FILTER_MIN_MAG_LINEAR_MIP_POINT, addressU = TEXTURE_ADDRESS_CLAMP, addressV = TEXTURE_ADDRESS_CLAMP)"
RWByteAddressBuffer answer : register(u0);
RWTexture1D<float4> written : register(u1);
RWTexture1DArray<float4> written_layers : register(u2);
Texture1D<float4> strip : register(t0);
Texture1DArray<float4> strips : register(t1);
SamplerState smooth : register(s0);
uint pack(float4 v) { uint4 b = (uint4)round(v * 255.0); return b.x | b.y << 8 | b.z << 16 | b.w << 24; }

[RootSignature(RS)] [numthreads(4, 1, 1)]
void cs_line(uint i : SV_DispatchThreadID)
{
    float x = (i * 2 + 1) / 8.0; // 第 0 级上落在第 2i、2i+1 个纹素正中间，第 1 级上落在第 i 个纹素的中心
    uint size, count, levels;
    answer.Store4(i * 16, uint4(pack(strip.Load(int2(i, 0))), pack(strip.Load(int2(i, 1))), pack(strip.Load(int2(i % 2, 2))), pack(strip.Load(int2(i, 0), 3))));
    answer.Store4(64 + i * 16, uint4(pack(strip.SampleLevel(smooth, x, 0)), pack(strip.SampleLevel(smooth, x, 1)), pack(strip.SampleLevel(smooth, x, 1, 1)),
                                     pack(strip.SampleGrad(smooth, x, 0.25, 0.25))));
    answer.Store4(128 + i * 16, uint4(pack(strips.Load(int3(i, i % 2, 1))), pack(strips.SampleLevel(smooth, float2(x, 1), 1)), pack(strips.SampleLevel(smooth, float2(x, i % 2), 0)),
                                      pack(strips.SampleGrad(smooth, float2(x, 1), 0.25, 0))));
    strip.GetDimensions(i, size, levels);
    answer.Store2(192 + i * 16, uint2(size, levels));
    strips.GetDimensions(i, size, count, levels);
    answer.Store2(200 + i * 16, uint2(size, count * 16 + levels));
    written[i] = strip.Load(int2(3 - i, 1));
    written_layers[uint2(i, 1)] = strips.Load(int3(3 - i, 0, 1));
}

[RootSignature(RS)]
float4 vs_whole(uint v : SV_VertexID) : SV_Position { return float4(v == 1 ? 3 : -1, v == 2 ? -3 : 1, 0, 1); }
struct Seen { float4 plain : SV_Target0; float4 biased : SV_Target1; };
// 画 4 个像素宽：第 0 级一个像素跨两个纹素，自己算出来正好是第 1 级；偏 1 是第 2 级
Seen ps_line(float4 at : SV_Position)
{
    Seen o;
    o.plain = strip.Sample(smooth, at.x / 4);
    o.biased = strip.SampleBias(smooth, at.x / 4, 1);
    return o;
}
