// SPDX-License-Identifier: MIT
// 十张可读写纹理（v5-67）：Metal 一个函数直接绑的可读写纹理最多 8 张，D3D12 没有这个限制（影之刃零里一个计算着色器用了 13 张，每张做原子「或」）。
// 一半做原子「或」、一半读了再写，每张 4x1、R32_UINT；一组 4 个线程，一个线程管一列。
// dxc -T cs_6_0 -E cs_main
#define RootSig "DescriptorTable(UAV(u0, numDescriptors=10))"
RWTexture2D<uint> t0 : register(u0);
RWTexture2D<uint> t1 : register(u1);
RWTexture2D<uint> t2 : register(u2);
RWTexture2D<uint> t3 : register(u3);
RWTexture2D<uint> t4 : register(u4);
RWTexture2D<uint> t5 : register(u5);
RWTexture2D<uint> t6 : register(u6);
RWTexture2D<uint> t7 : register(u7);
RWTexture2D<uint> t8 : register(u8);
RWTexture2D<uint> t9 : register(u9);
[RootSignature(RootSig)]
[numthreads(4, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID)
{
    uint2 p = uint2(id.x, 0);
    uint old;
    InterlockedOr(t0[p], 0x10000u << id.x, old);
    InterlockedOr(t2[p], 0x20000u << id.x, old);
    InterlockedOr(t4[p], 0x40000u << id.x, old);
    InterlockedOr(t6[p], 0x80000u << id.x, old);
    InterlockedOr(t8[p], 0x100000u << id.x, old);
    t1[p] = t1[p] * 3 + id.x;
    t3[p] = t3[p] * 5 + id.x;
    t5[p] = t5[p] * 7 + id.x;
    t7[p] = t7[p] * 11 + id.x;
    t9[p] = t9[p] * 13 + id.x;
}
