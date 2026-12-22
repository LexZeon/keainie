// SPDX-License-Identifier: MIT
// 按严格方式编的着色器（dxc -Gis）里，NaN、无穷、正负 0 怎么比、怎么取大取小（v5-69）。DXIL 里就是没有 fast 标志的 fcmp、带 dx.precise 的 FMax、FMin、Saturate。
// 八个数两两配对，一对一个线程；数从缓冲里读，编译的时候不知道。
// 用 dxc 编：-T cs_6_0 -E cs_main -Gis
#define RS "UAV(u0)"
RWByteAddressBuffer data : register(u0);

// NaN 是哪一种、0 带不带负号不比（规范没说死）
uint tidy(float x) { return isnan(x) ? 0x7fc00000 : x == 0 ? 0 : asuint(x); }

[RootSignature(RS)]
[numthreads(64, 1, 1)]
void cs_main(uint t : SV_DispatchThreadID)
{
    float a = asfloat(data.Load(t / 8 * 4)), b = asfloat(data.Load(t % 8 * 4));
    uint compared = 0;
    if (a < b) compared |= 1;
    if (a <= b) compared |= 2;
    if (a > b) compared |= 4;
    if (a >= b) compared |= 8;
    if (a == b) compared |= 16;
    if (a != b) compared |= 32;
    if (!(a < b)) compared |= 64;
    if (!(a <= b)) compared |= 128;
    if (!(a > b)) compared |= 256;
    if (!(a >= b)) compared |= 512;
    uint at = 64 + t * 32;
    data.Store4(at, uint4(compared, tidy(max(a, b)), tidy(min(a, b)), tidy(saturate(a))));
    // 现算出来的 NaN：0 / 0、无穷减无穷、0 乘无穷；程序常拿比较来挡
    float ratio = a / b, gap = a - b, product = a * b;
    uint made = 0;
    if (isnan(ratio)) made |= 1;
    if (isnan(gap)) made |= 2;
    if (isnan(product)) made |= 4;
    if (!(ratio > 0)) made |= 8;
    if (!(gap >= 0)) made |= 16;
    if (gap < 0) made |= 32;
    if (!(product <= 1)) made |= 64;
    data.Store2(at + 16, uint2(made, tidy(max(ratio, 0.25))));
}
