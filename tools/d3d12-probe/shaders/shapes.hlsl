// SPDX-License-Identifier: MIT
// 视图是一种形状、着色器里声明的是另一种（只看一层的数组视图给 Texture2D 用，Godot 4.8 给天空的模糊层就是这么建的）。探针 view_shapes。
// 用 dxc 编：-T cs_6_0 -E main -D KIND=0（1 是数组、2 是立方体、3 是立方体数组）；从堆里按下标取的再加 -D HEAP，用 cs_6_6
#define RSH "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED), RootConstants(num32BitConstants=4, b0), DescriptorTable(SRV(t0)), DescriptorTable(UAV(u0)), UAV(u1), " \
            "StaticSampler(s0, filter=FILTER_MIN_MAG_MIP_POINT)"
cbuffer Where : register(b0) { uint at; uint srv; uint uav; float put; };
RWByteAddressBuffer said : register(u1);
SamplerState plain : register(s0);
#if KIND == 0
#define SEEN Texture2D<float4>
#define DRAWN RWTexture2D<float4>
#elif KIND == 1
#define SEEN Texture2DArray<float4>
#define DRAWN RWTexture2DArray<float4>
#elif KIND == 2
#define SEEN TextureCube<float4>
#else
#define SEEN TextureCubeArray<float4>
#endif
#ifndef HEAP
SEEN seen_here : register(t0);
#if KIND < 2
DRAWN drawn_here : register(u0);
#endif
#endif
[RootSignature(RSH)]
[numthreads(1, 1, 1)]
void main()
{
#ifdef HEAP
    SEEN seen = ResourceDescriptorHeap[srv];
#define FROM seen
#if KIND < 2
    DRAWN drawn = ResourceDescriptorHeap[uav];
#define TO drawn
#endif
#else
#define FROM seen_here
#define TO drawn_here
#endif
    float4 first;
    float3 more;
    uint4 size = 0, room = 0;
#if KIND == 0
    first = FROM.Load(int3(1, 1, 0));
    more = float3(FROM.Load(int3(1, 1, 1)).x, FROM.SampleLevel(plain, float2(0.5, 0.5), 1).x, FROM.SampleLevel(plain, float2(0.5, 0.5), 0).x);
    FROM.GetDimensions(0, size.x, size.y, size.w);
    TO.GetDimensions(room.x, room.y);
    TO[uint2(1, 1)] = put;
#elif KIND == 1
    first = FROM.Load(int4(1, 1, 0, 0));
    more = float3(FROM.Load(int4(1, 1, 1, 0)).x, FROM.Load(int4(1, 1, 2, 0)).x, FROM.SampleLevel(plain, float3(0.5, 0.5, 0), 1).x);
    FROM.GetDimensions(0, size.x, size.y, size.z, size.w);
    TO.GetDimensions(room.x, room.y, room.z);
    TO[uint3(1, 1, 0)] = put;
    TO[uint3(1, 1, 1)] = put + 1;
#elif KIND == 2
    first = FROM.SampleLevel(plain, float3(1, 0, 0), 0);
    more = float3(FROM.SampleLevel(plain, float3(-1, 0, 0), 0).x, FROM.SampleLevel(plain, float3(0, 0, -1), 0).x, FROM.SampleLevel(plain, float3(1, 0, 0), 1).x);
    FROM.GetDimensions(0, size.x, size.y, size.w);
#else
    first = FROM.SampleLevel(plain, float4(1, 0, 0, 0), 0);
    more = float3(FROM.SampleLevel(plain, float4(-1, 0, 0, 0), 0).x, FROM.SampleLevel(plain, float4(0, 0, -1, 0), 0).x, FROM.SampleLevel(plain, float4(1, 0, 0, 0), 1).x);
    FROM.GetDimensions(0, size.x, size.y, size.z, size.w);
#endif
    said.Store4(at, asuint(first));
    said.Store4(at + 16, asuint(float4(more, 0)));
    said.Store4(at + 32, size);
    said.Store4(at + 48, room);
}
