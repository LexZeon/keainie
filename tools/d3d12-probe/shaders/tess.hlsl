// SPDX-License-Identifier: MIT
// 曲面细分（外壳、域着色器）。两类题：
//   细分器铺得对不对：一次画 64 块，每块的细分数从 given 里拿，每块画在自己那一格里，顶点都落在整像素上，每个三角形涂成它领头那个角的坐标，
//     一张画就答了「有哪些点、怎么连、领头的是谁」；
//   着色器写得全不全：几个控制点进、几个出，两个函数都读进来的和出去的控制点，按算出来的下标读写，块常数各种类型，图元号。
#define ROOT "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT), RootConstants(num32BitConstants=8, b0), SRV(t0), UAV(u0)"
cbuffer Told : register(b0) { uint across; float side; float full; uint shift; uint4 more; }; // 一排几块、一格几个像素、画布多宽
ByteAddressBuffer given : register(t0);  // 一块 32 字节：边的四个、里头的两个，空两个
RWByteAddressBuffer said : register(u0);

#ifndef MOST
#define MOST 64
#endif
#ifndef KEPT
#define KEPT 1
#endif
#ifndef TAKES
#define TAKES 1
#endif
#ifndef DOMAIN
#define DOMAIN 4
#endif
#if WAY == 1
#define PARTS "integer"
#elif WAY == 2
#define PARTS "pow2"
#elif WAY == 3
#define PARTS "fractional_odd"
#else
#define PARTS "fractional_even"
#endif
#if SHAPE == 1
#define FORM "point"
#elif SHAPE == 2
#define FORM "line"
#elif SHAPE == 4
#define FORM "triangle_ccw"
#else
#define FORM "triangle_cw"
#endif
#if DOMAIN == 3
#define NAME "tri"
#define EDGES 3
#define PLACE float3
#elif DOMAIN == 4
#define NAME "quad"
#define EDGES 4
#define PLACE float2
#else
#define NAME "isoline"
#define EDGES 2
#define PLACE float2
#endif

struct None { uint id : ID; };
[RootSignature(ROOT)]
None vs_none(uint id : SV_VertexID) { None o; o.id = id; return o; }
// 显卡自己算细分数：转够圈才写，画的要等它；画完马上盖掉的，画的不许看到
[RootSignature(ROOT)]
[numthreads(64, 1, 1)]
void cs_factors(uint3 id : SV_DispatchThreadID)
{
    uint x = id.x;
    [loop] for (uint i = 0; i < more.x; i++) x = x * 1664525 + 1013904223;
    said.Store4(id.x * 16, more.y ? asuint(float4(1, 1, 1, 1)) : given.Load4(id.x * 16) ^ (x == 12345));
}
struct Factors {
    float edge[EDGES] : SV_TessFactor;
#if DOMAIN == 3
    float inside : SV_InsideTessFactor;
#elif DOMAIN == 4
    float inside[2] : SV_InsideTessFactor;
#endif
};
Factors factors(uint patch : SV_PrimitiveID)
{
    Factors f;
    const uint4 e = given.Load4(patch * 32), i = given.Load4(patch * 32 + 16);
#if MOST == 64 && TAKES == 1
    [unroll] for (uint k = 0; k < EDGES; k++) f.edge[k] = asfloat(e[k]);
#else // 答的一样，写成带循环和分支的（TAKES 是 3 的也这样）
    float own[4] = { 0, 0, 0, 0 };
    [loop] for (uint j = 0; j < EDGES; j++) {
        [branch] if ((j + patch) & 1) own[j] = asfloat(e[j]);
        else own[j] = asfloat(given.Load(patch * 32 + j * 4));
    }
    [unroll] for (uint k = 0; k < EDGES; k++) f.edge[k] = own[k];
#endif
#if DOMAIN == 3
    f.inside = asfloat(i.x);
#elif DOMAIN == 4
    f.inside[0] = asfloat(i.x), f.inside[1] = asfloat(i.y);
#endif
    return f;
}
[domain(NAME)] [partitioning(PARTS)] [outputtopology(FORM)] [outputcontrolpoints(KEPT)] [patchconstantfunc("factors")] [maxtessfactor(MOST)]
None hs_none(InputPatch<None, TAKES> patch, uint i : SV_OutputControlPointID)
{
#if TAKES == 3 // 几个进、几个出，原样递过去
    return patch[i];
#else
    return patch[0];
#endif
}
struct Spot { nointerpolation uint4 what : WHAT; float4 at : SV_Position; };
float4 place(uint cell, float2 at) // 第 cell 格里的哪一点：落在整像素上，点、线的落在像素正中
{
    const float2 corner = float2(cell % across, cell / across) * side + 4 + floor(at * (side - 8) + 0.5);
#if SHAPE == 1 || SHAPE == 2
    const float2 p = corner + 0.5;
#else
    const float2 p = corner;
#endif
    return float4(p.x / full * 2 - 1, 1 - p.y / full * 2, 0.5, 1);
}
[domain(NAME)]
Spot ds_none(Factors f, PLACE at : SV_DomainLocation, const OutputPatch<None, KEPT> patch, uint id : SV_PrimitiveID)
{
    Spot o;
#if DOMAIN == 3
    o.what = uint4(at * 65536, id + 1);
#else
    o.what = uint4(at * 65536, 0, id + 1);
#endif
#if TAKES == 3
    o.what.z = patch[2].id * 65536 + patch[1].id * 256 + patch[0].id;
#endif
    o.at = place(id, at.xy);
    return o;
}
uint4 ps_none(Spot spot) : SV_Target { return spot.what; }

// ---- 写全的 ----
#ifdef __hlsl_dx_compiler
#define LIFTS(n) c.lift[n]
#define SECOND SV_ClipDistance1
#else // fxc 的外壳着色器只许有一组剪裁距离：第二组当普通的数传
#define SECOND AWAY
#define LIFTS(n) c.lift0
#endif
struct Corner { float3 at : AT; float4 tint : TINT; uint2 ids : IDS; float3 near : SV_ClipDistance0; float3 far : SECOND; };
Corner vs_rich(float3 at : POSITION, float4 tint : TINT, uint vertex : SV_VertexID, uint instance : SV_InstanceID)
{
    Corner o;
    o.at = at, o.tint = tint + more.w, o.ids = uint2(vertex, instance); // more.w 总是 0：顶点、外壳着色器都有常量缓冲
    o.near = at + 1, o.far = at.zxy * 2;
    return o;
}
struct Kept { float4 tint[2] : TINT; float3 at : AT; nointerpolation uint2 ids : IDS; float3 near : SV_ClipDistance0; float3 far : SECOND; };
struct Constants {
    float edge[4] : SV_TessFactor;
    float inside[2] : SV_InsideTessFactor;
#ifdef __hlsl_dx_compiler
    float3 lift[4] : LIFT;
#else // 老字节码的数组，真 Windows 的软件渲染器只接得上头一个，别的答 0；各起各的名字 fxc 又编不过：只留一个
    float3 lift0 : LIFT;
#endif
    uint2 patch : PATCH;
    int sum : SUM;
    float3 seen : SEEN; // 从外壳着色器刚写的控制点里回头读的：真 Windows 的软件渲染器两种字节码答得不一样，手算出来的又是第三样，所以只记不比
};
#define IN 3
#define OUT 4
Constants rich_constants(InputPatch<Corner, IN> from, const OutputPatch<Kept, OUT> to, uint patch : SV_PrimitiveID)
{
    Constants c;
    uint k;
    [unroll] for (k = 0; k < 4; k++) c.edge[k] = 1 << ((patch + k + shift) % 3); // 1、2、4
    c.inside[0] = max(c.edge[0], c.edge[2]), c.inside[1] = c.edge[1] * 2;
#ifdef __hlsl_dx_compiler
    c.lift[0] = from[patch % IN].at * 2, c.lift[1] = from[(patch + 1) % IN].at.zxy + patch, c.lift[2] = abs(from[(patch + 2) % IN].at) - 1, c.lift[3] = from[0].at * from[1].at;
#else
    c.lift0 = from[patch % IN].at * 2;
#endif
    c.patch = uint2(patch, from[patch % IN].ids.y);
    c.sum = 0;
    [loop] for (k = 0; k < IN + patch % 2; k++) c.sum += (int)from[k % IN].ids.x - (int)(from[(k + patch) % IN].tint[1 + (k & 1)] * 16);
    c.seen = to[patch % OUT].at + to[(patch + 1) % OUT].tint[1].xyz;
    return c;
}
[domain("quad")] [partitioning("integer")] [outputtopology("triangle_cw")] [outputcontrolpoints(OUT)] [patchconstantfunc("rich_constants")] [maxtessfactor(8)]
Kept hs_rich(InputPatch<Corner, IN> p, uint i : SV_OutputControlPointID, uint patch : SV_PrimitiveID)
{
    Kept o;
    const Corner c = p[i % IN], next = p[(i + 1 + patch) % IN];
    o.at = i < IN ? c.at : (p[0].at + p[1].at) * 0.5 + p[2].at;
    float4 tint[2] = { c.tint, next.tint + i };
    tint[(i + patch) & 1].x += 0.25;
    o.tint = tint;
    o.ids = c.ids * 16 + next.ids;
    o.near = c.near, o.far = next.far;
    return o;
}
struct Drawn {
    nointerpolation uint4 what : WHAT;
    nointerpolation uint4 more : MORE;
    float4 at : SV_Position;
#ifdef FAR
    uint layer : SV_RenderTargetArrayIndex;
    float2 clip : SV_ClipDistance;
#endif
};
uint mix(uint a, uint b) { return (a ^ b) * 16777619u; }
uint mix(uint a, float4 b) { return mix(mix(mix(mix(a, asuint(b.x)), asuint(b.y)), asuint(b.z)), asuint(b.w)); }
[domain("quad")]
Drawn ds_rich(Constants c, float2 at : SV_DomainLocation, const OutputPatch<Kept, OUT> p, uint patch : SV_PrimitiveID)
{
    Drawn o;
    uint sum = 2166136261u, k;
    [loop] for (k = 0; k < OUT; k++) {
        const Kept one = p[(k + patch) % OUT];
        sum = mix(sum, float4(one.at, 1)), sum = mix(sum, one.tint[k & 1]), sum = mix(sum, one.ids.x + 256 * one.ids.y), sum = mix(sum, float4(one.near, one.far.x)), sum = mix(sum, float4(one.far, 1));
    }
    o.what = uint4(at * 65536, sum, patch + 1);
#ifdef __hlsl_dx_compiler
    const float3 lift = c.lift[(patch + (uint)(at.x * 4)) % 4];
#else
    const float3 lift = c.lift0;
#endif
    o.more = uint4(asuint(lift.x) ^ asuint(lift.y) ^ asuint(lift.z), c.patch.x * 256 + c.patch.y, c.sum, asuint(c.edge[3] + c.inside[1] * 256));
#ifdef RAW // 第 more.x 个数原样出来：先是四个控制点各 13 个，再是整块面的 21 个
    uint all[24]; // 按下标挑的只能是局部数组（fxc X4576）
    const Kept one = p[min(more.x / 13, 3)];
    [unroll] for (k = 0; k < 24; k++) all[k] = 0;
    if (more.x < 52) {
        [unroll] for (k = 0; k < 3; k++) all[k] = asuint(one.at[k]);
        [unroll] for (k = 0; k < 8; k++) all[3 + k] = asuint(one.tint[k / 4][k % 4]);
        all[11] = one.ids.x, all[12] = one.ids.y;
    } else {
        [unroll] for (k = 0; k < 12; k++) all[k] = asuint(LIFTS(k / 3)[k % 3]);
        all[12] = c.patch.x, all[13] = c.patch.y, all[14] = (uint)c.sum;
        [unroll] for (k = 0; k < 4; k++) all[15 + k] = asuint(c.edge[k]);
        all[19] = asuint(c.inside[0]), all[20] = asuint(c.inside[1]), all[21] = asuint(c.seen.x), all[22] = asuint(c.seen.y), all[23] = asuint(c.seen.z);
    }
    o.what.z = all[more.x < 52 ? more.x % 13 : more.x - 52];
#endif
    const uint instance = p[0].ids.y >> 4;
#ifdef RAW
    o.at = place(patch + more.y, at);
#else
    o.at = place(patch + instance * across, at);
#endif
#ifdef FAR
    o.layer = patch % 3;
    o.clip = float2(at.x - 0.25, 0.75 - at.y);
#endif
    return o;
}
#ifdef RAW
uint4 ps_rich(Drawn d) : SV_Target { return d.what; }
#elif defined(FAR)
uint4 ps_rich(Drawn d, uint own : SV_PrimitiveID) : SV_Target { return uint4(d.what.xy, d.what.z ^ d.more.x ^ (d.more.y * 31) ^ (d.more.z * 17) ^ d.more.w ^ (own * 0x01000000u) ^ (d.layer * 0x10000000u), d.what.w); }
#else
uint4 ps_rich(Drawn d, uint own : SV_PrimitiveID) : SV_Target { return uint4(d.what.xy, d.what.z ^ d.more.x ^ (d.more.y * 31) ^ (d.more.z * 17) ^ d.more.w ^ (own * 0x01000000u), d.what.w); }
#endif

// ---- 两个阶段各有各的资源：寄存器号一样，照可见范围是不同的贴图、缓冲 ----
#define ROOT_BUMP "RootConstants(num32BitConstants=8, b0), DescriptorTable(SRV(t4, numDescriptors=2), visibility=SHADER_VISIBILITY_HULL), " \
                  "DescriptorTable(SRV(t4, numDescriptors=2), visibility=SHADER_VISIBILITY_DOMAIN), " \
                  "StaticSampler(s0, filter=FILTER_MIN_MAG_MIP_LINEAR, addressU=TEXTURE_ADDRESS_CLAMP, addressV=TEXTURE_ADDRESS_CLAMP, visibility=SHADER_VISIBILITY_DOMAIN)"
Texture2D<float> height : register(t4);
StructuredBuffer<float4> rows : register(t5);
SamplerState smooth : register(s0);
struct Held { float4 row : ROW; };
struct Bump { float edge[4] : SV_TessFactor; float inside[2] : SV_InsideTessFactor; float4 told : TOLD; };
Bump bump_factors(const OutputPatch<Held, 2> to, uint patch : SV_PrimitiveID)
{
    Bump f;
    uint w, h, levels, count, stride, k;
    height.GetDimensions(0, w, h, levels), rows.GetDimensions(count, stride);
    [unroll] for (k = 0; k < 4; k++) f.edge[k] = 1 + floor(height.Load(int3((patch + k) % w, k % h, 0)) * 4);
    f.inside[0] = 1 + (count + patch) % 5, f.inside[1] = 1 + (w + levels + patch) % 4;
    f.told = float4(w, h, levels, stride) + patch;
    return f;
}
[RootSignature(ROOT_BUMP)]
[domain("quad")] [partitioning("integer")] [outputtopology("triangle_cw")] [outputcontrolpoints(2)] [patchconstantfunc("bump_factors")]
Held hs_bump(InputPatch<None, 1> patch, uint i : SV_OutputControlPointID, uint id : SV_PrimitiveID)
{
    uint count, stride;
    rows.GetDimensions(count, stride);
    Held o;
    o.row = rows[(patch[0].id + i) % count] + id;
    return o;
}
[domain("quad")]
Spot ds_bump(Bump f, float2 at : SV_DomainLocation, const OutputPatch<Held, 2> patch, uint id : SV_PrimitiveID)
{
    uint w, h, count, stride;
    height.GetDimensions(w, h), rows.GetDimensions(count, stride);
    const float2 texel = floor(at * float2(w - 1, h - 1)) + 0.5;
    const float up = height.SampleLevel(smooth, texel / float2(w, h), 0);
    const float4 sum = lerp(patch[0].row, patch[1].row, at.x) + rows[(id + (uint)(at.y * 4)) % count] + f.told;
    Spot o;
    o.what = uint4(asuint(up), asuint(sum.x) ^ asuint(sum.y), asuint(sum.z) ^ asuint(sum.w), id + 1);
    o.at = place(id, at);
    return o;
}
