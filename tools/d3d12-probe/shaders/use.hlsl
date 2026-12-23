// SPDX-License-Identifier: MIT
// 每种格式真的用一遍（v5-70）：当顶点属性、类型缓冲（读、写）、贴图（取、采样）、渲染目标。CheckFeatureSupport 答「行」的都得真的行，
// 引擎照它挑格式，答了行却做不到比答不行更糟。
// 用 dxc 编：-T cs_6_0、vs_6_0、gs_6_0、ps_6_0 -E <入口>，整数的加 -D UINTS、-D SINTS；cs_count 加 -D COUNT，cs_count64、cs_again64 是 cs_6_6 加 -D COUNT64
#define RS "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT), DescriptorTable(UAV(u0, numDescriptors = 2), SRV(t0, numDescriptors = 2)), " \
           "StaticSampler(s0, filter = FILTER_MIN_MAG_MIP_POINT, addressU = TEXTURE_ADDRESS_CLAMP, addressV = TEXTURE_ADDRESS_CLAMP)"
#ifdef UINTS
typedef uint4 T;
static const T values[4] = { uint4(1, 2, 3, 1), uint4(100, 90, 80, 2), uint4(0, 7, 127, 3), uint4(200, 70, 5, 0) };
uint4 tidy(T v) { return v; }
#elif defined(SINTS)
typedef int4 T;
static const T values[4] = { int4(1, -2, 3, -4), int4(100, -90, 80, 2), int4(0, 7, -127, 3), int4(-128, 70, 5, -30) };
uint4 tidy(T v) { return (uint4)v; }
#else
typedef float4 T;
// 这些数在每种格式里都不落在两级正中间，怎么凑整答案都一样
static const T values[4] = { float4(0.25, 0.75, 1, 0.25), float4(0, 0.25, 0.75, 1), float4(2, -0.75, -2, 0.75), float4(0.125, 0.375, 0.625, 0.875) };
uint4 tidy(T v) { return (uint4)(int4)round(v * 4096.0); } // 归一化的数变浮点，末一位各家可以不同
#endif

RWByteAddressBuffer answer : register(u0);
#ifdef COUNT
RWTexture2D<uint> count : register(u1);
[RootSignature(RS)] [numthreads(64, 1, 1)]
void cs_count(uint t : SV_DispatchThreadID)
{
    uint was;
    InterlockedAdd(count[uint2(t % 4, 0)], t + 1, was);
    InterlockedMax(count[uint2(t % 4, 1)], t * 3, was);
}
#elif defined(COUNT64)
RWTexture2D<uint64_t> count : register(u1); // 纹理上的 64 位原子：格式是 R32G32_UINT
[RootSignature(RS)] [numthreads(64, 1, 1)]
void cs_count64(uint t : SV_DispatchThreadID)
{
    InterlockedAdd(count[uint2(t % 4, 0)], (uint64_t(t + 1) << 32) | t);
    InterlockedMax(count[uint2(t % 4, 1)], (uint64_t(t * 3) << 32) | (100 - t));
}
// 循环里自己写、自己读：每回都要读到刚写的。读要是被挪到循环外面，就一直转到头（60 回，不会转不出来）。只用取大：Metal 的 64 位纹理原子只有取大、取小
[RootSignature(RS)] [numthreads(4, 1, 1)]
void cs_again64(uint t : SV_DispatchThreadID)
{
    uint turns = 0;
    [loop] for (; turns < 60; turns++) {
        if ((uint)(count[uint2(t, 0)] >> 32) >= 5 + t) break;
        InterlockedMax(count[uint2(t, 0)], (uint64_t(turns + 1) << 32) | (100 - turns));
    }
    InterlockedMax(count[uint2(t, 1)], turns);
}
#else
RWBuffer<T> stored : register(u1);
Buffer<T> loaded : register(t0);
Texture2D<T> picture : register(t1);
SamplerState nearest : register(s0);

[RootSignature(RS)] [numthreads(4, 1, 1)]
void cs_buffer(uint i : SV_DispatchThreadID) { answer.Store4(i * 16, tidy(loaded[i])); }

[RootSignature(RS)] [numthreads(4, 1, 1)]
void cs_store(uint i : SV_DispatchThreadID) { stored[i] = values[i]; }

[RootSignature(RS)] [numthreads(4, 1, 1)]
void cs_picture(uint i : SV_DispatchThreadID)
{
    answer.Store4(i * 16, tidy(picture.Load(int3(i, 0, 0))));
#if !defined(UINTS) && !defined(SINTS)
    answer.Store4(64 + i * 16, tidy(picture.SampleLevel(nearest, float2((i + 0.5) / 4, 0.5), 0)));
#endif
}

// 顶点属性：一个实例画一个像素，属性一个实例读一条
struct Seen { float4 at : SV_Position; nointerpolation uint4 value : VALUE; };
[RootSignature(RS)]
Seen vs_attribute(uint v : SV_VertexID, uint i : SV_InstanceID, T a : A)
{
    Seen o;
    float2 corner = float2(v & 1, v >> 1); // 一个像素宽的方块，四个顶点一条带
    o.at = float4((i + corner.x) / 2 - 1, 1 - corner.y * 2, 0, 1);
    o.value = tidy(a);
    return o;
}
uint4 ps_seen(Seen i) : SV_Target { return i.value; }
// 中间夹一个原样转发的几何着色器：顶点属性照样要读对
[maxvertexcount(3)]
void gs_seen(triangle Seen corner[3], inout TriangleStream<Seen> made)
{
    for (uint k = 0; k < 3; k++) made.Append(corner[k]);
}

[RootSignature(RS)]
float4 vs_whole(uint v : SV_VertexID) : SV_Position { return float4(v == 1 ? 3 : -1, v == 2 ? -3 : 1, 0, 1); }
T ps_paint(float4 at : SV_Position) : SV_Target { return values[(uint)at.x]; }
#endif
