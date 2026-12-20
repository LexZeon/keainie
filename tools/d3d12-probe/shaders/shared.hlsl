// SPDX-License-Identifier: MIT
// M7b 着色器翻译第三批（v5-39）：组内共享内存（一维、二维数组，常量下标和变量下标）、组内同步（Barrier）、
// 每个线程自己的数组（变量下标，dxc 出 alloca）、静态常量表（变量下标）、按无符号取大（UMax）、三维点积、带小数的向下取整。
// 两组各 64 个线程；浮点只用整数和 0.5，结果精确。
// dxc -T cs_6_0 -E cs_main
#define RootSig "RootConstants(num32BitConstants=1, b0), UAV(u0)"
cbuffer Params : register(b0)
{
    uint salt;
};
RWStructuredBuffer<uint4> output : register(u0);
static const uint table[8] = { 3, 1, 4, 1, 5, 9, 2, 6 };
groupshared uint sum[64];
groupshared float grid[2][32];
[RootSignature(RootSig)]
[numthreads(64, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID, uint li : SV_GroupIndex)
{
    uint x = id.x;
    sum[li] = x * x + salt;
    grid[li & 1][li >> 1] = (float)(li * 3);
    GroupMemoryBarrierWithGroupSync();
    for (uint stride = 32; stride > 0; stride >>= 1) {
        if (li < stride)
            sum[li] += sum[li + stride];
        GroupMemoryBarrierWithGroupSync();
    }
    uint local[6];
    for (uint k = 0; k < 6; k++)
        local[k] = table[(x + k) & 7] * (k + 1);
    uint pick = local[(x * 7 + salt) % 6];
    float d3 = dot(float3(x, 1, 2), float3(0.5, x & 3, 4)) + floor((float)x * 0.25f - 0.5f) * 1024.0f;
    uint um = max(x * 0x10000001u, salt * 0x80000000u);
    float neighbour = grid[(li + 1) & 1][((li + 1) & 63) >> 1];
    output[x] = uint4(sum[0] ^ sum[1], pick ^ (um >> 4), asuint(d3), asuint(neighbour) ^ table[li & 7]);
}
