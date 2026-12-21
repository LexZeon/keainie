// SPDX-License-Identifier: MIT
// 着色器模型 6.6 的无绑定资源：ResourceDescriptorHeap[i]、SamplerDescriptorHeap[i]，各种资源类型都从堆里按下标取。
// 用 dxc 编：dxc -T cs_6_6 -E cs_main
#define RSH "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED | SAMPLER_HEAP_DIRECTLY_INDEXED), RootConstants(num32BitConstants=4, b0)"

struct Pick { uint base; uint sampler_base; uint pad0; uint pad1; };
ConstantBuffer<Pick> pick : register(b0);
struct Pair { uint a; float b; };
struct Params { float4 scale; uint4 flags; };

[RootSignature(RSH)]
[numthreads(8, 1, 1)]
void cs_main(uint gi : SV_GroupIndex)
{
    uint b = pick.base;
    // 堆里的摆法（探针照这个建描述符）：
    // 0 结果 RWStructuredBuffer<uint>；1 Texture2D<float4>；2 Texture2D<uint>；3 RWTexture2D<float4>；4 Texture2DArray<float4>；
    // 5 Texture3D<float4>；6 TextureCube<float4>；7 Buffer<float4>；8 RWBuffer<uint>；9 ByteAddressBuffer；10 RWByteAddressBuffer；
    // 11 StructuredBuffer<Pair>；12 ConstantBuffer<Params>；13 RWTexture2D<uint>（8x2）；14 又一张 Texture2D<float4>；
    // 15～17 空描述符（建视图时资源给 NULL）：Texture2D<float4>、StructuredBuffer<Pair>、Buffer<float4>，文档说读到 0
    // 采样器堆：0 点采样、夹边；1 线性、夹边
    RWStructuredBuffer<uint> results = ResourceDescriptorHeap[b];
    Texture2D<float4> colour = ResourceDescriptorHeap[b + 1];
    Texture2D<uint> integers = ResourceDescriptorHeap[b + 2];
    RWTexture2D<float4> canvas = ResourceDescriptorHeap[b + 3];
    Texture2DArray<float4> layers = ResourceDescriptorHeap[b + 4];
    Texture3D<float4> volume = ResourceDescriptorHeap[b + 5];
    TextureCube<float4> cube = ResourceDescriptorHeap[b + 6];
    Buffer<float4> typed = ResourceDescriptorHeap[b + 7];
    RWBuffer<uint> rwtyped = ResourceDescriptorHeap[b + 8];
    ByteAddressBuffer raw = ResourceDescriptorHeap[b + 9];
    RWByteAddressBuffer rwraw = ResourceDescriptorHeap[b + 10];
    StructuredBuffer<Pair> pairs = ResourceDescriptorHeap[b + 11];
    ConstantBuffer<Params> params = ResourceDescriptorHeap[b + 12];
    RWTexture2D<uint> marks = ResourceDescriptorHeap[b + 13];
    SamplerState point_clamp = SamplerDescriptorHeap[pick.sampler_base];

    uint at = gi * 20;
    float4 c = colour.Load(int3(gi & 3, gi >> 2, 0));
    results[at + 0] = asuint(c.x + c.y * 2 + c.z * 4 + c.w * 8);
    results[at + 1] = integers.Load(int3(gi & 3, gi >> 2, 0));
    float4 s = colour.SampleLevel(point_clamp, float2((gi & 3) * 0.25 + 0.125, 0.375), 0);
    results[at + 2] = asuint(s.x + s.w * 16);
    results[at + 3] = asuint(layers.SampleLevel(point_clamp, float3(0.5, 0.5, gi & 1), 0).y);
    results[at + 4] = asuint(volume.SampleLevel(point_clamp, float3(0.5, 0.5, (gi & 1) * 0.5 + 0.25), 0).z);
    results[at + 5] = asuint(cube.SampleLevel(point_clamp, float3(1, 0, 0), 0).x);
    results[at + 6] = asuint(typed[gi].x + typed[gi].w);
    uint old;
    InterlockedAdd(rwtyped[gi & 1], gi + 1, old);
    results[at + 7] = raw.Load(gi * 4) + raw.Load2(8).y;
    rwraw.Store(gi * 4, gi * 3 + 1);
    results[at + 8] = pairs[gi & 3].a + asuint(pairs[gi & 3].b);
    results[at + 9] = asuint(params.scale.y) ^ params.flags.z;
    canvas[uint2(gi & 3, gi >> 2)] = c * 0.5;
    InterlockedOr(marks[uint2(gi & 1, 0)], 1u << gi);
    uint w, h, n;
    colour.GetDimensions(0, w, h, n);
    uint count, stride;
    pairs.GetDimensions(count, stride);
    raw.GetDimensions(n);
    results[at + 10] = w | (h << 4) | (count << 8) | (stride << 16) | (n << 24);
    SamplerState chosen = SamplerDescriptorHeap[pick.sampler_base + (gi & 1)];
    results[at + 11] = asuint(colour.SampleLevel(chosen, float2(0.375, 0.375), 0).y);
    // 下标是变量：同一句按线程挑不同的格（不一致下标）
    Texture2D<float4> either = ResourceDescriptorHeap[NonUniformResourceIndex(b + 1 + (gi & 1) * 13)];
    results[at + 12] = asuint(either.Load(int3(1, 1, 0)).x);
    // 比较交换答原来的值：先成（原值 0），再拿不对的比较值做一次（不成，原值是刚换进去的）
    uint o1, o2;
    rwraw.InterlockedCompareExchange(32 + gi * 4, 0, gi + 7, o1);
    rwraw.InterlockedCompareExchange(32 + gi * 4, 99, 5, o2);
    results[at + 13] = o1 | (o2 << 8);
    InterlockedCompareExchange(marks[uint2(gi, 1)], 0, gi + 3, o1);
    InterlockedCompareExchange(marks[uint2(gi, 1)], 1, 9, o2);
    results[at + 14] = o1 | (o2 << 8);
    // 全组同一个地址的纹理原子：原值各不相同（次序不定，探针只看拿到了哪几个）
    InterlockedAdd(marks[uint2(2, 0)], 1, o1);
    results[at + 15] = o1;
    Texture2D<float4> blank = ResourceDescriptorHeap[b + 15];
    StructuredBuffer<Pair> no_pairs = ResourceDescriptorHeap[b + 16];
    Buffer<float4> no_typed = ResourceDescriptorHeap[b + 17];
    float4 z = blank.Load(int3(0, 0, 0)) + blank.SampleLevel(point_clamp, float2(0.5, 0.5), 0);
    results[at + 16] = asuint(z.x + z.y + z.z + z.w);
    results[at + 17] = no_pairs[gi].a + asuint(no_pairs[gi].b);
    results[at + 18] = asuint(no_typed[gi].x + no_typed[gi].w);
    results[at + 19] = 0x600d0000u + gi;
}
