// SPDX-License-Identifier: MIT
// 带类型的可读写视图：往每种格式的纹理里写四个像素，再读回来（v5-70）。程序问 CheckFeatureSupport 哪些格式能这样用（D3D12_FORMAT_SUPPORT2 的
// UAV_TYPED_LOAD、UAV_TYPED_STORE），我们答「行」的都得真的行。写和读分两个着色器：有的格式只许写。
// 用 dxc 编：-T cs_6_0 -E <入口>
#define RS "DescriptorTable(UAV(u0, numDescriptors = 2))"
RWByteAddressBuffer answer : register(u0);
#ifdef UINTS
RWTexture2D<uint4> picture : register(u1);
static const uint4 values[4] = { uint4(1, 2, 3, 1), uint4(100, 90, 80, 2), uint4(0, 7, 127, 3), uint4(300, 70000, 5, 4) }; // 最后一个装不进 8 位、16 位
uint4 tidy(uint4 v) { return v; }
#elif defined(SINTS)
RWTexture2D<int4> picture : register(u1);
static const int4 values[4] = { int4(1, -2, 3, -4), int4(100, -90, 80, 2), int4(0, 7, -127, 3), int4(300, -70000, 5, -300) };
uint4 tidy(int4 v) { return (uint4)v; }
#else
RWTexture2D<float4> picture : register(u1);
// 这些数在每种格式里都不落在两级正中间，怎么凑整答案都一样；第三个超出归一化格式的范围
static const float4 values[4] = { float4(0.25, 0.75, 1, 0.25), float4(0, 0.25, 0.75, 1), float4(2, -0.75, -2, 0.75), float4(0.125, 0.375, 0.625, 0.875) };
uint4 tidy(float4 v) { return (uint4)(int4)round(v * 4096.0); } // 归一化的数变浮点，末一位各家可以不同
#endif

[RootSignature(RS)]
[numthreads(4, 1, 1)]
void cs_store(uint3 at : SV_DispatchThreadID) { picture[at.xy] = values[at.x]; }

[RootSignature(RS)]
[numthreads(4, 1, 1)]
void cs_load(uint3 at : SV_DispatchThreadID) { answer.Store4(at.x * 16, tidy(picture[at.xy])); }

// 同一个着色器又读又写：读第 0 行，写到第 1 行
[RootSignature(RS)]
[numthreads(4, 1, 1)]
void cs_both(uint3 at : SV_DispatchThreadID) { picture[uint2(at.x, 1)] = picture[at.xy]; }
