// SPDX-License-Identifier: MIT
// 从描述符堆里直接取资源的计算，和它前面、后面的另一条命令列表（v5-70）：中间只有屏障、没有围栏，也得照先后。
// 用 dxc 编：-T cs_6_6 -E cs_across
struct Pick { uint from, to, add, pad; };
ConstantBuffer<Pick> pick : register(b0);

[RootSignature("RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED), RootConstants(num32BitConstants = 4, b0)")]
[numthreads(64, 1, 1)]
void cs_across(uint i : SV_DispatchThreadID)
{
    RWByteAddressBuffer from = ResourceDescriptorHeap[pick.from], to = ResourceDescriptorHeap[pick.to];
    to.Store(i * 4, from.Load(i * 4) + pick.add);
}
