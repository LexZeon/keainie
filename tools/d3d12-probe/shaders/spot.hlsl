// SPDX-License-Identifier: MIT
// 几处我们自己假设过、没问过真 Windows 的（v5-68）：
//   叠着放在同一段堆里的缓冲，按 GPU 地址读到谁的（顶点缓冲、索引缓冲、根常量缓冲、根只读缓冲）
//   像素着色器里 SV_Position 的 z、w（w 是裁剪空间的 w，不是 1/w）
//   顶点位置里有 NaN、无穷时三角形画不画
//   重复设同一个根签名，根参数还在不在
//   计算着色器 cs_math：NaN、无穷经过运算以后的判断和夹取、无符号整数除以 0、转半精度
// 三角形盖住整个视口，摆哪个角看顶点号除以 3 的余数。
// 用 dxc 编：-T vs_6_0 -E vs_main、vs_behind；-T ps_6_0 -E ps_main；-T cs_6_0 -E cs_math、cs_cast
#define RS "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT), RootConstants(num32BitConstants=8, b0), CBV(b1), SRV(t0), UAV(u0)"

cbuffer K : register(b0)
{
    float4 w;     // 三个角的 w
    uint poison;  // 0 不动；1 第 1 个角的 xy 是写死的 NaN；2 乘 0/0；3 w 是 NaN；4 加 1/0；5 三个角都乘 0/0
    float zero;   // 总是 0，编译器不知道
    uint2 unused;
};
cbuffer C : register(b1) { uint4 c; };
ByteAddressBuffer source : register(t0);
RWByteAddressBuffer result : register(u0); // [0] 属性 [4] 根常量缓冲 [8] 根只读缓冲 [12] 顶点号 [16] 像素数；32 起每个像素 z、w

struct V {
    float4 pos : SV_Position;
    nointerpolation uint4 seen : SEEN;
};

[RootSignature(RS)]
V vs_main(uint tag : TAG, uint id : SV_VertexID)
{
    V v;
    uint k = id % 3;
    float2 uv = float2((k << 1) & 2, k & 2);
    float4 p = float4(uv * float2(2, -2) + float2(-1, 1), 0.5, 1) * w[k];
    if (poison == 1 && k == 1) p.xy = asfloat(0xffffffff);
    if (poison == 2 && k == 1) p.xy *= zero / zero;
    if (poison == 3 && k == 1) p.w = asfloat(0xffffffff);
    if (poison == 4 && k == 1) p.xy += 1 / zero;
    if (poison == 5) p.xy *= zero / zero;
    v.pos = p;
    v.seen = uint4(tag, c.x, source.Load(0), id);
    return v;
}

// 第 0 个角在画面正中，另外两个往右、往下伸出去；哪个角的 w 是负的，画出来的就是从摄像机背后绕过来的那一块。裁剪距离总是 1（不裁）
struct B {
    float4 pos : SV_Position;
    nointerpolation uint4 seen : SEEN;
    float clip : SV_ClipDistance0;
};
[RootSignature(RS)]
B vs_behind(uint tag : TAG, uint id : SV_VertexID)
{
    B v;
    uint k = id % 3;
    v.pos = float4(k == 1 ? 2 : 0, k == 2 ? -2 : 0, 0.5, 1) * w[k];
    v.seen = uint4(tag, c.x, source.Load(0), id);
    v.clip = 1;
    return v;
}

[RootSignature(RS)]
void ps_main(V v)
{
    uint before;
    result.InterlockedMax(0, v.seen.x, before);
    result.InterlockedMax(4, v.seen.y, before);
    result.InterlockedMax(8, v.seen.z, before);
    result.InterlockedMax(12, v.seen.w, before);
    result.InterlockedAdd(16, 1, before);
    uint2 at = uint2(v.pos.xy);
    result.Store2(32 + (at.y * 4 + at.x) * 8, asuint(v.pos.zw));
}

[RootSignature(RS)]
[numthreads(8, 1, 1)]
void cs_math(uint i : SV_DispatchThreadID)
{
    float2 ab = asfloat(source.Load2(i * 8));
    uint2 n = source.Load2(i * 8);
    float q = ab.x / ab.y;
    uint bits = 0;
    if (isnan(q)) bits |= 1;
    if (isinf(q)) bits |= 2;
    if (q <= 0) bits |= 4;
    if (!(q <= 0)) bits |= 8;
    if (q != ab.x) bits |= 16;
    if (isfinite(q)) bits |= 32;
    result.Store4(i * 32, uint4(bits, asuint(saturate(q)), asuint(max(q, 0.25)), asuint(min(q, 0.25))));
    result.Store4(i * 32 + 16, uint4(n.x / n.y, n.x % n.y, f32tof16(ab.x), asuint(q)));
}

// 比出来的真、假当整数和浮点数用（编出来是 sext i1、sitofp i1、zext i1、trunc 到 i1），每线程八个数
[RootSignature(RS)]
[numthreads(8, 1, 1)]
void cs_cast(uint i : SV_DispatchThreadID)
{
    uint2 n = source.Load2(i * 8);
    bool less = (int)n.x < (int)n.y;
    uint flipped = less ? ~n.x : n.x;                  // 负数按反码存的写法
    int64_t wide = less ? (int64_t)-1 : (int64_t)0;
    wide += (int64_t)n.x;
    uint odd = 0;
    [branch] if ((bool)(n.x & 1) != less) odd = 7;
    result.Store4(i * 32, uint4(flipped, (uint)(-(int)less) >> 4, asuint((float)(-(int)less)), asuint(less ? -1.0 : 0.0)));
    result.Store4(i * 32 + 16, uint4((uint)wide, (uint)(wide >> 32), odd, (uint)((int)(n.x << 31) >> 31) + (uint)less));
}
