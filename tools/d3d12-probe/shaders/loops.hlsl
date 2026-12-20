// SPDX-License-Identifier: MIT
// 计算着色器（着色器模型 6.6，开 16 位类型）：有好几个出口的循环（break 前各做各的事、函数里循环中 return、两层循环里 return）、
// 结构缓冲和原始缓冲问尺寸、Gather（四个通道、带偏移）、unorm 纹理写了再读、计算着色器求导、16 位整数运算和按位宽取低几位的移位、
// 局部 float 数组当整数存取。顶点、像素着色器：签名里一项占三行（TEXCOORD0 到 2），行号是变量地写和读。
// 用 dxc 编：dxc -T cs_6_6 -E cs_main -enable-16bit-types、dxc -T cs_6_6 -E cs_line、dxc -T cs_6_6 -E cs_more、dxc -T vs_6_0 -E vs_main、dxc -T ps_6_0 -E ps_main
#define RSC "DescriptorTable(UAV(u0, numDescriptors = 2), SRV(t0, numDescriptors = 3)), " \
            "StaticSampler(s0, filter = FILTER_MIN_MAG_MIP_POINT, addressU = TEXTURE_ADDRESS_CLAMP, addressV = TEXTURE_ADDRESS_CLAMP)"
#define RSG "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT)"

RWStructuredBuffer<uint> results : register(u0); // 944 个
RWTexture2D<unorm float4> colours : register(u1); // 4x4 R8G8B8A8_UNORM
StructuredBuffer<uint2> pairs : register(t0);    // 5 项，一项 8 字节
ByteAddressBuffer raw : register(t1);            // 36 字节
Texture2D<float4> picture : register(t2);        // 4x4 R8G8B8A8_UNORM，(x, y) 是 (x * 60, y * 60, x * 16 + y * 4, 200 + x + y * 4)
SamplerState nearest : register(s0);

uint first_match(uint start, uint key)
{
    [loop] for (uint i = start; i < 64; i++) {
        uint v = (i * 37u) & 63u;
        if (v == key) return i;
        if (v > 60u) return 1000u + i;
    }
    return 999u;
}

uint pack4(float4 v) { return (uint)(v.x * 255.0 + 0.5) | ((uint)(v.y * 255.0 + 0.5) << 8) | ((uint)(v.z * 255.0 + 0.5) << 16) | ((uint)(v.w * 255.0 + 0.5) << 24); }
uint byte_of(float v) { return (uint)(int)v & 0xffu; }

[RootSignature(RSC)]
[numthreads(8, 8, 1)]
void cs_main(uint3 gt : SV_GroupThreadID, uint gi : SV_GroupIndex)
{
    uint at = gi * 12;
    // 有好几个出口的循环
    uint a = first_match(gi & 7, gi);
    uint c = 0;
    [loop] for (uint k = 0; k < 32; k++) {
        if (k == gi % 13u) {
            results[768 + gi] = 100 + k;
            c = 1;
            break;
        }
        if (k * k > gi + 20) {
            results[768 + gi] = 200 + k;
            c = 2;
            break;
        }
    }
    results[at + 0] = a;
    results[at + 1] = c;
    // 问尺寸
    uint n, stride, bytes;
    pairs.GetDimensions(n, stride);
    raw.GetDimensions(bytes);
    results[at + 2] = n | (stride << 8) | (bytes << 16);
    // Gather：点在纹素中心，四个纹素是 (x, y)、(x + 1, y)、(x, y + 1)、(x + 1, y + 1)（边上夹住）
    float2 uv = (float2(gi & 3, (gi >> 2) & 3) + 0.5) / 4.0;
    results[at + 3] = pack4(picture.GatherRed(nearest, uv));
    results[at + 4] = pack4(picture.GatherGreen(nearest, uv, int2(-1, 0)));
    results[at + 5] = pack4(picture.GatherBlue(nearest, uv));
    results[at + 6] = pack4(picture.GatherAlpha(nearest, uv, int2(0, 1)));
    // unorm 纹理：写了再读邻居
    if (gi < 16) colours[uint2(gi & 3, gi >> 2)] = float4(gi / 15.0, 0.5, 1.0 - gi / 15.0, 0.25);
    DeviceMemoryBarrierWithGroupSync();
    results[at + 7] = pack4(colours[uint2((gi + 1) & 3, ((gi + 1) >> 2) & 3)]);
    // 计算着色器求导
    float f = (float)(gt.x * gt.x + gt.y * 3 + gt.x * gt.y * 5);
    results[at + 8] = byte_of(ddx(f)) | (byte_of(ddy(f)) << 8) | (byte_of(ddx_fine(f)) << 16) | (byte_of(ddy_fine(f)) << 24);
    // 16 位整数：回绕，移位数按 16 位取低 4 位（只有计算着色器那趟开 16 位类型）
#if __HLSL_ENABLE_16_BIT
    uint16_t h = (uint16_t)(gi * 1000u);
    uint16_t h2 = h + (uint16_t)60000;
    uint16_t sh = h2 >> (uint16_t)(gi & 31u);
    int16_t s16 = (int16_t)(0 - (int)gi * 700);
    int16_t s2 = s16 >> (int16_t)((gi + 3) & 31u);
    results[at + 9] = (uint)h2 | ((uint)sh << 16);
    results[at + 10] = (uint)(uint16_t)s2 | ((uint)(uint16_t)(s16 * (int16_t)3) << 16);
#endif
    // 局部 float 数组当整数存取
    float tmp[8];
    [unroll] for (uint q = 0; q < 8; q++) tmp[q] = asfloat(gi * 8 + q + 0x3f000000u);
    tmp[(gi + 3) & 7] = asfloat(gi);
    results[at + 11] = asuint(tmp[gi & 7]) ^ asuint(tmp[(gi + 3) & 7]);
    // 两层循环里 return：跳出不止一层
    [loop] for (uint y = 0; y < 4; y++) {
        [loop] for (uint x = 0; x < 4; x++) {
            if (x + y * 4 == (gi & 15) && gi >= 48) {
                results[832 + gi] = 7000 + x + y * 4;
                return;
            }
        }
    }
    results[832 + gi] = 5;
}

// 一维的线程组求导：每 4 个连着的线程怎么分组
[RootSignature(RSC)]
[numthreads(16, 1, 1)]
void cs_line(uint gi : SV_GroupIndex)
{
    float f = (float)(gi * gi + (gi & 2) * 7);
    results[896 + gi] = byte_of(ddx(f)) | (byte_of(ddy(f)) << 8) | (byte_of(ddx_fine(f)) << 16) | (byte_of(ddy_fine(f)) << 24);
}

// 特殊浮点值的 isnan、isinf、isfinite（翻译按位判断，不靠快速数学）；带偏移的 Load
static const uint specials[16] = { 0u, 0x3f800000u, 0x7f800000u, 0xff800000u, 0x7fc00000u, 0x7f800001u, 0x00000001u, 0x80000000u,
                                   0x00800000u, 0x7f7fffffu, 0xffc00000u, 0x807fffffu, 0x40490fdbu, 0xff7fffffu, 0x7fffffffu, 0x80800000u };
[RootSignature(RSC)]
[numthreads(16, 1, 1)]
void cs_more(uint gi : SV_GroupIndex)
{
    float f = asfloat(specials[gi]);
    results[912 + gi * 2] = (isnan(f) ? 1u : 0u) | (isinf(f) ? 2u : 0u) | (isfinite(f) ? 4u : 0u) | (f != f ? 8u : 0u) | (f == f ? 16u : 0u);
    uint4 t = (uint4)(picture.Load(int3(gi & 1, ((gi >> 1) & 1) + 1, 0), int2(1, -1)) * 255.0 + 0.5);
    results[912 + gi * 2 + 1] = t.x | (t.y << 8) | (t.z << 16) | (t.w << 24);
}

struct VsIn {
    float3 position : POSITION;
    float4 colour : COLOR; // r：像素着色器读第几行；g：顶点着色器多写哪一行（一个三角形的三个顶点一样）
};
struct ArrayOut {
    float4 position : SV_Position;
    float4 t[3] : TEXCOORD0;
    nointerpolation uint pick : PICK;
};
[RootSignature(RSG)]
ArrayOut vs_main(VsIn input)
{
    ArrayOut o;
    o.position = float4(input.position, 1.0);
    [unroll] for (uint k = 0; k < 3; k++) o.t[k] = float4(0.1 + k * 0.3, 0.2, k * 0.25, 1.0);
    o.t[(uint)input.colour.g].y = 0.875; // 不挑正好卡在舍入边上的数（0.9 乘 255 是 229.5）
    o.pick = (uint)input.colour.r;
    return o;
}
[RootSignature(RSG)]
float4 ps_main(ArrayOut input) : SV_Target
{
    float4 a = input.t[input.pick], b = input.t[2];
    return float4(a.x, a.y, a.z + b.x * 0.25, b.y);
}
