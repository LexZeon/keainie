// SPDX-License-Identifier: MIT
// 资源数组（v5-76）：描述符表里一大排同一种资源，着色器按下标挑（Texture2D pics[]）。常数下标、整组一样的变量下标、一条道一个样的下标都有；
// 有的从 t2、u4 这种不是 0 的号起，有的不限个数。用 dxc 编：-T cs_6_0（CreateHandle）、cs_6_6（CreateHandleFromBinding）、ps_6_0、vs_6_0 -E <入口>
#define RSA "RootConstants(num32BitConstants = 4, b0), UAV(u0), " \
            "DescriptorTable(CBV(b1, space = 1, numDescriptors = 3), SRV(t2, space = 2, numDescriptors = 4), SRV(t8, space = 2, numDescriptors = 2), SRV(t12, space = 2, numDescriptors = 2), " \
            "UAV(u1, space = 1, numDescriptors = 3), UAV(u4, space = 1, numDescriptors = 2), SRV(t0, space = 1, numDescriptors = unbounded, offset = 20)), " \
            "DescriptorTable(Sampler(s0, space = 1, numDescriptors = 2))"
struct Pick { uint4 which; };
struct Where { uint base; uint taste; uint one; uint pad; };
ConstantBuffer<Where> at : register(b0);
RWByteAddressBuffer answer : register(u0);
ConstantBuffer<Pick> picks[3] : register(b1, space1);
StructuredBuffer<uint2> lists[4] : register(t2, space2);
ByteAddressBuffer raws[2] : register(t8, space2);
Buffer<uint> typed[2] : register(t12, space2);
RWTexture2D<uint> outs[3] : register(u1, space1);
RWStructuredBuffer<uint> writes[2] : register(u4, space1);
Texture2D<float4> pics[] : register(t0, space1);
SamplerState tastes[2] : register(s0, space1);

[RootSignature(RSA)] [numthreads(8, 1, 1)]
void cs_arrays(uint i : SV_GroupIndex)
{
    uint row = i * 48;
    // 一条道一个样
    answer.Store(row + 0, (uint)round(pics[NonUniformResourceIndex(at.base + i % 4)].SampleLevel(tastes[NonUniformResourceIndex(i & 1)], float2(0.5, 0.25), 0).x * 255));
    answer.Store(row + 4, lists[NonUniformResourceIndex(i % 4)][1].y);
    answer.Store(row + 8, raws[NonUniformResourceIndex(i & 1)].Load(4 * i));
    answer.Store(row + 12, typed[NonUniformResourceIndex(i & 1)][i]);
    answer.Store(row + 16, picks[NonUniformResourceIndex(i % 3)].which.z);
    // 常数下标；整组一样的变量下标
    answer.Store(row + 20, (uint)round(pics[2].Load(int3(i & 1, 0, 0)).x * 255));
    answer.Store(row + 24, lists[3][0].x + picks[2].which.x + raws[1].Load(0));
    answer.Store(row + 28, (uint)round(pics[at.base + at.one].Load(int3(i & 1, 1, 0)).x * 255));
    outs[NonUniformResourceIndex(i % 3)][uint2(i, 0)] = 100 + i;
    outs[1][uint2(i, 1)] = 200 + i;
    writes[NonUniformResourceIndex(i & 1)][i] = 300 + i;
    uint old;
    InterlockedAdd(writes[at.one][8], i + 1, old);
    uint w, h, n, stride;
    uint mips, all;
    // 问大小只用整组一样的下标：一条道一个样的，WARP 整组都答第一条道的那一个，定不了对错
    pics[at.base + at.one].GetDimensions(0, w, h, mips);
    lists[at.base + at.one].GetDimensions(n, stride);
    raws[at.one].GetDimensions(all);
    answer.Store(row + 32, w | h << 8 | n << 16 | stride << 24);
    answer.Store(row + 36, all | mips << 16);
    answer.Store2(row + 40, uint2(old < 36, 0x600d0000 + i));
}

[RootSignature(RSA)]
float4 vs_arrays(uint v : SV_VertexID, uint i : SV_InstanceID, out nointerpolation uint which : WHICH) : SV_Position
{
    // 顶点着色器里也从数组取：第几个实例画在第几列（列号放在 lists 里），用哪张图也从里面取
    uint2 place = lists[NonUniformResourceIndex(i)][0];
    which = place.y;
    float x = (place.x + (v == 1 ? 2 : 0)) / 4.0 - 1;
    return float4(x, v == 2 ? -3 : 1, 0, 1);
}
float4 ps_arrays(float4 p : SV_Position, nointerpolation uint which : WHICH) : SV_Target
{
    return pics[NonUniformResourceIndex(which)].Sample(tastes[0], float2(0.25, 0.25));
}
