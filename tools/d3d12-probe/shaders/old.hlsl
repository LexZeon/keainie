// SPDX-License-Identifier: MIT
// 老字节码（着色器模型 5.x，fxc 编的，2020 年以前的 D3D12 程序多半是它）：尽量把指令、修饰、声明都用到一遍，一个操作一格答案（探针 old_*）。
// 用 fxc 编（ask.sh fxc）：-T <cs_5_0、vs_5_0、ps_5_0、gs_5_0、cs_5_1> -E <入口>。同一份也用 dxc 编成 6.0 的，两条路该答一样的数。
// fxc 的 /Fc /No 列出每条指令的汇编和字节偏移，翻译器（base/d3d12/dxil/shex.h）照那个列表读
cbuffer Numbers : register(b0) { float4 f[8]; int4 n[8]; uint4 u[8]; uint which; float scale; float2 spare; };
cbuffer Rows : register(b1) { float4 rows[16]; };
Texture2D<float4> plain : register(t0);
Texture2DArray<float4> layered : register(t1);
TextureCube<float4> cube : register(t2);
Texture3D<float4> volume : register(t3);
Texture2DMS<float4> many : register(t4);
Texture2D<uint4> whole : register(t5);
Texture2D<float> deep : register(t6);
Buffer<float4> typed : register(t7);
ByteAddressBuffer raw : register(t8);
struct Item { float3 place; uint count; int2 pair; };
StructuredBuffer<Item> items : register(t9);
Texture1D<float2> line1 : register(t10);
TextureCubeArray<float4> cubes : register(t11);
Texture1DArray<float> lines : register(t12);
SamplerState smooth_ : register(s0);
SamplerComparisonState compare : register(s1);
RWTexture2D<float4> out2 : register(u0);
RWByteAddressBuffer answer : register(u1);
RWStructuredBuffer<Item> put : register(u2);
RWBuffer<uint> tally : register(u3);
RWTexture2D<uint> marks : register(u4);
AppendStructuredBuffer<uint> more : register(u5);
ConsumeStructuredBuffer<uint> less : register(u6);
RWTexture3D<float> out3 : register(u7);
// 一格 16 字节：第几趟（线程号）乘 48 再加第几个操作
#define PUT(nth, what) answer.Store4((at.x * 48 + (nth)) * 16, asuint((float4)(what)))
#define PUTU(nth, what) answer.Store4((at.x * 48 + (nth)) * 16, (uint4)(what))
// 小数的算术
[numthreads(1, 1, 1)]
void cs_float(uint3 at : SV_DispatchThreadID)
{
    float4 a = f[at.x], b = f[at.x + 1], s, c;
    PUT(0, a + b);
    PUT(1, a * b + f[2]);
    PUT(2, float4(dot(a.xy, b.xy), dot(a.xyz, b.xyz), dot(a, b), -abs(a.w)));
    PUT(3, min(a, b));
    PUT(4, max(a, -b));
    PUT(5, frac(a));
    PUT(6, floor(a));
    PUT(7, ceil(a));
    PUT(8, trunc(a));
    PUT(9, round(a));
    PUT(10, sqrt(abs(a)));
    PUT(11, rsqrt(abs(b)));
    PUT(12, exp2(a));
    PUT(13, log2(abs(b)));
    PUT(14, rcp(a));
    PUT(15, a / b);
    sincos(a, s, c);
    PUT(16, s);
    PUT(17, c);
    PUT(18, saturate(a));
    PUT(19, saturate(a * b - 0.25));
    PUT(20, a < b ? 1.0 : 2.0);
    PUT(21, a >= b ? a.wwww : b.zyxw);
    PUT(22, float4(a.x == b.y, a.y != b.y, isnan(a.z), isinf(a.x)));
    PUT(23, (a.x >= b.x || a.y == b.y) && a.z != b.z ? a.wzyx : 7.5);
    PUTU(24, f32tof16(a));
    PUT(25, f16tof32(u[at.x]));
    PUTU(26, (int4)a);
    PUTU(27, (uint4)a);
    PUT(28, sin(b.xy).xyxy + cos(a.zw).yxxy);
    PUT(29, float4(length(a.xyz), distance(a.xy, b.xy), pow(abs(a.x), 2.5), lerp(a.y, b.y, 0.25)));
    PUT(30, a.w > 0 ? -a : abs(b));
    PUT(31, float4(tan(a.x), atan2(a.y, b.y), asin(saturate(a.x)), acos(saturate(b.x))));
    PUT(32, asfloat(u[at.x])); // 照位搬：不许把发信号的 NaN、非规格化的数改掉
    PUT(33, fmod(a, 3.0));
    PUT(34, step(a, b) + smoothstep(0, 4, a));
}
// 整数的
[numthreads(1, 1, 1)]
void cs_whole(uint3 at : SV_DispatchThreadID)
{
    int4 a = n[at.x], b = n[at.x + 1];
    uint4 c = u[at.x], d = u[at.x + 1];
    PUTU(0, a + b);
    PUTU(1, a * b);
    PUTU(2, a << b);
    PUTU(3, a >> b);
    PUTU(4, c >> d);
    PUTU(5, min(a, b));
    PUTU(6, max(a, b));
    PUTU(7, min(c, d));
    PUTU(8, max(c, d));
    PUTU(9, abs(a));
    PUTU(10, -b);
    PUTU(11, a ^ b);
    PUTU(12, a | ~b);
    PUTU(13, c / d);
    PUTU(14, c % d);
    PUTU(15, a / b);
    PUTU(16, a % b);
    PUTU(17, countbits(c));
    PUTU(18, firstbithigh(c));
    PUTU(19, firstbithigh(a));
    PUTU(20, firstbitlow(d));
    PUTU(21, reversebits(c));
    PUTU(22, uint4(a.x < b.x, a.y >= b.y, c.z < d.z, c.w >= d.w));
    PUTU(23, uint4(a.x == b.x, a.y != b.y, any(a), all(c)));
    PUT(24, (float4)a);
    PUT(25, (float4)c);
    PUTU(26, uint4((a.x >> 4) & 0xff, (c.y & 0xffff0000) | (c.z & 0xffff), (uint)((a.y << 8) >> 20), (c.x << 3) | (c.w & 7)));
    PUTU(27, a < b ? a.wzyx : (int4)d);
    PUTU(28, a * b + a.yxwz);
    PUTU(29, c * d + 7);
    PUTU(30, a & b);
    PUTU(31, uint4(c.x / 10, c.y % 10, (uint)(a.z / 7), (uint)(a.w % 7)));
    PUTU(32, uint4((c.x >> 7) & 0x1ff, (uint)((a.y << 3) >> 11), (d.z & ~0xff0u) | ((c.w & 0xff) << 4), msad4(c.x, d.xy, uint4(1, 2, 3, 4)).y));
}
// 流程：分支、循环、switch、提前走、按下标的临时数组、常量数组
static const float4 table[4] = { { 1, 2, 3, 4 }, { 5, 6, 7, 8 }, { 9, 10, 11, 12 }, { 13, 14, 15, 16 } };
[numthreads(1, 1, 1)]
void cs_flow(uint3 at : SV_DispatchThreadID)
{
    float4 kept[6];
    uint i;
    [loop] for (i = 0; i < 6; i++) kept[i] = rows[i + which] * (i + 1);
    float sum = 0;
    [loop] for (i = 0; i < u[0].x + at.x * 3; i++) {
        [branch] if (rows[i & 15].x < 0) continue;
        if (sum > 1000) break;
        [forcecase] switch (i % 5) {
        case 0: sum += kept[i % 6].y; break;
        case 1:
        case 2: sum += table[i & 3].z; break;
        case 3: sum *= 1.5; break;
        default: sum -= 1; break;
        }
    }
    PUT(0, float4(sum, i, kept[at.x].x, table[at.x & 3].w));
    // 两层循环，里层直接走掉；循环里定的值拿到外面用
    uint found = 99, turns = 0;
    [loop] for (uint y = 0; y < 5; y++) {
        [loop] for (uint x = 0; x < 5; x++) {
            turns++;
            if (x * y == at.x + 2) { found = x * 10 + y; break; }
            if (x == 3 && y == 1) continue;
            if (turns == 23) { PUT(1, float4(found, turns, 1, 0)); PUT(2, 2.0); return; }
        }
        if (found != 99 && at.x != 2) break;
    }
    PUT(1, float4(found, turns, 0, 0));
    // 循环条件放在后面；switch 里套分支、分支里走掉
    uint a = at.x + 1, b = 0;
    [loop] do { a = a & 1 ? a * 3 + 1 : a / 2; b++; } while (a != 1 && b < 30);
    uint more_ = 300;
    [branch] if (b > 5) {
        [forcecase] switch (b) {
        case 6: PUT(2, float4(6, b, a, 1)); return;
        case 7: more_ = 100; break;
        default: if (a == 1) more_ = 200; else return; break;
        }
    }
    PUT(2, float4(b, a, more_, 2));
}
// 提前走掉的：循环里的 switch 里直接返回，几种情况共用一段
[numthreads(1, 1, 1)]
void cs_leave(uint3 at : SV_DispatchThreadID)
{
    uint sum = 0, i;
    [loop] for (i = 0; i < 24; i++) {
        [forcecase] switch ((i * 5 + at.x) % 7) {
        case 0: sum += i; break;
        case 1:
        case 4:
            sum = sum * 3 + 1;
            [branch] if (sum > 4000 + at.x * 9000) { PUTU(0, uint4(sum, i, 1, at.x)); return; }
            break;
        case 2: sum ^= 0x55; break;
        case 3:
            [branch] if (i > 9 + at.x * 3) { PUTU(0, uint4(sum, i, 2, at.x)); return; }
            sum += 7;
            break;
        default: sum += 100; break;
        }
        sum += 2;
    }
    PUTU(0, uint4(sum, i, 3, at.x));
}
// 一段接一段，每段里都可能走掉：没有哪一处是都要经过的，每支抄一遍就是成倍地长
[numthreads(1, 1, 1)]
void cs_chain(uint3 at : SV_DispatchThreadID)
{
    uint sum = at.x + 1, i;
    [loop] for (i = 0; i < 12; i++) {
        const uint k = (i * 7 + at.x * 3) & 15;
        [branch] if (k & 1) { sum += 3; [branch] if (k & 2) continue; sum ^= 5; }
        [branch] if (k & 4) { sum += 11; [branch] if (sum % 13 == 4) break; sum = sum * 2 + 1; }
        [branch] if (k & 8) { sum += 17; [branch] if (sum > 60000) { PUTU(0, uint4(sum, i, 1, 0)); return; } sum ^= 0x90; }
        sum += i;
    }
    PUTU(0, uint4(sum, i, 0, 0));
#define LINK(bit, then_, more_) [branch] if (sum & (bit)) { sum = then_; [branch] if ((sum & 7) == (more_)) { PUTU(1, uint4(sum, bit, 1, 0)); return; } sum ^= 0x35; } sum += bit;
    LINK(1, sum + 5, 1) LINK(4, sum * 3, 2) LINK(2, sum ^ 0x77, 3) LINK(8, sum + 9, 4) LINK(16, sum * 5, 5) LINK(32, sum - 3, 6) LINK(64, sum + 40, 7) LINK(128, sum ^ 0x1f0, 0)
    PUTU(1, uint4(sum, 0, 0, 0));
}
// 算出来的 NaN：和谁比都不成立，不许当作「不会有」折掉
float4 asked(float q) { return float4(q < 0 || q > 0 || q == 0 ? q : 5, q <= 0 || 0 <= q ? q : 6, q == q ? 1 : 2, !(q < 1) ? 3 : 4); }
[numthreads(1, 1, 1)]
void cs_nan(uint3 at : SV_DispatchThreadID)
{
    const float4 a = f[(at.x + 2) & 3]; // 头一趟是无穷、负零、NaN
    const float zero = f[2].y, endless_ = f[2].x;
    PUT(0, asked(a.x / zero));
    PUT(1, asked(a.y / zero));
    PUT(2, asked(a.x * zero));
    PUT(3, asked(-(a.y * endless_)));
    PUT(4, asked(sqrt(a.x)));
    PUT(5, asked(a.x - endless_));
    PUT(6, asked(rsqrt(a.w)));
    PUT(7, asked(log2(a.y)));
    PUT(8, asked(a.z));
    PUT(9, float4(isnan(sqrt(a.x)), isnan(abs(a.y / zero)), isinf(a.x / zero), isfinite(a.z)));
    PUT(10, float4(min(a.y / zero, 1), max(-1, a.y / zero), saturate(a.y / zero), frac(a.x)));
}
// 双精度（Metal 没有，还没做）
[numthreads(1, 1, 1)]
void cs_double(uint3 at : SV_DispatchThreadID)
{
    double a = asdouble(u[0].x, u[0].y), b = asdouble(u[0].z, u[0].w);
    double r = a * b + a - b / a + min(a, b) + max(a, b) + (double)f[0].x + (double)n[0].x + (double)u[1].x;
    r = a < b ? r : -r;
    r = fma(r, a, b);
    uint lo, hi;
    asuint(r, lo, hi);
    answer.Store4(0, uint4(lo, hi, asuint((float)r), (uint)(int)r));
}
// 读贴图、缓冲
[numthreads(1, 1, 1)]
void cs_read(uint3 at : SV_DispatchThreadID)
{
    int3 p = int3(at.x, 1, 0);
    float2 uv = f[at.x + 4].xy; // 正好落在纹素正中，或者两个正中间
    float3 way = f[at.x + 4].wzy;
    PUT(0, plain.Load(p));
    PUT(1, plain.Load(p, int2(1, -1)));
    PUT(2, plain.Load(int3(at.x & 1, 1, 1)));
    PUT(3, layered.Load(int4(p.xy, 1, 0)));
    PUT(4, volume.Load(int4(p.xy, 1, 0)));
    PUT(5, many.Load(p.xy, 2));
    PUTU(6, whole.Load(p));
    PUT(7, typed.Load(at.x));
    PUT(8, asfloat(raw.Load4(at.x * 4)));
    PUT(9, float4(asfloat(raw.Load(12)), deep.Load(p), line1.Load(int2(at.x, 0))));
    PUT(10, float4(lines.Load(int3(at.x, 1, 0)), items[at.x].place));
    PUTU(11, uint4(items[at.x].count, items[at.x].pair, items[at.x + 1].count));
    PUT(12, plain.SampleLevel(smooth_, uv, 0));
    PUT(13, plain.SampleLevel(smooth_, uv, 0.5));
    PUT(14, plain.SampleGrad(smooth_, uv, float2(0.5, 0), float2(0, 0.5), int2(1, 1)));
    PUT(15, layered.SampleLevel(smooth_, float3(uv, 1), 0));
    PUT(16, cube.SampleLevel(smooth_, way, 0));
    PUT(17, cubes.SampleLevel(smooth_, float4(way, 1), 0));
    PUT(18, volume.SampleLevel(smooth_, float3(uv, 0.25), 0));
    PUT(19, float4(deep.SampleCmpLevelZero(compare, uv, 0.5), deep.SampleCmpLevelZero(compare, uv, 0.05), line1.SampleLevel(smooth_, uv.x, 0)));
    PUT(20, plain.Gather(smooth_, uv));
    PUT(21, plain.GatherGreen(smooth_, uv, int2(1, 1)));
    PUT(22, deep.GatherCmp(compare, uv, 0.5));
    PUT(23, plain.GatherBlue(smooth_, uv, n[at.x + 4].xy));
    uint w, h, l, c;
    plain.GetDimensions(1, w, h, l);
    PUTU(24, uint4(w, h, l, 0));
    layered.GetDimensions(w, h, l);
    PUTU(25, uint4(w, h, l, 0));
    many.GetDimensions(w, h, c);
    PUTU(26, uint4(w, h, c, 0));
    raw.GetDimensions(w);
    items.GetDimensions(h, l);
    typed.GetDimensions(c);
    PUTU(27, uint4(w, h, l, c));
    volume.GetDimensions(w, h, l);
    line1.GetDimensions(c);
    PUTU(28, uint4(w, h, l, c));
    cubes.GetDimensions(w, h, l);
    lines.GetDimensions(c, l);
    PUTU(29, uint4(w, h, l, c));
    PUT(30, many.GetSamplePosition(at.x).xyxy);
    PUT(31, plain.Load(p).wzyx * plain.SampleLevel(smooth_, uv, 0).yyxw);
    float fw, fh, fl;
    plain.GetDimensions(0, fw, fh, fl); // 问大小直接答小数
    PUT(32, float4(fw, fh, fl, 1 / fw));
}
// 写、原子、组共享、屏障：答案都和先后无关
groupshared uint shared_count[64];
groupshared float4 shared_rows[16];
[numthreads(8, 2, 1)]
void cs_write(uint3 at : SV_DispatchThreadID, uint3 group : SV_GroupID, uint3 inside : SV_GroupThreadID, uint index : SV_GroupIndex)
{
    shared_count[index] = at.x * 10 + at.y;
    shared_count[index + 16] = 0;
    shared_rows[index] = 1;
    shared_rows[index].yz = at.xy;
    GroupMemoryBarrierWithGroupSync();
    uint was, seen;
    InterlockedAdd(shared_count[16], 3, was);          // 原值是 0、3……45，加起来 360
    InterlockedMax(shared_count[17], index);
    InterlockedOr(shared_count[18 + (index & 1)], 1u << index);
    InterlockedAdd(shared_count[20], was);
    InterlockedCompareExchange(shared_count[21], 0, 7, seen);
    InterlockedAdd(shared_count[22], seen);            // 只有头一个看到 0
    InterlockedExchange(shared_count[24 + index], index * index, seen);
    GroupMemoryBarrierWithGroupSync();
    out2[at.xy] = shared_rows[index ^ 1] + shared_count[index];
    out3[uint3(inside.xy, group.x)] = index + group.x * 100;
    Item t;
    t.place = at;
    t.count = shared_count[24 + index] + shared_count[16];
    t.pair = int2(group.xy) - 5;
    put[index + group.x * 16] = t;
    DeviceMemoryBarrier();
    uint a, b, c, d;
    int e;
    InterlockedAdd(tally[0], 1, a);
    InterlockedOr(tally[1], 1u << index);
    InterlockedAnd(tally[2], ~(1u << index), b);
    InterlockedCompareExchange(marks[at.xy], 0, index + 1, c);
    InterlockedExchange(marks[uint2(at.x, at.y + 2)], index, d);
    InterlockedCompareStore(tally[3], 4, 5);
    InterlockedXor(marks[uint2(0, 4)], 6u << index);
    answer.InterlockedMin(0, a + 3);
    answer.InterlockedMax(4, (int)index - 20, e);
    answer.InterlockedAdd(8, a);
    InterlockedMin(put[40].pair.x, -(int)index);
    InterlockedMax(put[40].count, index * 3);
    AllMemoryBarrierWithGroupSync();
    more.Append(at.x + at.y * 100);
    uint taken = less.Consume(), number = put.IncrementCounter();
    InterlockedAdd(tally[4], taken);
    InterlockedAdd(tally[5], number);
    if (index == 0) answer.Store4(16 + group.x * 48, uint4(shared_count[16], shared_count[17], shared_count[18], shared_count[19]));
    if (index == 1) answer.Store4(32 + group.x * 48, uint4(shared_count[20], shared_count[21], shared_count[22], shared_count[31]));
    if (index == 2) answer.Store4(48 + group.x * 48, uint4(tally[3], asuint(put[index + group.x * 16].place.xy), marks[at.xy]));
}
// 上面没用到的：要原值的几种原子、比较加算出来的偏移、不标记的 continue、return
[numthreads(1, 1, 1)]
void cs_rest(uint3 at : SV_DispatchThreadID)
{
    PUT(0, deep.GatherCmp(compare, f[at.x + 4].xy, 0.5, n[at.x + 4].xy));
    uint sum = 0, a, b, c, d;
    int x, y, z, w;
    for (uint i = 0; i < 10 + at.x; i++) {
        sum += i;
        if ((i + at.x) % 3 == 1) continue;
        sum += 100;
        if (sum > 500 + at.x * 100) break;
    }
    PUTU(1, uint4(sum, i, 0, 0));
    InterlockedOr(tally[8 + at.x], 0x1234 + at.x, a);
    InterlockedAnd(tally[8 + at.x], 0xff0f, b);
    InterlockedXor(tally[8 + at.x], 0x00ff, c);
    InterlockedMax(tally[8 + at.x], 0x80000000, d);
    PUTU(2, uint4(a, b, c, d));
    InterlockedMin(tally[8 + at.x], at.x + 5, a);
    InterlockedExchange(tally[8 + at.x], 77, b);
    PUTU(3, uint4(a, b, tally[8 + at.x], 0));
    InterlockedMin(put[42 + at.x].pair.y, -9, x);
    InterlockedMax(put[42 + at.x].pair.y, (int)at.x - 11, y);
    InterlockedAdd(put[42 + at.x].pair.y, 100, z);
    InterlockedCompareExchange(put[42 + at.x].pair.y, 91, -1, w);
    PUTU(4, int4(x, y, z, w));
    shared_count[at.x] = 0xf0f0;
    shared_rows[at.x].x = 2.5;
    InterlockedAnd(shared_count[at.x], 0xff00 + at.x, a);
    InterlockedOr(shared_count[at.x], 0xf, b);
    InterlockedXor(shared_count[at.x], 0xff, c);
    InterlockedMin(shared_count[at.x], at.x * 0x10000, d);
    PUTU(5, uint4(a, b, c, d));
    answer.InterlockedOr((at.x * 48 + 6) * 16, 6, a);
    answer.InterlockedXor((at.x * 48 + 6) * 16, 3, b);
    answer.InterlockedExchange((at.x * 48 + 6) * 16, 9, c);
    answer.InterlockedCompareExchange((at.x * 48 + 6) * 16, 9, 10, d);
    PUTU(7, uint4(a, b, c, d));
    if (at.x == 2) return;
    PUT(8, float4(shared_count[at.x], shared_rows[at.x].x, at.x, 1));
}
// 顶点
struct Vertex { float3 place : POSITION; float2 uv : TEXCOORD0; uint4 bones : BLENDINDICES; float4 color : COLOR1; uint id : SV_VertexID; uint instance : SV_InstanceID; };
struct Between { float4 at : SV_Position; float2 uv : TEXCOORD0; nointerpolation uint kind : KIND; noperspective float3 flat_ : TEXCOORD1; centroid float edge : EDGE; float2 clip : SV_ClipDistance; };
Between vs_all(Vertex v)
{
    Between o;
    float4x4 turn = float4x4(rows[v.bones.x], rows[v.bones.y], rows[v.bones.z], rows[v.bones.w]);
    o.at = mul(turn, float4(v.place, 1));
    o.uv = v.uv * scale + spare;
    o.kind = v.id + v.instance * 10;
    o.flat_ = v.color.xyz;
    o.edge = v.color.w;
    o.clip = float2(v.place.x + 0.8, 1);
    return o;
}
// 像素
struct Seen { float4 at : SV_Position; float2 uv : TEXCOORD0; nointerpolation uint kind : KIND; noperspective float3 flat_ : TEXCOORD1; centroid float edge : EDGE; };
struct Painted { float4 first : SV_Target0; float2 second : SV_Target1; uint third : SV_Target2; float depth : SV_Depth; };
Painted ps_all(Seen p, bool front : SV_IsFrontFace, uint primitive : SV_PrimitiveID)
{
    Painted o;
    float4 c = plain.Sample(smooth_, p.uv) + plain.SampleBias(smooth_, p.uv, 1) + plain.Sample(smooth_, p.uv, int2(-1, 1)) + layered.Sample(smooth_, float3(p.uv, p.kind & 1));
    c.y += deep.SampleCmp(compare, p.uv, 0.5);
    c.x += ddx(p.uv.x) * 8 + ddy_fine(p.uv.y) * 16 + ddx_coarse(p.uv.y) * 32 + ddy_coarse(p.uv.x) * 64 + fwidth(p.edge); // 横的竖的、两个分量各乘各的，弄混了就露出来
    clip(p.uv.x - 0.2);
    if (p.at.x < 4 && p.at.y > 6) discard; // 整整一个 2x2：只丢一半的，后面先测深度的那条 WARP 会多跑几个像素
    o.first = front ? c : c.wzyx;
    o.second = p.flat_.xy + p.at.xy * 8;
    o.third = (p.kind << 8) + primitive * 16 + (front ? 1 : 0);
    o.depth = p.at.z * 0.5;
    return o;
}
float4 ps_level(Seen p) : SV_Target
{
    return float4(plain.CalculateLevelOfDetail(smooth_, p.uv), plain.CalculateLevelOfDetailUnclamped(smooth_, p.uv), p.at.w, p.edge);
}
float4 ps_thin(Seen p) : SV_Target { return float4(p.flat_.xy, p.kind, p.uv.x + p.uv.y * 8); } // 几何着色器后面的：不许读图元号，除非几何着色器写了
// 采样点：四倍的目标上各写各的
struct Dots { float4 first : SV_Target0; uint cover : SV_Coverage; };
Dots ps_dots(Seen p, uint sample_ : SV_SampleIndex, uint cover : SV_Coverage)
{
    Dots o;
    o.first = float4(EvaluateAttributeSnapped(p.uv.x, int2(3, -4)), EvaluateAttributeAtSample(p.uv.y, 1), EvaluateAttributeCentroid(p.uv.x), sample_ + cover * 16 + GetRenderTargetSampleCount() * 256);
    o.cover = cover & 5;
    return o;
}
[earlydepthstencil] float4 ps_early(float4 at : SV_Position) : SV_Target { InterlockedAdd(tally[6], 1); return at; }
float4 ps_deeper(noperspective centroid float4 at : SV_Position, out float depth : SV_DepthGreaterEqual) : SV_Target { depth = at.z + 0.25; return at; }
float4 ps_nearer(noperspective centroid float4 at : SV_Position, out float depth : SV_DepthLessEqual) : SV_Target { depth = at.z - 0.125; return at; }
// 几何：一个三角形出两份，一份挪开；写第几层
struct Thin { float4 at : SV_Position; float2 uv : TEXCOORD0; nointerpolation uint kind : KIND; noperspective float3 flat_ : TEXCOORD1; centroid float edge : EDGE; };
[maxvertexcount(6)] [instance(2)]
void gs_all(triangle Thin v[3], uint primitive : SV_PrimitiveID, uint which_ : SV_GSInstanceID, inout TriangleStream<Seen> out_)
{
    [loop] for (uint i = 0; i < 3; i++) {
        Seen b;
        b.at = v[i].at;
        b.at.x = b.at.x * 0.5 + which_ - 0.5;
        b.uv = v[i].uv;
        b.kind = v[i].kind + primitive * 100 + which_ * 1000;
        b.flat_ = v[2 - i].flat_;
        b.edge = v[i].edge;
        out_.Append(b);
    }
    out_.RestartStrip();
}
[maxvertexcount(4)] // 着色器模型 4 的：不带第几路的 emit、cut，签名段也不一样
void gs_four(triangle Thin v[3], uint primitive : SV_PrimitiveID, inout TriangleStream<Seen> out_)
{
    Seen b = (Seen)0;
    for (uint i = 0; i < 3; i++) {
        b.at = v[i].at;
        b.at.y = b.at.y * 0.5 + 0.5;
        b.uv = v[i].uv;
        b.kind = v[i].kind + primitive * 100;
        b.flat_ = v[i].flat_;
        out_.Append(b);
    }
    out_.RestartStrip();
}
// 全屏的一个三角形；写出去的输出按下标挑（dcl_indexrange）
struct Spread { float4 at : SV_Position; float4 lanes[4] : LANE; };
Spread vs_spread(uint v : SV_VertexID)
{
    Spread o;
    o.at = float4(v == 1 ? 3 : -1, v == 2 ? -3 : 1, 0.25, 1);
    float4 turned[4];
    for (uint i = 0; i < 4; i++) turned[(i + which) & 3] = rows[i];
    o.lanes = turned;
    return o;
}
float4 ps_spread(Spread p) : SV_Target
{
    float4 sum = 0;
    for (uint i = 0; i < 3; i++) sum = sum * 10 + p.lanes[(uint(p.at.x) + i) & 3];
    return sum;
}
// 换个位置插值；下标是算出来的那个只记不比：规格 22.4.23～25 写明下标要算数，软件渲染器没理它、每次都答第 0 个
struct Lanes { float4 at : SV_Position; float3 lanes[3] : LANE; };
Lanes vs_lanes(uint v : SV_VertexID)
{
    Lanes o;
    const float2 p = float2(v == 1 ? 3 : -1, v == 2 ? -3 : 1), pixel = float2(p.x + 1, 1 - p.y) * 4;
    o.at = float4(p, 0.25, 1);
    o.lanes[0] = float3(pixel, 1), o.lanes[1] = float3(pixel * 2, 10), o.lanes[2] = float3(pixel.yx * 4, 100);
    return o;
}
float4 ps_eval(Lanes p) : SV_Target
{
    return float4(EvaluateAttributeSnapped(p.lanes[uint(p.at.x) % 3], int2(4, -8)).xy, EvaluateAttributeCentroid(p.lanes[uint(p.at.y) % 3]).xy);
}
float4 ps_eval_plain(Lanes p) : SV_Target { return float4(EvaluateAttributeSnapped(p.lanes[1], int2(4, -8)).x, EvaluateAttributeSnapped(p.lanes[2], int2(-8, 7)).y, EvaluateAttributeCentroid(p.lanes[2]).x, p.lanes[1].z); }
// 剪裁距离分两组写；几何着色器读了再改；像素着色器也读得到。切的边都在两列、两行像素中间
struct Cut { float4 at : SV_Position; float4 clips : SV_ClipDistance0; float edge : SV_ClipDistance1; nointerpolation uint id : ID; };
Cut vs_cut(uint v : SV_VertexID)
{
    Cut o;
    const float2 p = float2(v == 1 ? 3 : -1, v == 2 ? -3 : 1);
    o.at = float4(p, 0.25, 1), o.clips = float4(p.x + 0.5, 1, 2, p.y + 0.75), o.edge = 0.75 - p.x, o.id = v + 5;
    return o;
}
[maxvertexcount(3)]
void gs_cut(triangle Cut v[3], inout TriangleStream<Cut> out_)
{
    for (uint i = 0; i < 3; i++) {
        Cut c = v[i];
        c.clips.y = 0.75 - v[i].at.y;
        c.edge = v[i].edge - 0.25;
        c.id = v[i].id * 2;
        out_.Append(c);
    }
}
float4 ps_cut(Cut p) : SV_Target { return float4(p.clips.xw, p.edge, p.id); }
// 三角形条带：单数个三角形掉了头，不插值的、层号、图元号都听哪个顶点的；条带喂给几何着色器时三个顶点怎么排
struct Sheet { float4 at : SV_Position; nointerpolation uint id : ID; };
float4 belt(uint i) { return float4((i / 2) - 1.0, i & 1 ? -1 : 1, 0.5, 1); }
Sheet vs_sheet(uint v : SV_VertexID)
{
    Sheet o;
    o.at = belt(v), o.id = v + 1;
    return o;
}
float4 ps_sheet(Sheet p) : SV_Target { return p.id; }
struct Belt { float4 at : SV_Position; nointerpolation uint3 kind : KIND; uint layer : SV_RenderTargetArrayIndex; uint number : SV_PrimitiveID; }; // 三个分量：不然图元号两边排的寄存器对不上
[maxvertexcount(6)]
void gs_belt(triangle Sheet v[3], uint primitive : SV_PrimitiveID, inout TriangleStream<Belt> out_)
{
    for (uint i = 0; i < 6; i++) {
        Belt b;
        b.at = belt(i), b.kind = i * 10 + primitive, b.number = 70 + i, b.layer = i & 3;
        out_.Append(b);
    }
}
[maxvertexcount(3)]
void gs_order(triangle Sheet v[3], uint primitive : SV_PrimitiveID, inout TriangleStream<Belt> out_)
{
    for (uint i = 0; i < 3; i++) { // 第几个图元画在第几列
        Belt b;
        b.at = float4(primitive * 0.5 - 1 + (i == 1 ? 0.5 : 0), i == 2 ? -1 : 1, 0.5, 1);
        b.kind = v[0].id * 100 + v[1].id * 10 + v[2].id, b.number = primitive, b.layer = 4;
        out_.Append(b);
    }
}
float4 ps_belt(Belt b) : SV_Target { return float4(b.kind.y, b.number, b.layer, 1); }
// 曲面细分（还没做）
struct Corner { float4 at : SV_Position; float2 uv : TEXCOORD0; };
struct Patch { float edges[3] : SV_TessFactor; float inside : SV_InsideTessFactor; float3 extra : EXTRA; };
Patch hs_patch(InputPatch<Corner, 3> v, uint id : SV_PrimitiveID)
{
    Patch p;
    p.edges[0] = v[0].uv.x, p.edges[1] = v[1].uv.x, p.edges[2] = 3;
    p.inside = f[0].x;
    p.extra = v[2].at.xyz + id;
    return p;
}
[domain("tri")] [partitioning("fractional_odd")] [outputtopology("triangle_cw")] [outputcontrolpoints(3)] [patchconstantfunc("hs_patch")] [maxtessfactor(16)]
Corner hs_all(InputPatch<Corner, 3> v, uint i : SV_OutputControlPointID, uint id : SV_PrimitiveID)
{
    Corner o;
    o.at = v[i].at * 2 + v[(i + 1) % 3].at;
    o.uv = v[i].uv + id;
    return o;
}
[domain("tri")]
Corner ds_all(Patch p, float3 where : SV_DomainLocation, const OutputPatch<Corner, 3> v)
{
    Corner o;
    o.at = v[0].at * where.x + v[1].at * where.y + v[2].at * where.z + p.extra.xyzz;
    o.uv = v[0].uv * p.inside + p.edges[1];
    return o;
}
// 问大小：第几级过了界，宽高深答 0（倒数答无穷大）、级数照答
[numthreads(1, 1, 1)]
void cs_sizes(uint3 at : SV_DispatchThreadID)
{
    static const uint levels[4] = { 0, 3, 4, 40 };
    const uint level = levels[at.x & 3];
    uint w, h, d, l;
    float fw, fh, fl;
    plain.GetDimensions(level, w, h, l);
    PUTU(0, uint4(w, h, l, 0));
    layered.GetDimensions(level, w, h, d, l);
    PUTU(1, uint4(w, h, d, l));
    volume.GetDimensions(level, w, h, d, l);
    PUTU(2, uint4(w, h, d, l));
    line1.GetDimensions(level, w, l);
    PUTU(3, uint4(w, l, 0, 0));
    cube.GetDimensions(level, w, h, l);
    PUTU(4, uint4(w, h, l, 0));
    plain.GetDimensions(level, fw, fh, fl);
    PUT(5, float4(fw, fh, fl, 1.0 / fw));
}
// 签名里写了「第几个采样点」、程序没用：多重采样的目标上一个像素跑一回还是四回
struct Idle { float4 at : SV_Position; };
Idle vs_idle(uint v : SV_VertexID)
{
    Idle o;
    o.at = float4(v == 1 ? 3 : -1, v == 2 ? -3 : 1, 0.25, 1);
    return o;
}
float4 ps_idle(float4 at : SV_Position, uint s : SV_SampleIndex) : SV_Target { answer.InterlockedAdd(0, 1); return at; }
float4 ps_busy(float4 at : SV_Position, uint s : SV_SampleIndex) : SV_Target { answer.InterlockedAdd(0, 1); return at + s; }
float4 ps_places_over(float4 at : SV_Position) : SV_Target // 采样点号过了界：答 0
{
    const uint k = (uint)at.x;
    return float4(GetRenderTargetSamplePosition(k * 2), GetRenderTargetSamplePosition(k * 4) + GetRenderTargetSamplePosition(k * 40) * 2);
}

#ifdef FIVE_ONE // 5.1：资源数组、空间、带下标的常量缓冲
Texture2D<float4> pile[8] : register(t0, space1);
SamplerState pens[2] : register(s0, space1);
ConstantBuffer<Item> sets[4] : register(b0, space1);
RWStructuredBuffer<uint> bins[3] : register(u0, space1);
Texture2D<float4> endless[] : register(t0, space2);
[numthreads(4, 1, 1)]
void cs_51(uint3 at : SV_DispatchThreadID)
{
    PUT(0, pile[which].Load(int3(at.x, 0, 0)));
    PUT(1, pile[NonUniformResourceIndex(at.x)].SampleLevel(pens[NonUniformResourceIndex(at.x & 1)], 0.5, 0));
    PUT(2, pile[3].Load(int3(at.x, 1, 0)));
    PUT(3, float4(sets[NonUniformResourceIndex(at.x)].place, sets[1].count));
    PUT(4, endless[NonUniformResourceIndex(at.x + 5)].Load(int3(0, 0, 0)));
    bins[NonUniformResourceIndex(at.x % 3)][at.x] = at.x + 40;
    uint was = bins[1].IncrementCounter();
    InterlockedAdd(bins[2][8], was);
}
#endif
