// SPDX-License-Identifier: MIT
// 几次计算之间不隔屏障，先后由显卡定（v5-72）：都只往 data 里取大，谁先谁后做完都一样；用哪个数、写哪一格全从根常量、根视图、表里来，
// 哪一次用错了别的那次的状态，格子里的数就不对
//   cs_light 短的；cs_heavy 写的数大 50，前面多算一大段（代码长、转很多圈）；cs_peek 和 cs_heavy 一样长，写的是第 count 格里现在的数（要看见前面写的，就不能挪到前面去）；cs_peek_next 一次读两格、拿后一格的数比过才写前一格，
//   cs_peek_same 读的就是自己要写的那一格、可是把读到的数写去第 count 格，也都不能挪；
//   cs_peek_gate 要写的那一格不到 100 才写，cs_peek_free 那一格还是 0 才写，cs_peek_turn 那一格没到 turns 才写，cs_peek_ids 比得过才写、可是还写了第 count 格，看见旧的答案就变，也不能挪；
//   cs_peek_more 拿 value 比、写的数大得多，cs_peek_two 比不过这一格就去写第 count 格，cs_peek_path 写的数看走的是哪条路，cs_peek_array、cs_peek_once 只有头一回比得过才写（记在数组里、记在变量里），cs_peek_loop 比得过就写、写完加大再来一遍，cs_peek_other 看这一格写那一格，cs_peek_both 头一次看得没事、第二次有事，也不能挪；
//   cs_peek_fine 拿来比的就是要写的数：看见旧的顶多白写一次，挪了答案也一样；
//   cs_twice 把每一格乘 2 加 1（普通的写，前后都要隔屏障）
// 用 dxc 编：-T cs_6_0 -E 各入口
#define RS "RootConstants(num32BitConstants=4, b0), UAV(u0), DescriptorTable(SRV(t0))"
cbuffer K : register(b0) { uint slot, value, turns, count; };
RWByteAddressBuffer data : register(u0);
Buffer<uint> table : register(t0);

[RootSignature(RS)] [numthreads(4, 1, 1)]
void cs_light(uint3 id : SV_DispatchThreadID)
{
    uint old = value * 100 + table[0] + id.x;
    data.InterlockedMax(slot * 4, old);
}

uint slow(uint x)
{
    float4 a = float4(x, slot, value, 1);
    [loop] for (uint i = 0; i < turns; i++) {
        a = float4(sin(a.y + 1), cos(a.z), sqrt(abs(a.w)) + 1, frac(a.x * 1.7));
        a += float4(dot(a, a), a.x * a.y, exp2(-abs(a.z)), log2(abs(a.w) + 1.5));
        a = a.yzwx * 0.5 + float4(atan(a.x), a.y, tan(a.z * 0.1), pow(abs(a.w) + 0.1, 1.3));
        a = clamp(a, -4, 4);
    }
    return any(a > 5) ? 9999 : 0;
}
[RootSignature(RS)] [numthreads(4, 1, 1)]
void cs_heavy(uint3 id : SV_DispatchThreadID) { data.InterlockedMax(slot * 4, slow(id.x) + value * 100 + 50 + table[0] + id.x); }

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek(uint3 id : SV_DispatchThreadID) { data.InterlockedMax(slot * 4, slow(id.x) + data.Load(count * 4)); }

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_next(uint3 id : SV_DispatchThreadID)
{
    uint small = slow(id.x) + value;
    uint2 two = data.Load2(count * 4);
    if (two.y < small) data.InterlockedMax(count * 4, small);
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_same(uint3 id : SV_DispatchThreadID)
{
    uint old = data.Load(slot * 4);
    data.InterlockedMax(slot * 4, 1);
    data.InterlockedMax(count * 4, slow(id.x) + old);
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_gate(uint3 id : SV_DispatchThreadID)
{
    uint big = slow(id.x) + value * 1000 + 100;
    if (data.Load(slot * 4) < 100) data.InterlockedMax(slot * 4, big);
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_free(uint3 id : SV_DispatchThreadID)
{
    uint big = slow(id.x) + value * 1000;
    if (float(data.Load(slot * 4)) == 0) data.InterlockedMax(slot * 4, big);
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_turn(uint3 id : SV_DispatchThreadID)
{
    uint big = slow(id.x) + value * 1000;
    if (data.Load(slot * 4) < turns) data.InterlockedMax(slot * 4, big);
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_ids(uint3 id : SV_DispatchThreadID)
{
    uint small = slow(id.x) + value;
    if (data.Load(slot * 4) < small) {
        data.InterlockedMax(slot * 4, small);
        data.InterlockedMax(count * 4, 1);
    }
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_more(uint3 id : SV_DispatchThreadID)
{
    uint big = slow(id.x) + value * 1000;
    if (data.Load(slot * 4) < value) data.InterlockedMax(slot * 4, big);
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_two(uint3 id : SV_DispatchThreadID)
{
    uint mine = slow(id.x) + value * 10, a = data.Load(slot * 4), b = data.Load(count * 4);
    if (mine > a) data.InterlockedMax(slot * 4, mine);
    else if (mine > b) data.InterlockedMax(count * 4, mine);
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_path(uint3 id : SV_DispatchThreadID)
{
    uint mine = slow(id.x) + value;
    [branch] if (mine > data.Load(slot * 4)) mine = slow(id.x + 1) + 5000;
    data.InterlockedMax(slot * 4, mine);
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_array(uint3 id : SV_DispatchThreadID)
{
    uint times[2] = { 0, 0 };
    [loop] for (uint i = 0; i < count; i++) {
        uint mine = slow(id.x + i) + value + i * 1000;
        [branch] if (data.Load(slot * 4) < mine) {
            uint before = times[slot & 1];
            times[0] = before + 1;
            [branch] if (before == 0) data.InterlockedMax(slot * 4, mine);
        }
    }
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_once(uint3 id : SV_DispatchThreadID)
{
    bool wrote = false;
    [loop] for (uint i = 0; i < count; i++) {
        uint mine = slow(id.x + i) + value + i * 1000;
        [branch] if (data.Load(slot * 4) < mine) {
            [branch] if (!wrote) data.InterlockedMax(slot * 4, mine);
            wrote = true;
        }
    }
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_loop(uint3 id : SV_DispatchThreadID)
{
    uint mine = slow(id.x) + value;
    [loop] while (data.Load(slot * 4) < mine) {
        data.InterlockedMax(slot * 4, mine);
        if (mine > 3000) return;
        mine += 1000;
    }
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_fine(uint3 id : SV_DispatchThreadID)
{
    uint mine = slow(id.x) + value * 100 + 100;
    if (data.Load(slot * 4) < mine) data.InterlockedMax(slot * 4, mine);
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_other(uint3 id : SV_DispatchThreadID)
{
    uint mine = slow(id.x) + value * 10;
    if (data.Load(slot * 4) < mine) data.InterlockedMax(count * 4, mine);
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_peek_both(uint3 id : SV_DispatchThreadID)
{
    uint mine = slow(id.x) + value + 100, big = slow(id.x + 1) + value * 1000;
    if (data.Load(count * 4) < mine) data.InterlockedMax(count * 4, mine);
    if (data.Load(slot * 4) < value) data.InterlockedMax(slot * 4, big);
}

[RootSignature(RS)] [numthreads(1, 1, 1)]
void cs_twice(uint3 id : SV_DispatchThreadID)
{
    for (uint i = 0; i < count; i++) data.Store(i * 4, data.Load(i * 4) * 2 + 1);
}
