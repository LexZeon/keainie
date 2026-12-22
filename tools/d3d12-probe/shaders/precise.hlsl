// SPDX-License-Identifier: MIT
// 标了 precise 的运算不许换次序、不许合并（v5-69）。DXIL 里就是没有 fast 标志的四则运算、带 dx.precise 的调用。
//   cs_main 几个式子，结果按位写进 u0
//   vs_depth、vs_base 同一个位置算两遍（先只写深度，再按「相等」画颜色），多出来的一项运行时才知道是 0：两遍一个比特都不该差
//   ps_push_depth、ps_push_base 像素自己写深度：每个像素照一个图案往里推一点。两遍用同一串算式，都没标 precise；
//     程序就靠两遍算得一样，第二遍才敢按「相等」比（角色的皮肤、头发常这么做）
//   vs_free_depth、vs_free_base 同 vs_depth、vs_base，可什么都没标 precise，传给像素的位置也是各算各的
// 用 dxc 编：-T cs_6_0 -E cs_main；-T vs_6_0 -E vs_depth、vs_base、vs_free_depth、vs_free_base；-T ps_6_0 -E ps_base、ps_push_depth、ps_push_base
#define RS "RootConstants(num32BitConstants=28, b0), UAV(u0)"

cbuffer K : register(b0)
{
    float4 far_big, far_small; // 离原点很远的位置拆成大小两截；w 是别的数
    float4 eye_big, eye_small;
    float4 row[3];             // 投影的 x、y、w 三行；z 是 near / w
};
RWByteAddressBuffer result : register(u0);

[RootSignature(RS)]
[numthreads(1, 1, 1)]
void cs_main()
{
    float a = far_big.w, b = far_small.w, c = eye_big.w, d = eye_small.w;
    // 大数先相减，再加小的
    precise float3 at = row[0].xyz + (row[1].xyz + ((far_big.xyz - eye_big.xyz) + (far_small.xyz - eye_small.xyz)));
    result.Store3(0, asuint(at));
    // 两数之和丢掉的零头
    precise float sum = a + b;
    precise float lost = b - (sum - a);
    result.Store2(12, uint2(asuint(sum), asuint(lost)));
    // 乘完先舍入再加
    precise float two = c * d;
    precise float rest = c * d - row[2].x;
    precise float mads = mad(c, d, -row[2].x);
    result.Store3(20, uint3(asuint(two), asuint(rest), asuint(mads)));
    // 带补偿的累加
    precise float total = a, carry = 0;
    [loop] for (uint i = 0; i < 1000; i++)
    {
        precise float y = b - carry;
        precise float t = total + y;
        carry = (t - total) - y;
        total = t;
    }
    result.Store2(32, uint2(asuint(total), asuint(carry)));
    // 除了再乘
    precise float third = c / row[2].y;
    precise float back = third * row[2].y - c;
    result.Store2(40, uint2(asuint(third), asuint(back)));
}

struct V {
    float4 pos : SV_Position;
    float3 world : WORLD;
};

float hash(uint n)
{
    n = (n ^ 61) ^ (n >> 16);
    n *= 9;
    n ^= n >> 4;
    n *= 0x27d4eb2d;
    n ^= n >> 15;
    return (n & 0xffff) / 65536.0;
}

// 40x40 个小方格，每个角的高低不一样
float3 corner(uint id)
{
    static const uint2 corners[6] = { uint2(0, 0), uint2(1, 0), uint2(0, 1), uint2(0, 1), uint2(1, 0), uint2(1, 1) };
    uint cell = id / 6;
    uint2 at = uint2(cell % 40, cell / 40) + corners[id % 6];
    return float3(at.x * 0.37, at.y * 0.41, hash(at.y * 41 + at.x) * 0.9);
}

float4 project(float3 local, out float3 world)
{
    precise float3 near_eye = (far_big.xyz - eye_big.xyz) + (far_small.xyz - eye_small.xyz) + local;
    precise float4 p;
    p.x = near_eye.x * row[0].x + near_eye.y * row[0].y + near_eye.z * row[0].z + row[0].w;
    p.y = near_eye.x * row[1].x + near_eye.y * row[1].y + near_eye.z * row[1].z + row[1].w;
    p.w = near_eye.x * row[2].x + near_eye.y * row[2].y + near_eye.z * row[2].z + row[2].w;
    p.z = p.w * 0.25 - near_eye.z * 0.125;
    world = near_eye;
    return p;
}

[RootSignature(RS)]
float4 vs_depth(uint id : SV_VertexID) : SV_Position
{
    float3 unused;
    precise float4 p = project(corner(id), unused);
    return p;
}

[RootSignature(RS)]
V vs_base(uint id : SV_VertexID)
{
    V v;
    precise float4 p = project(corner(id), v.world);
    if (far_small.w > 1) p.z += 0.001 * p.w; // 总是不进来
    v.pos = p;
    v.world = v.world * 3 + p.xyz;
    return v;
}

float4 project_free(float3 local, out float3 world)
{
    float3 near_eye = (far_big.xyz - eye_big.xyz) + (far_small.xyz - eye_small.xyz) + local;
    float4 p;
    p.x = near_eye.x * row[0].x + near_eye.y * row[0].y + near_eye.z * row[0].z + row[0].w;
    p.y = near_eye.x * row[1].x + near_eye.y * row[1].y + near_eye.z * row[1].z + row[1].w;
    p.w = near_eye.x * row[2].x + near_eye.y * row[2].y + near_eye.z * row[2].z + row[2].w;
    p.z = p.w * 0.25 - near_eye.z * 0.125;
    world = near_eye;
    return p;
}

[RootSignature(RS)]
V vs_free_depth(uint id : SV_VertexID)
{
    V v;
    v.pos = project_free(corner(id), v.world);
    return v;
}

struct More {
    V v;
    float4 more : MORE; // 颜色那遍还要别的：同样几个数在这一遍里有别的用处
};

[RootSignature(RS)]
More vs_free_base(uint id : SV_VertexID)
{
    More m;
    m.v.pos = project_free(corner(id), m.v.world);
    float3 absolute = m.v.world + eye_big.xyz + eye_small.xyz;
    m.more = float4(absolute * row[0].x + m.v.world * row[2].z, m.v.pos.w * 0.25 + m.v.world.y * row[2].y);
    return m;
}

uint ps_base(V v) : SV_Target { return v.world.x > -1e9 ? 1 : 2; }

// 往里推多少：图案（五个一循环）加一点噪声，越远推得越少，再乘上法线朝不朝着眼睛
float push_of(float4 at, float3 world)
{
    float w = at.w;
    float noise = frac(52.9829189 * frac(dot(floor(at.xy), float2(0.06711056, 0.00583715))));
    float pattern = (float)(((uint)at.x + 2 * (uint)at.y) % 5);
    float far = saturate((log2(w) * 0.30102999 + 1) * 0.25);
    float3 toward = normalize(world);
    float facing = dot(toward, normalize(float3(row[0].y, row[1].y, row[2].y) + 0.3));
    return max(0, ((pattern + noise) / 6.0 - 0.3) * eye_small.w * (1 - far) * (1.5 + facing));
}

float ps_push_depth(V v) : SV_Depth
{
    float push = push_of(v.pos, v.world);
    return min(v.pos.z * v.pos.w / (v.pos.w + push), v.pos.z);
}

uint ps_push_base(V v, out float depth : SV_Depth) : SV_Target
{
    float push = push_of(v.pos, v.world);
    depth = min(v.pos.z * v.pos.w / (v.pos.w + push), v.pos.z);
    // 同样几个数在这一遍里还拿去算别的，编译器有理由换个次序
    float near = 1 / (v.pos.w + push), shade = log2(v.pos.w) * near + v.pos.z * near;
    float3 moved = v.world - normalize(v.world) * push;
    shade += dot(moved, v.world) * near + push / v.pos.w;
    return shade > -1e9 ? 1 : 2;
}
