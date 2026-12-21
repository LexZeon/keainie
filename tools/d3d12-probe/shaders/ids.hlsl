// SPDX-License-Identifier: MIT
// 起始顶点、基础顶点、起始实例不是 0 时，着色器读到的顶点号和实例号是多少（v5-67：影之刃零的竹叶、地面几个角被拉得很长）。
// 不用顶点缓冲。三角形盖住整个视口，摆哪个角看顶点号除以 3 的余数，所以号码从几数起都画得满。
// 像素着色器把领头顶点的两个号记进可读写缓冲：[0] 顶点号最大、[1] 取反以后最大（就是最小）、[2]、[3] 实例号同样、[4] 画了几个像素。
// gs_main 把三角形原样抄过去，考带几何着色器的那条路。
// 用 dxc 编：dxc -T vs_6_0 -E vs_main；-T gs_6_0 -E gs_main；-T ps_6_0 -E ps_main
#define RS "UAV(u0)"
RWByteAddressBuffer result : register(u0);

struct V {
    float4 pos : SV_Position;
    nointerpolation uint2 ids : IDS;
};

[RootSignature(RS)]
V vs_main(uint id : SV_VertexID, uint inst : SV_InstanceID)
{
    V v;
    uint k = id % 3;
    float2 uv = float2((k << 1) & 2, k & 2);
    v.pos = float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
    v.ids = uint2(id, inst);
    return v;
}

[RootSignature(RS)]
[maxvertexcount(3)]
void gs_main(triangle V v[3], inout TriangleStream<V> s)
{
    for (int i = 0; i < 3; i++) s.Append(v[i]);
}

[RootSignature(RS)]
void ps_main(V v)
{
    uint before;
    result.InterlockedMax(0, v.ids.x, before);
    result.InterlockedMax(4, ~v.ids.x, before);
    result.InterlockedMax(8, v.ids.y, before);
    result.InterlockedMax(12, ~v.ids.y, before);
    result.InterlockedAdd(16, 1, before);
}
