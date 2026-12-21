// SPDX-License-Identifier: MIT
// 几何着色器（v5-64：影之刃零进一局要建 480 个带几何着色器的管线，16 种，三类都有）：
//   gs_layer 三个顶点原样抄过去，顶点着色器给的整数当渲染目标数组的层号（最常见的一类：一次画到几层）
//   gs_quad  一个点扩成一个四边形（三角形条带 4 个顶点），用 SV_PrimitiveID
//   gs_loop  按常量缓冲里的数循环出几个三角形、每个后面断开条带，[instance(2)] 跑两遍
// 顶点从顶点缓冲读（POSITION 是 R32G32_FLOAT，COLOR 是 R8G8B8A8_UNORM），实例号当层号。
// 像素着色器：颜色的 rgb 原样，a 是 0.5 + 层号 * 0.25。
// 用 dxc 编：-T vs_6_0 -E vs_main；-T gs_6_0 -E gs_layer、gs_quad、gs_loop；-T ps_6_0 -E ps_main
#define RS "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT), RootConstants(num32BitConstants=1, b0)"

cbuffer K : register(b0) { uint copies; };

struct V {
    float4 pos : SV_Position;
    float4 color : COLOR;
    uint layer : LAYER;
};

struct G {
    float4 pos : SV_Position;
    float4 color : COLOR;
    uint layer : SV_RenderTargetArrayIndex;
};

[RootSignature(RS)]
V vs_main(float2 p : POSITION, float4 c : COLOR, uint inst : SV_InstanceID)
{
    V v;
    v.pos = float4(p, 0, 1);
    v.color = c;
    v.layer = inst;
    return v;
}

[RootSignature(RS)]
[maxvertexcount(3)]
void gs_layer(triangle V v[3], inout TriangleStream<G> s)
{
    for (int i = 0; i < 3; i++) {
        G g;
        g.pos = v[i].pos;
        g.color = v[i].color;
        g.layer = v[i].layer;
        s.Append(g);
    }
}

[RootSignature(RS)]
[maxvertexcount(4)]
void gs_quad(point V v[1], uint prim : SV_PrimitiveID, inout TriangleStream<G> s)
{
    float2 c = v[0].pos.xy;
    for (int i = 0; i < 4; i++) {
        G g;
        g.pos = float4(c + float2((i & 1) ? 0.5 : -0.5, (i & 2) ? -0.5 : 0.5), 0, 1);
        g.color = float4(v[0].color.rg, (prim + 1) * 0.25, 1);
        g.layer = 0;
        s.Append(g);
    }
}

[RootSignature(RS)]
[instance(2)]
[maxvertexcount(12)]
void gs_loop(triangle V v[3], uint inst : SV_GSInstanceID, inout TriangleStream<G> s)
{
    for (uint k = 0; k < copies; k++) {
        for (int i = 0; i < 3; i++) {
            G g;
            g.pos = v[i].pos + float4(k, -(float)inst, 0, 0);
            g.color = float4(v[i].color.r, k * 0.5, inst ? 1.0 : 0.5, 1);
            g.layer = 0;
            s.Append(g);
        }
        s.RestartStrip();
    }
}

[RootSignature(RS)]
float4 ps_main(G g) : SV_Target
{
    return float4(g.color.rgb, 0.5 + g.layer * 0.25);
}
