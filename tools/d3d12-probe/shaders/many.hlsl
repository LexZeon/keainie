// SPDX-License-Identifier: MIT
// 多重采样真的用一遍（v5-75）：每个采样点写不同的数，再一个采样点一个采样点地读；深度、模板也这样读；位置带 sample、centroid 修饰的；
// 像素着色器自己写覆盖掩码。用 dxc 编：-T cs_6_0、vs_6_0、ps_6_0 -E <入口>，整数的加 -D UINTS、-D SINTS
#define RS "DescriptorTable(SRV(t0, numDescriptors = 2)), UAV(u0), UAV(u1)"
#ifdef UINTS
typedef uint4 T;
static const T each[4] = { uint4(1, 10, 3, 1), uint4(2, 9, 7, 2), uint4(3, 8, 5, 3), uint4(4, 7, 9, 0) };
uint4 tidy(T v) { return v; }
#elif defined(SINTS)
typedef int4 T;
static const T each[4] = { int4(1, -10, 3, 1), int4(-2, 9, -7, 2), int4(3, -8, 5, -3), int4(-4, 7, 9, 0) };
uint4 tidy(T v) { return (uint4)v; }
#else
typedef float4 T;
// 平均是四分之三、四分之一这些：乘哪种位数都不落在两级正中间，怎么凑整答案都一样
static const T each[4] = { float4(1, 0, 1, 1), float4(1, 1, 0, 1), float4(1, 0, 1, 0), float4(0, 0, 1, 1) };
uint4 tidy(T v) { return (uint4)(int4)round(v * 4096.0); }
#endif
Texture2DMS<T> many : register(t0);
RWByteAddressBuffer answer : register(u0);
[RootSignature(RS)] [numthreads(4, 1, 1)]
void cs_many(uint s : SV_DispatchThreadID) { answer.Store4(s * 16, tidy(many.Load(int2(1, 1), s))); }
T ps_many(float4 at : SV_Position, uint s : SV_SampleIndex) : SV_Target { return each[s]; }

#if !defined(UINTS) && !defined(SINTS)
Texture2DMS<uint2> stencils : register(t1);
[RootSignature(RS)] [numthreads(4, 1, 1)]
void cs_deep(uint s : SV_DispatchThreadID) { answer.Store4(s * 16, uint4((uint)round(many.Load(int2(1, 1), s).x * 4096), stencils.Load(int2(1, 1), s).g, 0, 0)); }
RWByteAddressBuffer mark : register(u1);
[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_mark() { mark.Store(0, 77); }

[RootSignature(RS)]
float4 vs_whole(uint v : SV_VertexID) : SV_Position { return float4(v == 1 ? 3 : -1, v == 2 ? -3 : 1, 0, 1); }
[RootSignature(RS)]
float4 vs_tilt(uint v : SV_VertexID) : SV_Position { return float4(v == 1 ? 3 : -1, v == 2 ? -3 : 1, v == 1 ? 1 : v == 2 ? 0 : 0.5, 1); } // 深度往右、往下斜着变
float4 ps_place(noperspective sample float4 p : SV_Position) : SV_Target { return float4(frac(p.xy), p.z, p.w); }
float4 ps_place_plain(float4 p : SV_Position, uint s : SV_SampleIndex) : SV_Target { return float4(frac(p.xy), p.z, s); }
float4 ps_place_middle(noperspective centroid float4 p : SV_Position) : SV_Target { return float4(frac(p.xy), p.z, p.w); }
// 自己写覆盖掩码，中间有一处提前走的
struct Cover { float4 color : SV_Target; uint mask : SV_Coverage; };
Cover ps_cover(float4 at : SV_Position)
{
    Cover c;
    c.color = float4(1, 1, 0, 1);
    c.mask = 0x6;
    if (at.x < 4) return c;
    c.color = float4(1, 0, 1, 1);
    c.mask = 0x9;
    return c;
}
#endif
