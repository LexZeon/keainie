// SPDX-License-Identifier: MIT
// 类型缓冲的界（v5-88）：视图从第 5 个元素起、看 4 个，缓冲比视图大得多。读、写、做原子都故意过界，有的加上起点刚好绕回缓冲开头。
// 用 dxc 编：-T cs_6_0 -E <入口>；从描述符堆里取的加 -D HEAP -T cs_6_6；老字节码用 fxc 编：/T cs_5_0 /E <入口>
#ifdef HEAP
#define RS "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED), DescriptorTable(UAV(u0, numDescriptors = 2), SRV(t0, numDescriptors = 3))"
static RWByteAddressBuffer answer = ResourceDescriptorHeap[0];
static RWBuffer<uint> work = ResourceDescriptorHeap[1];
static Buffer<uint> words = ResourceDescriptorHeap[2];
static Buffer<float4> colors = ResourceDescriptorHeap[3];
static Buffer<float4> pairs = ResourceDescriptorHeap[4];
#else
#define RS "DescriptorTable(UAV(u0, numDescriptors = 2), SRV(t0, numDescriptors = 3))"
RWByteAddressBuffer answer : register(u0);
RWBuffer<uint> work : register(u1);
Buffer<uint> words : register(t0);
Buffer<float4> colors : register(t1);
Buffer<float4> pairs : register(t2);
#endif
static const uint which[8] = { 0, 3, 4, 5, 0xfffffffb, 0xffffffff, 0x0fffffff, 0x80000000 };

[RootSignature(RS)]
[numthreads(8, 1, 1)]
void cs_look(uint3 at : SV_DispatchThreadID)
{
    const uint i = which[at.x];
    answer.Store(at.x * 48, words[i]);
    answer.Store4(at.x * 48 + 4, (uint4)round(colors[i] * 255));
    answer.Store4(at.x * 48 + 20, (uint4)round(pairs[i] * 4));
    uint n = 0;
    if (at.x == 0) words.GetDimensions(n);
    if (at.x == 1) colors.GetDimensions(n);
    if (at.x == 2) pairs.GetDimensions(n);
    if (at.x == 3) work.GetDimensions(n);
    answer.Store(at.x * 48 + 36, n);
}

[RootSignature(RS)]
[numthreads(8, 1, 1)]
void cs_put(uint3 at : SV_DispatchThreadID) { work[which[at.x]] = 0x50 + at.x; }

[RootSignature(RS)]
[numthreads(8, 1, 1)]
void cs_add(uint3 at : SV_DispatchThreadID)
{
    uint old;
    InterlockedAdd(work[which[at.x]], 0x10000, old);
    answer.Store(at.x * 48, old);
}
