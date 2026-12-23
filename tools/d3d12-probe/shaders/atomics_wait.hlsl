// SPDX-License-Identifier: MIT
// 原子操作前后的先后（v5-88）：前面的拷贝、后面的拷贝和画，隔着资源屏障，都得等得到。先空转 rounds 圈再动手，没等就一定露馅。
// 用 dxc 编：-T cs_6_0 -E cs_add，-T vs_6_0 -E vs，-T ps_6_0 -E ps_look、ps_add
#define RS "RootConstants(num32BitConstants = 1, b0), DescriptorTable(UAV(u0, numDescriptors = 2), SRV(t0))"
RWTexture2D<uint> flat : register(u0);
RWBuffer<uint> row : register(u1);
Texture2D<uint> seen : register(t0);
cbuffer Turns : register(b0) { uint rounds; };

uint late(uint x) // 总是答 5，可是编译器看不出来
{
    [loop] for (uint i = 0; i < rounds; i++) x = x * 1664525u + 1013904223u;
    return x == 12345u && rounds == 1 ? 6 : 5;
}

[RootSignature(RS)]
[numthreads(8, 8, 1)]
void cs_add(uint3 at : SV_DispatchThreadID)
{
    const uint n = late(at.x);
    InterlockedAdd(flat[at.xy], n);
    InterlockedAdd(row[at.y * 1024 + at.x], n);
}

[RootSignature(RS)]
float4 vs(uint v : SV_VertexID) : SV_Position { return float4(v == 1 ? 3 : -1, v == 2 ? 3 : -1, 0, 1); }
[RootSignature(RS)]
uint ps_look(float4 at : SV_Position) : SV_Target { return seen.Load(int3(at.xy, 0)); }
[RootSignature(RS)]
uint ps_add(float4 at : SV_Position) : SV_Target
{
    InterlockedAdd(flat[uint2(at.xy)], late((uint)at.x));
    return 1;
}
