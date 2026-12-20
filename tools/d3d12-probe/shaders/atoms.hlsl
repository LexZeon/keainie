// SPDX-License-Identifier: MIT
// 计算着色器（着色器模型 6.0）：纹理和类型缓冲上的原子、组内共享内存的原子（拿原值再做原子）、不带同步的栅栏、
// 数投票的位数、带梯度的采样、问尺寸。像素着色器：四个一组读邻居（QuadReadAcross）。
// 用 dxc 编：dxc -T cs_6_0 -E cs_main、dxc -T ps_6_0 -E ps_main
#define RS "DescriptorTable(UAV(u0, numDescriptors = 3), SRV(t0)), StaticSampler(s0, filter = FILTER_MIN_MAG_MIP_POINT)"
RWTexture2D<uint> grid : register(u0);  // 8x8 R32_UINT，(x, y) 起初是 (x + 8y) * 1000
RWBuffer<int> signed_ : register(u1);   // R32_SINT，从第 1 个元素起
RWStructuredBuffer<uint> results : register(u2);
Texture2D<float4> picture : register(t0); // 16x16，五级 mip，第 k 级每个像素都是 (k * 50, …)
SamplerState nearest : register(s0);
groupshared uint shared_count;
groupshared uint shared_sum;
groupshared uint shared_max;

[RootSignature(RS)]
[numthreads(64, 1, 1)]
void cs_main(uint3 tid : SV_DispatchThreadID, uint gi : SV_GroupIndex)
{
    uint i = tid.x, old, ignored;
    if (gi == 0) {
        shared_count = 0;
        shared_sum = 0;
        shared_max = 0;
    }
    GroupMemoryBarrierWithGroupSync();
    InterlockedAdd(shared_count, 1, old);
    InterlockedAdd(shared_sum, old);  // 原值各不一样：0 + 1 + … + 63
    InterlockedMax(shared_max, old);
    InterlockedOr(grid[uint2(i & 7, 1)], 1u << (i >> 3));
    InterlockedMax(grid[uint2(i & 7, 2)], i * 5);
    InterlockedAdd(grid[uint2(i & 7, 3)], 1, old); // 原值各不一样，次序不定：只记加起来的
    InterlockedAdd(grid[uint2(i & 7, 4)], old);
    uint was;
    if (i < 8) {
        InterlockedExchange(grid[uint2(i, 5)], i * 3, was);
        results[i * 4 + 3] = was;
        InterlockedCompareExchange(grid[uint2(i, 6)], (i & 1) ? 1u : (i + 48) * 1000, 777, was); // 偶数的比得上
        results[i * 4 + 2] = was;
    }
    int lowest;
    InterlockedMin(signed_[i & 3], -(int)i, lowest);
    InterlockedAdd(signed_[4 + (i & 1)], 1);
    GroupMemoryBarrier();
    uint lanes = WaveGetLaneCount(), lane = WaveGetLaneIndex();
    uint flags = (WaveActiveCountBits(true) == lanes ? 1u : 0u) | (WavePrefixCountBits(true) == lane ? 2u : 0u) |
                 (WaveActiveCountBits((lane & 1) == 0) == (lanes + 1) / 2 ? 4u : 0u) | (WavePrefixCountBits((lane & 1) != 0) == lane / 2 ? 8u : 0u);
    float2 uv = float2(i & 7, i >> 3) / 8.0;
    float4 sampled = picture.SampleGrad(nearest, uv, float2(0.25, 0), float2(0, 0.25)); // 梯度 0.25 乘 16 = 4 个像素：第 2 级
    uint w, h, levels, gw, gh;
    picture.GetDimensions(1, w, h, levels);
    grid.GetDimensions(gw, gh);
    results[256 + i * 2] = flags | ((uint)(sampled.r * 255.0 + 0.5) << 8);
    results[256 + i * 2 + 1] = w | (h << 8) | (levels << 16) | (gw << 24) | (gh << 28);
    GroupMemoryBarrierWithGroupSync();
    if (gi == 0) {
        results[400] = shared_count;
        results[401] = shared_sum;
        results[402] = shared_max;
    }
}

struct VsOut {
    float4 position : SV_Position;
    float4 colour : COLOR;
    float clip : SV_ClipDistance0;
};
[RootSignature(RS)]
float4 ps_main(VsOut input) : SV_Target
{
    float x = input.position.x, y = input.position.y;
    float ax = QuadReadAcrossX(x), ay = QuadReadAcrossY(y), ad = QuadReadAcrossDiagonal(x + y * 4.0);
    return float4((ax - x) * 0.25 + 0.5, (ay - y) * 0.25 + 0.5, (ad - (x + y * 4.0)) * 0.05 + 0.5, 1.0);
}
