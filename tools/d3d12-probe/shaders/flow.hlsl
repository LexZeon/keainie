// SPDX-License-Identifier: MIT
// M7b 着色器翻译第二批（v5-39）：流程控制（循环带 break、if/else、switch，会出 PHI）、着色器模型 6.6 的句柄
// （CreateHandleFromBinding、AnnotateHandle）、最大最小、开方指数对数取整、打包和打包点积、半精度转单精度、
// 原始缓冲读（RawBufferLoad）、可读写纹理写（TextureStore）。浮点的输入挑结果精确的（完全平方数、2 的幂），
// 再按 1/16 取整，免得两块 GPU 舍入不一样。
// dxc -T cs_6_6 -E cs_main
#define RootSig "RootConstants(num32BitConstants=2, b0), SRV(t0), UAV(u0), DescriptorTable(UAV(u1))"
cbuffer Params : register(b0)
{
    uint count;
    uint seed;
};
ByteAddressBuffer input : register(t0);
RWStructuredBuffer<uint4> output : register(u0);
RWTexture2D<float4> image : register(u1);
[RootSignature(RootSig)]
[numthreads(64, 1, 1)]
void cs_main(uint3 id : SV_DispatchThreadID)
{
    uint x = id.x;
    uint a = input.Load(x * 4);
    uint acc = seed;
    uint steps = 0;
    for (uint i = 0; i < (x & 7) + count; i++) {
        acc = acc * 1664525u + 1013904223u;
        steps++;
        if ((acc >> 28) == 3)
            break;
    }
    int s = (int)a - 50;
    int m = min(max(s, -20), 20);
    float f = (float)(x * x);
    float g;
    if (x & 1)
        g = sqrt(f) + exp2((float)(x & 7));
    else
        g = log2((float)(1u << (x & 15))) - floor((float)x * 0.5f);
    g = min(max(g, -8.0f), 200.0f);
    float t = trunc((float)x * 1.5f);
    uint packed = pack_u8(uint4(x, x + 1, x + 2, x + 3));
    int d = dot4add_i8packed(packed, 0x01FF0203u, 5);
    float h = f16tof32(x * 1000u);
    uint w;
    switch (x % 3) {
    case 0:
        w = 7;
        break;
    case 1:
        w = acc & 255;
        break;
    default:
        w = 9 + steps;
        break;
    }
    uint gq = (uint)(int)round(g * 16.0f);
    output[x] = uint4(acc ^ (steps << 24), gq ^ ((uint)t << 16), packed ^ (uint)d, (uint)m ^ (w << 8) ^ asuint(h));
    image[uint2(x % 8, x / 8)] = float4((float)(x & 255) / 255.0f, (float)(w & 255) / 255.0f, (float)(steps & 255) / 255.0f, 1.0f);
}
