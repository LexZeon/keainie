// SPDX-License-Identifier: MIT
// 整块从常量缓冲抄进局部数组、再按下标取（v5-90）。cs_plain 里的都是原样抄的，我们不建数组、直接去常量缓冲拿；
// cs_changed 里的看着像，可是抄完改过、只抄了一部分、两处来源、倒着抄、有条件地抄、抄两遍，都得老老实实建数组。
// 用 dxc 编：-T cs_6_0 -E <入口>；常量缓冲从描述符堆里取的加 -D HEAP -T cs_6_6；老字节码用 fxc 编：/T cs_5_0 /E <入口>
struct Whole {
    float4x4 m[6];  // 第 0～23 行
    float4 a[6];    // 24～29
    int4 n[6];      // 30～35
    float4 far[12]; // 36～47
    float3x1 thin[6]; // 48～53，一行只用 3 个
    uint4 pick[2];  // 54～55：3 0 5 1 4 2 5 0
};
#ifdef HEAP
#define RS "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED), UAV(u0), CBV(b0), CBV(b1)"
static ConstantBuffer<Whole> one = ResourceDescriptorHeap[0];
static ConstantBuffer<Whole> two = ResourceDescriptorHeap[1];
#else
#define RS "UAV(u0), CBV(b0), CBV(b1)"
cbuffer One : register(b0) { Whole one; };
cbuffer Two : register(b1) { Whole two; };
#endif
RWByteAddressBuffer answer : register(u0);

[RootSignature(RS)]
[numthreads(8, 1, 1)]
void cs_plain(uint3 at : SV_DispatchThreadID)
{
    const uint j = one.pick[at.x >> 2][at.x & 3], side = at.x & 3;
    float4x4 m[6];
    float4 a[6], f[6], later[6];
    int4 n[6];
    float3x1 thin[6];
    [loop] for (int i = 0; i < 6; i++) {
        m[i] = one.m[i];
        a[i] = one.a[i];
        n[i] = one.n[i];
        f[i] = one.far[i * 2 + 1];
        later[i] = one.far[i + 3];
        thin[i] = one.thin[i];
    }
    answer.Store4(at.x * 96, asuint(m[j][side]));
    answer.Store4(at.x * 96 + 16, asuint(a[j]));
    answer.Store4(at.x * 96 + 32, asuint(n[j]));
    answer.Store4(at.x * 96 + 48, asuint(f[j] + m[5 - j][2]));
    answer.Store4(at.x * 96 + 64, asuint(later[j]));
    answer.Store4(at.x * 96 + 80, asuint(float4(thin[j][side % 3][0], thin[j][0][0], thin[5 - j][1][0], thin[5 - j][2][0])));
}

[RootSignature(RS)]
[numthreads(8, 1, 1)]
void cs_changed(uint3 at : SV_DispatchThreadID)
{
    const uint j = one.pick[at.x >> 2][at.x & 3], side = at.x & 3;
    int i;
    float4x4 edited[6], partly[6];
    [loop] for (i = 0; i < 6; i++) edited[i] = one.m[i];
    edited[j][2][1] = 7777; // 老编译器不许行号也是算出来的
    [loop] for (i = 0; i < 5; i++) partly[i] = one.m[i];
    partly[5] = two.m[0];
    float4x4 crossed[6], flipped[6];
    [loop] for (i = 0; i < 6; i++) { // 每格只写一次，后两列来自另一块
        const float4x4 a = one.m[i], b = two.m[i];
        crossed[i] = float4x4(a[0].xy, b[0].zw, a[1].xy, b[1].zw, a[2].xy, b[2].zw, a[3].xy, b[3].zw);
    }
    [loop] for (i = 0; i < 6; i++) flipped[i] = transpose(one.m[i]);
    float4 mixed[6], turned[6], some[6], twice[6], grown[6], late[6];
    [loop] for (i = 0; i < 6; i++) mixed[i] = i & 1 ? one.a[i] : two.a[i];
    [loop] for (i = 0; i < 6; i++) turned[5 - i] = one.a[i];
    [loop] for (i = 0; i < 6; i++) some[i] = -1;
    [loop] for (i = 0; i < 6; i++) if (one.pick[0][i & 3] & 1) some[i] = one.a[i];
    [loop] for (i = 0; i < 6; i++) twice[i] = one.a[i];
    if (j > 2) { [loop] for (i = 0; i < 6; i++) twice[i] = two.a[i]; }
    [loop] for (i = 0; i < 6; i++) grown[i] = one.a[i];
    [loop] for (i = 0; i < (int)j; i++) grown[i] += 1;
    [loop] for (uint t = 0; t <= side; t++) { [loop] for (i = 0; i < 6; i++) late[i] = one.a[(i + t) % 6]; }
    answer.Store4(at.x * 160, asuint(edited[j][side]));
    answer.Store4(at.x * 160 + 16, asuint(partly[j][side]));
    answer.Store4(at.x * 160 + 32, asuint(mixed[j]));
    answer.Store4(at.x * 160 + 48, asuint(turned[j]));
    answer.Store4(at.x * 160 + 64, asuint(some[j]));
    answer.Store4(at.x * 160 + 80, asuint(twice[j]));
    answer.Store4(at.x * 160 + 96, asuint(grown[j ? j - 1 : 0]));
    answer.Store4(at.x * 160 + 112, asuint(late[j]));
    answer.Store4(at.x * 160 + 128, asuint(crossed[j][side]));
    answer.Store4(at.x * 160 + 144, asuint(flipped[j][side]));
}
