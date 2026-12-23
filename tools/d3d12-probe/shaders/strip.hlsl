// SPDX-License-Identifier: MIT
// 索引条带断开值（IBStripCutValue）：断在哪、断开以后绕向从哪边起、图元号怎么数。
// 顶点号从顶点缓冲读（第 n 个顶点里放着 n），基础顶点加没加看得出来；读过了界是 0。
// 三角形：双号在上、单号在下，两个号往右一格；线：全在一行上，一个号往右一格；点：一个号一格。
// 画布一格两个数：图元号加一、头一个顶点的号加一。
#define RS "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT), RootConstants(num32BitConstants=1, b0)"
cbuffer K : register(b0) { uint flat_row; }; // 1：全在一行上

struct V {
    float4 at : SV_Position;
    nointerpolation uint who : WHO;
};
struct G {
    float4 at : SV_Position;
    nointerpolation uint who : WHO;
    uint prim : SV_PrimitiveID;
};

// 画布 64 x 4
[RootSignature(RS)]
V vs_strip(uint n : NUMBER)
{
    const uint k = n & 31;
    const float2 spot = flat_row ? float2(k * 2 + 0.5, 1.5) : float2((k >> 1) * 4, (k & 1) * 4);
    V v;
    v.at = float4(spot.x / 32 - 1, 1 - spot.y / 2, 0, 1);
    v.who = n;
    return v;
}
[RootSignature(RS)]
[maxvertexcount(3)]
void gs_strip(triangle V v[3], uint prim : SV_PrimitiveID, inout TriangleStream<G> s)
{
    for (int i = 0; i < 3; i++) {
        G g;
        g.at = v[i].at, g.who = v[i].who, g.prim = prim;
        s.Append(g);
    }
}
[RootSignature(RS)]
[maxvertexcount(4)]
void gs_strip_line(line V v[2], uint prim : SV_PrimitiveID, inout TriangleStream<G> s) // 一条线段扩成一格高的方块
{
    for (int i = 0; i < 4; i++) {
        G g;
        g.at = v[i & 1].at + float4(0, (i & 2) ? -0.25 : 0.25, 0, 0), g.who = v[0].who, g.prim = prim;
        s.Append(g);
    }
}
// 很多图元的（strip_cuts_many）：第几个图元画在第几格（画布 64 x 32），写几个顶点的号搅在一起的数，次序换了也看得出来
void spot(uint prim, uint who, inout TriangleStream<G> s)
{
    for (int i = 0; i < 3; i++) { // 只盖住这一格的正中
        const float2 at = float2(prim & 63, prim >> 6) + float2(i == 1 ? 1.9 : 0, i == 2 ? 1.9 : 0);
        G g;
        g.at = float4(at.x / 32 - 1, 1 - at.y / 16, 0, 1), g.who = who, g.prim = prim;
        s.Append(g);
    }
}
[RootSignature(RS)]
[maxvertexcount(3)]
void gs_strip_many(triangle V v[3], uint prim : SV_PrimitiveID, inout TriangleStream<G> s) { spot(prim, v[0].who + v[1].who * 4099 + v[2].who * 16777259, s); }
[RootSignature(RS)]
[maxvertexcount(3)]
void gs_strip_line_many(line V v[2], uint prim : SV_PrimitiveID, inout TriangleStream<G> s) { spot(prim, v[0].who + v[1].who * 4099, s); }
uint2 ps_strip(V v, uint prim : SV_PrimitiveID) : SV_Target { return uint2(prim + 1, v.who + 1); }
