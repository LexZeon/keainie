// SPDX-License-Identifier: MIT
// 常见的几样用法（v5-76）：比较采样自己挑细节层（SampleCmp）、四个一起比（GatherCmp）、问落在哪一级（CalculateLevelOfDetail）、
// 带计数器的缓冲（Append、Consume、IncrementCounter）、多重采样里问采样点在哪、在别的采样点上算插值、带进位的加减。
// 用 dxc 编：-T ps_6_0、vs_6_0、cs_6_0 -E <入口>
#define RSU "DescriptorTable(SRV(t0, numDescriptors = 3), UAV(u0, numDescriptors = 4)), DescriptorTable(Sampler(s0, numDescriptors = 2)), RootConstants(num32BitConstants = 4, b0), StaticSampler(s2, filter = FILTER_MIN_MAG_MIP_LINEAR, mipLODBias = 1.25)"
Texture2D<float> depths : register(t0);
Texture2DArray<float> layers : register(t1);
Texture2D<float4> steps : register(t2);
SamplerComparisonState closer : register(s0);
SamplerState smooth_one : register(s1);
SamplerState fixed_one : register(s2); // 写死在根签名里的，偏移 1.25
cbuffer Given : register(b0) { float scale; float against; uint given; uint given2; };

struct Way { float4 at : SV_Position; float2 uv : UV; };
[RootSignature(RSU)]
Way vs_usual(uint v : SV_VertexID)
{
    Way w;
    w.at = float4(v == 1 ? 3 : -1, v == 2 ? -3 : 1, 0, 1);
    w.uv = float2(v == 1 ? 2 : 0, v == 2 ? 2 : 0);
    return w;
}
struct Four { float4 a : SV_Target0; float4 b : SV_Target1; float4 c : SV_Target2; };
Four ps_compare(Way w)
{
    Four f;
    float2 uv = w.uv * scale; // 8x8 的画布，16x16 的贴图：scale 是 1 时一步两个纹素，正好第 1 级
    f.a.x = depths.SampleCmp(closer, uv, against);
    f.a.y = layers.SampleCmp(closer, float3(uv, 1), against);
    f.a.z = depths.SampleCmpLevelZero(closer, uv, against);
    f.a.w = depths.SampleCmp(closer, uv, against, int2(1, 0));
    f.b = float4(steps.CalculateLevelOfDetail(smooth_one, uv), steps.CalculateLevelOfDetailUnclamped(smooth_one, uv), steps.Sample(fixed_one, uv).x, steps.SampleLevel(fixed_one, uv, 0.5).x);
    // 第 n 级里全是 n / 8：读出来的就是落在哪一级
    f.c = float4(steps.Sample(smooth_one, uv).x, steps.SampleBias(smooth_one, uv, 0.5).x, steps.SampleLevel(smooth_one, uv, 0.5).x, steps.SampleGrad(smooth_one, uv, ddx(uv), ddy(uv)).x);
    return f;
}
float4 ps_gather(Way w) : SV_Target { return depths.GatherCmp(closer, float2(0.25, 0.25), against) + layers.GatherCmp(closer, float3(0.25, 0.25, 1), against) * 2; }

RWStructuredBuffer<uint> pile : register(u0);
AppendStructuredBuffer<uint> more : register(u1);
ConsumeStructuredBuffer<uint> less : register(u2);
RWByteAddressBuffer answer : register(u3);
[RootSignature(RSU)] [numthreads(16, 1, 1)]
void cs_count(uint i : SV_GroupIndex)
{
    uint a = pile.IncrementCounter();
    pile[a] = 100 + a;
    if (i % 2 == 0) more.Append(1000 + i);
    uint took = less.Consume();
    answer.InterlockedAdd(0, took);
}
[RootSignature(RSU)] [numthreads(1, 1, 1)]
void cs_carry()
{
    uint2 a = uint2(0xffffffff - given, 5), b = uint2(given + 1 + given2, 7);
    answer.Store2(0, AddUint64(a, b));
    answer.Store4(8, msad4(0x01020304 + given, uint2(0x05010203, 0x00ff0a0b), uint4(1, 2, 3, 4)));
    answer.Store4(24, msad4(0x01000304 + given, uint2(0x05010203, 0x00ff0a0b), uint4(1, 2, 3, 4))); // 参考的有一个字节是 0：不算那一个
    answer.Store2(40, AddUint64(uint2(5 + given, 1), uint2(given2 - 2, 2))); // 加 0：和等于原来的数，没有进位
}
[RootSignature(RSU)] [numthreads(4, 1, 1)]
void cs_empty(uint t : SV_GroupIndex) { answer.Store(128 + t * 4, pile.IncrementCounter()); } // 视图没给计数器的：加几回都答 0
RWStructuredBuffer<uint> piles[3] : register(u0); // 一排带计数器的，下标是算出来的；一组里下标要一样（不一样的 WARP 只按头一条道走）
[RootSignature(RSU)] [numthreads(16, 1, 1)]
void cs_count_many(uint3 group : SV_GroupID)
{
    const uint k = (group.x + given) % 3;
    const uint a = piles[k].IncrementCounter();
    piles[k][a] = 200 + a;
}

Texture2DMS<float4> many : register(t0);
float4 ps_places(Way w, uint s : SV_SampleIndex) : SV_Target
{
    return float4(GetRenderTargetSamplePosition(s), GetRenderTargetSampleCount(), many.GetSamplePosition(s).x);
}
float4 ps_eval(Way w, uint s : SV_SampleIndex) : SV_Target
{
    float2 here = EvaluateAttributeAtSample(w.uv, s) * 8, snapped = frac(EvaluateAttributeSnapped(w.uv, int2(4, -4)) * 8);
    return float4(frac(here), snapped.x * 0.5 + snapped.y * 0.25, frac(w.uv.x * 8)); // 最后一个是平常的读：还在像素正中
}
float4 ps_eval_middle(Way w) : SV_Target { return float4(frac(EvaluateAttributeCentroid(w.uv) * 8), 0, 1); }

// —— v5-76 审查出来的几样
TextureCube<float4> box : register(t2); // 第 n 级里全是 n / 8
float4 ps_cube(Way w) : SV_Target
{
    float3 d = float3(1, w.uv * scale * 2 - 1);
    return float4(box.CalculateLevelOfDetail(smooth_one, d), box.CalculateLevelOfDetailUnclamped(smooth_one, d), box.Sample(smooth_one, d).x, box.SampleLevel(smooth_one, d, 0.5).x);
}
Texture2D<min16float> half_depths : register(t0); // 比较的、不比较的混着用同一张
float4 ps_half(Way w) : SV_Target
{
    min16float a = half_depths.SampleCmp(closer, w.uv, against), b = half_depths.SampleLevel(smooth_one, float2(0.1, 0.1), 0);
    min16float c = half_depths.GatherCmp(closer, w.uv, against).x, d = half_depths.Gather(smooth_one, float2(0.1, 0.1)).x + half_depths.Load(int3(0, 0, 0));
    return float4(a, b, c, d);
}
Texture2D<float> deep24 : register(t0), deep16 : register(t1), deep32 : register(t2); // 比较值过了 0 到 1 的界
float4 ps_over(Way w) : SV_Target
{
    return float4(deep24.SampleCmpLevelZero(closer, 0.5, against), deep16.SampleCmpLevelZero(closer, 0.5, against), deep32.SampleCmpLevelZero(closer, 0.5, against),
                  deep24.GatherCmp(closer, 0.5, against).x + 2 * deep16.GatherCmp(closer, 0.5, against).x + 4 * deep32.GatherCmp(closer, 0.5, against).x);
}
#define RSC "DescriptorTable(SRV(t0, numDescriptors = 71)), UAV(u0)"
Buffer<uint> crowd[70] : register(t0); // 类型缓冲多到排过第 64 号
ByteAddressBuffer counted : register(t70);
[RootSignature(RSC)] [numthreads(1, 1, 1)]
void cs_crowd()
{
    uint sum = 0, bytes;
    [unroll] for (uint i = 0; i < 70; i++) sum += crowd[i][0] * (i % 7 + 1);
    counted.GetDimensions(bytes);
    pile[0] = sum, pile[1] = bytes, pile[2] = counted.Load(4);
}
#define RSN "DescriptorTable(SRV(t0)), DescriptorTable(Sampler(s0, space = 1, numDescriptors = 2)), RootConstants(num32BitConstants = 4, b0), UAV(u0)"
SamplerState tastes[2] : register(s0, space1); // 声明了、这一回不去读：程序没设采样器堆，也没设那张表
[RootSignature(RSN)] [numthreads(1, 1, 1)]
void cs_unset()
{
    uint said = 0x600d0;
    if (given) said += (uint)depths.SampleLevel(tastes[given & 1], float2(0.5, 0.5), 0);
    pile[0] = said;
}
#define RSB "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT), DescriptorTable(SRV(t0, numDescriptors = 17))"
StructuredBuffer<uint> lots[17] : register(t0); // 17 个缓冲，又要两个顶点缓冲
struct Both { float4 at : SV_Position; nointerpolation uint4 value : VALUE; };
[RootSignature(RSB)]
Both vs_both(uint v : SV_VertexID, uint a : A, uint b : B)
{
    Both o;
    uint sum = 0;
    [unroll] for (uint i = 0; i < 15; i++) sum += lots[i][1];
    o.at = float4(v == 1 ? 3 : -1, v == 2 ? -3 : 1, 0, 1), o.value = uint4(a, b, lots[16][1], sum + lots[15][1]);
    return o;
}
float4 ps_both(Both i) : SV_Target { return float4(i.value); }
// 「读出来、加一、换成了吗，没换成再读」：三种资源各一个数，带上限（转满了记一笔）
#define RSA "DescriptorTable(UAV(u0, space = 2, numDescriptors = 3)), RootConstants(num32BitConstants = 4, b0)"
RWByteAddressBuffer again_raw : register(u0, space2);
RWBuffer<uint> again_typed : register(u1, space2);
RWTexture2D<uint> again_picture : register(u2, space2);
#define AGAIN(load, exchange, where, bit) \
    n = 0; \
    do { \
        old = load; \
        exchange(where, old, old + 1, got); \
    } while (got != old && ++n < 5000); \
    if (n == 5000) again_raw.InterlockedAdd(4, bit);
[RootSignature(RSA)] [numthreads(64, 1, 1)]
void cs_again(uint i : SV_GroupIndex)
{
    if (given) { // 第二次：另两个数抄出来
        if (!i) again_raw.Store2(16, uint2(again_typed[0], again_picture[uint2(0, 0)]));
        return;
    }
    uint old, got, n;
    AGAIN(again_raw.Load(0), again_raw.InterlockedCompareExchange, 0, 1)
    AGAIN(again_typed[0], InterlockedCompareExchange, again_typed[0], 1024)
    AGAIN(again_picture[uint2(0, 0)], InterlockedCompareExchange, again_picture[uint2(0, 0)], 1048576)
}
// 自己写的自己马上读（中间没有屏障）：D3D 保证读得到，Metal 的纹理写要隔一道 fence 才看得到。每条线程只碰自己那一格，一样一个答案
#define RSO "DescriptorTable(UAV(u0, space = 3, numDescriptors = 6))"
RWByteAddressBuffer own_answer : register(u0, space3);
RWBuffer<uint> own_typed : register(u1, space3);
RWTexture2D<uint> own_picture : register(u2, space3);
RWTexture2D<float4> own_colors : register(u3, space3);
RWTexture2DArray<float> own_layers : register(u4, space3);
RWTexture3D<uint> own_volume : register(u5, space3);
[RootSignature(RSO)] [numthreads(8, 1, 1)]
void cs_own(uint i : SV_GroupIndex)
{
    uint n, was, at = i * 36;
    own_picture[uint2(i, 0)] = 5 + i;
    own_answer.Store(at, own_picture[uint2(i, 0)]);
    [loop] for (n = 0; n < 3 + (i & 3); n++) own_typed[i] = own_typed[i] + 2;
    own_answer.Store(at + 4, own_typed[i]);
    own_colors[uint2(i, 1)] = float4(i, 1, 2, 3) * 0.25;
    [loop] for (n = 0; n < 2; n++) own_colors[uint2(i, 1)] = own_colors[uint2(i, 1)].yzwx + 0.5;
    own_answer.Store(at + 8, (uint)dot(own_colors[uint2(i, 1)], float4(4, 40, 400, 4000)));
    if (i & 1) own_layers[uint3(i, 0, 1)] = i + 0.5; // 两条路，只有一条写了
    own_answer.Store(at + 12, (uint)(own_layers[uint3(i, 0, 1)] * 2));
    own_picture[uint2(i, 1)] = 10 * i; // 写了接着做原子加
    InterlockedAdd(own_picture[uint2(i, 1)], 3, was);
    own_answer.Store(at + 16, was * 1000 + own_picture[uint2(i, 1)]);
    own_volume[uint3(i, 1, 1)] = 7 + i;
    own_volume[uint3(i, 1, 0)] = own_volume[uint3(i, 1, 1)] * 2;
    own_answer.Store(at + 20, own_volume[uint3(i, 1, 0)]);
    [loop] for (n = 0; n < 60; n++) { // 写到够了为止；一直读到旧的就转满 60 回
        if (own_picture[uint2(i, 3)] >= 5 + i) break;
        own_picture[uint2(i, 3)] = n + 1;
    }
    own_answer.Store(at + 24, n);
    own_picture[uint2(i, 2)] = i * 11; // 隔着组内屏障，别人写的也读得到
    own_typed[8 + i] = i * 13;
    AllMemoryBarrierWithGroupSync();
    own_answer.Store(at + 28, own_picture[uint2((i + 1) % 8, 2)] * 1000 + own_typed[8 + (i + 3) % 8]);
    AllMemoryBarrierWithGroupSync();
    own_picture[uint2(i, 2)] = own_picture[uint2(i, 2)] + 1;
    own_answer.Store(at + 32, own_picture[uint2(i, 2)]);
}
// 同一件事，没有分支、没有循环的（翻译器里走的是另一条路）；一排里的、别的贴图夹在中间读的
#define RSP "DescriptorTable(UAV(u0, space = 3, numDescriptors = 6), SRV(t0, space = 3), UAV(u0, space = 4, numDescriptors = 2))"
Buffer<uint> own_quiet : register(t0, space3);
RWTexture2D<uint> own_pair[2] : register(u0, space4);
[RootSignature(RSP)] [numthreads(8, 1, 1)]
void cs_own_straight(uint i : SV_GroupIndex)
{
    uint was, at = i * 36;
    own_picture[uint2(i, 0)] = 5 + i;
    own_answer.Store(at, own_picture[uint2(i, 0)]);
    own_typed[i] = 3 * i + 1;
    own_answer.Store(at + 4, own_typed[i]);
    own_picture[uint2(i, 1)] = 10 * i; // 写了接着做原子加
    InterlockedAdd(own_picture[uint2(i, 1)], 3, was);
    own_answer.Store(at + 8, was * 1000 + own_picture[uint2(i, 1)]);
    own_volume[uint3(i, 1, 1)] = 7 + i;
    own_answer.Store(at + 12, own_volume[uint3(i, 1, 1)]);
    own_pair[0][uint2(i, 0)] = 100 + i; // 中间读的是同一排的另一张
    own_answer.Store(at + 16, own_pair[1][uint2(i, 0)]);
    own_answer.Store(at + 20, own_pair[0][uint2(i, 0)]);
}
#ifdef HEAP
// 从描述符堆里直接取的（着色器模型 6.6），第几格照上面那张表排
[RootSignature("RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED)")] [numthreads(8, 1, 1)]
void cs_own_heap(uint i : SV_GroupIndex)
{
    RWByteAddressBuffer said = ResourceDescriptorHeap[0];
    RWTexture2D<uint> one = ResourceDescriptorHeap[2], two = ResourceDescriptorHeap[7];
    Buffer<uint> quiet = ResourceDescriptorHeap[6];
    const uint at = i * 36;
    one[uint2(i, 2)] = 40 + i; // 中间读一张只读的
    said.Store(at + 24, quiet[i]);
    said.Store(at + 28, one[uint2(i, 2)]);
    one[uint2(i, 3)] = 70 + i; // 中间读另一张可读写的
    said.Store(at + 32, two[uint2(i, 1)] * 1000 + one[uint2(i, 3)]);
}
#endif
// 每条线程在自己那一格上来回做，上万条线程一起，没有屏障、没有循环，写的数不靠读到的：数「答得不对的」有几回，都该是 0。
// 只有几条线程时看不出来：Metal 上有的写法几万次才错一次
#define RST "DescriptorTable(UAV(u0, space = 5, numDescriptors = 15))"
RWByteAddressBuffer turns_wrong : register(u0, space5);
RWBuffer<uint> turns_typed : register(u1, space5);
RWTexture2D<uint> turns_picture : register(u2, space5);
#define EIGHT [unroll] for (uint k = 0; k < 8; k++)
#define TURNS(cell, first) \
    { EIGHT { InterlockedAdd(cell, 1); bad[first] += cell != k + 1; } } /* 原子、读 */ \
    { EIGHT { cell = k * 3; InterlockedAdd(cell, 1); bad[first + 1] += cell != k * 3 + 1; } } /* 写、原子、读 */ \
    { EIGHT { cell = 100 + k; bad[first + 2] += cell != 100 + k; } } /* 写、读，紧跟着又写 */ \
    { EIGHT { InterlockedExchange(cell, 200 + k, was); bad[first + 3] += was != (k ? 299 + k : 107); cell = 300 + k; } } /* 原子、写 */ \
    { EIGHT { was = cell; InterlockedAdd(cell, 1); bad[first + 4] += was != 307 + k; } } /* 读、原子 */
[RootSignature(RST)] [numthreads(64, 1, 1)]
void cs_own_turns(uint t : SV_DispatchThreadID)
{
    uint bad[10] = { 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 }, was;
    const uint2 at = uint2(t % 64, t / 64);
    TURNS(turns_picture[at], 0)
    TURNS(turns_typed[t], 5)
    [unroll] for (uint n = 0; n < 10; n++) turns_wrong.InterlockedAdd(4 * n, bad[n]);
}
RWTexture2D<uint> turns_quiet : register(u4, space5); // 这两样上没有原子
RWBuffer<uint> turns_quiet_typed : register(u5, space5);
[RootSignature(RST)] [numthreads(8, 1, 1)]
void cs_own_turns_quiet(uint t : SV_DispatchThreadID)
{
    uint wrong[2] = { 0, 0 };
    const uint2 at = uint2(t % 64, t / 64);
    { EIGHT { turns_quiet[at] = k + 1; wrong[0] += turns_quiet[at] != k + 1; } }
    { EIGHT { turns_quiet_typed[t] = k + 1; wrong[1] += turns_quiet_typed[t] != k + 1; } }
    turns_wrong.InterlockedAdd(56, wrong[0]);
    turns_wrong.InterlockedAdd(60, wrong[1]);
}
RWTexture2D<uint> turns_rows[2] : register(u6, space5); // 按算出来的下标挑
RWTexture2D<uint> turns_calm[2] : register(u8, space5); // 也是，不做原子
// 八条线程抢着给同一格加 1：读出来、换、没换成再读。读到的要是一直是旧的就换不成，六十回还没成算错
#define TAKE_TURNS(cell, wrong) \
    { [loop] for (n = 0; n < 60; n++) { x = cell; InterlockedCompareExchange(cell, x, x + 1, was); if (was == x) break; } wrong += n == 60; }
[RootSignature(RST)] [numthreads(8, 1, 1)]
void cs_own_turns_rows(uint t : SV_DispatchThreadID)
{
    uint wrong[6] = { 0, 0, 0, 0, 0, 0 }, x, was, n;
    const uint2 at = uint2(t % 64, t / 64), shared_ = uint2(t / 8 % 64, t / 512);
    const uint pick = turns_wrong.Load(252); // 是 0，编译器不知道
    { EIGHT { InterlockedAdd(turns_rows[pick][at], 1); wrong[0] += turns_rows[pick][at] != k + 1; } }
    TAKE_TURNS(turns_rows[pick + 1][shared_], wrong[1])
    if (t < 8192) { EIGHT { // 读到的数判过一个分支，可是写在分支合拢以后，不管判的结果都要写。用上半张
        x = turns_quiet[at], n = 0;
        [branch] if (x == 5) n = turns_wrong.Load(248) + 1;
        turns_quiet[at] = k + 1;
        wrong[2] += (k && x != k) + (n > 1);
    } }
    if (t < 8192) { EIGHT { // 走一边，写的数靠读到的；走的都是另一边：那也要等读到了再写
        x = turns_quiet[at], n = 7;
        [branch] if (turns_wrong.Load(248)) n = x + turns_wrong.Load(244);
        turns_quiet[at] = n + k;
        wrong[5] += k && x != 6 + k;
    } }
    if (t < 1024) { // 一个循环读一行，另一个循环清掉：两个循环里的坐标不是同一个数。用下半张
        const uint2 row = uint2(t % 8 * 8, 128 + t / 8);
        [loop] for (n = 0; n < 8; n++) turns_quiet[row + uint2(n, 0)] = n + t;
        x = 0;
        [loop] for (n = 0; n < 8; n++) x += turns_quiet[row + uint2(n, 0)];
        [loop] for (n = 0; n < 8; n++) turns_quiet[row + uint2(n, 0)] = 1000;
        wrong[3] += x != 28 + 8 * t;
    }
    { EIGHT { // 两张都写了，再两张都读：隔了一张不等于另一张也隔了
        turns_calm[pick][at] = k + 1, turns_calm[pick + 1][at] = k + 2;
        wrong[4] += turns_calm[pick][at] != k + 1;
        wrong[4] += turns_calm[pick + 1][at] != k + 2;
    } }
    [unroll] for (uint i = 0; i < 4; i++) turns_wrong.InterlockedAdd(64 + 4 * i, wrong[i]);
    turns_wrong.InterlockedAdd(92, wrong[4]);
    turns_wrong.InterlockedAdd(124, wrong[5]);
}
// 一组八条线程都加同一格，隔了组屏障，由头一条写：别人的加也要先落地，不只是它自己那次。写的数是它自己那次的答案再加一个常数。
// 拿再加一次答回来的数核对，不另外读：读一下就会把前面的都等齐，看不出写的时候等没等。只做一回，不转八圈：第二圈的写会替头一圈的隔（下面 cs_own_turns_last 也是）。
// APART：等齐和栅栏分成两句写，意思一样
#ifdef APART
#define TOGETHER DeviceMemoryBarrier(); GroupMemoryBarrierWithGroupSync();
#else
#define TOGETHER AllMemoryBarrierWithGroupSync();
#endif
groupshared uint turns_put;
[RootSignature(RST)] [numthreads(8, 1, 1)]
void cs_own_turns_group(uint t : SV_DispatchThreadID)
{
    uint old;
    const uint2 at = uint2(t / 8 % 64, t / 512);
    InterlockedAdd(turns_quiet[at], 1, old);
    TOGETHER
    if (t % 8 == 0) turns_quiet[at] = turns_put = old + 1000;
    TOGETHER
    InterlockedAdd(turns_quiet[at], 1, old);
    const uint wrong = old - turns_put > 7;
#ifdef APART
    turns_wrong.InterlockedAdd(128, wrong);
#else
    turns_wrong.InterlockedAdd(96, wrong);
#endif
}
// 循环里加四格，出来以后写头一格，写的数靠的是最后一次的答案：头一次的也要先落地。一条线程四格，只派四千条线程（probe.cpp）
[RootSignature(RST)] [numthreads(8, 1, 1)]
void cs_own_turns_last(uint t : SV_DispatchThreadID)
{
    uint old, first;
    const uint2 row = uint2(t % 16 * 4, t / 16);
    [loop] for (uint n = 0; n < 4; n++) InterlockedAdd(turns_quiet[row + uint2(n, 0)], 1, old);
    turns_quiet[row] = old + 1000;
    InterlockedAdd(turns_quiet[row], 1, first);
    turns_wrong.InterlockedAdd(100, first != old + 1000);
}
// 读一格、再写同一格，写的数看着是拿读到的算的，其实消得掉（mad(x, -1, 5) + x 就是 5）：编译器折成常数以后，写就不用等那次读，会跑到读前面。
// mad、max、min 在 DXIL 里是不透明的调用，dxc 自己不折。七样：乘加、取大、取小、连着读两次相减、小数乘加、小数连乘两回很小的数、写的坐标消得掉
groupshared uint turns_between[64];
#define CANCELS(slot, cell, value) { EIGHT { x = cell; cell = value; wrong[slot] += k && x != 4 + k; } }
[RootSignature(RST)] [numthreads(64, 1, 1)]
void cs_own_turns_cancel(uint t : SV_DispatchThreadID, uint i : SV_GroupIndex)
{
    uint wrong[7] = { 0, 0, 0, 0, 0, 0, 0 }, x, y;
    const uint2 at = uint2(t % 64, t / 64);
    CANCELS(0, turns_calm[0][at], mad(x, 0xffffffffu, 5 + k) + x)
    CANCELS(1, turns_calm[0][at], max(x, 0u) - x + 5 + k)
    CANCELS(2, turns_calm[0][at], (min(x, 0xffffffffu) ^ x) + 5 + k)
    { EIGHT { x = turns_calm[0][at], turns_between[i] = k, y = turns_calm[0][at]; turns_calm[0][at] = y - x + 5 + k; wrong[3] += k && x != 4 + k; } }
    CANCELS(4, turns_calm[0][at], (uint)(mad((float)x, -1.0, 5.0 + k) + (float)x))
    CANCELS(5, turns_calm[0][at], (uint)((float)x * 1e-30 * 1e-30) + 5 + k)
    CANCELS(6, turns_calm[0][uint2(mad(x, 0xffffffffu, at.x) + x, at.y)], 5 + k)
    [unroll] for (uint n = 0; n < 7; n++) turns_wrong.InterlockedAdd(200 + 4 * n, wrong[n]);
}
// 写明全局一致的，在循环里一遍遍读、等它变：读到的要是一直是旧数，就永远等不到。为了答案是定死的，由这条线程自己从另一个视图写同一块内存；
// 一共转一百圈，转满了还没等到的算错。别的组写、这一组等的，先后不定死，放在 native.mm 里跑（poll.hlsl）
globallycoherent RWTexture2D<uint> wait_page : register(u4, space5);
globallycoherent RWByteAddressBuffer wait_raw : register(u12, space5);
RWByteAddressBuffer wait_raw_too : register(u13, space5);  // 和 u12 是同一块
RWTexture2D<uint> wait_page_too : register(u14, space5);   // 和 u4 是同一张
[RootSignature(RST)] [numthreads(64, 1, 1)]
void cs_far_wait(uint t : SV_DispatchThreadID)
{
    uint n;
    const uint2 at = uint2(t % 64, t / 64);
    wait_raw.Store(4 * t, 0);
    [loop] for (n = 0; n < 100; n++) {
        wait_raw_too.Store(4 * t, n);
        if (wait_raw.Load(4 * t) >= 5) break;
    }
    turns_wrong.InterlockedAdd(228, n == 100);
    wait_page[at] = 0;
    [loop] for (n = 0; n < 100; n++) {
        wait_page_too[at] = n;
        if (wait_page[at] >= 5) break;
    }
    turns_wrong.InterlockedAdd(232, n == 100);
}
// 队列：这一项准备好了才看下一项。地址有时变、有时不变；不变的那几圈也要真的再读
[RootSignature(RST)] [numthreads(64, 1, 1)]
void cs_far_queue(uint t : SV_DispatchThreadID)
{
    uint n, next = 0;
    [unroll] for (uint i = 0; i < 8; i++) wait_raw.Store(4 * (t * 8 + i), 0);
    [loop] for (n = 0; n < 200 && next < 8; n++) {
        wait_raw_too.Store(4 * (t * 8 + next), n % 5 == 4);
        if (wait_raw.Load(4 * (t * 8 + next))) next++;
    }
    turns_wrong.InterlockedAdd(240, next != 8);
}
#ifdef FAR
// 写明全局一致的（globallycoherent）：每组写自己那 64 格、数一下是第几个写完的，最后写完的那组把别人写的全读一遍（单遍生成 mip 的常见写法）。
// FAR 1 是写完隔一道设备一级的栅栏，2 是只等自己那一组（那种着色器就是这么写的），3 同 2，资源从描述符堆里取。
// FAR 4 一道屏障都没有：两条不同组的线程共用一个数，各写自己那格、加一下，后到的读先到的写的（从叶子往上建包围盒树的常见写法）
#if FAR == 3
#define FAR_ROOT "RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED)"
#else
#define FAR_ROOT RST
globallycoherent RWTexture2D<uint> far_page : register(u4, space5);
globallycoherent RWByteAddressBuffer far_raw : register(u12, space5);
#endif
groupshared uint far_last;
[RootSignature(FAR_ROOT)] [numthreads(8, 8, 1)]
void cs_far(uint3 t : SV_DispatchThreadID, uint i : SV_GroupIndex)
{
#if FAR == 3
    RWByteAddressBuffer said = ResourceDescriptorHeap[0];
    globallycoherent RWTexture2D<uint> far_page = ResourceDescriptorHeap[4];
    globallycoherent RWByteAddressBuffer far_raw = ResourceDescriptorHeap[12];
#else
    RWByteAddressBuffer said = turns_wrong;
#endif
    const uint mine = t.y * 64 + t.x;
    far_page[t.xy] = FAR * 65536 + mine;
    far_raw.Store(mine * 4, FAR * 65536 + mine);
#if FAR == 4
    uint order;
    far_raw.InterlockedAdd(65536 + 4 * (mine % 8192), 1, order);
    if (order) {
        const uint other = mine ^ 8192;
        said.InterlockedAdd(188, far_page[uint2(other % 64, other / 64)] != FAR * 65536 + other);
        said.InterlockedAdd(192, far_raw.Load(other * 4) != FAR * 65536 + other);
        said.InterlockedAdd(196, 1);
    }
    return;
#endif
#if FAR == 1
    DeviceMemoryBarrier();
#endif
    GroupMemoryBarrierWithGroupSync();
    if (i == 0) {
        uint nth;
        said.InterlockedAdd(148 + 4 * FAR, 1, nth);
        far_last = nth % 256 == 255;
    }
    GroupMemoryBarrierWithGroupSync();
    if (far_last) {
        uint wrong[2] = { 0, 0 };
        [loop] for (uint n = i; n < 16384; n += 64) {
            wrong[0] += far_page[uint2(n % 64, n / 64)] != FAR * 65536 + n;
            wrong[1] += far_raw.Load(n * 4) != FAR * 65536 + n;
        }
        said.InterlockedAdd(156 + 8 * FAR, wrong[0]);
        said.InterlockedAdd(160 + 8 * FAR, wrong[1]);
    }
}
#endif
#ifdef TURNS_HEAP
[RootSignature("RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED)")] [numthreads(8, 1, 1)]
void cs_own_turns_heap(uint t : SV_DispatchThreadID)
{
    RWByteAddressBuffer said = ResourceDescriptorHeap[0];
    const uint pick = 6 + said.Load(252);
    RWTexture2D<uint> one = ResourceDescriptorHeap[pick], two = ResourceDescriptorHeap[pick + 1];
    uint wrong[2] = { 0, 0 }, x, was, n;
    const uint2 at = uint2(t % 64, t / 64), shared_ = uint2(t / 8 % 64, 128 + t / 512);
    { EIGHT { InterlockedAdd(one[at], 1); wrong[0] += one[at] != k + 9; } } // 接着上一个着色器加的
    TAKE_TURNS(two[shared_], wrong[1])
    said.InterlockedAdd(80, wrong[0]);
    said.InterlockedAdd(84, wrong[1]);
    RWTexture2D<uint64_t> deep = ResourceDescriptorHeap[pick - 3]; // 当 64 位看的那张，前面的着色器最多写到 50
    uint far = 0;
    { EIGHT { InterlockedMax(deep[at], uint64_t(k + 100) << 32 | 7); far += (uint)(deep[at] >> 32) != k + 100; } }
    said.InterlockedAdd(120, far);
}
#endif
#ifdef WIDE_HEAP
// 描述符堆里取的资源上的 64 位取大、取小（可选能力 AtomicInt64OnDescriptorHeapResourceSupported）：二维的、带数组层的、类型缓冲、每条线程各挑各的，
// 还有原始缓冲、结构缓冲。答案由另一条命令拷回去看；这里读一格出来，是隔着组屏障看别人写的
[RootSignature("RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED)")] [numthreads(64, 1, 1)]
void cs_wide_heap(uint t : SV_DispatchThreadID)
{
    RWByteAddressBuffer said = ResourceDescriptorHeap[0];
    const uint base = said.Load(252);
    RWTexture2D<uint64_t> flat = ResourceDescriptorHeap[base + 1];
    RWTexture2DArray<uint64_t> layers = ResourceDescriptorHeap[base + 2];
    RWBuffer<uint64_t> typed = ResourceDescriptorHeap[base + 3];
    RWTexture2D<uint64_t> either = ResourceDescriptorHeap[NonUniformResourceIndex(base + 4 + t % 2)];
    RWStructuredBuffer<uint64_t> items = ResourceDescriptorHeap[base + 6];
    if (t < 4) flat[uint2(t, 1)] = ~0ull, typed[4 + t] = ~0ull, items[4 + t] = ~0ull, said.Store<uint64_t>(32 + 8 * t, ~0ull);
    AllMemoryBarrierWithGroupSync();
    const uint64_t big = uint64_t(t * 3) << 32 | (100 - t), small = uint64_t(90 - t) << 32 | t;
    InterlockedMax(flat[uint2(t % 4, 0)], big);
    InterlockedMin(flat[uint2(t % 4, 1)], small);
    InterlockedMax(layers[uint3(t % 4, 0, t / 4 % 2)], big);
    InterlockedMax(typed[t % 4], big);
    InterlockedMin(typed[4 + t % 4], small);
    InterlockedMax(either[uint2(t / 2 % 4, 0)], big);
    InterlockedMax(items[t % 4], big);
    InterlockedMin(items[4 + t % 4], small);
    said.InterlockedMax64(8 * (t % 4), big);
    said.InterlockedMin64(32 + 8 * (t % 4), small);
    AllMemoryBarrierWithGroupSync();
    if (t < 4) said.Store<uint64_t>(64 + 8 * t, flat[uint2(3 - t, 0)]);
}
// 一个着色器里两种 64 位原子，做在不同的格子上：同一项里挨着的两个字段、堆里两个不同的缓冲
[RootSignature("RootFlags(CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED)")] [numthreads(64, 1, 1)]
void cs_wide_fields(uint t : SV_DispatchThreadID)
{
    RWByteAddressBuffer raw = ResourceDescriptorHeap[0];
    RWStructuredBuffer<uint64_t> items = ResourceDescriptorHeap[6];
    const uint64_t mix = uint64_t(0x89abcdefu * (t + 1)) << 32 | (0xfedcba98u - t * 0x01234567u);
    const uint row = t % 4 * 16;
    raw.InterlockedAdd64(row, mix);
    raw.InterlockedOr64(row + 8, mix & 0x1111222244448888ull);
    InterlockedXor(items[t % 8], mix);
}
#endif
#ifdef WIDE_BUFFERS
// 缓冲上的 64 位原子，不要原值的（着色器模型 6.6 说根描述符上的必须有）：一格一种做法，六十四条线程抢同一格
RWByteAddressBuffer wide_raw : register(u0, space5);
RWStructuredBuffer<uint64_t> wide_items : register(u1, space5);
[RootSignature("UAV(u0, space = 5), UAV(u1, space = 5)")] [numthreads(64, 1, 1)]
void cs_wide_buffers(uint t : SV_DispatchThreadID)
{
    const uint64_t mix = uint64_t(0x89abcdefu * (t + 1)) << 32 | (0xfedcba98u - t * 0x01234567u); // 两半都进位、都不一样
    if (t == 0) wide_raw.Store<uint64_t>(8, 0), wide_raw.Store<uint64_t>(24, 0), wide_items[1] = 0, wide_items[3] = 0; // 取或、取大从 0 起，别的从全 1 起
    AllMemoryBarrierWithGroupSync();
    wide_raw.InterlockedAdd64(0, mix);
    wide_raw.InterlockedOr64(8, mix & 0x1111222244448888ull);
    wide_raw.InterlockedXor64(16, mix);
    wide_raw.InterlockedMax64(24, mix);
    wide_raw.InterlockedMin64(32, mix);
    wide_raw.InterlockedAnd64(40, mix | 0xf0f0f0f00f0f0f0full);
    wide_raw.InterlockedAdd64(48, 0x190000000ull); // 大家加的一样多：苹果的编译器会合成一次做，答回来的原值当成全组一样，进位就错
    InterlockedAdd(wide_items[0], mix);
    InterlockedOr(wide_items[1], mix & 0x8888444422221111ull);
    InterlockedXor(wide_items[2], mix);
    InterlockedMax(wide_items[3], mix);
    InterlockedMin(wide_items[4], mix);
    InterlockedAnd(wide_items[5], mix | 0x0f0f0f0ff0f0f0f0ull);
}
// 同一格上先取小、大家都到齐了再加：Metal 没有整个的 64 位加，要拆成两半做；中间隔着组屏障，两种不会同时做，拆开也对
[RootSignature("UAV(u0, space = 5), UAV(u1, space = 5)")] [numthreads(64, 1, 1)]
void cs_wide_mixed(uint t : SV_DispatchThreadID)
{
    const uint64_t mix = uint64_t(0x89abcdefu * (t + 1)) << 32 | (0xfedcba98u - t * 0x01234567u);
    wide_raw.InterlockedMin64(0, mix);
    AllMemoryBarrierWithGroupSync();
    wide_raw.InterlockedAdd64(0, mix);
}
#endif
#ifdef TURNS64
RWTexture2D<uint64_t> turns_wide : register(u3, space5); // 64 位的取大取小（着色器模型 6.6）不答原值
RWTexture2D<uint64_t> turns_wide_rows[2] : register(u10, space5);
#define HIGH(n) (uint64_t(n) << 32)
[RootSignature(RST)] [numthreads(64, 1, 1)]
void cs_own_turns64(uint t : SV_DispatchThreadID)
{
    uint bad[8] = { 0, 0, 0, 0, 0, 0, 0, 0 }, was, n;
    const uint2 at = uint2(t % 64, t / 64), next = uint2(t % 64, (t / 64) ^ 1);
    { EIGHT { InterlockedMax(turns_wide[at], HIGH(k + 1) | 7); bad[0] += (uint)(turns_wide[at] >> 32) != k + 1; } }
    { EIGHT { InterlockedMax(turns_wide[at], HIGH(10 + k)); InterlockedMax(turns_wide[next], HIGH(1)); bad[1] += (uint)(turns_wide[at] >> 32) != 10 + k; } } // 中间写了别处（写小的，不算数）
    { EIGHT { InterlockedMin(turns_wide[at], HIGH(9 - k)); bad[2] += (uint)(turns_wide[at] >> 32) != 9 - k; } }
    { EIGHT { was = (uint)(turns_wide[at] >> 32); InterlockedMax(turns_wide[at], HIGH(20 + k)); bad[3] += was != (k ? 19 + k : 2); } }
    { EIGHT { turns_wide[at] = HIGH(50); InterlockedMax(turns_wide[at], HIGH(5)); turns_wide[at] = HIGH(k + 1); bad[4] += (uint)(turns_wide[at] >> 32) != k + 1; } } // 本来就够大，取大不起作用
    { EIGHT { turns_wide[at] = HIGH(50); InterlockedMax(turns_wide[at], HIGH(5)); was = (uint)(turns_wide[at] >> 32); turns_wide[at] = HIGH(k + 1); bad[5] += was != 50 || (uint)(turns_wide[at] >> 32) != k + 1; } } // 中间读过一次
    InterlockedMax(turns_wide_rows[0][at], HIGH(9)); // 点名做原子，按算出来的下标读
    bad[6] += (uint)(turns_wide_rows[turns_wrong.Load(252)][at] >> 32) != 9;
    { EIGHT { InterlockedMax(turns_wide_rows[turns_wrong.Load(252)][at], HIGH(20 + k)); bad[7] += (uint)(turns_wide_rows[turns_wrong.Load(252)][at] >> 32) != 20 + k; } } // 原子也按下标挑
    [unroll] for (n = 0; n < 4; n++) turns_wrong.InterlockedAdd(40 + 4 * n, bad[n]);
    turns_wrong.InterlockedAdd(88, bad[4]);
    turns_wrong.InterlockedAdd(104, bad[5]);
    turns_wrong.InterlockedAdd(112, bad[6]);
    turns_wrong.InterlockedAdd(116, bad[7]);
}
// 先看一眼，高半截比它小才写：第二回正好相等，不许再写，低半截留的是头一回的。写完由下一个着色器看：在这里读，就会等它落地
[RootSignature(RST)] [numthreads(64, 1, 1)]
void cs_own_turns_look(uint t : SV_DispatchThreadID)
{
    const uint2 at = uint2(t % 64, t / 64);
    const uint none = turns_wrong.Load(252); // 是 0，编译器不知道
    EIGHT {
        const uint high = 200 + k + none; // 比的和写的是同一个数，翻译器才认得出「只为省事先看一眼」
        [loop] for (uint n = 1; n < 3; n++)
            if ((uint)(turns_wide[at] >> 32) < high) InterlockedMax(turns_wide[at], uint64_t(high) << 32 | n);
    }
    // 取大、取小接着做，后面还要写另一张：先取到 100，再取小到 50。取小以前要是先看一眼、看到的是旧的 50，就会当成不用做了，留下 100
    EIGHT {
        InterlockedMax(turns_wide_rows[0][at], HIGH(100));
        InterlockedMin(turns_wide_rows[none][at], HIGH(50)); // 第几张先读好：中间夹一次读，取大就来得及落地了
        turns_wide_rows[1][at] = HIGH(k);
    }
}
[RootSignature(RST)] [numthreads(64, 1, 1)]
void cs_own_turns_seen(uint t : SV_DispatchThreadID)
{
    turns_wrong.InterlockedAdd(108, turns_wide[uint2(t % 64, t / 64)] != (HIGH(207) | 1));
    turns_wrong.InterlockedAdd(148, turns_wide_rows[0][uint2(t % 64, t / 64)] != HIGH(50));
}
// 缓冲上的 64 位：取大、写了再取大，做完自己马上读；循环里「读出来，不够大就取大，再读」，第二圈就该出来。加（低半截要进位）另放一个着色器：
// Metal 没有整个的 64 位加，拆成两半做，同一格上又取大又加的我们照实报做不了
RWByteAddressBuffer turns_raw : register(u12, space5);
[RootSignature(RST)] [numthreads(64, 1, 1)]
void cs_own_turns_raw64(uint t : SV_DispatchThreadID)
{
    uint bad[3] = { 0, 0, 0 }, n;
    const uint at = 8 * t;
    turns_raw.Store<uint64_t>(at, 0);
    { EIGHT { turns_raw.InterlockedMax64(at, HIGH(k + 1) | 7); bad[0] += turns_raw.Load<uint64_t>(at) != (HIGH(k + 1) | 7); } }
    { EIGHT { turns_raw.Store<uint64_t>(at, HIGH(50)); turns_raw.InterlockedMax64(at, HIGH(60 + k)); bad[1] += turns_raw.Load<uint64_t>(at) != HIGH(60 + k); } }
    { EIGHT {
        [loop] for (n = 0; n < 60; n++) {
            if ((uint)(turns_raw.Load<uint64_t>(at) >> 32) >= 1000 + k) break;
            turns_raw.InterlockedMax64(at, HIGH(1000 + k));
        }
        bad[2] += n != 1;
    } }
    turns_wrong.InterlockedAdd(132, bad[0]);
    turns_wrong.InterlockedAdd(136, bad[1]);
    turns_wrong.InterlockedAdd(144, bad[2]);
}
[RootSignature(RST)] [numthreads(64, 1, 1)]
void cs_own_turns_add64(uint t : SV_DispatchThreadID)
{
    uint bad = 0;
    uint64_t want = 0;
    turns_raw.Store<uint64_t>(8 * t, 0);
    EIGHT { turns_raw.InterlockedAdd64(8 * t, HIGH(1) | 0x90000000u); want += HIGH(1) | 0x90000000u; bad += turns_raw.Load<uint64_t>(8 * t) != want; }
    turns_wrong.InterlockedAdd(140, bad);
}
// 先看一眼、够大了就不写：六十四位的读要是分两次读，别的线程的取大插进来，看到的是新的高半截加旧的低半截，比哪个真有过的数都大，该写的就漏了。
// TEAR 0 填好起始值，1 两百五十六条线程抢着取大，2 数最后不是最大那个数的格子
#ifdef TEAR
[RootSignature(RST)] [numthreads(32, 1, 1)]
void cs_own_turns_tear(uint t : SV_DispatchThreadID)
{
    const uint64_t mine = HIGH(2) + t;
#if TEAR == 1
    [loop] for (uint n = 0; n < 16384; n++) {
        const uint64_t old = turns_raw.Load<uint64_t>(n * 8);
        if (old < mine) turns_raw.InterlockedMax64(n * 8, mine);
    }
#else
    uint wrong = 0;
    [loop] for (uint n = t; n < 16384; n += 256) {
#if TEAR == 0
        turns_raw.Store<uint64_t>(n * 8, HIGH(1) | 0xffffffffu);
#else
        wrong += turns_raw.Load<uint64_t>(n * 8) != HIGH(2) + 255;
#endif
    }
    turns_wrong.InterlockedAdd(236, wrong);
#endif
}
#endif
#endif
// 剪裁距离占两行：顶点着色器分两项写，几何着色器当一个数组读、按算出来的行号读，像素着色器也当数组读。切的边都在像素中间
struct Cut { float4 at : SV_Position; float4 clips : SV_ClipDistance0; float4 more : SV_ClipDistance1; };
struct Cuts { float4 at : SV_Position; float4 clips[2] : SV_ClipDistance; };
Cut vs_rows(uint v : SV_VertexID)
{
    Cut o;
    const float2 p = float2(v == 1 ? 3 : -1, v == 2 ? -3 : 1);
    o.at = float4(p, 0.25, 1), o.clips = float4(p.x + 0.5, 1, 2, p.y + 0.75), o.more = float4(0.75 - p.x, 3, 0.75 - p.y, 4);
    return o;
}
[maxvertexcount(3)]
void gs_rows(triangle Cuts v[3], inout TriangleStream<Cut> out_)
{
    for (uint i = 0; i < 3; i++) {
        float4 rows[2];
        for (uint row = 0; row < 2; row++) rows[row] = v[i].clips[row], rows[row].y += v[i].clips[1 - row].w;
        Cut c = { v[i].at, rows[0], rows[1] };
        out_.Append(c);
    }
}
// 出的时候也当一个数组：规格说两行都剪，软件渲染器只剪了头一行，所以只记不比
[maxvertexcount(3)]
void gs_rows_out(triangle Cuts v[3], inout TriangleStream<Cuts> out_)
{
    for (uint i = 0; i < 3; i++) out_.Append(v[i]);
}
float4 ps_rows(Cuts p) : SV_Target { return float4(p.clips[0].xy, p.clips[1].xy); }
// —— v5-77 审查控制流时挑出来的：四条线程一个波，每条线程答 32 字节
#define RSL "UAV(u0, space = 5), SRV(t0, space = 5)"
RWByteAddressBuffer last_answer : register(u0, space5);
ByteAddressBuffer last_asked : register(t0, space5);
// 一支里有人提前走了，剩下的和另一支汇合：合计的是所有还在的，不是各支各算
[RootSignature(RSL)] [numthreads(4, 1, 1)]
void cs_join(uint i : SV_GroupIndex)
{
    const uint a = last_asked.Load(i * 4);
    if (a & 1) {
        last_answer.Store(i * 32, 100 + i);
        if (a & 2) return;
    }
    last_answer.Store(i * 32 + 4, WaveActiveSum(i + 1));
}
[RootSignature(RSL)] [numthreads(4, 1, 1)]
void cs_join_or(uint i : SV_GroupIndex) // || 会短路：两条路进同一块
{
    if ((last_asked.Load(i * 4) & 1) || last_asked.Load(64 + i * 4)) last_answer.Store(i * 32, WaveActiveCountBits(true));
}
[RootSignature(RSL)] [numthreads(4, 1, 1)]
void cs_join_loop(uint i : SV_GroupIndex) // 循环里有人半路 break
{
    uint sum = 0;
    [loop] for (uint n = 0; n < 4; n++) {
        const uint a = last_asked.Load(128 + n * 16 + i * 4);
        if (a & 1) {
            last_answer.Store(i * 32 + 4 + n * 4, 100 + n);
            if (a & 2) break;
        }
        sum = sum * 10 + WaveActiveSum(1);
    }
    last_answer.Store(i * 32, sum);
}
#ifdef WIDE
[RootSignature(RSL)] [numthreads(4, 1, 1)]
void cs_wide(uint i : SV_GroupIndex) // 先读 64 位的旧数，盖掉，后面的分支里才用旧数
{
    const uint64_t old = last_answer.Load<uint64_t>(i * 32);
    last_answer.Store<uint64_t>(i * 32, 7 + i);
    if (last_asked.Load(i * 4) & 1) last_answer.Store<uint64_t>(i * 32 + 8, old);
}
#endif
[RootSignature(RSL)] [numthreads(4, 1, 1)]
void cs_wide_waves(uint i : SV_GroupIndex, uint3 group : SV_GroupID) // 64 位的波操作：进位、正负、低的一半才分得出大小的
{
    const uint2 v = last_asked.Load2(96 + i * 8);
    const int64_t x = (int64_t)((uint64_t)v.y << 32 | v.x);
    int64_t a[4];
    if (group.x == 0) a[0] = WaveActiveSum(x), a[1] = WavePrefixSum(x), a[2] = WaveActiveProduct(x | 1), a[3] = WavePrefixProduct(x | 1);
    else if (group.x == 1) a[0] = WaveActiveMin(x), a[1] = WaveActiveMax(x), a[2] = WaveActiveMin((uint64_t)x), a[3] = WaveActiveMax((uint64_t)x);
    else a[0] = WaveActiveBitAnd((uint64_t)x | 0xf00000000ull), a[1] = WaveActiveBitOr((uint64_t)x), a[2] = WaveActiveBitXor((uint64_t)x), a[3] = WaveReadLaneAt(x, 3 - i) + WaveReadLaneFirst(x) + WaveActiveAllEqual(x);
    for (uint k = 0; k < 4; k++) last_answer.Store2(group.x * 128 + i * 32 + k * 8, uint2((uint)a[k], (uint)((uint64_t)a[k] >> 32)));
}
#ifdef SHORT
[RootSignature(RSL)] [numthreads(4, 1, 1)]
void cs_switch_short(uint i : SV_GroupIndex) // 按 16 位的数分支；几个相等比较也会被合成一个 switch
{
    const uint16_t kind = (uint16_t)last_asked.Load(80 + i * 4);
    uint said = 7;
    [forcecase] switch (kind) {
    case 1: said = last_asked.Load(0) + 100; break;
    case 0x7ff0: said = last_asked.Load(4) + 200; break;
    case 5: said = last_asked.Load(8) + 300; break;
    case 6: said = last_asked.Load(12) + 400; break;
    }
    if (kind == (uint16_t)1 || kind == (uint16_t)2 || kind == (uint16_t)5 || kind == (uint16_t)0x7ff0) last_answer.Store(i * 32 + 4, last_asked.Load(16));
    last_answer.Store(i * 32, said);
}
#endif
// 问大小：第几级过了界，宽高深答 0、级数照答。用 old.hlsl 那间屋子的贴图
RWByteAddressBuffer size_answer : register(u1);
Texture2D<float4> size_flat : register(t0);
Texture2DArray<float4> size_layers : register(t1);
Texture3D<float4> size_deep : register(t3);
Texture1D<float2> size_line : register(t10);
[numthreads(1, 1, 1)]
void cs_sizes(uint3 at : SV_DispatchThreadID)
{
    static const uint levels[4] = { 0, 3, 4, 40 };
    const uint level = levels[at.x & 3];
    uint w, h, d, l;
    size_flat.GetDimensions(level, w, h, l);
    size_answer.Store4(at.x * 768, uint4(w, h, l, 0));
    size_layers.GetDimensions(level, w, h, d, l);
    size_answer.Store4(at.x * 768 + 16, uint4(w, h, d, l));
    size_deep.GetDimensions(level, w, h, d, l);
    size_answer.Store4(at.x * 768 + 32, uint4(w, h, d, l));
    size_line.GetDimensions(level, w, l);
    size_answer.Store4(at.x * 768 + 48, uint4(w, l, 0, 0));
}
float4 ps_places_over(Way w) : SV_Target // 采样点号过了界（目标是四个采样点的）：答 0
{
    const uint k = (uint)w.at.x; // 读的是 (1, 1) 那个像素
    return float4(GetRenderTargetSamplePosition(k * 2), GetRenderTargetSamplePosition(k * 4) + GetRenderTargetSamplePosition(k * 40) * 2);
}
