// SPDX-License-Identifier: MIT
// 间接画、间接算的命令签名里带别的参数：根常量、根地址、顶点和索引缓冲。每条命令看到了什么，记下来或者画成一格颜色
#define RS "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT), RootConstants(num32BitConstants=4, b0), CBV(b1), SRV(t0), UAV(u0), UAV(u1)"
cbuffer Four : register(b0) { uint4 four; };
cbuffer View : register(b1) { uint4 view; };
ByteAddressBuffer given : register(t0);
RWByteAddressBuffer said : register(u0);
RWByteAddressBuffer sums : register(u1);

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_args(uint3 group : SV_GroupID)
{
    uint at;
    said.InterlockedAdd(0, 1, at);
    if (at >= 60) return;
    said.Store4(32 + at * 32, four);
    said.Store4(48 + at * 32, uint4(view.x, given.Load(0), group.x, group.y));
    sums.InterlockedAdd(0, 1 + four.x);
}

struct In { float2 place : PLACE; uint key : KEY; };
struct Out { float4 position : SV_Position; nointerpolation uint4 colour : COLOUR; };
// 画布分成 8 乘 8 格，画在第 four.x 格；颜色是顶点缓冲里的号、根地址里的两个数、four.y
[RootSignature(RS)]
Out vs_args(In i, uint instance : SV_InstanceID)
{
    Out o;
    const float2 at = (float2((four.x + instance) % 8, (four.x + instance) / 8) + i.place) / 4 - 1;
    o.position = float4(at.x, -at.y, 0, 1);
    o.colour = uint4(i.key, view.x, given.Load(0), four.y);
    return o;
}
float4 ps_args(Out i) : SV_Target { return i.colour / 255.0; }
[maxvertexcount(3)]
void gs_args(triangle Out i[3], inout TriangleStream<Out> to)
{
    for (int k = 0; k < 3; k++) {
        Out o = i[k];
        o.colour.a += 100;
        to.Append(o);
    }
}
