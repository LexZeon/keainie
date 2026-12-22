// SPDX-License-Identifier: MIT
// 缓冲一次读写几个分量、半精度换单精度（v5-71）：翻译器把挨着的几个分量并成一次读写、把半精度交给硬件换，这里考它们的边角。
// 用 dxc 编：-T cs_6_2 -E cs_reads；-T cs_6_2 -E cs_halves；-T cs_6_6 -E cs_canvas
#define RS "SRV(t0), UAV(u0), UAV(u1)"
struct Row { uint4 v; uint3 w; uint last; };
ByteAddressBuffer given : register(t0);     // 1024 字节，CPU 填的
RWByteAddressBuffer said : register(u0);    // 开始全是 0
RWStructuredBuffer<Row> rows : register(u1); // 开始和 given 重复着放的一样

uint mix(uint x, uint k) { x ^= k * 0x9e3779b9u; x ^= x >> 16; x *= 0x7feb352du; x ^= x >> 15; return x; }
uint same_nan(float f) { return isnan(f) ? 0x7fc00000u : asuint(f); } // 算出来的 NaN 是哪一个没有规定

[RootSignature(RS)]
[numthreads(32, 1, 1)]
void cs_reads(uint i : SV_DispatchThreadID)
{
    uint at = i * 4, to = i * 64;
    said.Store3(to, given.Load3(at));                  // 三个
    said.Store4(to + 12, given.Load4(at + 4));         // 四个
    said.Store2(to + 28, given.Load4(at + 8).yz);      // 只用中间两个
    said.Store2(to + 36, given.Load4(at + 12).xw);     // 只用两头
    said.Store(to + 44, given.Load4(at + 16).w);       // 只用最后一个
    said.Store3(to + 48, given.Load4(at + 20).yzw);    // 不要头一个
    Row row = rows[i];
    rows[i].v.yz = row.w.xy;    // 从中间写起
    rows[i].v.xw = row.w.zz;    // 中间空着
    rows[i].w.yz = row.v.wx;
    uint3 was = rows[i + 32].w; // 先读、再写同一处、再用读到的
    rows[i + 32].w = was.zxy + 1;
    said.Store(to + 60, was.x * 3 + was.y * 5 + was.z * 7);
}

[RootSignature(RS)]
[numthreads(64, 1, 1)]
void cs_halves(uint i : SV_DispatchThreadID) // 1024 个线程各 64 个：半精度的 65536 种位全过一遍
{
    uint low = 0, high = 0, less = 0, bits = 0, itself = 0, minus = 0, ignored;
    for (uint k = 0; k < 64; k++) {
        uint h = i * 64 + k;
        low += mix(same_nan(f16tof32(h | 0xabcd0000u) + 1.0f), h);
        high += mix(same_nan(f16tof32((h << 16 | 0x1234u) >> 16) * 3.0f), h);
        less += f16tof32(h) < 0.5f;
        precise float exact = f16tof32(h);
        bits += mix(asuint(exact), h);
        precise float odd = exact == exact ? 0.0f : 1.0f; // 比较也要精确：不然 dxc 自己就把它化简成一样
        itself += (uint)odd;
        minus += mix(same_nan(-f16tof32(h)), h);
    }
    said.InterlockedAdd(0, low, ignored);
    said.InterlockedAdd(4, high, ignored);
    said.InterlockedAdd(8, less, ignored);
    said.InterlockedAdd(12, bits, ignored);
    said.InterlockedAdd(16, itself, ignored);
    said.InterlockedAdd(20, minus, ignored);
}

#if __SHADER_TARGET_MINOR >= 6
struct Pick { uint canvas, to, read, pad; };
ConstantBuffer<Pick> pick : register(b0);

[RootSignature("RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED), RootConstants(num32BitConstants = 4, b0)")]
[numthreads(8, 8, 1)]
void cs_canvas(uint2 at : SV_DispatchThreadID) // 整数的可读写纹理从描述符堆里取：先写一遍，再另一次计算读回来
{
    RWTexture2D<uint> canvas = ResourceDescriptorHeap[pick.canvas];
    RWByteAddressBuffer to = ResourceDescriptorHeap[pick.to];
    const uint i = at.y * 8 + at.x;
    if (!pick.read) canvas[at] = i * 77 + 5;
    else to.Store(i * 4, canvas[at] ^ 0x5a5a);
}
#endif
