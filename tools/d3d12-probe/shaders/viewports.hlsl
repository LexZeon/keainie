// SPDX-License-Identifier: MIT
// 好几个视口、裁剪框：每个实例画一个盖满视口的三角形，说自己要第几个视口。几何着色器说的、顶点着色器说的各一份
#define RS "RootConstants(num32BitConstants=16, b0)"
cbuffer Which : register(b0) { uint4 which[4]; }; // 第几个实例要第几个视口
struct ToRaster { float4 position : SV_Position; nointerpolation uint name : NAME; uint view : SV_ViewportArrayIndex; };
struct ToGeometry { float4 position : POSITION; nointerpolation uint name : NAME; uint view : VIEW; };
float4 corner(uint vertex) { return float4(vertex == 1 ? 3 : -1, vertex == 2 ? 3 : -1, 0.5, 1); }

[RootSignature(RS)]
ToGeometry vs_views(uint vertex : SV_VertexID, uint instance : SV_InstanceID)
{
    ToGeometry o;
    o.position = corner(vertex);
    o.name = instance;
    o.view = which[instance / 4 % 4][instance % 4];
    return o;
}
[maxvertexcount(3)]
void gs_views(triangle ToGeometry i[3], inout TriangleStream<ToRaster> to)
{
    for (uint k = 0; k < 3; k++) {
        ToRaster o;
        o.position = i[k].position;
        o.name = i[k].name;
        o.view = i[k].view;
        to.Append(o);
    }
}
// 三个顶点各说各的：听哪一个
[maxvertexcount(3)]
void gs_views_mixed(triangle ToGeometry i[3], inout TriangleStream<ToRaster> to)
{
    for (uint k = 0; k < 3; k++) {
        ToRaster o;
        o.position = i[k].position;
        o.name = i[k].name;
        o.view = i[k].view + k;
        to.Append(o);
    }
}
[RootSignature(RS)]
ToRaster vs_views_plain(uint vertex : SV_VertexID, uint instance : SV_InstanceID)
{
    ToRaster o;
    o.position = corner(vertex);
    o.name = instance;
    o.view = which[instance / 4 % 4][instance % 4];
    return o;
}
// 谁画的、读到的视口号、深度（看得出用的是哪个视口的深度范围）、画的次数由混合加起来
uint4 ps_views(ToRaster i) : SV_Target { return uint4(1 + i.name, i.view, asuint(i.position.z), 1); }

// 顶点着色器自己说第几层（不经几何着色器）；像素着色器读到的层号
struct ToLayer { float4 position : SV_Position; nointerpolation uint name : NAME; uint view : SV_ViewportArrayIndex; uint layer : SV_RenderTargetArrayIndex; };
[RootSignature(RS)]
ToLayer vs_layers(uint vertex : SV_VertexID, uint instance : SV_InstanceID)
{
    ToLayer o;
    const uint said = which[instance / 4 % 4][instance % 4];
    o.position = corner(vertex);
    o.name = instance;
    o.view = said >> 16 & 0x7fff;
    o.layer = (said >> 31) ? 0xffff0000 | said : said & 0xffff;
    return o;
}
uint4 ps_layers(ToLayer i) : SV_Target { return uint4(1 + i.name, i.layer, asuint(i.position.z), 1 + i.view); }

// 不说视口号的：总是第 0 个
struct ToPlain { float4 position : SV_Position; nointerpolation uint name : NAME; };
[RootSignature(RS)]
ToPlain vs_views_none(uint vertex : SV_VertexID, uint instance : SV_InstanceID)
{
    ToPlain o;
    o.position = corner(vertex);
    o.name = 40 + instance;
    return o;
}
uint4 ps_views_none(ToPlain i) : SV_Target { return uint4(1 + i.name, 99, asuint(i.position.z), 1); }
