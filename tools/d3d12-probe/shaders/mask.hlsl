// SPDX-License-Identifier: MIT
// 管线的 SampleMask 和像素着色器里数数的、丢弃的、提前测深度的、读写覆盖掩码的碰到一起（v5-75）。根签名和 many.hlsl 的一样，数数写在 u1。
// 三角形整个在视口里（盖住 8x8 的左上半边，斜边上的像素只盖住几个采样点）。用 dxc 编：-T vs_6_0、ps_6_0 -E <入口>
#define RS "DescriptorTable(SRV(t0, numDescriptors = 2)), UAV(u0), UAV(u1)"
RWByteAddressBuffer count : register(u1);
struct Point { float4 at : SV_Position; float2 plain : PLAIN; };
[RootSignature(RS)]
Point vs_corner(uint v : SV_VertexID)
{
    Point p;
    p.at = float4(v == 1 ? 1 : -1, v == 2 ? -1 : 1, 0.5, 1);
    p.plain = float2(v == 1 ? 8 : 0, v == 2 ? 8 : 0); // 就是像素坐标
    return p;
}
float4 one() { count.InterlockedAdd(0, 1); return 1; }
float4 ps_count(float4 at : SV_Position) : SV_Target { return one(); }
[earlydepthstencil]
float4 ps_count_early(float4 at : SV_Position) : SV_Target { return one(); }
[earlydepthstencil]
float4 ps_plain_early(float4 at : SV_Position) : SV_Target { return 1; } // 不写缓冲的
[earlydepthstencil]
float4 ps_gone_plain(float4 at : SV_Position) : SV_Target { if (at.x < 2) discard; return 1; } // (1, 1) 丢掉了
float4 ps_cover(float4 at : SV_Position, uint covered : SV_Coverage) : SV_Target
{
    count.InterlockedOr(4, covered);
    count.InterlockedAdd(8, countbits(covered));
    return one();
}
float4 ps_each(float4 at : SV_Position, uint s : SV_SampleIndex) : SV_Target { count.InterlockedOr(4, 1u << s); return one(); }
float4 ps_each_cover(float4 at : SV_Position, uint s : SV_SampleIndex, uint covered : SV_Coverage) : SV_Target // 一个采样点跑一回的，读到的覆盖是整个像素的还是自己那一个
{
    count.InterlockedOr(4, covered);
    count.InterlockedAdd(8, countbits(covered));
    return one();
}
float4 ps_gone(float4 at : SV_Position) : SV_Target { if (at.x < 2) discard; return one(); }
[earlydepthstencil]
float4 ps_gone_early(float4 at : SV_Position) : SV_Target { if (at.x < 2) discard; return one(); }
float4 ps_got(float4 at : SV_Position) : SV_Target // 用得着原来的数：几回的「原来的数」加起来，每回拿到的都不一样
{
    uint was;
    count.InterlockedAdd(0, 1, was);
    count.InterlockedAdd(4, was);
    return 1;
}
float4 ps_put(float4 at : SV_Position) : SV_Target { count.Store(uint(at.y) * 32 + uint(at.x) * 4, 1); return 1; } // 普通的写
float4 ps_middle(float4 at : SV_Position, centroid float2 spot : PLAIN) : SV_Target { return float4(frac(spot), 0, 1); }
struct Cover { float4 color : SV_Target; uint mask : SV_Coverage; };
Cover ps_cover_out(float4 at : SV_Position) { Cover c; c.color = float4(1, 1, 1, 0.3); c.mask = 0xb; return c; } // 开着透明度换掩码
[earlydepthstencil]
Cover ps_cover_out_early(float4 at : SV_Position) { Cover c; c.color = float4(1, 1, 1, 0); c.mask = 0xb; return c; } // 先测先写的深度，后来自己给的掩码收不收得回
[earlydepthstencil]
float4 ps_faint_early(float4 at : SV_Position) : SV_Target { return float4(1, 1, 1, 0); } // 开着透明度换掩码：一个采样点都不剩
float4 ps_retry(float4 at : SV_Position) : SV_Target // 比较交换的重试，带上限：转满了答 0
{
    uint old, got, n = 0;
    do {
        old = count.Load(0);
        count.InterlockedCompareExchange(0, old, old + 1, got);
    } while (got != old && ++n < 1000);
    return n < 1000 ? 1 : 0;
}
float4 ps_middle_slope(float4 at : SV_Position, centroid float2 spot : PLAIN) : SV_Target // 斜边上的像素拿旁边一个采样点都没盖住的求导
{
    count.Store(uint(at.y) * 32 + uint(at.x) * 4, uint(round(ddx_fine(spot.x) * 4096)));
    return 1;
}
float4 ps_wave(float4 at : SV_Position) : SV_Target // 先合计、再写一次
{
    uint n = WaveActiveCountBits(true);
    if (WaveIsFirstLane()) count.InterlockedAdd(0, n);
    return 1;
}
[earlydepthstencil]
float4 ps_cover_early(float4 at : SV_Position, uint covered : SV_Coverage) : SV_Target
{
    count.InterlockedOr(4, covered);
    count.InterlockedAdd(8, countbits(covered));
    return one();
}
[earlydepthstencil]
float4 ps_shown_early(float4 at : SV_Position, uint covered : SV_Coverage) : SV_Target { return float4(covered / 15.0, 0, 0, 1); } // 不写缓冲的，读到的覆盖一样么
float4 ps_shown(float4 at : SV_Position, uint covered : SV_Coverage) : SV_Target { return float4(covered / 15.0, 0, 0, 1); }
