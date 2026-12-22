// SPDX-License-Identifier: MIT
// 比较交换碰到外面（v5-70）：一半的格子在纹理、缓冲外面，比较值是 0。真 Windows 上越界的原子操作不写、马上做完；
// Metal 的弱比较交换在外面一直答「没换成、原值 0」，照「失败了就再来」翻就永远出不来。
// 用 dxc 编：-T cs_6_0 -E cs_cas
RWTexture2D<uint> picture : register(u0); // 4×4
RWBuffer<uint> numbers : register(u1);    // 8 个
RWByteAddressBuffer said : register(u2);

[RootSignature("DescriptorTable(UAV(u0, numDescriptors = 2)), UAV(u2)")]
[numthreads(1, 1, 1)]
void cs_cas()
{
    for (uint round = 0; round < 2; round++)
        for (uint i = 0; i < 4; i++) {
            uint old;
            InterlockedCompareExchange(picture[uint2(i * 3, i)], 0, 7 + round, old); // 0、3 在里面，6、9 在外面
            said.Store(round * 32 + i * 4, old);
            InterlockedCompareExchange(numbers[i * 5], 0, 7 + round, old); // 0、5 在里面，10、15 在外面
            said.Store(round * 32 + 16 + i * 4, old);
        }
    said.Store(64, 1);
}
