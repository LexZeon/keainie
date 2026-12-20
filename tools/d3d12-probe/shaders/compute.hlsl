// SPDX-License-Identifier: MIT
// M7b 计算着色器的第一个：每个线程往缓冲里写一个数，再加一点整数运算和根常量。
// dxc -T cs_6_0 -E cs_main
#define RootSig "RootConstants(num32BitConstants=2, b0), UAV(u0)"
cbuffer Params : register(b0)
{
    uint scale;
    uint bias;
};
RWStructuredBuffer<uint> output : register(u0);
[RootSignature(RootSig)]
[numthreads(64, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID, uint3 group : SV_GroupID, uint index : SV_GroupIndex)
{
    uint value = id.x * scale + bias;
    value ^= (group.x << 16) | index;
    output[id.x] = value;
}
