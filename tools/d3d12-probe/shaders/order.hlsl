// SPDX-License-Identifier: MIT
// 前后两次计算的先后（v5-69）。每次都先转很多圈再写，下一次读的正是它写的：没等到就从旧数接着算，最后的数一定对不上。
// 全是整数回绕运算，答案只有一个。
//   cs_step 同一块缓冲读了再写；cs_copy 从只读的一块写到另一块；cs_typed 同 cs_step，按类型缓冲看；cs_texel 同 cs_step，写纹理
//   cs_args 慢慢算出间接参数（和几条）；cs_mark 每组给自己这一轮的格子加一；cs_tally 每个线程写自己的号；cs_free 各写各的一段，再对同一个数加一
// 用 dxc 编：-T cs_6_0 -E 各入口
#define RS "RootConstants(num32BitConstants=4, b0), UAV(u0), UAV(u1), SRV(t0), DescriptorTable(UAV(u2, numDescriptors = 2))"

cbuffer K : register(b0) { uint turns, at, salt, unused; };
RWByteAddressBuffer data : register(u0);
RWByteAddressBuffer other : register(u1);
ByteAddressBuffer source : register(t0);
RWBuffer<uint> typed : register(u2);
RWTexture2D<uint> image : register(u3);

uint spin(uint x)
{
    [loop] for (uint i = 0; i < turns; i++) x = x * 1664525 + 1013904223 + salt;
    return x ^ (x >> 15);
}

[RootSignature(RS)] [numthreads(64, 1, 1)]
void cs_step(uint t : SV_DispatchThreadID) { data.Store(at + t * 4, spin(data.Load(at + t * 4))); }

[RootSignature(RS)] [numthreads(64, 1, 1)]
void cs_copy(uint t : SV_DispatchThreadID) { other.Store(at + t * 4, spin(source.Load(at + t * 4))); }

[RootSignature(RS)] [numthreads(64, 1, 1)]
void cs_typed(uint t : SV_DispatchThreadID) { typed[at / 4 + t] = spin(typed[at / 4 + t]); }

[RootSignature(RS)] [numthreads(8, 8, 1)]
void cs_texel(uint2 t : SV_DispatchThreadID) { image[t] = spin(image[t]); }

// 两条间接算的参数在 0 和 12，条数在 24
[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_args()
{
    uint x = spin(data.Load(0));
    other.Store3(0, uint3(1 + (x & 3), 1, 1));
    other.Store3(12, uint3(1 + ((x >> 2) & 3), 1, 1));
    other.Store(24, 1 + ((x >> 4) & 1));
    data.Store(0, x);
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_mark(uint g : SV_GroupID)
{
    uint was;
    data.InterlockedAdd(at + g * 4, 1, was);
}

// 只用线程号，也不用原子加（翻成 Metal 会带上 simd 内的序号）：Metal 只对这样的着色器不等前一个编码器算好间接参数（v5-70）
[RootSignature(RS)] [numthreads(8, 1, 1)]
void cs_tally(uint t : SV_DispatchThreadID) { data.Store(at + t * 4, t + 1); }

[RootSignature(RS)] [numthreads(64, 1, 1)]
void cs_free(uint t : SV_DispatchThreadID)
{
    uint was;
    data.Store(at + t * 4, spin(at + t));
    data.InterlockedAdd(0, 1, was);
}
