// SPDX-License-Identifier: MIT
// 比较采样（阴影贴图那种）和 64 位原始缓冲读写。
// 深度纹理是 R32_TYPELESS 带深度模板标志的资源，着色器看它是 R32_FLOAT（游戏的阴影贴图就是这样）。
// 用 dxc 编：dxc -T cs_6_6 -E cs_main
#define RSC "DescriptorTable(SRV(t0, numDescriptors=2), UAV(u0, numDescriptors=3)), " \
    "StaticSampler(s0, filter=FILTER_COMPARISON_MIN_MAG_MIP_POINT, comparisonFunc=COMPARISON_LESS, " \
    "addressU=TEXTURE_ADDRESS_CLAMP, addressV=TEXTURE_ADDRESS_CLAMP, addressW=TEXTURE_ADDRESS_CLAMP), " \
    "StaticSampler(s1, filter=FILTER_COMPARISON_MIN_MAG_LINEAR_MIP_POINT, comparisonFunc=COMPARISON_LESS_EQUAL, " \
    "addressU=TEXTURE_ADDRESS_CLAMP, addressV=TEXTURE_ADDRESS_CLAMP, addressW=TEXTURE_ADDRESS_CLAMP), " \
    "StaticSampler(s2, filter=FILTER_COMPARISON_MIN_MAG_MIP_POINT, comparisonFunc=COMPARISON_GREATER, " \
    "addressU=TEXTURE_ADDRESS_WRAP, addressV=TEXTURE_ADDRESS_WRAP, addressW=TEXTURE_ADDRESS_WRAP)"

Texture2D<float> depth : register(t0);              // 4x4
ByteAddressBuffer wide : register(t1);              // 32 个 64 位数
RWStructuredBuffer<uint> results : register(u0);    // 每个线程 12 格
RWByteAddressBuffer wide_out : register(u1);        // 每个线程写 16 字节
RWStructuredBuffer<uint64_t> pairs : register(u2);  // 每个线程一个
SamplerComparisonState point_less : register(s0);
SamplerComparisonState linear_le : register(s1);
SamplerComparisonState point_greater_wrap : register(s2);

[RootSignature(RSC)]
[numthreads(8, 1, 1)]
void cs_main(uint gi : SV_GroupIndex)
{
    uint at = gi * 12;
    float2 uv = float2((gi & 3) + 0.5, (gi >> 2) + 0.5) / 4.0; // 上面两行的纹素中心
    float ref = 0.3 + 0.05 * gi;
    results[at + 0] = asuint(depth.SampleCmpLevelZero(point_less, uv, ref));
    results[at + 1] = asuint(depth.SampleCmpLevelZero(linear_le, uv + float2(0.125, 0.125), ref)); // 四个纹素中间：四个比较的结果按权重混
    results[at + 2] = asuint(depth.SampleCmpLevelZero(linear_le, uv + float2(0.0625, 0.1875), ref)); // 权重不均
    results[at + 3] = asuint(depth.SampleCmpLevelZero(point_greater_wrap, uv + float2(0.75, 0.5), ref)); // 绕回
    results[at + 4] = asuint(depth.SampleCmpLevelZero(point_less, uv, ref, int2(1, 1))); // 带偏移
    results[at + 5] = asuint(depth.SampleCmpLevelZero(point_less, uv, 1.5));            // 比较值大于 1
    results[at + 6] = asuint(depth.SampleCmpLevelZero(point_greater_wrap, uv, -0.5));   // 比较值小于 0
    // 线性过滤的坐标小数部分都取 1/256 的整数倍：规范只要求至少 8 位小数精度，WARP 向下截到 1/256，苹果 GPU 更细，
    // 不落在格点上的坐标两边都合规范却答得不一样（v5-58 第一版 uv * 0.9 + 0.05 就是这样）
    results[at + 7] = asuint(depth.SampleCmpLevelZero(linear_le, uv + float2(0.0625, 0.03125), ref, int2(-1, 0))); // 线性加偏移
    results[at + 8] = asuint(depth.SampleCmpLevelZero(linear_le, float2(-0.2, 0.59375 + 0.0625 * gi), ref)); // 出界、夹边
    // 64 位
    uint64_t a = wide.Load<uint64_t>(gi * 8);
    uint64_t2 b = wide.Load<uint64_t2>(64 + gi * 16);
    uint64_t c = a * 3 + (b.x ^ (b.y >> 7));
    wide_out.Store<uint64_t>(gi * 16, c);
    wide_out.Store<uint64_t>(gi * 16 + 8, b.y - a);
    pairs[gi] = a + ((uint64_t)gi << 40);
    results[at + 9] = (uint)(c >> 32);
    results[at + 10] = (uint)c;
    results[at + 11] = 0x0c3a0000 + gi;
}
