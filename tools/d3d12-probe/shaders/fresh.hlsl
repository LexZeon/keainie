// SPDX-License-Identifier: MIT
// 刚建好、谁也没写过的贴图，从描述符堆里直接取来读（v5-83）：数有几个像素不是 0。每条线程另加 1，证明真的算过。
// 用 dxc 编：-T cs_6_6 -E cs_fresh
struct Pick { uint first, count, to, pad; };
ConstantBuffer<Pick> pick : register(b0);

[RootSignature("RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED), RootConstants(num32BitConstants = 4, b0)")]
[numthreads(64, 1, 1)]
void cs_fresh(uint x : SV_DispatchThreadID)
{
    RWByteAddressBuffer to = ResourceDescriptorHeap[pick.to];
    uint bad = 0;
    for (uint n = 0; n < pick.count; n++) {
        Texture2D<float4> one = ResourceDescriptorHeap[pick.first + n];
        for (uint y = 0; y < 64; y++) bad += any(one[uint2(x, y)] != 0);
    }
    to.InterlockedAdd(0, 1);
    to.InterlockedAdd(4, bad);
}
