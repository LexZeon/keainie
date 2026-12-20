// SPDX-License-Identifier: MIT
// 计算着色器（着色器模型 6.0）：类型缓冲照格式转、写类型缓冲、缓冲上的原子、位运算、波（SIMD 组）运算。
// 波的题只问和一组几个线程无关的事（WARP 和苹果的 GPU 一组线程数不一样），一组几个另记一行不比。
// 用 dxc 编：dxc -T cs_6_0 -E cs_main
#define RS "DescriptorTable(SRV(t0, numDescriptors = 3), UAV(u0, numDescriptors = 3))"
Buffer<float4> colours : register(t0); // R8G8B8A8_UNORM，从第 1 个元素起
Buffer<uint> narrow : register(t1);    // R16_UINT
Buffer<float2> halves : register(t2);  // R16G16_FLOAT
RWBuffer<uint> written : register(u0); // R32_UINT
RWByteAddressBuffer counters : register(u1);
RWStructuredBuffer<uint> results : register(u2);

[RootSignature(RS)]
[numthreads(64, 1, 1)]
void cs_main(uint3 tid : SV_DispatchThreadID)
{
    uint i = tid.x;
    float4 c = colours[i & 3];
    uint n = narrow[i & 7];
    float2 h = halves[i & 3];
    written[i] = i * 3 + 1;
    uint old, ignored;
    counters.InterlockedAdd(0, 1, old);
    counters.InterlockedAdd(12, old, ignored); // 答回来的原值加起来：0 + 1 + … + 63，和先后无关
    counters.InterlockedMax(4, i, ignored);
    counters.InterlockedOr(8, 1u << (i & 31), ignored);
    int lowest;
    counters.InterlockedMin(16, -(int)i, lowest);
    uint b = 0x00f0f000u ^ (i * 0x01010101u);
    results[i * 8 + 0] = (uint)(c.x * 255.0 + 0.5) | ((uint)(c.w * 255.0 + 0.5) << 8) | (n << 16);
    results[i * 8 + 1] = asuint(h.x) ^ (asuint(h.y) << 1);
    results[i * 8 + 2] = firstbithigh(b) | (firstbitlow(b) << 8) | (countbits(b) << 16);
    results[i * 8 + 3] = reversebits(b);
    results[i * 8 + 4] = (uint)firstbithigh((int)(b | 0x80000000u)) | ((uint)firstbithigh((int)b) << 8) | ((uint)firstbitlow(0u) << 16);
    uint lanes = WaveGetLaneCount(), lane = WaveGetLaneIndex();
    uint waves = (WaveActiveSum(1u) == lanes ? 1u : 0u) | (WavePrefixSum(1u) == lane ? 2u : 0u) | (WaveReadLaneFirst(lane) == 0 ? 4u : 0u) |
                 (countbits(WaveActiveBallot(true).x) == min(lanes, 32u) ? 8u : 0u) | (WaveActiveAllTrue(true) ? 16u : 0u) | (WaveActiveAnyTrue(true) ? 32u : 0u) |
                 (WaveActiveMax(i) - WaveActiveMin(i) == lanes - 1 ? 64u : 0u) | (WaveReadLaneAt(i, 1) - WaveReadLaneFirst(i) == 1 ? 128u : 0u) |
                 (WaveIsFirstLane() == (lane == 0) ? 256u : 0u) | (WaveActiveBitOr(1u << (lane & 31)) != 0 ? 512u : 0u) |
                 (WaveActiveAllEqual(lanes) ? 1024u : 0u) | (WavePrefixProduct(2u) == (1u << min(lane, 31u)) ? 2048u : 0u);
    results[i * 8 + 5] = waves;
    results[i * 8 + 6] = lanes;
    results[i * 8 + 7] = 0x5eed0000u | i;
}
